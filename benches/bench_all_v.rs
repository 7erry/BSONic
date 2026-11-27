//! bench_all_v — Redis2Mongo RESP benchmark.
//!
//! Benchmarks both subsystems in a single run and prints a unified summary
//! table. Vector benchmarks are intentionally excluded.
//!
//! Usage:
//!   cargo run --release --features bench-tools --bin bench_all_v [-- --smoke]
//!
//! Environment:
//!   REDIS2MONGO_WORKERS=N   override RESP worker count (default: num_cpus)

use redis2mongo::storage::store::Store;
use std::io::{Read, Write};
use std::net::TcpStream;
use std::sync::Arc;
use std::time::{Duration, Instant};

// ── Result collection ─────────────────────────────────────────────────────────

struct Row {
   section: &'static str,
   label: &'static str,
   ops: u64,
   elapsed: Duration,
}

impl Row {
   fn rate(&self) -> f64 {
      self.ops as f64 / self.elapsed.as_secs_f64()
   }
}

fn fmt_rate(r: f64) -> String {
   if r >= 1e9 {
      format!("{:.2}B ops/s", r / 1e9)
   } else if r >= 1e6 {
      format!("{:.2}M ops/s", r / 1e6)
   } else if r >= 1e3 {
      format!("{:.1}k ops/s", r / 1e3)
   } else {
      format!("{:.0} ops/s", r)
   }
}

fn print_summary(rows: &[Row]) {
   const W_SEC: usize = 10;
   const W_LBL: usize = 38;
   const W_EL: usize = 9;
   const W_TP: usize = 16;
   println!();
   println!("══ Summary ═══════════════════════════════════════════════════════════════");
   println!(
      "  {:<W_SEC$}  {:<W_LBL$}  {:>W_EL$}  {:>W_TP$}",
      "Section", "Benchmark", "Elapsed", "Throughput"
   );
   println!(
      "  {:<W_SEC$}  {:<W_LBL$}  {:>W_EL$}  {:>W_TP$}",
      "─".repeat(W_SEC),
      "─".repeat(W_LBL),
      "─".repeat(W_EL),
      "─".repeat(W_TP)
   );
   let mut last = "";
   for r in rows {
      let sec = if r.section != last {
         last = r.section;
         r.section
      } else {
         ""
      };
      println!(
         "  {:<W_SEC$}  {:<W_LBL$}  {:>W_EL$}  {:>W_TP$}",
         sec,
         r.label,
         format!("{:.0}ms", r.elapsed.as_millis()),
         fmt_rate(r.rate()),
      );
   }
   println!("══════════════════════════════════════════════════════════════════════════");
}

// ── RESP (Redis2Mongo) TCP helpers ─────────────────────────────────────────────────

fn resp_connect(port: u16) -> TcpStream {
   let s = TcpStream::connect(("127.0.0.1", port)).expect("resp connect");
   s.set_nodelay(true).unwrap();
   s
}

fn build_set_batch(base: usize, n: usize, out: &mut Vec<u8>) {
   out.clear();
   for i in 0..n {
      let k = format!("bk{}", base + i);
      write!(
         out,
         "*3\r\n$3\r\nSET\r\n${}\r\n{}\r\n$5\r\nvalue\r\n",
         k.len(),
         k
      )
      .unwrap();
   }
}

fn build_get_batch(base: usize, n: usize, out: &mut Vec<u8>) {
   out.clear();
   for i in 0..n {
      let k = format!("bk{}", base + i);
      write!(out, "*2\r\n$3\r\nGET\r\n${}\r\n{}\r\n", k.len(), k).unwrap();
   }
}

