use std::collections::HashMap;
use std::env;
use std::fmt;

#[derive(Clone, Default)]
pub struct AuthUsers {
   users: HashMap<String, String>,
}

impl AuthUsers {
   pub fn from_pairs<I, U, P>(users: I) -> Self
   where
      I: IntoIterator<Item = (U, P)>,
      U: AsRef<str>,
      P: AsRef<str>,
   {
      let mut auth = Self::default();
      for (user, password) in users {
         auth.insert(user.as_ref(), password.as_ref());
      }
      auth
   }

   pub fn password(&self, user: &str) -> Option<&str> {
      self.users.get(user).map(String::as_str)
   }

   pub fn len(&self) -> usize {
      self.users.len()
   }

   pub fn is_empty(&self) -> bool {
      self.users.is_empty()
   }

   pub fn insert(&mut self, user: &str, password: &str) {
      let user = user.trim();
      if !user.is_empty() {
         self.users
            .insert(user.to_string(), password.trim().to_string());
      }
   }

   fn parse_inline(&mut self, spec: &str) {
      for entry in spec.split([';', ',']) {
         if let Some((user, password)) = entry.split_once(':') {
            self.insert(user, password);
         }
      }
   }

   fn parse_file(&mut self, path: &str) {
      let Ok(contents) = std::fs::read_to_string(path) else {
         eprintln!("redis2mongo: cannot read REDIS2MONGO_DB_AUTH_FILE={path}");
         return;
      };
      for line in contents.lines() {
         let line = line.trim();
         if line.is_empty() || line.starts_with('#') {
            continue;
         }
         if let Some((user, password)) = line.split_once(':') {
            self.insert(user, password);
         }
      }
   }
}

impl fmt::Debug for AuthUsers {
   fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
      let mut users: Vec<&String> = self.users.keys().collect();
      users.sort();
      f.debug_struct("AuthUsers").field("users", &users).finish()
   }
}

#[derive(Debug, Clone)]
pub struct DbCacheConfig {
   pub enabled: bool,
   pub upstream_addr: Option<String>,
   pub listen_addr: String,
   pub auth_users: AuthUsers,
}

impl Default for DbCacheConfig {
   fn default() -> Self {
      Self {
         enabled: false,
         upstream_addr: None,
         listen_addr: "0.0.0.0:27017".to_string(),
         auth_users: AuthUsers::default(),
      }
   }
}

fn is_mongo_uri(uri: &str) -> bool {
   uri.starts_with("mongodb://") || uri.starts_with("mongodb+srv://")
}

impl DbCacheConfig {
   pub fn from_env() -> Self {
      Self::from_lookup(|name| env::var(name).ok())
   }

   pub fn from_lookup(get: impl Fn(&str) -> Option<String>) -> Self {
      let var = |names: &[&str]| -> Option<String> {
         names
            .iter()
            .find_map(|name| get(name).filter(|value| !value.is_empty()))
      };
      let flag = |names: &[&str]| -> Option<bool> {
         var(names).map(|v| v == "1" || v.eq_ignore_ascii_case("true") || v == "yes")
      };

      let upstream = var(&["REDIS2MONGO_PROXY_UPSTREAM_URL", "REDIS2MONGO_DB_UPSTREAM"]);
      let mongo = upstream.as_deref().is_some_and(is_mongo_uri);
      let enabled =
         mongo || flag(&["REDIS2MONGO_PROXY_ENABLED", "REDIS2MONGO_DB_PROXY"]).unwrap_or(false);

      let port = var(&["REDIS2MONGO_PROXY_PORT", "REDIS2MONGO_DB_PORT"])
         .and_then(|p| p.parse::<u16>().ok())
         .unwrap_or(27017);
      let bind =
         var(&["REDIS2MONGO_PROXY_BIND", "REDIS2MONGO_DB_BIND"]).unwrap_or_else(|| "0.0.0.0".to_string());

      let mut auth_users = AuthUsers::default();
      if let Some(ref uri) = upstream
         && let Some((user, password)) = crate::mongo::credentials_from_uri(uri)
      {
         auth_users.insert(&user, &password);
      }
      if let Some(spec) = var(&["REDIS2MONGO_PROXY_USERS", "REDIS2MONGO_DB_AUTH_USERS"]) {
         auth_users.parse_inline(&spec);
      }
      if let Some(path) = var(&["REDIS2MONGO_PROXY_USERS_FILE", "REDIS2MONGO_DB_AUTH_FILE"]) {
         auth_users.parse_file(&path);
      }

      Self {
         enabled,
         upstream_addr: upstream.filter(|uri| is_mongo_uri(uri)),
         listen_addr: format!("{bind}:{port}"),
         auth_users,
      }
   }
}

#[cfg(test)]
mod tests {
   use super::*;

   fn config(vars: &[(&str, &str)]) -> DbCacheConfig {
      let vars: HashMap<String, String> = vars
         .iter()
         .map(|(k, v)| (k.to_string(), v.to_string()))
         .collect();
      DbCacheConfig::from_lookup(|name| vars.get(name).cloned())
   }

   #[test]
   fn mongo_upstream_enables_the_proxy() {
      let c = config(&[
         (
            "REDIS2MONGO_PROXY_UPSTREAM_URL",
            "mongodb://alice:secret@cluster.example/?retryWrites=true",
         ),
         ("REDIS2MONGO_PROXY_PORT", "27018"),
         ("REDIS2MONGO_PROXY_BIND", "127.0.0.1"),
         ("REDIS2MONGO_PROXY_USERS", "bob:pw2"),
      ]);
      assert!(c.enabled);
      assert_eq!(c.listen_addr, "127.0.0.1:27018");
      assert_eq!(c.auth_users.password("alice"), Some("secret"));
      assert_eq!(c.auth_users.password("bob"), Some("pw2"));
   }

   #[test]
   fn non_mongo_upstream_is_ignored() {
      let c = config(&[("REDIS2MONGO_PROXY_UPSTREAM_URL", "postgres://u:p@db:5432/app")]);
      assert!(!c.enabled);
      assert!(c.upstream_addr.is_none());
   }
}
