use bson::doc;
use mongodb::bson::Document;
use mongodb::sync::Client;
use std::env;
use std::sync::{Mutex, OnceLock};

const KINDS: &[&str] = &[
   "string", "list", "hash", "set", "zset", "bitmap", "stream", "hll", "geo", "json",
];

pub fn enabled() -> bool {
   static ON: OnceLock<bool> = OnceLock::new();
   *ON.get_or_init(|| {
      env::var("REDIS2MONGO_DB_UPSTREAM")
         .ok()
         .is_some_and(|uri| uri.starts_with("mongodb://") || uri.starts_with("mongodb+srv://"))
   })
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
   let uri = env::var("REDIS2MONGO_DB_UPSTREAM").map_err(|err| err.to_string())?;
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
