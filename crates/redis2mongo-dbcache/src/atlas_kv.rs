use bson::doc;
use mongodb::bson::Document;
use mongodb::sync::Client;
use std::env;
use std::sync::{Mutex, OnceLock};

const KINDS: &[&str] = &[
   "string", "list", "hash", "set", "zset", "bitmap", "stream", "hll", "geo", "json",
];

static CLI_UPSTREAM: OnceLock<String> = OnceLock::new();

pub fn is_mirror_uri(uri: &str) -> bool {
   uri.starts_with("mongodb://") || uri.starts_with("mongodb+srv://")
}

/// `--db-upstream` is the switch operators pass. The mirror reads the same URI.
pub fn install_cli_upstream(uri: &str) {
   if is_mirror_uri(uri) {
      let _ = CLI_UPSTREAM.set(uri.to_string());
   }
}

fn upstream_uri() -> Option<String> {
   match env::var("REDIS2MONGO_DB_UPSTREAM") {
      Ok(uri) if !uri.is_empty() => Some(uri),
      _ => CLI_UPSTREAM.get().cloned(),
   }
}

pub fn enabled() -> bool {
   static ON: OnceLock<bool> = OnceLock::new();
   *ON.get_or_init(|| upstream_uri().as_deref().is_some_and(is_mirror_uri))
}

pub fn collection_name(kind: &str) -> String {
   let prefix = env::var("REDIS2MONGO_ATLAS_COLLECTION_PREFIX").unwrap_or_default();
   format!("{prefix}{kind}")
}

fn database_name() -> String {
   env::var("REDIS2MONGO_ATLAS_DB").unwrap_or_else(|_| "redis2mongo".to_string())
}

fn client() -> Result<Client, String> {
   static CLIENT: Mutex<Option<Client>> = Mutex::new(None);
   let mut guard = CLIENT.lock().map_err(|err| err.to_string())?;
   if let Some(existing) = guard.clone() {
      return Ok(existing);
   }
   let uri = upstream_uri().ok_or_else(|| "atlas upstream is unset".to_string())?;
   let connected = Client::with_uri_str(&uri).map_err(|err| err.to_string())?;
   *guard = Some(connected.clone());
   Ok(connected)
}

pub fn upsert_payload(kind: &str, key: &str, payload: &str) -> Result<(), String> {
   let collection = client()?
      .database(&database_name())
      .collection::<Document>(&collection_name(kind));
   let body = doc! { "_id": key, "type": kind, "payload": payload };
   collection
      .replace_one(doc! { "_id": key }, body)
      .upsert(true)
      .run()
      .map_err(|err| err.to_string())?;
   Ok(())
}

pub fn delete_key(key: &str) -> Result<(), String> {
   let db = client()?.database(&database_name());
   for kind in KINDS {
      db.collection::<Document>(&collection_name(kind))
         .delete_one(doc! { "_id": key })
         .run()
         .map_err(|err| err.to_string())?;
   }
   Ok(())
}

pub fn upsert_at(
   database: &str,
   collection: &str,
   kind: &str,
   key: &str,
   payload: &str,
) -> Result<(), String> {
   let collection = client()?
      .database(database)
      .collection::<Document>(collection);
   let body = doc! { "_id": key, "type": kind, "payload": payload };
   collection
      .replace_one(doc! { "_id": key }, body)
      .upsert(true)
      .run()
      .map_err(|err| err.to_string())?;
   Ok(())
}

pub fn find_string_payload(key: &str) -> Result<Option<String>, String> {
   Ok(find_payload(&database_name(), &collection_name("string"), key)?.map(|(_, payload)| payload))
}

/// Returns `(type, payload)` for a document this process wrote.
pub fn find_payload(database: &str, collection: &str, key: &str) -> Result<Option<(String, String)>, String> {
   let found = client()?
      .database(database)
      .collection::<Document>(collection)
      .find_one(doc! { "_id": key })
      .run()
      .map_err(|err| err.to_string())?;
   let Some(doc) = found else {
      return Ok(None);
   };
   let type_name = doc.get_str("type").unwrap_or("").to_string();
   let payload = doc.get_str("payload").unwrap_or("").to_string();
   Ok(Some((type_name, payload)))
}

#[cfg(test)]
mod tests {
   use super::is_mirror_uri;

   #[test]
   fn mirror_follows_mongodb_uris_only() {
      assert!(is_mirror_uri("mongodb://localhost:27017"));
      assert!(is_mirror_uri("mongodb+srv://cluster.example.net/"));
      assert!(!is_mirror_uri("redis://127.0.0.1"));
      assert!(!is_mirror_uri(""));
   }
}
