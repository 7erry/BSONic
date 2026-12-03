//! redis-cli against a live server, then the MongoDB driver against Atlas.
//! The URI comes from `BSONIC_DB_UPSTREAM` and is never written here.

use std::process::{Command, Stdio};
use std::time::{Duration, Instant};

use bsonic::dbcache::atlas_kv;

const REDIS_CLI: &str = "/opt/homebrew/bin/redis-cli";
const PREFIX: &str = "bsonic_test_";

#[test]
fn redis_cli_types_round_trip_through_atlas() {
   let Some(upstream) = atlas_upstream() else {
      return;
   };
   let version = Command::new(REDIS_CLI)
      .arg("--version")
      .output()
      .expect("redis-cli at /opt/homebrew/bin/redis-cli");
   let version = String::from_utf8_lossy(&version.stdout);
   assert!(
      version.contains("8.12"),
      "expected Redis 8.12 redis-cli, got {version}"
   );

   let port = 18000 + (std::process::id() % 2000) as u16;
   let mut child = spawn_server(port, &upstream, true);
   if !wait_ping(port, Duration::from_secs(20)) {
      let _ = child.kill();
      panic!(
         "bsonic did not answer PING: {:?}",
         child.wait_with_output().ok()
      );
   }

   let stamp = std::process::id();
   let result = std::panic::catch_unwind(|| {
      check_string_miss(port, &format!("atlas_only_{stamp}"));
      check_strings(port, &format!("s_{stamp}"));
      check_lists(port, &format!("l_{stamp}"));
      check_hashes(port, &format!("h_{stamp}"));
      check_sets(port, &format!("set_{stamp}"));
      check_zsets(port, &format!("z_{stamp}"));
      check_bitmap(port, &format!("b_{stamp}"));
      check_stream(port, &format!("x_{stamp}"));
      check_hll(port, &format!("pf_{stamp}"));
      check_geo(port, &format!("g_{stamp}"));
      check_json(port, &format!("j_{stamp}"));
   });

   let _ = child.kill();
   let _ = child.wait();
   if let Err(err) = result {
      std::panic::resume_unwind(err);
   }
}

#[test]
fn db_upstream_flag_mirrors_without_env() {
   let Some(upstream) = atlas_upstream() else {
      return;
   };
   let port = 21000 + (std::process::id() % 2000) as u16;
   let mut child = spawn_server(port, &upstream, false);
   if !wait_ping(port, Duration::from_secs(20)) {
      let _ = child.kill();
      panic!("bsonic --db-upstream did not answer PING");
   }
   let key = format!("flag_{}", std::process::id());
   let result = std::panic::catch_unwind(|| {
      redis(port, &["SET", &key, "hello"]);
      let got = redis(port, &["GET", &key]);
      assert!(got.contains("hello"), "{got}");
      let payload = atlas("string", &key);
      assert!(payload.contains("\"value\":\"hello\""), "{payload}");
      cleanup(port, "string", &key);
   });
   let _ = child.kill();
   let _ = child.wait();
   if let Err(err) = result {
      std::panic::resume_unwind(err);
   }
}

fn atlas_upstream() -> Option<String> {
   let Ok(upstream) = std::env::var("BSONIC_DB_UPSTREAM") else {
      eprintln!("skipping: BSONIC_DB_UPSTREAM is unset");
      return None;
   };
   assert!(
      upstream.starts_with("mongodb://") || upstream.starts_with("mongodb+srv://"),
      "BSONIC_DB_UPSTREAM must be a mongodb URI"
   );
   Some(upstream)
}

fn check_string_miss(port: u16, key: &str) {
   atlas_kv::upsert_at(
      "bsonic",
      &format!("{PREFIX}string"),
      "string",
      key,
      r#"{"value":"world"}"#,
   )
   .expect("seed atlas string");
   let got = redis(port, &["GET", key]);
   assert!(got.contains("world"), "memory-miss GET: {got}");
   cleanup(port, "string", key);
}

