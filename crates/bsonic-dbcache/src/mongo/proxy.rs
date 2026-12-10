use super::backend::{AtlasBackend, FindQuery, MongoBackend, find_reply};
use super::scram::ScramServer;
use super::wire::{command_name, read_message, write_reply};
use crate::config::AuthUsers;
use bson::{Binary, Bson, Document, doc};
use std::collections::HashMap;
use std::io::{self, BufReader, BufWriter, Write};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};

// shortcut: cached finds live until a write to that namespace. There is no TTL.

struct CacheKey {
   ns: String,
   parts: Vec<u8>,
   generation: u64,
}

impl PartialEq for CacheKey {
   fn eq(&self, other: &Self) -> bool {
      self.ns == other.ns && self.generation == other.generation && self.parts == other.parts
   }
}

impl Eq for CacheKey {}

impl std::hash::Hash for CacheKey {
   fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
      self.ns.hash(state);
      self.generation.hash(state);
      self.parts.hash(state);
   }
}

struct Shared<B> {
   backend: B,
   users: AuthUsers,
   generation: Mutex<HashMap<String, u64>>,
   cache: Mutex<HashMap<CacheKey, Vec<Document>>>,
}

struct Session {
   authed: bool,
   conversation: Option<(i32, ScramServer)>,
   next_id: i32,
}

pub fn credentials_from_uri(uri: &str) -> Option<(String, String)> {
   let rest = uri
      .strip_prefix("mongodb+srv://")
      .or_else(|| uri.strip_prefix("mongodb://"))?;
   let (creds, _) = rest.split_once('@')?;
   let (user, pass) = creds.split_once(':')?;
   Some((percent_decode(user), percent_decode(pass)))
}

pub fn start_mongo_proxy(
   listen: &str,
   upstream_uri: &str,
   users: &AuthUsers,
) -> io::Result<JoinHandle<()>> {
   let backend = AtlasBackend::connect(upstream_uri).map_err(io::Error::other)?;
   let listener = TcpListener::bind(listen)?;
   let shared = Arc::new(Shared::new(backend, users.clone()));
   thread::Builder::new()
      .name("bsonic-mongo-proxy".into())
      .spawn(move || accept_loop(listener, shared))
}

pub fn spawn_mongo_proxy(
   backend: impl MongoBackend + 'static,
   users: &AuthUsers,
) -> io::Result<SocketAddr> {
   let listener = TcpListener::bind("127.0.0.1:0")?;
   let addr = listener.local_addr()?;
   let shared = Arc::new(Shared::new(backend, users.clone()));
   thread::Builder::new()
      .name("bsonic-mongo-test".into())
      .spawn(move || accept_loop(listener, shared))?;
   Ok(addr)
}

impl<B: MongoBackend> Shared<B> {
   fn new(backend: B, users: AuthUsers) -> Self {
      Self {
         backend,
         users,
         generation: Mutex::new(HashMap::new()),
         cache: Mutex::new(HashMap::new()),
      }
   }

   fn generation(&self, ns: &str) -> u64 {
      self
         .generation
         .lock()
         .unwrap_or_else(|e| e.into_inner())
         .get(ns)
         .copied()
         .unwrap_or(0)
   }

   fn invalidate(&self, ns: &str) {
      self
         .generation
         .lock()
         .unwrap_or_else(|e| e.into_inner())
         .entry(ns.to_string())
         .and_modify(|g| *g += 1)
         .or_insert(1);
      self
         .cache
         .lock()
         .unwrap_or_else(|e| e.into_inner())
         .retain(|key, _| key.ns != ns);
   }
}

fn accept_loop<B: MongoBackend + 'static>(listener: TcpListener, shared: Arc<Shared<B>>) {
   loop {
      let Ok((stream, _)) = listener.accept() else {
         break;
      };
      let shared = Arc::clone(&shared);
      let _ = thread::Builder::new()
         .name("bsonic-mongo-conn".into())
         .spawn(move || {
            if let Err(err) = serve_conn(stream, &shared)
               && err.kind() != io::ErrorKind::UnexpectedEof
            {
               eprintln!("bsonic: mongo proxy connection: {err}");
            }
         });
   }
}

