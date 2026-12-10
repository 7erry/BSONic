use bson::{Document, from_slice};
use std::io::{self, Read, Write};

pub const OP_REPLY: i32 = 1;
pub const OP_QUERY: i32 = 2004;
pub const OP_MSG: i32 = 2013;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpCode {
   Query,
   Msg,
}

pub fn read_message(stream: &mut impl Read) -> io::Result<(i32, OpCode, Document)> {
   let mut len_buf = [0u8; 4];
   stream.read_exact(&mut len_buf)?;
   let len = i32::from_le_bytes(len_buf) as usize;
   if !(16..=48_000_000).contains(&len) {
      return Err(io::Error::new(
         io::ErrorKind::InvalidData,
         "mongo message length",
      ));
   }
   let mut rest = vec![0u8; len - 4];
   stream.read_exact(&mut rest)?;
   let request_id = i32::from_le_bytes(rest[0..4].try_into().unwrap());
   let op = i32::from_le_bytes(rest[8..12].try_into().unwrap());
   match op {
      OP_MSG => {
         let body = parse_sections(&rest[12..])?;
         Ok((request_id, OpCode::Msg, body))
      }
      OP_QUERY => {
         let body = parse_op_query(&rest[12..])?;
         Ok((request_id, OpCode::Query, body))
      }
      _ => Err(io::Error::new(
         io::ErrorKind::InvalidData,
         format!("unsupported opcode {op}; only OP_MSG and OP_QUERY are supported"),
      )),
   }
}

#[allow(dead_code)]
pub fn read_op_msg(stream: &mut impl Read) -> io::Result<(i32, Document)> {
   let (id, op, doc) = read_message(stream)?;
   if op != OpCode::Msg {
      return Err(io::Error::new(
         io::ErrorKind::InvalidData,
         "expected OP_MSG",
      ));
   }
   Ok((id, doc))
}

fn parse_op_query(payload: &[u8]) -> io::Result<Document> {
   if payload.len() < 12 {
      return Err(io::Error::new(io::ErrorKind::InvalidData, "short OP_QUERY"));
   }
   let _flags = i32::from_le_bytes(payload[0..4].try_into().unwrap());
   let nul_pos = payload[4..]
      .iter()
      .position(|b| *b == 0)
      .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "OP_QUERY collection name"))?;
   let collection = String::from_utf8_lossy(&payload[4..4 + nul_pos]);
   let after_coll = 4 + nul_pos + 1;
   if after_coll + 8 > payload.len() {
      return Err(io::Error::new(io::ErrorKind::InvalidData, "short OP_QUERY"));
   }
   let _skip = i32::from_le_bytes(payload[after_coll..after_coll + 4].try_into().unwrap());
   let _limit = i32::from_le_bytes(payload[after_coll + 4..after_coll + 8].try_into().unwrap());
   let doc_start = after_coll + 8;
   if doc_start + 4 > payload.len() {
      return Err(io::Error::new(io::ErrorKind::InvalidData, "short OP_QUERY"));
   }
   let doc_len = i32::from_le_bytes(payload[doc_start..doc_start + 4].try_into().unwrap()) as usize;
   if doc_len < 5 || doc_start + doc_len > payload.len() {
      return Err(io::Error::new(
         io::ErrorKind::InvalidData,
         "bad OP_QUERY doc",
      ));
   }
   let mut query: Document = from_slice(&payload[doc_start..doc_start + doc_len])
      .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
   let db = collection
      .strip_suffix(".$cmd")
      .unwrap_or(&collection)
      .to_string();
   query.insert("$db", db);
   Ok(query)
}

pub fn write_op_msg(stream: &mut impl Write, response_to: i32, doc: &Document) -> io::Result<()> {
   let payload = bson::to_vec(doc).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
   let len = (16 + 4 + 1 + payload.len()) as i32;
   let mut buf = Vec::with_capacity(len as usize);
   buf.extend_from_slice(&len.to_le_bytes());
   // Drivers match replies on responseTo. requestID is set to the same value so
   // a local read of a frame we just wrote still returns that id.
   buf.extend_from_slice(&response_to.to_le_bytes());
   buf.extend_from_slice(&response_to.to_le_bytes());
   buf.extend_from_slice(&OP_MSG.to_le_bytes());
   buf.extend_from_slice(&0u32.to_le_bytes());
   buf.push(0);
   buf.extend_from_slice(&payload);
   stream.write_all(&buf)
}

pub fn write_op_reply(stream: &mut impl Write, response_to: i32, doc: &Document) -> io::Result<()> {
   let payload = bson::to_vec(doc).map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?;
   let len = (16 + 20 + payload.len()) as i32;
   let mut buf = Vec::with_capacity(len as usize);
   buf.extend_from_slice(&len.to_le_bytes());
   buf.extend_from_slice(&response_to.to_le_bytes());
   buf.extend_from_slice(&response_to.to_le_bytes());
   buf.extend_from_slice(&OP_REPLY.to_le_bytes());
   buf.extend_from_slice(&0i32.to_le_bytes()); // responseFlags
   buf.extend_from_slice(&0i64.to_le_bytes()); // cursorID
   buf.extend_from_slice(&0i32.to_le_bytes()); // startingFrom
   buf.extend_from_slice(&1i32.to_le_bytes()); // numberReturned
   buf.extend_from_slice(&payload);
   stream.write_all(&buf)
}