fn check_strings(port: u16, key: &str) {
   let other = format!("{key}_b");
   redis(port, &["SET", key, "hello"]);
   assert!(redis(port, &["GET", key]).contains("hello"));
   assert!(atlas("string", key).contains("\"value\":\"hello\""));
   redis(port, &["APPEND", key, "!"]);
   assert!(redis(port, &["GET", key]).contains("hello!"));
   assert!(redis(port, &["STRLEN", key]).contains('6'));
   assert!(redis(port, &["GETRANGE", key, "0", "4"]).contains("hello"));
   redis(port, &["SETRANGE", key, "5", "?"]);
   assert!(redis(port, &["GET", key]).contains("hello?"));
   assert!(atlas("string", key).contains("hello?"));
   redis(port, &["SET", key, "1"]);
   redis(port, &["INCR", key]);
   redis(port, &["INCRBY", key, "3"]);
   redis(port, &["DECR", key]);
   redis(port, &["DECRBY", key, "1"]);
   assert!(redis(port, &["GET", key]).contains('3'));
   redis(port, &["INCRBYFLOAT", key, "0.5"]);
   assert!(redis(port, &["GET", key]).contains("3.5"));
   assert!(atlas("string", key).contains("3.5"));
   redis(port, &["SETNX", &other, "nx"]);
   assert!(redis(port, &["GET", &other]).contains("nx"));
   assert!(atlas("string", &other).contains("nx"));
   redis(port, &["MSET", key, "m", &other, "n"]);
   let mget = redis(port, &["MGET", key, &other]);
   assert!(mget.contains('m') && mget.contains('n'), "{mget}");
   assert!(atlas("string", key).contains("\"value\":\"m\""));
   redis(port, &["GETSET", key, "old"]);
   assert!(redis(port, &["GET", key]).contains("old"));
   redis(port, &["SETEX", key, "60", "ex"]);
   assert!(redis(port, &["GET", key]).contains("ex"));
   assert!(!redis(port, &["TTL", key]).contains("-1"));
   redis(port, &["PSETEX", key, "60000", "px"]);
   assert!(redis(port, &["GET", key]).contains("px"));
   redis(port, &["PERSIST", key]);
   assert!(redis(port, &["TTL", key]).contains("-1"));
   redis(port, &["EXPIRE", key, "30"]);
   redis(port, &["PEXPIRE", key, "30000"]);
   redis(port, &["GETEX", key, "PERSIST"]);
   assert!(redis(port, &["TYPE", key]).contains("string"));
   assert!(redis(port, &["EXISTS", key]).contains('1'));
   let gone = redis(port, &["GETDEL", key]);
   assert!(gone.contains("px"), "{gone}");
   let after = redis(port, &["GET", key]);
   assert!(
      after.contains("nil") || after.trim().is_empty(),
      "after GETDEL: {after:?}"
   );
   cleanup(port, "string", key);
   cleanup(port, "string", &other);
}

fn check_lists(port: u16, key: &str) {
   let dst = format!("{key}_d");
   redis(port, &["LPUSH", key, "a"]);
   redis(port, &["RPUSH", key, "b"]);
   assert!(redis(port, &["LRANGE", key, "0", "-1"]).contains('b'));
   assert!(atlas("list", key).contains("\"a\""));
   assert!(redis(port, &["LLEN", key]).contains('2'));
   assert!(redis(port, &["LINDEX", key, "0"]).contains('a'));
   redis(port, &["LSET", key, "0", "A"]);
   redis(port, &["LINSERT", key, "AFTER", "A", "c"]);
   redis(port, &["LREM", key, "1", "c"]);
   redis(port, &["LTRIM", key, "0", "1"]);
   assert!(redis(port, &["LPOS", key, "A"]).contains('0'));
   redis(port, &["RPUSH", &dst, "z"]);
   redis(port, &["LMOVE", key, &dst, "LEFT", "RIGHT"]);
   assert!(atlas("list", &dst).contains('A') || atlas("list", key).contains('b'));
   redis(port, &["RPUSH", key, "q"]);
   redis(port, &["RPOPLPUSH", key, &dst]);
   let popped = redis(port, &["LPOP", key]);
   assert!(!popped.contains("ERR"), "{popped}");
   let _ = redis(port, &["RPOP", &dst]);
   cleanup(port, "list", key);
   cleanup(port, "list", &dst);
}

