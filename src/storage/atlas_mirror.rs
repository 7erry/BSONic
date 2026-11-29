use std::cell::Cell;

use serde_json::{Map, Value, json};

use super::store::Store;
use super::value::Redis2Mongo;
use crate::dbcache::atlas_kv;

thread_local! {
   static COMMAND_KIND: Cell<&'static str> = const { Cell::new("") };
}

pub fn enabled() -> bool {
   atlas_kv::enabled()
}

pub struct CommandKind;

impl CommandKind {
   pub fn set(command: &[u8]) -> KindGuard {
      if enabled() {
         COMMAND_KIND.set(kind_of(command));
      }
      KindGuard
   }
}

pub struct KindGuard;

impl Drop for KindGuard {
   fn drop(&mut self) {
      COMMAND_KIND.set("");
   }
}

fn kind_of(command: &[u8]) -> &'static str {
   if command.eq_ignore_ascii_case(b"SETBIT")
      || command.eq_ignore_ascii_case(b"BITOP")
      || command.eq_ignore_ascii_case(b"BITFIELD")
   {
      "bitmap"
   } else if command.eq_ignore_ascii_case(b"PFADD") || command.eq_ignore_ascii_case(b"PFMERGE") {
      "hll"
   } else if command.eq_ignore_ascii_case(b"GEOADD") || command.eq_ignore_ascii_case(b"GEOSEARCHSTORE") {
      "geo"
   } else if command.eq_ignore_ascii_case(b"JSON.SET")
      || command.eq_ignore_ascii_case(b"JSON.DEL")
      || command.eq_ignore_ascii_case(b"JSON.FORGET")
      || command.eq_ignore_ascii_case(b"JSON.NUMINCRBY")
      || command.eq_ignore_ascii_case(b"JSON.NUMMULTBY")
      || command.eq_ignore_ascii_case(b"JSON.STRAPPEND")
      || command.eq_ignore_ascii_case(b"JSON.ARRAPPEND")
      || command.eq_ignore_ascii_case(b"JSON.ARRINSERT")
      || command.eq_ignore_ascii_case(b"JSON.ARRPOP")
      || command.eq_ignore_ascii_case(b"JSON.ARRTRIM")
      || command.eq_ignore_ascii_case(b"JSON.TOGGLE")
      || command.eq_ignore_ascii_case(b"JSON.CLEAR")
   {
      "json"
   } else if command.eq_ignore_ascii_case(b"LPUSH")
      || command.eq_ignore_ascii_case(b"RPUSH")
      || command.eq_ignore_ascii_case(b"LPOP")
      || command.eq_ignore_ascii_case(b"RPOP")
      || command.eq_ignore_ascii_case(b"LSET")
      || command.eq_ignore_ascii_case(b"LTRIM")
      || command.eq_ignore_ascii_case(b"LREM")
      || command.eq_ignore_ascii_case(b"LINSERT")
      || command.eq_ignore_ascii_case(b"LMOVE")
      || command.eq_ignore_ascii_case(b"RPOPLPUSH")
   {
      "list"
   } else if command.eq_ignore_ascii_case(b"HSET") || command.eq_ignore_ascii_case(b"HMSET") {
      "hash"
   } else if command.eq_ignore_ascii_case(b"SADD") || command.eq_ignore_ascii_case(b"SREM") {
      "set"
   } else if command.eq_ignore_ascii_case(b"ZADD") || command.eq_ignore_ascii_case(b"ZREM") {
      "zset"
   } else if command.eq_ignore_ascii_case(b"XADD")
      || command.eq_ignore_ascii_case(b"XDEL")
      || command.eq_ignore_ascii_case(b"XTRIM")
      || command.eq_ignore_ascii_case(b"XGROUP")
      || command.eq_ignore_ascii_case(b"XACK")
      || command.eq_ignore_ascii_case(b"XCLAIM")
      || command.eq_ignore_ascii_case(b"XAUTOCLAIM")
   {
      "stream"
   } else if command.eq_ignore_ascii_case(b"SET")
      || command.eq_ignore_ascii_case(b"SETNX")
      || command.eq_ignore_ascii_case(b"SETEX")
      || command.eq_ignore_ascii_case(b"INCR")
      || command.eq_ignore_ascii_case(b"APPEND")
   {
      "string"
   } else {
      ""
   }
}

/// Memory miss: return the Atlas string document's `payload.value`.
pub fn write_string(key: &[u8], out: &mut Vec<u8>) -> bool {
   if !enabled() {
      return false;
   }
   let Ok(key) = std::str::from_utf8(key) else {
      return false;
   };
   let Ok(Some(payload)) = atlas_kv::find_string_payload(key) else {
      return false;
   };
   let Some(value) = string_from_payload(&payload) else {
      return false;
   };
   crate::utils::resp::write_bulk(out, &value);
   true
}

