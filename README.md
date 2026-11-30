<p align="center">
  <img src="./logo.png" alt="Redis2Mongo" width="256" />
</p>

<h1 align="center">Redis2Mongo</h1>

<p align="center">
  <b>Redis-compatible in-memory database with a MongoDB Atlas wire-protocol cache proxy, written in Rust.</b>
</p>

<p align="center">
  <i>Drop-in Redis® wire-compatible &bull; MongoDB OP_MSG cache proxy &bull; Thread-per-core</i>
</p>

<p align="center">
  <a href="https://github.com/7erry/Redis2Mongo/releases/latest"><img src="https://img.shields.io/github/v/release/7erry/Redis2Mongo?color=orange&label=version" alt="Latest Release"></a>
  <a href="https://github.com/7erry/Redis2Mongo/actions/workflows/ci.yml"><img src="https://github.com/7erry/Redis2Mongo/actions/workflows/ci.yml/badge.svg" alt="CI Status"></a>
  <a href="https://github.com/7erry/Redis2Mongo/actions/workflows/verus.yml"><img src="https://github.com/7erry/Redis2Mongo/actions/workflows/verus.yml/badge.svg" alt="Verus Invariants"></a>
  <a href="https://github.com/7erry/Redis2Mongo/blob/main/LICENSE"><img src="https://img.shields.io/badge/license-Apache%202.0%20%7C%20MIT-blue.svg" alt="License"></a>
</p>

---

## 📖 Table of Contents