/// Pipelined RESP benchmark. reply_bytes: 5 for SET (+OK\r\n), 11 for GET ($5\r\nvalue\r\n).
fn bench_resp(
   port: u16,
   clients: usize,
   ops: usize,
   batch: usize,
   is_set: bool,
   reply_bytes: usize,
) -> Duration {
   let start = Instant::now();
   std::thread::scope(|scope| {
      for id in 0..clients {
         scope.spawn(move || {
            let mut w = resp_connect(port);
            let mut r = w.try_clone().unwrap();
            r.set_read_timeout(Some(Duration::from_secs(30))).unwrap();
            let expected = ops * reply_bytes;
            std::thread::scope(|inner| {
               inner.spawn(move || {
                  let mut buf = [0u8; 256 * 1024];
                  let mut got = 0usize;
                  while got < expected {
                     match r.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => got += n,
                     }
                  }
               });
               let mut send = Vec::with_capacity(batch * 40);
               let mut sent = 0usize;
               while sent < ops {
                  let n = batch.min(ops - sent);
                  if is_set {
                     build_set_batch(id * ops + sent, n, &mut send);
                  } else {
                     build_get_batch(id * ops + sent, n, &mut send);
                  }
                  if w.write_all(&send).is_err() {
                     break;
                  }
                  sent += n;
               }
            });
         });
      }
   });
   start.elapsed()
}

fn main() {
   let smoke = std::env::args().any(|a| a == "--smoke" || a == "-s");

   // Scale: (pg_clients, pg_ops, resp_clients, resp_ops, batch)
   let (resp_c, resp_ops, batch) = if smoke {
      (4usize, 20_000usize, 500usize)
   } else {
      (8usize, 500_000usize, 2_500usize)
   };

   let workers: usize = std::env::var("REDIS2MONGO_WORKERS")
      .ok()
      .and_then(|v| v.parse().ok())
      .filter(|&w: &usize| w > 0)
      .unwrap_or_else(num_cpus::get);

   println!("══════════════════════════════════════════════════════════════════════════");
   println!("                      Redis2Mongo RESP Benchmark   (bench-all-v)             ");
   println!("══════════════════════════════════════════════════════════════════════════");
   println!("  RESP workers: {workers} | RESP clients: {resp_c}×{resp_ops} ops");
   if smoke {
      println!("  (smoke mode)");
   }
   println!("══════════════════════════════════════════════════════════════════════════\n");

   let mut rows: Vec<Row> = Vec::new();

   // ── Redis2Mongo RESP server ────────────────────────────────────────────────────
   let probe = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
   let resp_port = probe.local_addr().unwrap().port();
   drop(probe);

   let resp_store = Arc::new(Store::with_config(
      32,
      (resp_c * resp_ops * 2).max(2_000_000),
   ));
   let pubsub = Arc::new(redis2mongo::pubsub::PubSub::new());
   for idx in 0..workers {
      let s = Arc::clone(&resp_store);
      let p = Arc::clone(&pubsub);
      std::thread::Builder::new()
         .name(format!("bench-resp-{idx}"))
         .spawn(move || redis2mongo::worker::run_worker(&s, &p, resp_port, "127.0.0.1", None, idx))
         .unwrap();
   }
   std::thread::sleep(Duration::from_millis(100));

   // RESP warmup ping
   {
      let mut w = resp_connect(resp_port);
      w.write_all(b"*1\r\n$4\r\nPING\r\n").unwrap();
      let mut pong = [0u8; 7];
      w.read_exact(&mut pong).unwrap();
   }

   // ── Section 1: Redis2Mongo RESP ────────────────────────────────────────────────
   let total_resp = (resp_c * resp_ops) as u64;
   println!(
      "── Redis2Mongo RESP  ({resp_c} clients × {resp_ops} ops, batch {batch}) ─────────────────────────────"
   );

   let el = bench_resp(resp_port, resp_c, resp_ops, batch, true, 5);
   println!(
      "  SET pipelined    {:>7.0}ms  {}",
      el.as_millis(),
      fmt_rate(total_resp as f64 / el.as_secs_f64())
   );
   rows.push(Row {
      section: "Redis2Mongo",
      label: "SET pipelined",
      ops: total_resp,
      elapsed: el,
   });

   // GET: keys were populated by the SET run above (same key range)
   let el = bench_resp(resp_port, resp_c, resp_ops, batch, false, 11);
   println!(
      "  GET pipelined    {:>7.0}ms  {}\n",
      el.as_millis(),
      fmt_rate(total_resp as f64 / el.as_secs_f64())
   );
   rows.push(Row {
      section: "Redis2Mongo",
      label: "GET pipelined",
      ops: total_resp,
      elapsed: el,
   });

   print_summary(&rows);
}