fn check_hashes(port: u16, key: &str) {
   redis(port, &["HSET", key, "f", "v"]);
   assert!(redis(port, &["HGET", key, "f"]).contains('v'));
   assert!(atlas("hash", key).contains("\"f\":\"v\""));
   redis(port, &["HSETNX", key, "g", "w"]);
   redis(port, &["HMSET", key, "f", "v2"]);
   assert!(redis(port, &["HMGET", key, "f", "g"]).contains("v2"));
   assert!(redis(port, &["HGETALL", key]).contains('w'));
   assert!(redis(port, &["HEXISTS", key, "g"]).contains('1'));
   assert!(redis(port, &["HLEN", key]).contains('2'));
   assert!(redis(port, &["HKEYS", key]).contains('f'));
   assert!(redis(port, &["HVALS", key]).contains("v2"));
   redis(port, &["HINCRBY", key, "n", "2"]);
   redis(port, &["HINCRBYFLOAT", key, "n", "0.5"]);
   assert!(redis(port, &["HGET", key, "n"]).contains("2.5"));
   assert!(atlas("hash", key).contains("2.5"));
   let _ = redis(port, &["HRANDFIELD", key]);
   let _ = redis(port, &["HSCAN", key, "0"]);
   redis(port, &["HDEL", key, "g"]);
   cleanup(port, "hash", key);
}

fn check_sets(port: u16, key: &str) {
   let other = format!("{key}_b");
   let dest = format!("{key}_d");
   redis(port, &["SADD", key, "m", "n"]);
   redis(port, &["SADD", &other, "n", "o"]);
   assert!(redis(port, &["SISMEMBER", key, "m"]).contains('1'));
   assert!(atlas("set", key).contains("\"m\""));
   assert!(redis(port, &["SMISMEMBER", key, "m", "z"]).contains('1'));
   assert!(redis(port, &["SMEMBERS", key]).contains('n'));
   assert!(redis(port, &["SCARD", key]).contains('2'));
   redis(port, &["SMOVE", key, &other, "m"]);
   assert!(atlas("set", &other).contains("\"m\""));
   let stored = redis(port, &["SUNIONSTORE", &dest, key, &other]);
   let found = atlas_kv::find_payload("bsonic", &format!("{PREFIX}set"), &dest)
      .ok()
      .flatten();
   assert!(
      found
         .as_ref()
         .is_some_and(|(_, payload)| payload.contains("\"n\"")),
      "sunionstore reply {stored:?} atlas {found:?}"
   );
   redis(port, &["SINTERSTORE", &dest, key, &other]);
   redis(port, &["SDIFFSTORE", &dest, &other, key]);
   assert!(redis(port, &["SUNION", key, &other]).contains('n'));
   assert!(redis(port, &["SINTER", key, &other]).contains('n'));
   let _ = redis(port, &["SDIFF", &other, key]);
   let _ = redis(port, &["SINTERCARD", "2", key, &other]);
   let _ = redis(port, &["SRANDMEMBER", key]);
   let _ = redis(port, &["SSCAN", key, "0"]);
   let _ = redis(port, &["SPOP", key]);
   redis(port, &["SREM", &other, "o"]);
   cleanup(port, "set", key);
   cleanup(port, "set", &other);
   cleanup(port, "set", &dest);
}

