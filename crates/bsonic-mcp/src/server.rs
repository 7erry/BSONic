use axum::extract::State;
use axum::http::{StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use bson::doc;
use mongodb::bson::Document;
use mongodb::options::{ClientOptions, Credential};
use mongodb::sync::Client;
use rmcp::handler::server::wrapper::Parameters;
use rmcp::transport::streamable_http_server::session::local::LocalSessionManager;
use rmcp::transport::{StreamableHttpServerConfig, StreamableHttpService, stdio};
use rmcp::{ErrorData, ServiceExt, model::ErrorCode, tool, tool_router};
use schemars::JsonSchema;
use serde::Deserialize;

use crate::protocol::{self, DEFAULT_VECTOR_FIELD, HEALTH_REDIS_COMMANDS, MIRROR_KINDS};

#[derive(Clone, Default)]
pub struct BsonicMcp;

impl BsonicMcp {
   pub fn new() -> Self {
      Self
   }
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RedisExecArgs {
   /// Redis command name. Allowlist only; comparison is case-insensitive.
   pub command: String,
   #[serde(default)]
   pub args: Vec<String>,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct RedisWriteArgs {
   pub command: String,
   #[serde(default)]
   pub args: Vec<String>,
   /// Must be true. Any other value refuses the write.
   #[serde(default)]
   pub confirm: bool,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct ProxyFindArgs {
   pub database: String,
   pub collection: String,
   #[serde(default)]
   pub filter: serde_json::Value,
   #[serde(default = "default_limit")]
   pub limit: i64,
}

fn default_limit() -> i64 {
   20
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct MirrorInspectArgs {
   pub key: String,
}

#[derive(Debug, Deserialize, JsonSchema)]
pub struct VectorSearchArgs {
   pub index: String,
   pub vector: Vec<f32>,
   /// Hybrid filter without the KNN clause. Example: `@cat:{x}`.
   #[serde(default)]
   pub filter: Option<String>,
   #[serde(default = "default_knn_limit")]
   pub limit: u64,
   /// Vector attribute name. Defaults to `embedding`.
   #[serde(default)]
   pub field: Option<String>,
}

fn default_knn_limit() -> u64 {
   10
}

fn tool_error(message: impl Into<String>) -> ErrorData {
   ErrorData::new(ErrorCode::INVALID_PARAMS, message.into(), None)
}

async fn redis_argv(command: &str, args: &[Vec<u8>]) -> Result<String, String> {
   let client = redis::Client::open(protocol::redis_url()).map_err(|err| err.to_string())?;
   let mut connection = client
      .get_multiplexed_async_connection()
      .await
      .map_err(|err| err.to_string())?;
   let mut cmd = redis::cmd(command);
   for arg in args {
      cmd.arg(arg.as_slice());
   }
   let value: redis::Value = cmd
      .query_async(&mut connection)
      .await
      .map_err(|err| err.to_string())?;
   Ok(protocol::format_redis(&value))
}

async fn redis_strings(command: &str, args: &[String]) -> Result<String, String> {
   let encoded: Vec<Vec<u8>> = args.iter().map(|arg| arg.as_bytes().to_vec()).collect();
   redis_argv(command, &encoded).await
}

fn mongo_sync<T, F>(work: F) -> Result<T, String>
where
   T: Send + 'static,
   F: FnOnce() -> Result<T, String> + Send + 'static,
{
   tokio::task::block_in_place(work)
}

fn atlas_client() -> Result<Client, String> {
   let uri =
      std::env::var("BSONIC_DB_UPSTREAM").map_err(|_| "BSONIC_DB_UPSTREAM is unset".to_string())?;
   if !protocol::health_checks_atlas(Some(&uri)) {
      return Err("BSONIC_DB_UPSTREAM is not a mongodb URI".to_string());
   }
   Client::with_uri_str(&uri).map_err(|err| err.to_string())
}

fn proxy_client() -> Result<Client, String> {
   let uri =
      std::env::var("BSONIC_DB_UPSTREAM").map_err(|_| "BSONIC_DB_UPSTREAM is unset".to_string())?;
   let (user, password) = protocol::credentials_from_uri(&uri)
      .ok_or_else(|| "BSONIC_DB_UPSTREAM has no user:password".to_string())?;
   let address = format!("mongodb://127.0.0.1:{}", protocol::db_port());
   let mut options = ClientOptions::parse(address)
      .run()
      .map_err(|err| err.to_string())?;
   options.credential = Some(
      Credential::builder()
         .username(user)
         .password(password)
         .build(),
   );
   Client::with_options(options).map_err(|err| err.to_string())
}

#[tool_router(server_handler)]
impl BsonicMcp {
   #[tool(
      description = "PING and INFO against BSONic, plus an Atlas ping when BSONIC_DB_UPSTREAM is set.",
      annotations(
         read_only_hint = true,
         destructive_hint = false,
         open_world_hint = true
      )
   )]
   async fn bsonic_health(&self) -> Result<String, ErrorData> {
      let mut parts = Vec::new();
      for command in HEALTH_REDIS_COMMANDS {
         let text = redis_strings(command, &[]).await.map_err(tool_error)?;
         parts.push(format!("{command}\n{text}"));
      }
      let upstream = std::env::var("BSONIC_DB_UPSTREAM").ok();
      if protocol::health_checks_atlas(upstream.as_deref()) {
         let ping = mongo_sync(|| {
            let client = atlas_client()?;
            client
               .database("admin")
               .run_command(doc! { "ping": 1 })
               .run()
               .map_err(|err| err.to_string())?;
            Ok("ok".to_string())
         })
         .map_err(tool_error)?;
         parts.push(format!("ATLAS PING\n{ping}"));
      }
      Ok(parts.join("\n"))
   }

   #[tool(
      description = "Read-only Redis command. Allowlist: GET, HGETALL, JSON.GET, FT.SEARCH, FT.INFO, XRANGE, TYPE, TTL.",
      annotations(
         read_only_hint = true,
         destructive_hint = false,
         open_world_hint = true
      )
   )]
   async fn bsonic_redis_exec(
      &self,
      Parameters(RedisExecArgs { command, args }): Parameters<RedisExecArgs>,
   ) -> Result<String, ErrorData> {
      if !protocol::read_command_allowed(&command) {
         return Err(tool_error(format!(
            "command `{command}` is not in the read allowlist"
         )));
      }
      redis_strings(&protocol::normalize_command(&command), &args)
         .await
         .map_err(tool_error)
   }

   #[tool(
      description = "Write Redis command. Allowlist: SET, JSON.SET, HSET, XADD, DEL. Requires confirm=true.",
      annotations(
         read_only_hint = false,
         destructive_hint = true,
         open_world_hint = true
      )
   )]
   async fn bsonic_redis_write(
      &self,
      Parameters(RedisWriteArgs {
         command,
         args,
         confirm,
      }): Parameters<RedisWriteArgs>,
   ) -> Result<String, ErrorData> {
      protocol::require_write_confirm(confirm).map_err(tool_error)?;
      if !protocol::write_command_allowed(&command) {
         return Err(tool_error(format!(
            "command `{command}` is not in the write allowlist"
         )));
      }
      redis_strings(&protocol::normalize_command(&command), &args)
         .await
         .map_err(tool_error)
   }

   #[tool(
      description = "find through the local OP_MSG proxy (127.0.0.1:$BSONIC_DB_PORT). The reply does not say whether the proxy served cache or Atlas. This tool does not call getMore.",
      annotations(
         read_only_hint = true,
         destructive_hint = false,
         open_world_hint = true
      )
   )]
   async fn bsonic_proxy_find(
      &self,
      Parameters(ProxyFindArgs {
         database,
         collection,
         filter,
         limit,
      }): Parameters<ProxyFindArgs>,
   ) -> Result<String, ErrorData> {
      let limit = limit.clamp(0, 100);
      let body = mongo_sync(move || {
         let filter = match filter {
            serde_json::Value::Null => Document::new(),
            other => {
               let bson = bson::to_bson(&other).map_err(|err| err.to_string())?;
               bson
                  .as_document()
                  .cloned()
                  .ok_or_else(|| "filter must be a JSON object".to_string())?
            }
         };
         let client = proxy_client()?;
         let batch = u32::try_from(limit.max(1)).unwrap_or(1);
         let mut cursor = client
            .database(&database)
            .collection::<Document>(&collection)
            .find(filter)
            .limit(limit)
            .batch_size(batch)
            .run()
            .map_err(|err| err.to_string())?;
         let mut docs = Vec::new();
         while docs.len() < usize::try_from(limit).unwrap_or(0) {
            let Some(next) = cursor.next().transpose().map_err(|err| err.to_string())? else {
               break;
            };
            docs.push(next);
         }
         let listed = docs
            .iter()
            .map(|document| {
               bson::from_document::<serde_json::Value>(document.clone())
                  .unwrap_or(serde_json::Value::Null)
            })
            .collect::<Vec<_>>();
         Ok(serde_json::to_string_pretty(&listed).unwrap_or_else(|_| "[]".to_string()))
      })
      .map_err(tool_error)?;
      Ok(format!(
         "The proxy does not label whether this reply was a cache hit or a read from Atlas.\n{body}"
      ))
   }

   #[tool(
      description = "Read {_id, type, payload} for one Redis key from each Atlas mirror collection.",
      annotations(
         read_only_hint = true,
         destructive_hint = false,
         open_world_hint = true
      )
   )]
   async fn bsonic_atlas_mirror_inspect(
      &self,
      Parameters(MirrorInspectArgs { key }): Parameters<MirrorInspectArgs>,
   ) -> Result<String, ErrorData> {
      let body = mongo_sync(move || {
         let client = atlas_client()?;
         let db = client.database(&protocol::atlas_db());
         let mut found = Vec::new();
         for kind in MIRROR_KINDS {
            let name = protocol::collection_name(kind);
            let doc = db
               .collection::<Document>(&name)
               .find_one(doc! { "_id": &key })
               .projection(doc! { "_id": 1, "type": 1, "payload": 1 })
               .run()
               .map_err(|err| err.to_string())?;
            let entry = match doc {
               Some(document) => serde_json::json!({
                  "collection": name,
                  "found": true,
                  "_id": document.get_str("_id").unwrap_or(&key),
                  "type": document.get_str("type").unwrap_or(""),
                  "payload": document.get_str("payload").unwrap_or(""),
               }),
               None => serde_json::json!({
                  "collection": name,
                  "found": false,
               }),
            };
            found.push(entry);
         }
         serde_json::to_string_pretty(&found).map_err(|err| err.to_string())
      })
      .map_err(tool_error)?;
      Ok(body)
   }

   #[tool(
      description = "FT.SEARCH KNN on BSONIC_URL. Query is *=>[KNN <limit> @<field> $v AS s] or (<filter>)=>[KNN ...], with PARAMS v set to little-endian f32 bytes. Default field name is embedding.",
      annotations(
         read_only_hint = true,
         destructive_hint = false,
         open_world_hint = true
      )
   )]
   async fn bsonic_vector_search(
      &self,
      Parameters(VectorSearchArgs {
         index,
         vector,
         filter,
         limit,
         field,
      }): Parameters<VectorSearchArgs>,
   ) -> Result<String, ErrorData> {
      if vector.is_empty() {
         return Err(tool_error("vector must contain at least one float"));
      }
      let limit = limit.clamp(1, 100);
      let field = field.unwrap_or_else(|| DEFAULT_VECTOR_FIELD.to_string());
      let query = protocol::knn_query(&field, limit, filter.as_deref());
      let vector_bytes = protocol::vector_param_bytes(&vector);
      let args = vec![
         index.into_bytes(),
         query.into_bytes(),
         b"PARAMS".to_vec(),
         b"2".to_vec(),
         b"v".to_vec(),
         vector_bytes,
      ];
      redis_argv("FT.SEARCH", &args).await.map_err(tool_error)
   }
}

