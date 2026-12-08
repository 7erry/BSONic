//! Command allowlists, Atlas URI parsing, and the FT.SEARCH KNN string this server sends.

pub const READ_COMMANDS: &[&str] = &[
   "GET",
   "HGETALL",
   "JSON.GET",
   "FT.SEARCH",
   "FT.INFO",
   "XRANGE",
   "TYPE",
   "TTL",
];

pub const WRITE_COMMANDS: &[&str] = &["SET", "JSON.SET", "HSET", "XADD", "DEL"];

pub const MIRROR_KINDS: &[&str] = &[
   "string", "list", "hash", "set", "zset", "bitmap", "stream", "hll", "geo", "json",
];

/// Default vector field when the caller omits one. Indexes created for this tool should name the vector attribute `embedding`.
pub const DEFAULT_VECTOR_FIELD: &str = "embedding";

pub const HEALTH_REDIS_COMMANDS: &[&str] = &["PING", "INFO"];

pub fn normalize_command(name: &str) -> String {
   name.trim().to_ascii_uppercase()
}

pub fn read_command_allowed(name: &str) -> bool {
   let name = normalize_command(name);
   READ_COMMANDS.iter().any(|allowed| *allowed == name)
}

pub fn write_command_allowed(name: &str) -> bool {
   let name = normalize_command(name);
   WRITE_COMMANDS.iter().any(|allowed| *allowed == name)
}

pub fn require_write_confirm(confirm: bool) -> Result<(), &'static str> {
   if confirm {
      Ok(())
   } else {
      Err("refusing write: confirm must be true")
   }
}

/// `*=>[KNN <limit> @<field> $v AS s]`, or `(<filter>)=>[KNN ...]` when a hybrid filter is set.
pub fn knn_query(field: &str, limit: u64, filter: Option<&str>) -> String {
   let knn = format!("[KNN {limit} @{field} $v AS s]");
   match filter.map(str::trim).filter(|text| !text.is_empty()) {
      Some(text) if text.starts_with('(') => format!("{text}=>{knn}"),
      Some(text) => format!("({text})=>{knn}"),
      None => format!("*=>{knn}"),
   }
}

pub fn vector_param_bytes(values: &[f32]) -> Vec<u8> {
   let mut bytes = Vec::with_capacity(values.len() * 4);
   for value in values {
      bytes.extend_from_slice(&value.to_le_bytes());
   }
   bytes
}

pub fn health_checks_atlas(upstream: Option<&str>) -> bool {
   upstream.is_some_and(|uri| {
      !uri.is_empty() && (uri.starts_with("mongodb://") || uri.starts_with("mongodb+srv://"))
   })
}

/// User and password from a `mongodb://` or `mongodb+srv://` URI. Passwords are percent-decoded and not SASLprep-normalized.
pub fn credentials_from_uri(uri: &str) -> Option<(String, String)> {
   let rest = uri
      .strip_prefix("mongodb+srv://")
      .or_else(|| uri.strip_prefix("mongodb://"))?;
   let (creds, _) = rest.split_once('@')?;
   let (user, pass) = creds.split_once(':')?;
   Some((percent_decode(user), percent_decode(pass)))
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

pub fn redis_url() -> String {
   std::env::var("BSONIC_URL").unwrap_or_else(|_| "redis://127.0.0.1:8000".to_string())
}

pub fn db_port() -> u16 {
   std::env::var("BSONIC_DB_PORT")
      .ok()
      .and_then(|text| text.parse().ok())
      .unwrap_or(27017)
}

pub fn atlas_db() -> String {
   std::env::var("BSONIC_ATLAS_DB").unwrap_or_else(|_| "bsonic".to_string())
}

pub fn collection_name(kind: &str) -> String {
   let prefix = std::env::var("BSONIC_ATLAS_COLLECTION_PREFIX").unwrap_or_default();
   format!("{prefix}{kind}")
}

pub fn format_redis(value: &redis::Value) -> String {
   match value {
      redis::Value::Nil => "(nil)".to_string(),
      redis::Value::Int(number) => number.to_string(),
      redis::Value::Okay => "OK".to_string(),
      redis::Value::SimpleString(text) => text.clone(),
      redis::Value::BulkString(bytes) => String::from_utf8_lossy(bytes).into_owned(),
      redis::Value::Array(items) => items
         .iter()
         .map(format_redis)
         .collect::<Vec<_>>()
         .join("\n"),
      redis::Value::Map(items) => items
         .iter()
         .map(|(key, item)| format!("{}: {}", format_redis(key), format_redis(item)))
         .collect::<Vec<_>>()
         .join("\n"),
      redis::Value::Boolean(flag) => flag.to_string(),
      redis::Value::Double(number) => number.to_string(),
      other => format!("{other:?}"),
   }
}
