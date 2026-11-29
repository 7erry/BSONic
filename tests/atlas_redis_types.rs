use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use redis2mongo::dbcache::atlas_kv;

#[test]
fn redis_cli_types_round_trip_through_atlas() {
   let upstream = std::env::var("REDIS2MONGO_DB_UPSTREAM")
      .expect("REDIS2MONGO_DB_UPSTREAM must be a mongodb URI");
   assert!(
      upstream.starts_with("mongodb://") || upstream.starts_with("mongodb+srv://"),
      "REDIS2MONGO_DB_UPSTREAM must be a mongodb URI"
   );

   let port = 18000 + (std::process::id() % 2000) as u16;
   let db_port = port + 1;
   let mut child = Command::new(env!("CARGO_BIN_EXE_redis2mongo"))
      .env("REDIS2MONGO_DB_UPSTREAM", &upstream)
      .env("REDIS2MONGO_ATLAS_DB", "redis2mongo")
      .env("REDIS2MONGO_ATLAS_COLLECTION_PREFIX", "redis2mongo_test_")
      .env("REDIS2MONGO_PORT", port.to_string())
      .env("REDIS2MONGO_BIND", "127.0.0.1")
      .env("REDIS2MONGO_WORKERS", "1")
      .env("REDIS2MONGO_RDB_INTERVAL", "0")
      .env("REDIS2MONGO_DB_PORT", db_port.to_string())
      .env("REDIS2MONGO_DB_BIND", "127.0.0.1")
      .stdout(Stdio::null())
      .stderr(Stdio::piped())
      .spawn()
      .expect("spawn redis2mongo");

   let ready = wait_ping(port, Duration::from_secs(20));
   if !ready {
      let _ = child.kill();
      let output = child.wait_with_output().ok();
      panic!("redis2mongo did not answer PING: {output:?}");
   }

   let stamp = std::process::id();
   let result = std::panic::catch_unwind(|| {
      check_string(port, &format!("redis2mongo_test_string_{stamp}"));
      check_list(port, &format!("redis2mongo_test_list_{stamp}"));
      check_hash(port, &format!("redis2mongo_test_hash_{stamp}"));
      check_set(port, &format!("redis2mongo_test_set_{stamp}"));
      check_zset(port, &format!("redis2mongo_test_zset_{stamp}"));
      check_bitmap(port, &format!("redis2mongo_test_bitmap_{stamp}"));
      check_stream(port, &format!("redis2mongo_test_stream_{stamp}"));
      check_hll(port, &format!("redis2mongo_test_hll_{stamp}"));
      check_geo(port, &format!("redis2mongo_test_geo_{stamp}"));
      check_json(port, &format!("redis2mongo_test_json_{stamp}"));
   });

   let _ = child.kill();
   let _ = child.wait();
   if let Err(err) = result {
      std::panic::resume_unwind(err);
   }
}

fn check_string(port: u16, key: &str) {
   redis(port, &["SET", key, "hello"]);
   let got = redis(port, &["GET", key]);
   assert!(got.contains("hello"), "{got}");
   let payload = atlas("string", key);
   assert!(payload.contains("\"value\":\"hello\""), "{payload}");
   cleanup(port, "string", key);
}

fn check_list(port: u16, key: &str) {
   redis(port, &["LPUSH", key, "a"]);
   let got = redis(port, &["LRANGE", key, "0", "-1"]);
   assert!(got.contains("a"), "{got}");
   let payload = atlas("list", key);
   assert!(payload.contains("\"a\""), "{payload}");
   cleanup(port, "list", key);
}

fn check_hash(port: u16, key: &str) {
   redis(port, &["HSET", key, "f", "v"]);
   let got = redis(port, &["HGET", key, "f"]);
   assert!(got.contains("v"), "{got}");
   let payload = atlas("hash", key);
   assert!(payload.contains("\"f\":\"v\""), "{payload}");
   cleanup(port, "hash", key);
}

fn check_set(port: u16, key: &str) {
   redis(port, &["SADD", key, "m"]);
   let got = redis(port, &["SISMEMBER", key, "m"]);
   assert!(got.contains('1'), "{got}");
   let payload = atlas("set", key);
   assert!(payload.contains("\"m\""), "{payload}");
   cleanup(port, "set", key);
}