pub async fn serve_stdio() -> anyhow::Result<()> {
   let running = BsonicMcp::new().serve(stdio()).await?;
   running.waiting().await?;
   Ok(())
}

async fn require_bearer(
   State(expected): State<String>,
   request: axum::extract::Request,
   next: Next,
) -> Response {
   let presented = request
      .headers()
      .get(header::AUTHORIZATION)
      .and_then(|value| value.to_str().ok());
   let matches = presented.is_some_and(|value| value == format!("Bearer {expected}"));
   if !matches {
      return StatusCode::UNAUTHORIZED.into_response();
   }
   next.run(request).await
}

pub async fn serve_http(addr: &str) -> anyhow::Result<()> {
   let service = StreamableHttpService::new(
      || Ok(BsonicMcp::new()),
      LocalSessionManager::default().into(),
      StreamableHttpServerConfig::default()
         .with_json_response(true)
         .disable_allowed_hosts(),
   );
   let router = axum::Router::new().route_service("/mcp", service);
   let router = if let Ok(token) = std::env::var("BSONIC_MCP_TOKEN")
      && !token.is_empty()
   {
      router.layer(axum::middleware::from_fn_with_state(token, require_bearer))
   } else {
      router
   };
   let listener = tokio::net::TcpListener::bind(addr).await?;
   eprintln!("bsonic mcp http {addr}");
   axum::serve(listener, router).await?;
   Ok(())
}

pub fn run() -> i32 {
   let args: Vec<String> = std::env::args().skip(2).collect();
   let runtime = match tokio::runtime::Builder::new_multi_thread()
      .enable_all()
      .build()
   {
      Ok(runtime) => runtime,
      Err(err) => {
         eprintln!("bsonic mcp: {err}");
         return 1;
      }
   };
   let result = match args.as_slice() {
      [] => runtime.block_on(serve_stdio()),
      [flag, addr] if flag == "--http" => runtime.block_on(serve_http(addr)),
      _ => {
         eprintln!("usage: bsonic mcp [--http <addr>]");
         return 2;
      }
   };
   if let Err(err) = result {
      eprintln!("bsonic mcp: {err:#}");
      return 1;
   }
   0
}
