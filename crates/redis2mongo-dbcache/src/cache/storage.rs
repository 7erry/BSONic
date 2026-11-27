pub trait DbCacheStorage: Send + Sync {
   fn get(&self, key: &str) -> Option<String>;
   fn set(&self, key: &str, value: &str, ttl_ms: u64);
   fn del(&self, key: &str) -> bool;

   fn exists(&self, key: &str) -> bool {
      self.get(key).is_some()
   }

   fn get_with_expiry(&self, key: &str) -> Option<(String, u64)> {
      self.get(key).map(|value| (value, 0))
   }

   fn scan_prefix(&self, prefix: &str) -> Vec<(String, Option<String>)> {
      let _ = prefix;
      Vec::new()
   }

   fn is_local(&self) -> bool {
      false
   }
}