pub(crate) fn string_from_payload(payload: &str) -> Option<String> {
   let parsed = serde_json::from_str::<Value>(payload).ok()?;
   parsed.get("value")?.as_str().map(str::to_owned)
}

pub fn sync_key(store: &Store, key: &[u8]) {
   let Ok(key) = std::str::from_utf8(key) else {
      return;
   };
   let kind = COMMAND_KIND.get();
   let encoded = store.data.get_ref(key).and_then(|value| {
      if value.is_expired() || value.value.is_drained_collection() {
         None
      } else {
         Some(encode(&value.value, kind))
      }
   });
   let result = match encoded {
      Some((kind, payload)) => atlas_kv::upsert_payload(&kind, key, &payload),
      None => atlas_kv::delete_key(key),
   };
   if let Err(err) = result {
      eprintln!("redis2mongo: atlas mirror failed for key {key}: {err}");
   }
}

fn encode(value: &Redis2Mongo, hinted: &str) -> (String, String) {
   let (kind, payload) = match value {
      Redis2Mongo::String(text) => {
         let bytes = text.as_bytes();
         if hinted == "bitmap" {
            ("bitmap", json!({ "bytes_hex": hex(bytes) }))
         } else if hinted == "hll" || is_hll(bytes) {
            ("hll", json!({ "bytes_hex": hex(bytes) }))
         } else {
            match text.try_as_str() {
               Ok(text) => ("string", json!({ "value": text })),
               Err(_) => ("string", json!({ "bytes_hex": hex(bytes) })),
            }
         }
      }
      Redis2Mongo::List(list) => {
         let items: Vec<&str> = list.iter().collect();
         ("list", json!({ "items": items }))
      }
      Redis2Mongo::Hash(hash) => {
         let mut fields = Map::new();
         for (field, field_value) in hash.iter() {
            fields.insert(
               String::from_utf8_lossy(field.as_bytes()).into_owned(),
               Value::String(String::from_utf8_lossy(field_value.as_bytes()).into_owned()),
            );
         }
         ("hash", json!({ "fields": fields }))
      }
      Redis2Mongo::Set(set) => {
         let members: Vec<String> = set
            .iter()
            .map(|member| {
               String::from_utf8_lossy(member.to_small_str().as_bytes()).into_owned()
            })
            .collect();
         ("set", json!({ "members": members }))
      }
      Redis2Mongo::ZSet(zset) => {
         if hinted == "geo" {
            let points: Vec<Value> = zset
               .iter()
               .map(|entry| {
                  let (lon, lat) = super::geo::geohash_decode(entry.score.to_bits());
                  json!({
                     "member": entry.member.try_as_str().unwrap_or(""),
                     "lon": lon,
                     "lat": lat,
                  })
               })
               .collect();
            ("geo", json!({ "points": points }))
         } else {
            let entries: Vec<Value> = zset
               .iter()
               .map(|entry| {
                  json!({
                     "member": entry.member.try_as_str().unwrap_or(""),
                     "score": entry.score,
                  })
               })
               .collect();
            ("zset", json!({ "entries": entries }))
         }
      }
      Redis2Mongo::Stream(stream) => {
         let mut entries = Vec::new();
         stream.for_each(|id, fields| {
            let mut object = Map::new();
            for (field, field_value) in fields {
               object.insert(field.to_string(), Value::String(field_value.to_string()));
            }
            entries.push(json!({ "id": id.to_string(), "fields": object }));
         });
         ("stream", json!({ "entries": entries }))
      }
      Redis2Mongo::Json(text) => {
         let parsed = serde_json::from_str::<Value>(text).unwrap_or(Value::String(text.to_string()));
         ("json", json!({ "json": parsed }))
      }
   };
   let kind = if hinted.is_empty() { kind } else { hinted };
   (kind.to_string(), payload.to_string())
}

#[cfg(test)]
mod tests {
   use super::string_from_payload;

   #[test]
   fn string_payload_value_field() {
      assert_eq!(string_from_payload(r#"{"value":"world"}"#).as_deref(), Some("world"));
      assert_eq!(string_from_payload(r#"{"bytes_hex":"00"}"#), None);
   }
}

fn is_hll(bytes: &[u8]) -> bool {
   bytes.len() == 4 + 16384 && bytes.starts_with(b"HLL\x01")
}

fn hex(bytes: &[u8]) -> String {
   const DIGITS: &[u8; 16] = b"0123456789abcdef";
   let mut out = String::with_capacity(bytes.len() * 2);
   for byte in bytes {
      out.push(DIGITS[(byte >> 4) as usize] as char);
      out.push(DIGITS[(byte & 0x0f) as usize] as char);
   }
   out
}
