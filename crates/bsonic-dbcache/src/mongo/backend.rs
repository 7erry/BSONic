use bson::{Bson, Document, doc};
use mongodb::bson::Document as MongoDoc;
use mongodb::sync::Client;
#[cfg(test)]
use std::collections::HashMap;
#[cfg(test)]
use std::sync::Mutex;

pub trait MongoBackend: Send + Sync {
   fn find(&self, ns: &str, query: &FindQuery) -> Result<Vec<Document>, String>;
   fn insert(&self, ns: &str, docs: Vec<Document>) -> Result<usize, String>;
   fn update(&self, ns: &str, updates: &[Document]) -> Result<WriteStats, String>;
   fn delete(&self, ns: &str, deletes: &[Document]) -> Result<u64, String>;
}

#[derive(Clone)]
pub struct FindQuery {
   pub filter: Document,
   pub sort: Option<Document>,
   pub projection: Option<Document>,
   pub limit: Option<i64>,
   pub skip: Option<u64>,
}

pub struct WriteStats {
   pub n: u64,
   pub n_modified: u64,
   pub upserted_id: Option<Bson>,
}

#[cfg(test)]
pub struct MemoryBackend {
   docs: Mutex<HashMap<String, Vec<Document>>>,
}

#[cfg(test)]
impl MemoryBackend {
   pub fn new() -> Self {
      Self {
         docs: Mutex::new(HashMap::new()),
      }
   }
}

#[cfg(test)]
impl MongoBackend for MemoryBackend {
   fn find(&self, ns: &str, query: &FindQuery) -> Result<Vec<Document>, String> {
      let guard = self.docs.lock().map_err(|e| e.to_string())?;
      let mut out: Vec<Document> = guard
         .get(ns)
         .map(|rows| {
            rows
               .iter()
               .filter(|row| query.filter.iter().all(|(k, v)| row.get(k) == Some(v)))
               .cloned()
               .collect()
         })
         .unwrap_or_default();
      let skip = query.skip.unwrap_or(0) as usize;
      if skip < out.len() {
         out.drain(0..skip);
      } else {
         out.clear();
      }
      if let Some(limit) = query.limit
         && limit >= 0
      {
         out.truncate(limit as usize);
      }
      if let Some(proj) = &query.projection {
         for row in &mut out {
            let include: Vec<String> = proj
               .iter()
               .filter(|(k, v)| {
                  *k != "_id" && matches!(v, Bson::Int32(1) | Bson::Int64(1) | Bson::Boolean(true))
               })
               .map(|(k, _)| k.clone())
               .collect();
            if !include.is_empty() {
               let kept: Document = include
                  .iter()
                  .filter_map(|k| row.get(k).map(|v| (k.clone(), v.clone())))
                  .collect();
               *row = kept;
            }
         }
      }
      Ok(out)
   }

   fn insert(&self, ns: &str, docs: Vec<Document>) -> Result<usize, String> {
      let mut guard = self.docs.lock().map_err(|e| e.to_string())?;
      let n = docs.len();
      guard.entry(ns.to_string()).or_default().extend(docs);
      Ok(n)
   }

   fn update(&self, ns: &str, updates: &[Document]) -> Result<WriteStats, String> {
      let mut guard = self.docs.lock().map_err(|e| e.to_string())?;
      let rows = guard.entry(ns.to_string()).or_default();
      let mut stats = WriteStats {
         n: 0,
         n_modified: 0,
         upserted_id: None,
      };
      for spec in updates {
         let q = spec.get_document("q").cloned().unwrap_or_default();
         let u = match spec.get("u") {
            Some(Bson::Document(d)) => d.clone(),
            _ => return Err("update document required".into()),
         };
         let multi = spec.get_bool("multi").unwrap_or(false);
         let mut matched = false;
         for row in rows.iter_mut() {
            if q.iter().all(|(k, v)| row.get(k) == Some(v)) {
               apply_update(row, &u);
               stats.n += 1;
               stats.n_modified += 1;
               matched = true;
               if !multi {
                  break;
               }
            }
         }
         if !matched && spec.get_bool("upsert").unwrap_or(false) {
            let mut row = q.clone();
            apply_update(&mut row, &u);
            stats.upserted_id = row.get("_id").cloned();
            rows.push(row);
            stats.n += 1;
         }
      }
      Ok(stats)
   }

   fn delete(&self, ns: &str, deletes: &[Document]) -> Result<u64, String> {
      let mut guard = self.docs.lock().map_err(|e| e.to_string())?;
      let Some(rows) = guard.get_mut(ns) else {
         return Ok(0);
      };
      let mut n = 0u64;
      for spec in deletes {
         let q = spec.get_document("q").cloned().unwrap_or_default();
         let limit = spec.get_i32("limit").unwrap_or(0);
         let mut removed = 0i32;
         rows.retain(|row| {
            let hit = q.iter().all(|(k, v)| row.get(k) == Some(v));
            if hit && (limit == 0 || removed < limit) {
               removed += 1;
               n += 1;
               false
            } else {
               true
            }
         });
      }
      Ok(n)
   }
}