fn check_zset(port: u16, key: &str) {
   redis(port, &["ZADD", key, "1.5", "m"]);
   let got = redis(port, &["ZSCORE", key, "m"]);
   assert!(got.contains("1.5"), "{got}");
   let payload = atlas("zset", key);
   assert!(payload.contains("1.5") && payload.contains("\"m\""), "{payload}");
   cleanup(port, "zset", key);
}

fn check_bitmap(port: u16, key: &str) {
   redis(port, &["SETBIT", key, "0", "1"]);
   let got = redis(port, &["GETBIT", key, "0"]);
   assert!(got.contains('1'), "{got}");
   let payload = atlas("bitmap", key);
   assert!(payload.contains("80"), "{payload}");
   cleanup(port, "bitmap", key);
}

fn check_stream(port: u16, key: &str) {
   redis(port, &["XADD", key, "*", "f", "v"]);
   let got = redis(port, &["XRANGE", key, "-", "+"]);
   assert!(got.contains('v'), "{got}");
   let payload = atlas("stream", key);
   assert!(payload.contains("\"f\":\"v\""), "{payload}");
   cleanup(port, "stream", key);
}

fn check_hll(port: u16, key: &str) {
   redis(port, &["PFADD", key, "a"]);
   let got = redis(port, &["PFCOUNT", key]);
   assert!(got.contains('1'), "{got}");
   let payload = atlas("hll", key);
   assert!(payload.contains("484c4c01"), "{payload}");
   cleanup(port, "hll", key);
}

fn check_geo(port: u16, key: &str) {
   redis(port, &["GEOADD", key, "13.361389", "38.115556", "Palermo"]);
   let got = redis(port, &["GEOPOS", key, "Palermo"]);
   assert!(got.contains("13.3"), "{got}");
   let payload = atlas("geo", key);
   assert!(payload.contains("Palermo") && payload.contains("13.3"), "{payload}");
   cleanup(port, "geo", key);
}

fn check_json(port: u16, key: &str) {
   redis(port, &["JSON.SET", key, "$", "{\"a\":1}"]);
   let got = redis(port, &["JSON.GET", key]);
   assert!(got.contains("\"a\":1") || got.contains("\"a\": 1"), "{got}");
   let payload = atlas("json", key);
   assert!(payload.contains("\"a\":1"), "{payload}");
   cleanup(port, "json", key);
}

fn atlas(kind: &str, key: &str) -> String {
   let collection = format!("redis2mongo_test_{kind}");
   let found = atlas_kv::find_payload("redis2mongo", &collection, key)
      .unwrap_or_else(|err| panic!("{kind} {key}: {err}"));
   let Some((type_name, payload)) = found else {
      panic!("missing atlas doc {kind} {key}");
   };
   assert_eq!(type_name, kind);
   payload
}

fn cleanup(port: u16, kind: &str, key: &str) {
   let _ = redis(port, &["DEL", key]);
   let collection = format!("redis2mongo_test_{kind}");
   if let Ok(Some(_)) = atlas_kv::find_payload("redis2mongo", &collection, key) {
      panic!("atlas doc {kind}/{key} survived DEL");
   }
}

fn redis(port: u16, args: &[&str]) -> String {
   let mut cmd = Command::new("redis-cli");
   cmd.arg("-h").arg("127.0.0.1").arg("-p").arg(port.to_string());
   for arg in args {
      cmd.arg(arg);
   }
   let output = cmd.output().expect("redis-cli is installed");
   let text = String::from_utf8_lossy(&output.stdout).to_string();
   let err = String::from_utf8_lossy(&output.stderr);
   assert!(
      output.status.success() && !text.starts_with("ERR") && !text.starts_with("(error)"),
      "redis-cli {args:?} failed: {text}{err}"
   );
   text
}

fn wait_ping(port: u16, limit: Duration) -> bool {
   let start = Instant::now();
   while start.elapsed() < limit {
      if let Ok(output) = Command::new("redis-cli")
         .args(["-h", "127.0.0.1", "-p", &port.to_string(), "PING"])
         .output()
         && output.stdout.starts_with(b"PONG")
      {
         return true;
      }
      std::thread::sleep(Duration::from_millis(50));
   }
   false
}