fn check_zsets(port: u16, key: &str) {
   let other = format!("{key}_b");
   let dest = format!("{key}_d");
   redis(port, &["ZADD", key, "1.5", "m"]);
   redis(port, &["ZADD", &other, "2", "m"]);
   assert!(redis(port, &["ZSCORE", key, "m"]).contains("1.5"));
   assert!(atlas("zset", key).contains("1.5") && atlas("zset", key).contains("\"m\""));
   assert!(redis(port, &["ZMSCORE", key, "m"]).contains("1.5"));
   assert!(redis(port, &["ZRANK", key, "m"]).contains('0'));
   assert!(redis(port, &["ZREVRANK", key, "m"]).contains('0'));
   assert!(redis(port, &["ZCARD", key]).contains('1'));
   assert!(redis(port, &["ZCOUNT", key, "0", "2"]).contains('1'));
   redis(port, &["ZINCRBY", key, "1", "m"]);
   assert!(redis(port, &["ZRANGE", key, "0", "-1"]).contains('m'));
   assert!(redis(port, &["ZREVRANGE", key, "0", "-1"]).contains('m'));
   assert!(redis(port, &["ZRANGEBYSCORE", key, "-inf", "+inf"]).contains('m'));
   assert!(redis(port, &["ZREVRANGEBYSCORE", key, "+inf", "-inf"]).contains('m'));
   redis(port, &["ZRANGESTORE", &dest, key, "0", "-1"]);
   assert!(atlas("zset", &dest).contains('m'));
   redis(port, &["ZUNIONSTORE", &dest, "2", key, &other]);
   redis(port, &["ZINTERSTORE", &dest, "2", key, &other]);
   redis(port, &["ZDIFFSTORE", &dest, "2", key, &other]);
   let _ = redis(port, &["ZUNION", "2", key, &other]);
   let _ = redis(port, &["ZINTER", "2", key, &other]);
   let _ = redis(port, &["ZDIFF", "2", key, &other]);
   let _ = redis(port, &["ZRANDMEMBER", key]);
   let _ = redis(port, &["ZSCAN", key, "0"]);
   let _ = redis(port, &["ZPOPMIN", &other]);
   let _ = redis(port, &["ZPOPMAX", key]);
   redis(port, &["ZADD", key, "1", "a", "2", "b"]);
   redis(port, &["ZREM", key, "a"]);
   let _ = redis(port, &["ZLEXCOUNT", key, "-", "+"]);
   let _ = redis(port, &["ZRANGEBYLEX", key, "-", "+"]);
   cleanup(port, "zset", key);
   cleanup(port, "zset", &other);
   cleanup(port, "zset", &dest);
}

fn check_bitmap(port: u16, key: &str) {
   let dest = format!("{key}_d");
   redis(port, &["SETBIT", key, "0", "1"]);
   assert!(redis(port, &["GETBIT", key, "0"]).contains('1'));
   assert!(atlas("bitmap", key).contains("80"));
   assert!(redis(port, &["BITCOUNT", key]).contains('1'));
   assert!(redis(port, &["BITPOS", key, "1"]).contains('0'));
   redis(port, &["BITOP", "NOT", &dest, key]);
   assert!(redis(port, &["GETBIT", &dest, "0"]).contains('0'));
   assert!(atlas("bitmap", &dest).contains("bytes_hex"));
   redis(port, &["BITFIELD", key, "SET", "u8", "0", "1"]);
   assert!(redis(port, &["GETBIT", key, "7"]).contains('1'));
   cleanup(port, "bitmap", key);
   cleanup(port, "bitmap", &dest);
}