fn serve_conn<B: MongoBackend + 'static>(stream: TcpStream, shared: &Shared<B>) -> io::Result<()> {
   let _ = stream.set_nodelay(true);
   let mut reader = BufReader::new(stream.try_clone()?);
   let mut writer = BufWriter::new(stream);
   let mut session = Session {
      authed: shared.users.is_empty(),
      conversation: None,
      next_id: 1,
   };
   loop {
      let (request_id, op, body) = read_message(&mut reader)?;
      let reply = dispatch(&body, shared, &mut session);
      write_reply(&mut writer, request_id, op, &reply)?;
      writer.flush()?;
   }
}

fn dispatch<B: MongoBackend>(
   body: &Document,
   shared: &Shared<B>,
   session: &mut Session,
) -> Document {
   let name = command_name(body).unwrap_or("");
   if !session.authed
      && !matches!(
         name,
         "hello" | "ismaster" | "isMaster" | "saslStart" | "saslContinue"
      )
   {
      return err("authentication required");
   }
   match name {
      "hello" | "ismaster" | "isMaster" => hello(body, shared),
      "saslStart" => sasl_start(body, shared, session),
      "saslContinue" => sasl_continue(body, session),
      "ping" | "endSessions" | "killCursors" => doc! { "ok": 1.0 },
      "find" => find_cmd(body, shared),
      "insert" => write_cmd(body, shared, WriteKind::Insert),
      "update" => write_cmd(body, shared, WriteKind::Update),
      "delete" => write_cmd(body, shared, WriteKind::Delete),
      // shortcut: one firstBatch and cursor id 0; clients must not call getMore
      "getMore" => err("getMore is not supported"),
      _ => err("command not supported"),
   }
}

enum WriteKind {
   Insert,
   Update,
   Delete,
}

fn hello<B: MongoBackend>(body: &Document, shared: &Shared<B>) -> Document {
   let mut reply = doc! {
      "isWritablePrimary": true,
      "ismaster": true,
      "minWireVersion": 0_i32,
      "maxWireVersion": 21_i32,
      "maxBsonObjectSize": 16_777_216_i32,
      "maxMessageSizeBytes": 48_000_000_i32,
      "maxWriteBatchSize": 100_000_i32,
      "ok": 1.0,
   };
   if body.contains_key("saslSupportedMechs") && !shared.users.is_empty() {
      reply.insert("saslSupportedMechs", vec!["SCRAM-SHA-256"]);
   }
   reply
}

fn sasl_start<B: MongoBackend>(
   body: &Document,
   shared: &Shared<B>,
   session: &mut Session,
) -> Document {
   // shortcut: no SASLprep; passwords are compared as stored UTF-8
   if body.get_str("mechanism").ok() != Some("SCRAM-SHA-256") {
      return err("mechanism not supported");
   }
   let Ok(client_first) = payload_text(body) else {
      return err("sasl payload");
   };
   let Some(user) = scram_user(&client_first) else {
      return err("sasl payload");
   };
   let Some(password) = shared.users.password(user) else {
      return err("authentication failed");
   };
   let Ok((server, server_first)) = ScramServer::start(password, &client_first) else {
      return err("authentication failed");
   };
   let id = session.next_id;
   session.next_id = session.next_id.wrapping_add(1);
   session.conversation = Some((id, server));
   doc! {
      "conversationId": id,
      "done": false,
      "payload": binary(server_first.into_bytes()),
      "ok": 1.0,
   }
}

fn sasl_continue(body: &Document, session: &mut Session) -> Document {
   let id = match body.get("conversationId") {
      Some(Bson::Int32(n)) => *n,
      Some(Bson::Int64(n)) => *n as i32,
      _ => return err("conversationId"),
   };
   let Some((active, server)) = session.conversation.as_ref() else {
      return err("conversationId");
   };
   if *active != id {
      return err("conversationId");
   }
   let Ok(client_final) = payload_text(body) else {
      return err("sasl payload");
   };
   match server.finish(&client_final) {
      Ok(server_final) => {
         session.authed = true;
         session.conversation = None;
         doc! {
            "conversationId": id,
            "done": true,
            "payload": binary(server_final.into_bytes()),
            "ok": 1.0,
         }
      }
      Err(_) => err("authentication failed"),
   }
}

