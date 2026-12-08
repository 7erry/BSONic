mod protocol;
mod server;

pub use server::run;

#[cfg(test)]
mod tests {
   use super::protocol::{
      HEALTH_REDIS_COMMANDS, credentials_from_uri, health_checks_atlas, knn_query,
      read_command_allowed, require_write_confirm, write_command_allowed,
   };

   #[test]
   fn read_allowlist_is_case_insensitive() {
      assert!(read_command_allowed("get"));
      assert!(read_command_allowed("JSON.GET"));
      assert!(read_command_allowed("ft.search"));
      assert!(read_command_allowed("XRANGE"));
      assert!(!read_command_allowed("EVAL"));
      assert!(!read_command_allowed("FLUSHALL"));
      assert!(!read_command_allowed("SET"));
      assert!(!read_command_allowed("DEBUG"));
      assert!(!read_command_allowed("CONFIG"));
      assert!(!read_command_allowed("MULTI"));
   }

   #[test]
   fn write_allowlist_rejects_unknown_commands() {
      assert!(write_command_allowed("set"));
      assert!(write_command_allowed("JSON.SET"));
      assert!(write_command_allowed("hset"));
      assert!(write_command_allowed("XADD"));
      assert!(write_command_allowed("del"));
      assert!(!write_command_allowed("GET"));
      assert!(!write_command_allowed("FLUSHALL"));
      assert!(!write_command_allowed("EVAL"));
   }

   #[test]
   fn write_refuses_without_confirm() {
      assert!(require_write_confirm(false).is_err());
      assert!(require_write_confirm(true).is_ok());
   }

   #[test]
   fn knn_query_matches_ft_search_shape() {
      assert_eq!(
         knn_query("embedding", 4, None),
         "*=>[KNN 4 @embedding $v AS s]"
      );
      assert_eq!(
         knn_query("e", 2, Some("@cat:{x}")),
         "(@cat:{x})=>[KNN 2 @e $v AS s]"
      );
      assert_eq!(
         knn_query("e", 2, Some("(@cat:{x})")),
         "(@cat:{x})=>[KNN 2 @e $v AS s]"
      );
   }

   #[test]
   fn uri_credentials_percent_decode() {
      let (user, pass) =
         credentials_from_uri("mongodb+srv://alice:p%40ss@cluster.example.net/app").unwrap();
      assert_eq!(user, "alice");
      assert_eq!(pass, "p@ss");
      assert!(credentials_from_uri("postgres://localhost/db").is_none());
      assert!(credentials_from_uri("mongodb://localhost:27017").is_none());
   }

   #[test]
   fn health_command_assembly() {
      assert_eq!(HEALTH_REDIS_COMMANDS, ["PING", "INFO"]);
      assert!(!health_checks_atlas(None));
      assert!(!health_checks_atlas(Some("")));
      assert!(health_checks_atlas(Some(
         "mongodb+srv://user:pass@cluster.example.net/"
      )));
   }

   #[tokio::test]
   #[ignore = "requires a live BSONic on BSONIC_URL"]
   async fn live_health_ping() {
      let url =
         std::env::var("BSONIC_URL").unwrap_or_else(|_| "redis://127.0.0.1:8000".to_string());
      let client = match redis::Client::open(url) {
         Ok(client) => client,
         Err(_) => return,
      };
      let mut connection = match client.get_multiplexed_async_connection().await {
         Ok(connection) => connection,
         Err(_) => return,
      };
      let pong: String = redis::cmd("PING")
         .query_async(&mut connection)
         .await
         .expect("PING");
      assert!(pong.eq_ignore_ascii_case("PONG"));
   }
}