pub fn write_reply(
   stream: &mut impl Write,
   response_to: i32,
   op: OpCode,
   doc: &Document,
) -> io::Result<()> {
   match op {
      OpCode::Msg => write_op_msg(stream, response_to, doc),
      OpCode::Query => write_op_reply(stream, response_to, doc),
   }
}

fn parse_sections(payload: &[u8]) -> io::Result<Document> {
   if payload.len() < 5 {
      return Err(io::Error::new(io::ErrorKind::InvalidData, "short OP_MSG"));
   }
   let flags = u32::from_le_bytes(payload[0..4].try_into().unwrap());
   let end = if flags & 1 == 1 {
      payload.len().saturating_sub(4)
   } else {
      payload.len()
   };
   let mut i = 4;
   let mut body: Option<Document> = None;
   while i < end {
      let kind = payload[i];
      i += 1;
      if kind == 0 {
         if i + 4 > end {
            break;
         }
         let doc_len = i32::from_le_bytes(payload[i..i + 4].try_into().unwrap()) as usize;
         if doc_len < 5 || i + doc_len > end {
            return Err(io::Error::new(io::ErrorKind::InvalidData, "bad bson"));
         }
         body = Some(
            from_slice(&payload[i..i + doc_len])
               .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
         );
         i += doc_len;
      } else if kind == 1 {
         if i + 4 > end {
            break;
         }
         let size = i32::from_le_bytes(payload[i..i + 4].try_into().unwrap()) as usize;
         let section_end = i + size;
         if size < 5 || section_end > end {
            return Err(io::Error::new(
               io::ErrorKind::InvalidData,
               "bad document sequence",
            ));
         }
         i += 4;
         let nul = payload[i..section_end]
            .iter()
            .position(|b| *b == 0)
            .ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "sequence name"))?;
         let name = String::from_utf8_lossy(&payload[i..i + nul]).into_owned();
         i += nul + 1;
         let mut docs = Vec::new();
         while i + 4 <= section_end {
            let doc_len = i32::from_le_bytes(payload[i..i + 4].try_into().unwrap()) as usize;
            if doc_len < 5 || i + doc_len > section_end {
               return Err(io::Error::new(
                  io::ErrorKind::InvalidData,
                  "bad sequence doc",
               ));
            }
            docs.push(
               from_slice::<Document>(&payload[i..i + doc_len])
                  .map_err(|e| io::Error::new(io::ErrorKind::InvalidData, e))?,
            );
            i += doc_len;
         }
         let body = body.get_or_insert_with(Document::new);
         body.insert(name, docs);
         i = section_end;
      } else {
         return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "unknown OP_MSG section",
         ));
      }
   }
   body.ok_or_else(|| io::Error::new(io::ErrorKind::InvalidData, "OP_MSG missing body"))
}

pub fn command_name(doc: &Document) -> Option<&str> {
   doc.iter().next().map(|(k, _)| k.as_str())
}

#[cfg(test)]
mod tests {
   use super::*;
   use bson::doc;
   use std::io::Cursor;

   #[test]
   fn round_trip_and_document_sequence() {
      let mut raw = Vec::new();
      write_op_msg(
         &mut raw,
         7,
         &doc! { "find": "orders", "filter": { "a": 1 }, "$db": "app" },
      )
      .unwrap();
      let (id, doc) = read_op_msg(&mut Cursor::new(&raw)).unwrap();
      assert_eq!(id, 7);
      assert_eq!(doc.get_str("find").unwrap(), "orders");

      let extra = bson::to_vec(&doc! { "_id": 1, "a": 1 }).unwrap();
      let ident = b"documents\0";
      let seq_size = (4 + ident.len() + extra.len()) as i32;
      let body = bson::to_vec(&doc! { "insert": "orders", "$db": "app" }).unwrap();
      let msg_len = (16 + 4 + 1 + body.len() + 1 + seq_size as usize) as i32;
      let mut frame = Vec::new();
      frame.extend_from_slice(&msg_len.to_le_bytes());
      frame.extend_from_slice(&1i32.to_le_bytes());
      frame.extend_from_slice(&0i32.to_le_bytes());
      frame.extend_from_slice(&OP_MSG.to_le_bytes());
      frame.extend_from_slice(&0u32.to_le_bytes());
      frame.push(0);
      frame.extend_from_slice(&body);
      frame.push(1);
      frame.extend_from_slice(&seq_size.to_le_bytes());
      frame.extend_from_slice(ident);
      frame.extend_from_slice(&extra);
      let (_, parsed) = read_op_msg(&mut Cursor::new(frame)).unwrap();
      let docs = parsed.get_array("documents").unwrap();
      assert_eq!(docs.len(), 1);
   }
}
