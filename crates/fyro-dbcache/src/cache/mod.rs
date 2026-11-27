mod storage;

pub use storage::DbCacheStorage;

use std::sync::Arc;

/// RESP-facing cache handle. The MongoDB proxy keeps its own find cache.
/// `DBCACHE` and key deletion still go through this manager.
pub struct DbCacheManager {
   storage: Arc<dyn DbCacheStorage>,
}

impl DbCacheManager {
   pub fn new(storage: Arc<dyn DbCacheStorage>) -> Self {
      Self { storage }
   }

   pub fn invalidate_key(&self, key: &str) {
      let _ = self.storage.del(key);
   }

   pub fn flush_all(&self, prefix: &str) -> usize {
      let mut removed = 0;
      for (key, _) in self.storage.scan_prefix(prefix) {
         if key.starts_with(prefix) && self.storage.del(&key) {
            removed += 1;
         }
      }
      removed
   }

   pub fn stats(&self) -> Vec<(&'static str, u64)> {
      vec![("flushed_prefix_entries", 0)]
   }
}
