---
name: bsonic
description: Configure, run, query, and debug BSONic—the Rust Redis-compatible in-memory store, HNSW vector engine, and MongoDB Atlas OP_MSG cache proxy. Use when setting up BSONic servers, Redis-to-Atlas mirroring, JSON/Vector commands, or MongoDB OP_MSG caching.
---

# BSONic Agent Guide

## 1. Ports & Connection Defaults
- **Redis Protocol (RESP2/RESP3):** Defaults to port `8000` (`--port` / `BSONIC_PORT`), NOT `6379`, unless explicitly overridden.
- **MongoDB Wire Protocol (`OP_MSG`):** Enabled via `--db-upstream <mongodb_uri>` and `--db-port <port>` (e.g., `27017`).
- **Authentication:**
  - Redis clients: `--auth <pwd>` (`BSONIC_AUTH`).
  - MongoDB proxy clients: Automatically requires `SCRAM-SHA-256` matching the user/password in `--db-upstream`. Passwords are not SASLprep-normalized.

## 2. MongoDB Atlas Cache Proxy Rules (`OP_MSG`)
- **Supported Commands:** `find`, `insert`, `update`, `delete`, `ping`, `hello` / `ismaster`, `endSessions`, `killCursors`.
- **Caching & Invalidation:** `find` replies are cached by `(namespace, filter, sort, projection, limit, skip)`. Any write (`insert`, `update`, `delete`) invalidates the entire cache for that collection.
- **No `getMore` Cursors:** `find` always returns `cursor.id = 0` with a single `firstBatch`. Do not configure drivers or agents to rely on multi-batch `getMore` iteration through the proxy.
- Schema and index changes made with BSONLog directly on Atlas skip this proxy’s collection-cache invalidation unless the write goes through `--db-port` or that collection’s cache is flushed.

## 3. Redis-to-Atlas Type Mirroring
When `BSONIC_DB_UPSTREAM` or `--db-upstream` is set, Redis writes mirror asynchronously/synchronously into `BSONIC_ATLAS_DB` (default: `bsonic`) as `{ _id: <redis_key>, type, payload }`:
- Collections map to `{BSONIC_ATLAS_COLLECTION_PREFIX}<type>`: `string`, `list`, `hash`, `set`, `zset`, `bitmap`, `stream`, `hll`, `geo`, `json`.
- Cache-aside fallback: `GET` on a cache miss reads `{prefix}string` from Atlas and returns `payload.value` if it is a string.
- Unsupported for Atlas mirroring: Blocking list/zset pops (`BLPOP`, `BRPOP`), stream consumer groups (`XGROUP`, `XREADGROUP`), `MULTI/EXEC`, `EVAL`, `FT.*`, and key renames (`RENAME`, `COPY`).

## 4. Multi-Model Commands
- **JSON:** `JSON.SET`, `JSON.GET`, `JSON.DEL`, `JSON.TYPE`, `JSON.ARRAPPEND`, `JSON.NUMINCRBY`, etc.
- **Vector Search (HNSW):** `FT.CREATE` (Cosine, L2, IP; SQ8 quantization), `FT.SEARCH`, `FT.INFO`, `FT.DROPINDEX`.