fn check_stream(port: u16, key: &str) {
   let id = redis(port, &["XADD", key, "*", "f", "v"]);
   assert!(id.contains('-'), "{id}");
   assert!(redis(port, &["XRANGE", key, "-", "+"]).contains('v'));
   assert!(atlas("stream", key).contains("\"f\":\"v\""));
   assert!(redis(port, &["XLEN", key]).contains('1'));
   assert!(redis(port, &["XREVRANGE", key, "+", "-"]).contains('v'));
   assert!(redis(port, &["XREAD", "STREAMS", key, "0"]).contains('v'));
   let id = id.trim();
   redis(port, &["XDEL", key, id]);
   redis(port, &["XADD", key, "*", "f", "w"]);
   redis(port, &["XTRIM", key, "MAXLEN", "1"]);
   assert!(atlas("stream", key).contains('w') || atlas("stream", key).contains("entries"));
   cleanup(port, "stream", key);
}

fn check_hll(port: u16, key: &str) {
   let other = format!("{key}_b");
   let dest = format!("{key}_d");
   redis(port, &["PFADD", key, "a"]);
   redis(port, &["PFADD", &other, "b"]);
   assert!(redis(port, &["PFCOUNT", key]).contains('1'));
   assert!(atlas("hll", key).contains("484c4c01"));
   redis(port, &["PFMERGE", &dest, key, &other]);
   assert!(
      redis(port, &["PFCOUNT", &dest]).contains('2')
         || redis(port, &["PFCOUNT", &dest]).contains('1')
   );
   assert!(atlas("hll", &dest).contains("484c4c01"));
   cleanup(port, "hll", key);
   cleanup(port, "hll", &other);
   cleanup(port, "hll", &dest);
}

fn check_geo(port: u16, key: &str) {
   let dest = format!("{key}_d");
   redis(port, &["GEOADD", key, "13.361389", "38.115556", "Palermo"]);
   redis(port, &["GEOADD", key, "15.087269", "37.502669", "Catania"]);
   assert!(redis(port, &["GEOPOS", key, "Palermo"]).contains("13.3"));
   assert!(atlas("geo", key).contains("Palermo"));
   assert!(redis(port, &["GEODIST", key, "Palermo", "Catania", "km"]).contains('.'));
   let _ = redis(port, &["GEOHASH", key, "Palermo"]);
   assert!(
      redis(
         port,
         &[
            "GEOSEARCH",
            key,
            "FROMMEMBER",
            "Palermo",
            "BYRADIUS",
            "200",
            "km"
         ]
      )
      .contains("Catania")
         || redis(
            port,
            &[
               "GEOSEARCH",
               key,
               "FROMMEMBER",
               "Palermo",
               "BYRADIUS",
               "200",
               "km"
            ]
         )
         .contains("Palermo")
   );
   redis(
      port,
      &[
         "GEOSEARCHSTORE",
         &dest,
         key,
         "FROMMEMBER",
         "Palermo",
         "BYRADIUS",
         "200",
         "km",
      ],
   );
   assert!(atlas("geo", &dest).contains("Palermo") || atlas("geo", &dest).contains("points"));
   cleanup(port, "geo", key);
   cleanup(port, "geo", &dest);
}