fn find_cmd<B: MongoBackend>(body: &Document, shared: &Shared<B>) -> Document {
   let Some(ns) = namespace(body, "find") else {
      return err("namespace");
   };
   let query = FindQuery {
      filter: document_field(body, "filter"),
      sort: optional_document(body, "sort"),
      projection: optional_document(body, "projection"),
      limit: optional_i64(body, "limit"),
      skip: optional_i64(body, "skip").map(|n| n.max(0) as u64),
   };
   let parts = bson::to_vec(&doc! {
      "filter": query.filter.clone(),
      "sort": query.sort.clone().unwrap_or_default(),
      "projection": query.projection.clone().unwrap_or_default(),
      "limit": query.limit.unwrap_or(-1),
      "skip": query.skip.unwrap_or(0) as i64,
   })
   .unwrap_or_default();
   let generation = shared.generation(&ns);
   let key = CacheKey {
      ns: ns.clone(),
      parts,
      generation,
   };
   if let Some(hit) = shared
      .cache
      .lock()
      .unwrap_or_else(|e| e.into_inner())
      .get(&key)
      .cloned()
   {
      return find_reply(&ns, hit);
   }
   match shared.backend.find(&ns, &query) {
      Ok(docs) => {
         shared
            .cache
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .insert(key, docs.clone());
         find_reply(&ns, docs)
      }
      Err(message) => err(&message),
   }
}

fn write_cmd<B: MongoBackend>(body: &Document, shared: &Shared<B>, kind: WriteKind) -> Document {
   let field = match kind {
      WriteKind::Insert => "insert",
      WriteKind::Update => "update",
      WriteKind::Delete => "delete",
   };
   let Some(ns) = namespace(body, field) else {
      return err("namespace");
   };
   let result = match kind {
      WriteKind::Insert => {
         let docs = documents_field(body, "documents");
         shared
            .backend
            .insert(&ns, docs)
            .map(|n| doc! { "n": n as i32, "ok": 1.0 })
      }
      WriteKind::Update => {
         let updates = documents_field(body, "updates");
         shared.backend.update(&ns, &updates).map(|stats| {
            let mut reply = doc! {
               "n": stats.n as i32,
               "nModified": stats.n_modified as i32,
               "ok": 1.0,
            };
            if let Some(id) = stats.upserted_id {
               reply.insert("upserted", vec![doc! { "index": 0_i32, "_id": id }]);
            }
            reply
         })
      }
      WriteKind::Delete => {
         let deletes = documents_field(body, "deletes");
         shared
            .backend
            .delete(&ns, &deletes)
            .map(|n| doc! { "n": n as i32, "ok": 1.0 })
      }
   };
   match result {
      Ok(reply) => {
         shared.invalidate(&ns);
         reply
      }
      Err(message) => err(&message),
   }
}

fn namespace(body: &Document, command: &str) -> Option<String> {
   let coll = match body.get(command)? {
      Bson::String(name) => name.clone(),
      _ => return None,
   };
   let db = body.get_str("$db").ok()?;
   if db.is_empty() || coll.is_empty() {
      return None;
   }
   Some(format!("{db}.{coll}"))
}

fn documents_field(body: &Document, key: &str) -> Vec<Document> {
   match body.get(key) {
      Some(Bson::Array(items)) => items
         .iter()
         .filter_map(|item| match item {
            Bson::Document(doc) => Some(doc.clone()),
            _ => None,
         })
         .collect(),
      _ => Vec::new(),
   }
}

fn document_field(body: &Document, key: &str) -> Document {
   optional_document(body, key).unwrap_or_default()
}

fn optional_document(body: &Document, key: &str) -> Option<Document> {
   match body.get(key) {
      Some(Bson::Document(doc)) => Some(doc.clone()),
      _ => None,
   }
}

fn optional_i64(body: &Document, key: &str) -> Option<i64> {
   match body.get(key) {
      Some(Bson::Int32(n)) => Some(i64::from(*n)),
      Some(Bson::Int64(n)) => Some(*n),
      Some(Bson::Double(n)) => Some(*n as i64),
      _ => None,
   }
}