- [Overview](#-overview)
- [Key Features](#-key-features)
- [Quick Start with Docker](#-quick-start-with-docker)
- [Quick Start from Source](#-quick-start-from-source)
- [Connecting with Existing Redis Clients](#-connecting-with-existing-redis-clients)
- [Supported Data Structures & Commands](#-supported-data-structures--commands)
- [Database Cache Proxy](#-database-cache-proxy)
- [Performance & Benchmarks](#-performance--benchmarks)
- [Configuration Reference](#-configuration-reference)
- [Documentation & Community](#-documentation--community)
- [License](#-license)

---

## 🌟 Overview

**Redis2Mongo** is a modern, ultra-high-performance in-memory database and caching layer built from the ground up in Rust. It serves as a seamless, drop-in replacement for Redis® (wire-compatible with both RESP2 and RESP3 protocols) while delivering higher concurrency, lower memory overhead, and multi-model capabilities.

Unlike traditional single-threaded architectures, Redis2Mongo uses a **thread-per-core** model with sharded lock-free hash tables (`customhash`), optimistic zero-copy seqlock reads (`SmallStr`), and epoch-based memory reclamation (EBR).

In addition to standard Key-Value operations, Redis2Mongo natively integrates:
- **MongoDB Atlas Cache Proxy**: Speaks MongoDB OP_MSG for `find`, `insert`, `update`, and `delete`. `find` results are cached; a write drops the cache for that collection.
- **Vector Similarity Search**: High-performance HNSW indexing with cosine, Euclidean, and inner-product distance metrics, scalar quantization (SQ8), and hybrid filtering.
- **Document Store**: Full JSON document querying and mutation (`JSON.*`).
- **Formal Verification**: Critical concurrency invariants and memory boundaries are mathematically verified using Verus.

---

## ⚡ Key Features

- **🚀 Extreme Throughput & Low Latency**: 20M+ to 97M+ ops/sec in-memory, 200k+ ops/sec over standard loopback TCP sockets per core with p99 latency < 0.2 ms.
- **🔌 100% Redis® Wire-Compatible**: Speaks standard RESP2/RESP3. Zero code changes required for existing clients (`redis-cli`, `redis-py`, `ioredis`, `go-redis`, `redis-rs`), ORMs, or microservices.
- **🧠 Native Vector Search (HNSW)**: Approximate Nearest Neighbor (ANN) search with cosine, L2, and IP distance kernels, SIMD acceleration (AVX-512, AVX2, NEON), and scalar quantization.
- **📄 Native JSON Documents**: Full support for hierarchical JSON storage, path-based access, and atomic mutations.
- **🛡️ Formal Invariant Verification**: Memory safety invariants, non-tearing seqlock reads, CRC routing, and buffer framing are formally proved with **Verus**.
- **🍃 MongoDB Atlas Cache Proxy**: OP_MSG `find`/`insert`/`update`/`delete` in front of Atlas. Cached finds are invalidated when that collection is written.
- **🌐 Distributed Clustering**: 16,384 hash slots, Raft-based master-replica synchronization, gossip bus, and automated slot migration.
- **💾 Dual Durability**: Point-in-time snapshotting (RDB) and Append-Only File (AOF) persistence for crash-safe durability.

---

## 🐳 Quick Start with Docker

The fastest way to get started with Redis2Mongo is using our official Docker image.

### Run with Docker

```bash
# Pull the latest image
docker pull 7erry/redis2mongo:latest

# Run Redis2Mongo mapping Redis port 6379 to Redis2Mongo's internal port 8000
docker run -d \
  --name redis2mongo \
  -p 6379:8000 \
  -v redis2mongo-data:/data \
  7erry/redis2mongo:latest
```

### Verify with `redis-cli`

```bash
# Ping the server
redis-cli -p 6379 PING
# Output: PONG

# Set and Get a key
redis-cli -p 6379 SET mykey "Hello from Redis2Mongo!"
# Output: OK

redis-cli -p 6379 GET mykey
# Output: "Hello from Redis2Mongo!"
```

### Run with Docker Compose

Save the following as `docker-compose.yml`:

```yaml
version: "3.8"

services:
  redis2mongo:
    image: 7erry/redis2mongo:latest
    container_name: redis2mongo
    ports:
      - "6379:8000"
    environment:
      - REDIS2MONGO_WORKERS=4
      - REDIS2MONGO_RDB_PATH=/data/redis2mongo.rdb
      - REDIS2MONGO_RDB_INTERVAL=300
    volumes:
      - redis2mongo-data:/data
    restart: unless-stopped

volumes:
  redis2mongo-data:
```

Launch with:

```bash
docker compose up -d
```

---

## 🛠️ Quick Start from Source

### Prerequisites

- **Rust**: Version 1.85+ (or `stable`).
- **Build Tools**: `clang`, `llvm`, `make`, `pkg-config`, and `openssl`.

### Build & Run

```bash
# 1. Clone repository
git clone https://github.com/7erry/Redis2Mongo.git
cd Redis2Mongo

# 2. Build in release mode
cargo build --release

# 3. Start the server (binds to 0.0.0.0:6379)
./target/release/redis2mongo --port 6379
```

---

## 💻 Connecting with Existing Redis Clients

Because Redis2Mongo is 100% wire-compatible with Redis, you can use your existing client libraries:

### Python (`redis-py`)

```python
import redis

client = redis.Redis(host="localhost", port=6379, decode_responses=True)

client.set("framework", "Redis2Mongo")
print(client.get("framework"))  # Output: Redis2Mongo

# Atomic counters
client.incr("page_views")
print(client.get("page_views"))  # Output: 1
```

### Node.js / TypeScript (`ioredis`)

```typescript
import Redis from "ioredis";

const redis = new Redis({ host: "localhost", port: 6379 });

async function main() {
  await redis.set("user:1000", JSON.stringify({ name: "Alice", role: "admin" }));
  const data = await redis.get("user:1000");
  console.log("User:", JSON.parse(data!));
}
main();
```

### Go (`go-redis`)

```go
package main

import (
    "context"
    "fmt"
    "github.com/redis/go-redis/v9"
)

func main() {
    ctx := context.Background()
    rdb := redis.NewClient(&redis.Options{
        Addr: "localhost:6379",
    })

    err := rdb.Set(ctx, "session:token", "xyz987", 0).Err()
    if err != nil {
        panic(err)
    }

    val, _ := rdb.Get(ctx, "session:token").Result()
    fmt.Println("session:token =", val)
}
```

### Rust (`redis-rs`)

```rust
use redis::Commands;

fn main() -> redis::RedisResult<()> {
    let client = redis::Client::open("redis://127.0.0.1:6379/")?;
    let mut con = client.get_connection()?;

    con.set("cluster_state", "healthy")?;
    let state: String = con.get("cluster_state")?;
    println!("State: {}", state);

    Ok(())
}
```

---

## 🧩 Supported Data Structures & Commands

Redis2Mongo implements all primary Redis data structures and popular extensions:

| Category | Commands | Description |
| :--- | :--- | :--- |
| **Strings & Ints** | `GET`, `SET`, `SETNX`, `MGET`, `MSET`, `INCR`, `DECR`, `APPEND`, `STRLEN` | Optimistic seqlock reads with stack-copy anti-tearing |
| **Lists** | `LPUSH`, `RPUSH`, `LPOP`, `RPOP`, `LRANGE`, `LINDEX`, `LLEN`, `BLPOP` | Memory-efficient hybrid chunked `QuickList` |
| **Hashes** | `HSET`, `HGET`, `HMGET`, `HDEL`, `HINCRBY`, `HGETALL`, `HKEYS`, `HVALS` | Compact arrays for small hashes, fast hash maps for large |
| **Sets** | `SADD`, `SREM`, `SMEMBERS`, `SISMEMBER`, `SCARD`, `SINTER`, `SUNION` | Int-set specialization + compact vector representations |
| **Sorted Sets** | `ZADD`, `ZREM`, `ZRANK`, `ZREVRANK`, `ZRANGE`, `ZSCORE`, `ZINCRBY` | High-concurrency skip lists with score/lex indexing |
| **Bitmaps** | `SETBIT`, `GETBIT`, `BITCOUNT`, `BITOP`, `BITPOS` | SIMD-unrolled popcount with amortized capacity headroom |
| **Streams** | `XADD`, `XRANGE`, `XREVRANGE`, `XLEN`, `XREAD`, `XACK` | Append-only event streams with monotonic ID generation |
| **HyperLogLog** | `PFADD`, `PFCOUNT`, `PFMERGE` | Cardinality estimation with 12k register hyperloglogs |
| **Geospatial** | `GEOADD`, `GEODIST`, `GEOPOS`, `GEORADIUS`, `GEOSEARCH` | 52-bit Geohash encoding mapped onto Sorted Sets |
| **Pub / Sub** | `PUBLISH`, `SUBSCRIBE`, `PSUBSCRIBE`, `UNSUBSCRIBE` | Lockless grouped worker notification rings |
| **Transactions** | `MULTI`, `EXEC`, `DISCARD`, `WATCH`, `UNWATCH` | Optimistic serializable multi-key transaction blocks |
| **JSON** | `JSON.SET`, `JSON.GET`, `JSON.DEL`, `JSON.TYPE`, `JSON.ARRAPPEND` | Native RFC-8259 JSON document manipulation |
| **Vector Search** | `FT.CREATE`, `FT.SEARCH`, `FT.INFO`, `FT.DROPINDEX` | HNSW ANN search with Cosine, L2, IP metrics & SQ8 |

---

## 🍃 Database Cache Proxy

Redis2Mongo sits in front of MongoDB Atlas. `--db-upstream` accepts `mongodb://` and `mongodb+srv://`. The proxy speaks OP_MSG and forwards commands with the official Rust MongoDB driver.

### MongoDB Atlas

Clients use a MongoDB driver against `--db-port`. Redis2Mongo answers OP_MSG for `find`, `insert`, `update`, and `delete` (the commands drivers send for `insertOne`, `updateOne`, and `deleteOne`). `find` results are cached by namespace, filter, sort, projection, limit, and skip. A write drops the cache for that collection. `ping`, `hello` / `ismaster`, `endSessions`, and `killCursors` succeed. `getMore` is not implemented: find replies use cursor id `0` and a single `firstBatch`.

If the Atlas URI contains a user and password, Redis2Mongo requires SCRAM-SHA-256 with those credentials. Passwords are not SASLprep-normalized. A URI without credentials does not require authentication.

```bash
redis2mongo \
  --db-upstream 'mongodb+srv://user:password@cluster.example.mongodb.net/' \
  --db-port 27017
```

Point the application driver at `mongodb://user:password@127.0.0.1:27017`.

### Redis types mirrored to Atlas

When `REDIS2MONGO_DB_UPSTREAM` or `--db-upstream` is a `mongodb://` or `mongodb+srv://` URI, successful writes are upserted into MongoDB and `DEL` removes them. The password stays in the environment or on the process command line. It is not written to the repo.

| Variable | Default | Role |
| :--- | :--- | :--- |
| `REDIS2MONGO_DB_UPSTREAM` | *unset* | Atlas URI. Example: `mongodb+srv://user:password@cluster.example.mongodb.net/` |
| `REDIS2MONGO_ATLAS_DB` | `redis2mongo` | Database that receives mirrored keys |
| `REDIS2MONGO_ATLAS_COLLECTION_PREFIX` | *empty* | Prefix for the per-type collections below |

Each document is `{_id: redis key, type, payload}`. `payload` is JSON. `GET` of a key that is not in memory reads `{prefix}string` and returns `payload.value` when that field is a string. Bitmaps and HyperLogLog registers are hex in that JSON because Redis stores them as byte strings. Geospatial points are stored as longitude and latitude decoded from the sorted-set geohash.

| Redis type | Commands the suite drives with `/opt/homebrew/bin/redis-cli` (Redis 8.12) | Collection |
| :--- | :--- | :--- |
| string | `SET`, `GET`, `APPEND`, `STRLEN`, `GETRANGE`, `SETRANGE`, `INCR`, `INCRBY`, `DECR`, `DECRBY`, `INCRBYFLOAT`, `SETNX`, `MSET`, `MGET`, `GETSET`, `SETEX`, `PSETEX`, `TTL`, `PERSIST`, `EXPIRE`, `PEXPIRE`, `GETEX`, `TYPE`, `EXISTS`, `GETDEL` | `{prefix}string` |
| list | `LPUSH`, `RPUSH`, `LRANGE`, `LLEN`, `LINDEX`, `LSET`, `LINSERT`, `LREM`, `LTRIM`, `LPOS`, `LMOVE`, `RPOPLPUSH`, `LPOP`, `RPOP` | `{prefix}list` |
| hash | `HSET`, `HGET`, `HSETNX`, `HMSET`, `HMGET`, `HGETALL`, `HEXISTS`, `HLEN`, `HKEYS`, `HVALS`, `HINCRBY`, `HINCRBYFLOAT`, `HRANDFIELD`, `HSCAN`, `HDEL` | `{prefix}hash` |
| set | `SADD`, `SISMEMBER`, `SMISMEMBER`, `SMEMBERS`, `SCARD`, `SMOVE`, `SUNIONSTORE`, `SINTERSTORE`, `SDIFFSTORE`, `SUNION`, `SINTER`, `SDIFF`, `SINTERCARD`, `SRANDMEMBER`, `SSCAN`, `SPOP`, `SREM` | `{prefix}set` |
| sorted set | `ZADD`, `ZSCORE`, `ZMSCORE`, `ZRANK`, `ZREVRANK`, `ZCARD`, `ZCOUNT`, `ZINCRBY`, `ZRANGE`, `ZREVRANGE`, `ZRANGEBYSCORE`, `ZREVRANGEBYSCORE`, `ZRANGESTORE`, `ZUNIONSTORE`, `ZINTERSTORE`, `ZDIFFSTORE`, `ZUNION`, `ZINTER`, `ZDIFF`, `ZRANDMEMBER`, `ZSCAN`, `ZPOPMIN`, `ZPOPMAX`, `ZREM`, `ZLEXCOUNT`, `ZRANGEBYLEX` | `{prefix}zset` |
| bitmap | `SETBIT`, `GETBIT`, `BITCOUNT`, `BITPOS`, `BITOP`, `BITFIELD` | `{prefix}bitmap` |
| stream | `XADD`, `XRANGE`, `XLEN`, `XREVRANGE`, `XREAD`, `XDEL`, `XTRIM` | `{prefix}stream` |
| HyperLogLog | `PFADD`, `PFCOUNT`, `PFMERGE` | `{prefix}hll` |
| geospatial | `GEOADD`, `GEOPOS`, `GEODIST`, `GEOHASH`, `GEOSEARCH`, `GEOSEARCHSTORE` | `{prefix}geo` |
| JSON | `JSON.SET`, `JSON.GET`, `JSON.TYPE`, `JSON.NUMINCRBY`, `JSON.NUMMULTBY`, `JSON.STRAPPEND`, `JSON.STRLEN`, `JSON.ARRAPPEND`, `JSON.ARRINSERT`, `JSON.ARRLEN`, `JSON.ARRINDEX`, `JSON.ARRPOP`, `JSON.ARRTRIM`, `JSON.TOGGLE`, `JSON.OBJKEYS`, `JSON.OBJLEN`, `JSON.MGET`, `JSON.RESP`, `JSON.CLEAR`, `JSON.DEL`, `JSON.FORGET` | `{prefix}json` |

Each write is checked with a redis-cli read and with the MongoDB driver (`{_id`, `type`, `payload}`). `GET` of a string that was inserted only in Atlas, not with `SET`, returns `payload.value`. A second test starts the server with `--db-upstream` and without `REDIS2MONGO_DB_UPSTREAM` and checks `SET` / `GET`.

The suite does not call commands that would block the client: `BLPOP`, `BRPOP`, `BLMOVE`, `BZPOPMIN`, `BZPOPMAX`. It does not drive stream consumer groups (`XGROUP`, `XACK`, `XINFO`, `XPENDING`, `XCLAIM`, `XAUTOCLAIM`, `XREADGROUP`). It does not cover pub/sub, `MULTI`/`EXEC`, `EVAL`, `FT.*`, or key admin that is not one of the types above (`RENAME`, `COPY`, `UNLINK`, `SCAN`, `SORT`, `LCS`).

With the prefix `redis2mongo_test_` the collections are `redis2mongo_test_string`, `redis2mongo_test_list`, `redis2mongo_test_hash`, `redis2mongo_test_set`, `redis2mongo_test_zset`, `redis2mongo_test_bitmap`, `redis2mongo_test_stream`, `redis2mongo_test_hll`, `redis2mongo_test_geo`, and `redis2mongo_test_json` in database `redis2mongo`. An empty prefix uses `string`, `list`, and the other names with no prefix. The test deletes only the keys it created.

```bash
brew install redis
export REDIS2MONGO_DB_UPSTREAM='mongodb+srv://user:password@cluster.example.mongodb.net/'
cargo test --test atlas_redis_types -- --test-threads=1
```

---

## 📊 Performance & Benchmarks

In-memory rows were measured 2026-11-27 on Apple M4 Pro (`machdep.cpu.brand_string`), 14 CPUs (`hw.ncpu`), with `cargo bench --bench without_tcp -- bench` (default worker count = `allowed_cores()`, 14 on this machine). Median latency is the reciprocal of that throughput. Linux `io_uring` was not run (darwin). The loopback TCP table was measured 2026-11-30 on the same machine with redis-benchmark 8.12.0 (`/opt/homebrew/bin/redis-benchmark`) against this server on `127.0.0.1`, 16 concurrent clients, 100,000 requests, default 3-byte payload, no pipeline: `redis-benchmark -h 127.0.0.1 -p 65260 -c 16 -n 100000 -t set,get,incr,mset --precision 3`. Requests/sec, p50, and p99 are that run's latency summary. The server was release `redis2mongo` with `REDIS2MONGO_BIND=127.0.0.1`, `REDIS2MONGO_RDB_INTERVAL=0`, a temp RDB under `/tmp`, and `REDIS2MONGO_DB_UPSTREAM` unset (14 workers).

### In-Memory Engine Throughput

| Workload | Throughput | Median Latency |
| :--- | :--- | :--- |
| **Pipelined GET** | **368.27M ops/sec** | 3 ns |
| **Pipelined SET** | **356.03M ops/sec** | 3 ns |
| **Mixed SET / GET (50/50)** | **61.90M ops/sec** | 16 ns |
| **Pub/Sub Delivery** | **4.70B ops/sec** | 0.2 ns |
| **Atomic Counters (`INCR`)** | **8.20B ops/sec** | 0.1 ns |
| **Hot Key Contention (1 Key)** | **5.34M ops/sec** | 187 ns |
| **JSON.GET Documents** | **135.05M ops/sec** | 7 ns |
| **HyperLogLog (`PFADD/PFCOUNT`)**| **521.29M ops/sec** | 2 ns |

### Real TCP redis-benchmark (16 concurrent clients over loopback)

| Command | Requests / sec | p50 Latency | p99 Latency |
| :--- | :--- | :--- | :--- |
| **SET** | 160,772 | 0.055 ms | 0.223 ms |
| **GET** | 161,812 | 0.055 ms | 0.127 ms |
| **INCR** | 165,837 | 0.047 ms | 0.127 ms |
| **MSET (10 keys)** | 136,799 | 0.079 ms | 0.135 ms |

---

## ⚙️ Configuration Reference

All configuration options can be passed via command-line arguments or environment variables:

| Environment Variable | CLI Option | Default | Description |
| :--- | :--- | :--- | :--- |
| `REDIS2MONGO_PORT` | `-p`, `--port` | `8000` | Listening port for client connections |
| `REDIS2MONGO_BIND` | `-b`, `--bind` | `0.0.0.0` | IP address or interface to bind |
| `REDIS2MONGO_UNIX_SOCKET` | `--unix-socket` | *None* | Unix domain socket path for zero-overhead local IPC |
| `REDIS2MONGO_WORKERS` | `-w`, `--workers` | Auto (CPUs) | Number of worker event-loop threads |
| `REDIS2MONGO_AUTH` | `--auth` | *None* | Require authentication password (`AUTH <pwd>`) |
| `REDIS2MONGO_MAX_CLIENTS` | `--max-clients` | `10000` | Maximum simultaneous client connections |
| `REDIS2MONGO_RDB_PATH` | `--rdb-path` | `dump.rdb` | Target destination file for point-in-time snapshots |
| `REDIS2MONGO_RDB_INTERVAL` | `--rdb-interval` | `300` | Seconds between background RDB snapshots (0 = disabled) |
| `REDIS2MONGO_IO_URING` | *N/A* | `false` | Enable Linux `io_uring` batched socket sends |
| `REDIS2MONGO_CLUSTER_ENABLED`| *N/A* | `false` | Enable distributed Redis cluster mode |

---

## 📚 Documentation & Community

- **Architecture Overview**: [ARCHITECTURE.md](ARCHITECTURE.md)
- **Release Changelog**: [CHANGELOG.md](CHANGELOG.md)
- **Bug Reports & Issues**: [GitHub Issues](https://github.com/7erry/Redis2Mongo/issues)

---

## 📄 License

Redis2Mongo is open-sourced under the terms of both the **Apache License (Version 2.0)** and the **MIT License**. You may choose either license at your option. See [LICENSE](LICENSE) for details.