#[cfg(test)]
fn apply_update(row: &mut Document, update: &Document) {
   if let Ok(set) = update.get_document("$set") {
      for (k, v) in set {
         row.insert(k, v.clone());
      }
   } else {
      let id = row.get("_id").cloned();
      *row = update.clone();
      if let Some(id) = id {
         row.insert("_id", id);
      }
   }
}

pub struct AtlasBackend {
   client: Client,
}

impl AtlasBackend {
   pub fn connect(uri: &str) -> Result<Self, String> {
      let client = Client::with_uri_str(uri).map_err(|e| e.to_string())?;
      Ok(Self { client })
   }
}

impl MongoBackend for AtlasBackend {
   fn find(&self, ns: &str, query: &FindQuery) -> Result<Vec<Document>, String> {
      let (db, coll) = split_ns(ns)?;
      let collection = self.client.database(&db).collection::<MongoDoc>(&coll);
      let mut find = collection.find(query.filter.clone());
      if let Some(limit) = query.limit {
         find = find.limit(limit);
      }
      if let Some(skip) = query.skip {
         find = find.skip(skip);
      }
      if let Some(sort) = &query.sort {
         find = find.sort(sort.clone());
      }
      if let Some(projection) = &query.projection {
         find = find.projection(projection.clone());
      }
      let cursor = find.run().map_err(|e| e.to_string())?;
      cursor
         .collect::<Result<Vec<_>, _>>()
         .map_err(|e| e.to_string())
   }

   fn insert(&self, ns: &str, docs: Vec<Document>) -> Result<usize, String> {
      let (db, coll) = split_ns(ns)?;
      let collection = self.client.database(&db).collection::<MongoDoc>(&coll);
      let n = docs.len();
      if n == 0 {
         return Ok(0);
      }
      collection
         .insert_many(docs)
         .run()
         .map_err(|e| e.to_string())?;
      Ok(n)
   }

   fn update(&self, ns: &str, updates: &[Document]) -> Result<WriteStats, String> {
      let (db, coll) = split_ns(ns)?;
      let collection = self.client.database(&db).collection::<MongoDoc>(&coll);
      let mut stats = WriteStats {
         n: 0,
         n_modified: 0,
         upserted_id: None,
      };
      for spec in updates {
         let q = spec.get_document("q").cloned().unwrap_or_default();
         let multi = spec.get_bool("multi").unwrap_or(false);
         let upsert = spec.get_bool("upsert").unwrap_or(false);
         let (matched, modified, upserted) = match spec.get("u") {
            Some(Bson::Document(d)) => {
               apply_atlas_update(&collection, q, d.clone(), multi, upsert)?
            }
            Some(Bson::Array(items)) => {
               let pipeline: Vec<MongoDoc> = items
                  .iter()
                  .filter_map(|item| match item {
                     Bson::Document(d) => Some(d.clone()),
                     _ => None,
                  })
                  .collect();
               apply_atlas_update(&collection, q, pipeline, multi, upsert)?
            }
            _ => return Err("update document required".into()),
         };
         stats.n += matched;
         stats.n_modified += modified;
         if let Some(id) = upserted {
            stats.n += 1;
            stats.upserted_id = Some(id);
         }
      }
      Ok(stats)
   }

   fn delete(&self, ns: &str, deletes: &[Document]) -> Result<u64, String> {
      let (db, coll) = split_ns(ns)?;
      let collection = self.client.database(&db).collection::<MongoDoc>(&coll);
      let mut n = 0u64;
      for spec in deletes {
         let q = spec.get_document("q").cloned().unwrap_or_default();
         let limit = spec.get_i32("limit").unwrap_or(0);
         if limit == 1 {
            let result = collection.delete_one(q).run().map_err(|e| e.to_string())?;
            n += result.deleted_count;
         } else {
            let result = collection.delete_many(q).run().map_err(|e| e.to_string())?;
            n += result.deleted_count;
         }
      }
      Ok(n)
   }
}

fn apply_atlas_update(
   collection: &mongodb::sync::Collection<MongoDoc>,
   filter: Document,
   update: impl Into<mongodb::options::UpdateModifications>,
   multi: bool,
   upsert: bool,
) -> Result<(u64, u64, Option<Bson>), String> {
   if multi {
      let result = collection
         .update_many(filter, update)
         .upsert(upsert)
         .run()
         .map_err(|e| e.to_string())?;
      Ok((
         result.matched_count,
         result.modified_count,
         result.upserted_id,
      ))
   } else {
      let result = collection
         .update_one(filter, update)
         .upsert(upsert)
         .run()
         .map_err(|e| e.to_string())?;
      Ok((
         result.matched_count,
         result.modified_count,
         result.upserted_id,
      ))
   }
}

fn split_ns(ns: &str) -> Result<(String, String), String> {
   let (db, coll) = ns
      .split_once('.')
      .ok_or_else(|| format!("namespace {ns}"))?;
   if db.is_empty() || coll.is_empty() {
      return Err(format!("namespace {ns}"));
   }
   Ok((db.to_string(), coll.to_string()))
}

pub fn find_reply(ns: &str, docs: Vec<Document>) -> Document {
   doc! {
      "cursor": {
         "id": 0_i64,
         "ns": ns,
         "firstBatch": docs,
      },
      "ok": 1.0,
   }
}