fn payload_text(body: &Document) -> Result<String, ()> {
   match body.get("payload") {
      Some(Bson::String(text)) => Ok(text.clone()),
      Some(Bson::Binary(binary)) => String::from_utf8(binary.bytes.clone()).map_err(|_| ()),
      _ => Err(()),
   }
}

fn scram_user(client_first: &str) -> Option<&str> {
   let bare = client_first.strip_prefix("n,,")?;
   bare.split(',').next()?.strip_prefix("n=")
}

fn binary(bytes: Vec<u8>) -> Bson {
   Bson::Binary(Binary {
      subtype: bson::spec::BinarySubtype::Generic,
      bytes,
   })
}

fn err(message: &str) -> Document {
   doc! { "ok": 0.0, "errmsg": message, "code": 59_i32 }
}

fn percent_decode(value: &str) -> String {
   let mut bytes = Vec::with_capacity(value.len());
   let mut iter = value.as_bytes().iter();
   while let Some(&byte) = iter.next() {
      if byte == b'%' {
         let high = iter.next().copied();
         let low = iter.next().copied();
         if let (Some(high), Some(low)) = (high, low)
            && let Ok(decoded) =
               u8::from_str_radix(std::str::from_utf8(&[high, low]).unwrap_or(""), 16)
         {
            bytes.push(decoded);
            continue;
         }
      }
      bytes.push(byte);
   }
   String::from_utf8_lossy(&bytes).into_owned()
}

#[cfg(test)]
mod tests {
   use super::*;
   use crate::mongo::wire::{read_op_msg, write_op_msg, OP_QUERY, OP_REPLY};
   use crate::mongo::backend::MemoryBackend;
   use std::io::{Read, Write};
   use std::net::TcpStream;

   fn roundtrip(stream: &mut TcpStream, id: i32, cmd: Document) -> Document {
      write_op_msg(stream, id, &cmd).unwrap();
      stream.flush().unwrap();
      let (got, body) = read_op_msg(stream).unwrap();
      assert_eq!(got, id);
      body
   }

   fn write_op_query(stream: &mut impl Write, id: i32, collection: &str, query: &Document) {
      let query_bytes = bson::to_vec(query).unwrap();
      let coll_bytes = collection.as_bytes();
      let len = (16 + 4 + coll_bytes.len() + 1 + 8 + query_bytes.len()) as i32;
      let mut buf = Vec::with_capacity(len as usize);
      buf.extend_from_slice(&len.to_le_bytes());
      buf.extend_from_slice(&id.to_le_bytes());
      buf.extend_from_slice(&0i32.to_le_bytes()); // responseTo
      buf.extend_from_slice(&OP_QUERY.to_le_bytes());
      buf.extend_from_slice(&0i32.to_le_bytes()); // flags
      buf.extend_from_slice(coll_bytes);
      buf.push(0); // null terminator
      buf.extend_from_slice(&0i32.to_le_bytes()); // numberToSkip
      buf.extend_from_slice(&(-1i32).to_le_bytes()); // numberToReturn
      buf.extend_from_slice(&query_bytes);
      stream.write_all(&buf).unwrap();
   }

   fn read_op_reply(stream: &mut impl Read) -> (i32, Document) {
      let mut len_buf = [0u8; 4];
      stream.read_exact(&mut len_buf).unwrap();
      let len = i32::from_le_bytes(len_buf) as usize;
      let mut rest = vec![0u8; len - 4];
      stream.read_exact(&mut rest).unwrap();
      let response_to = i32::from_le_bytes(rest[4..8].try_into().unwrap());
      let op = i32::from_le_bytes(rest[8..12].try_into().unwrap());
      assert_eq!(op, OP_REPLY);
      // After header: responseFlags(4) + cursorID(8) + startingFrom(4) + numberReturned(4) = 20
      // But rest starts after length, so: requestID(4) + responseTo(4) + opCode(4) + 20 = 32
      let doc_start = 32;
      let doc: Document = bson::from_slice(&rest[doc_start..]).unwrap();
      (response_to, doc)
   }