fn check_json(port: u16, key: &str) {
   redis(
      port,
      &[
         "JSON.SET",
         key,
         "$",
         "{\"a\":1,\"b\":\"x\",\"ok\":true,\"arr\":[1]}",
      ],
   );
   let got = redis(port, &["JSON.GET", key]);
   assert!(got.contains('1'), "{got}");
   assert!(atlas("json", key).contains("\"a\":1"));
   assert!(
      redis(port, &["JSON.TYPE", key]).contains("object")
         || redis(port, &["JSON.TYPE", key]).contains("OBJECT")
   );
   redis(port, &["JSON.NUMINCRBY", key, "$.a", "1"]);
   redis(port, &["JSON.NUMMULTBY", key, "$.a", "2"]);
   redis(port, &["JSON.STRAPPEND", key, "$.b", "\"y\""]);
   assert!(
      redis(port, &["JSON.STRLEN", key, "$.b"]).contains('2')
         || redis(port, &["JSON.GET", key]).contains('y')
   );
   redis(port, &["JSON.ARRAPPEND", key, "$.arr", "2"]);
   redis(port, &["JSON.ARRINSERT", key, "$.arr", "0", "0"]);
   let _ = redis(port, &["JSON.ARRLEN", key, "$.arr"]);
   let _ = redis(port, &["JSON.ARRINDEX", key, "$.arr", "1"]);
   let _ = redis(port, &["JSON.ARRPOP", key, "$.arr"]);
   redis(port, &["JSON.ARRTRIM", key, "$.arr", "0", "1"]);
   redis(port, &["JSON.TOGGLE", key, "$.ok"]);
   let _ = redis(port, &["JSON.OBJKEYS", key]);
   let _ = redis(port, &["JSON.OBJLEN", key]);
   let _ = redis(port, &["JSON.MGET", key, "$"]);
   let _ = redis(port, &["JSON.RESP", key]);
   redis(port, &["JSON.CLEAR", key, "$.arr"]);
   assert!(atlas("json", key).contains("json"));
   redis(port, &["JSON.DEL", key, "$.b"]);
   redis(port, &["JSON.SET", key, "$", "{\"c\":1}"]);
   redis(port, &["JSON.FORGET", key]);
   assert!(
      redis(port, &["JSON.GET", key]).contains("nil")
         || redis(port, &["EXISTS", key]).contains('0')
   );
   cleanup(port, "json", key);
}

fn atlas(kind: &str, key: &str) -> String {
   let collection = format!("{PREFIX}{kind}");
   let found = atlas_kv::find_payload("bsonic", &collection, key)
      .unwrap_or_else(|err| panic!("{kind} {key}: {err}"));
   let Some((type_name, payload)) = found else {
      panic!("missing atlas doc {collection} {key}");
   };
   assert_eq!(type_name, kind, "{payload}");
   payload
}

fn cleanup(port: u16, kind: &str, key: &str) {
   let _ = redis(port, &["DEL", key]);
   let collection = format!("{PREFIX}{kind}");
   if let Ok(Some(_)) = atlas_kv::find_payload("bsonic", &collection, key) {
      panic!("atlas doc {kind}/{key} survived DEL");
   }
}

fn redis(port: u16, args: &[&str]) -> String {
   let mut cmd = Command::new(REDIS_CLI);
   cmd.arg("-h")
      .arg("127.0.0.1")
      .arg("-p")
      .arg(port.to_string());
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

fn spawn_server(port: u16, upstream: &str, from_env: bool) -> std::process::Child {
   let db_port = port + 1;
   let rdb = std::env::temp_dir().join(format!("bsonic-atlas-{port}.rdb"));
   let mut cmd = Command::new(env!("CARGO_BIN_EXE_bsonic"));
   cmd.env("BSONIC_ATLAS_DB", "bsonic")
      .env("BSONIC_ATLAS_COLLECTION_PREFIX", PREFIX)
      .env("BSONIC_BIND", "127.0.0.1")
      .env("BSONIC_WORKERS", "1")
      .env("BSONIC_RDB_INTERVAL", "0")
      .env("BSONIC_RDB_PATH", rdb)
      .env("BSONIC_DB_BIND", "127.0.0.1")
      .stdout(Stdio::null())
      .stderr(Stdio::piped());
   if from_env {
      cmd.env("BSONIC_DB_UPSTREAM", upstream)
         .env("BSONIC_PORT", port.to_string())
         .env("BSONIC_DB_PORT", db_port.to_string());
   } else {
      cmd.env_remove("BSONIC_DB_UPSTREAM").args([
         "--port",
         &port.to_string(),
         "--db-port",
         &db_port.to_string(),
         "--db-upstream",
         upstream,
      ]);
   }
   cmd.spawn().expect("spawn bsonic")
}

fn wait_ping(port: u16, limit: Duration) -> bool {
   let start = Instant::now();
   while start.elapsed() < limit {
      if let Ok(output) = Command::new(REDIS_CLI)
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