   #[test]
   fn credentials_percent_decode() {
      let (user, pass) =
         credentials_from_uri("mongodb+srv://alice:p%40ss@cluster.example.net/app").unwrap();
      assert_eq!(user, "alice");
      assert_eq!(pass, "p@ss");
      assert!(credentials_from_uri("postgres://localhost/db").is_none());
   }

   #[test]
   fn memory_proxy_crud_and_cache_invalidation() {
      let addr = spawn_mongo_proxy(MemoryBackend::new(), &AuthUsers::default()).unwrap();
      let mut stream = TcpStream::connect(addr).unwrap();

      let hello = roundtrip(&mut stream, 1, doc! { "hello": 1_i32, "$db": "admin" });
      assert_eq!(hello.get_f64("ok").unwrap(), 1.0);
      assert_eq!(hello.get_i32("maxWireVersion").unwrap(), 21);

      let inserted = roundtrip(
         &mut stream,
         2,
         doc! {
            "insert": "items",
            "$db": "app",
            "documents": [ { "_id": 1_i32, "n": 1_i32 } ],
         },
      );
      assert_eq!(inserted.get_i32("n").unwrap(), 1);

      let found = roundtrip(
         &mut stream,
         3,
         doc! { "find": "items", "$db": "app", "filter": { "_id": 1_i32 } },
      );
      let batch = found
         .get_document("cursor")
         .unwrap()
         .get_array("firstBatch")
         .unwrap();
      assert_eq!(batch.len(), 1);
      assert_eq!(batch[0].as_document().unwrap().get_i32("n").unwrap(), 1);

      let updated = roundtrip(
         &mut stream,
         4,
         doc! {
            "update": "items",
            "$db": "app",
            "updates": [ { "q": { "_id": 1_i32 }, "u": { "$set": { "n": 2_i32 } } } ],
         },
      );
      assert_eq!(updated.get_i32("nModified").unwrap(), 1);

      let found = roundtrip(
         &mut stream,
         5,
         doc! { "find": "items", "$db": "app", "filter": { "_id": 1_i32 } },
      );
      let batch = found
         .get_document("cursor")
         .unwrap()
         .get_array("firstBatch")
         .unwrap();
      assert_eq!(batch[0].as_document().unwrap().get_i32("n").unwrap(), 2);

      let deleted = roundtrip(
         &mut stream,
         6,
         doc! {
            "delete": "items",
            "$db": "app",
            "deletes": [ { "q": { "_id": 1_i32 }, "limit": 1_i32 } ],
         },
      );
      assert_eq!(deleted.get_i32("n").unwrap(), 1);

      let empty = roundtrip(
         &mut stream,
         7,
         doc! { "find": "items", "$db": "app", "filter": { "_id": 1_i32 } },
      );
      let batch = empty
         .get_document("cursor")
         .unwrap()
         .get_array("firstBatch")
         .unwrap();
      assert!(batch.is_empty());
   }

   #[test]
   fn op_query_hello_handshake() {
      let addr = spawn_mongo_proxy(MemoryBackend::new(), &AuthUsers::default()).unwrap();
      let mut stream = TcpStream::connect(addr).unwrap();

      write_op_query(&mut stream, 1, "admin.$cmd", &doc! { "isMaster": 1_i32 });
      stream.flush().unwrap();
      let (response_to, reply) = read_op_reply(&mut stream);
      assert_eq!(response_to, 1);
      assert_eq!(reply.get_f64("ok").unwrap(), 1.0);
      assert!(reply.get_bool("ismaster").unwrap());
      assert!(reply.get_i32("maxWireVersion").is_ok());

      write_op_query(&mut stream, 2, "admin.$cmd", &doc! { "hello": 1_i32 });
      stream.flush().unwrap();
      let (response_to, reply) = read_op_reply(&mut stream);
      assert_eq!(response_to, 2);
      assert_eq!(reply.get_f64("ok").unwrap(), 1.0);
      assert!(reply.get_bool("isWritablePrimary").unwrap());

      let hello = roundtrip(&mut stream, 3, doc! { "hello": 1_i32, "$db": "admin" });
      assert_eq!(hello.get_f64("ok").unwrap(), 1.0);
   }
}
