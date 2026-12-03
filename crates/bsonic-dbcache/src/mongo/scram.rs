use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use hmac::{Hmac, KeyInit, Mac};
use pbkdf2::pbkdf2_hmac;
use sha2::{Digest, Sha256};

type HmacSha256 = Hmac<Sha256>;

pub struct ScramServer {
   password: String,
   client_first_bare: String,
   server_first: String,
   nonce: String,
}

impl ScramServer {
   pub fn start(password: &str, client_first: &str) -> Result<(Self, String), &'static str> {
      let bare = client_first
         .strip_prefix("n,,")
         .ok_or("channel binding is not supported")?;
      let user_part = bare.split(',').next().ok_or("client first")?;
      if !user_part.starts_with("n=") {
         return Err("client first");
      }
      let nonce = bare
         .split(',')
         .find_map(|p| p.strip_prefix("r="))
         .ok_or("client nonce")?;
      let mut server_nonce = nonce.to_string();
      server_nonce.push_str(&random_nonce());
      let salt = random_nonce();
      let server_first = format!("r={server_nonce},s={salt},i=4096");
      Ok((
         Self {
            password: password.to_string(),
            client_first_bare: bare.to_string(),
            server_first: server_first.clone(),
            nonce: server_nonce,
         },
         server_first,
      ))
   }

   pub fn finish(&self, client_final: &str) -> Result<String, &'static str> {
      let mut proof = None;
      let mut without = String::new();
      for (i, part) in client_final.split(',').enumerate() {
         if let Some(p) = part.strip_prefix("p=") {
            proof = Some(p.to_string());
         } else {
            if i > 0 {
               without.push(',');
            }
            without.push_str(part);
         }
      }
      let proof = proof.ok_or("client proof")?;
      let got = STANDARD.decode(proof).map_err(|_| "client proof")?;
      let r = without
         .split(',')
         .find_map(|p| p.strip_prefix("r="))
         .ok_or("nonce")?;
      if r != self.nonce {
         return Err("nonce");
      }
      let server_first_parts: Vec<&str> = self.server_first.split(',').collect();
      let salt_b64 = server_first_parts
         .iter()
         .find_map(|p| p.strip_prefix("s="))
         .ok_or("salt")?;
      let iters: u32 = server_first_parts
         .iter()
         .find_map(|p| p.strip_prefix("i="))
         .ok_or("iters")?
         .parse()
         .map_err(|_| "iters")?;
      let salt = STANDARD.decode(salt_b64).map_err(|_| "salt")?;
      let auth_message = format!(
         "{},{},{}",
         self.client_first_bare, self.server_first, without
      );
      let (client_key, server_key) = keys(self.password.as_bytes(), &salt, iters);
      let stored = Sha256::digest(&client_key);
      let client_sig = hmac(stored.as_slice(), auth_message.as_bytes());
      let mut expected = client_key;
      for (b, s) in expected.iter_mut().zip(client_sig) {
         *b ^= s;
      }
      if expected.as_slice() != got.as_slice() {
         return Err("authentication failed");
      }
      let server_sig = hmac(&server_key, auth_message.as_bytes());
      Ok(format!("v={}", STANDARD.encode(server_sig)))
   }
}

fn keys(password: &[u8], salt: &[u8], iters: u32) -> ([u8; 32], [u8; 32]) {
   let mut salted = [0u8; 32];
   pbkdf2_hmac::<Sha256>(password, salt, iters, &mut salted);
   (hmac(&salted, b"Client Key"), hmac(&salted, b"Server Key"))
}

fn hmac(key: &[u8], data: &[u8]) -> [u8; 32] {
   let mut mac = HmacSha256::new_from_slice(key).expect("hmac key");
   mac.update(data);
   mac.finalize().into_bytes().into()
}

fn random_nonce() -> String {
   let mut buf = [0u8; 18];
   getrandom::fill(&mut buf).expect("getrandom");
   STANDARD.encode(buf)
}

#[cfg(test)]
mod tests {
   use super::*;

   #[test]
   fn rfc7677_proof() {
      let password = b"pencil";
      let salt = STANDARD.decode("W22ZaJ0SNY7soEsUEjb6gQ==").unwrap();
      let (client_key, _) = keys(password, &salt, 4096);
      let bare = "n=user,r=rOprNGfwEbeRWgbNEkqO";
      let server =
         "r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0,s=W22ZaJ0SNY7soEsUEjb6gQ==,i=4096";
      let without = "c=biws,r=rOprNGfwEbeRWgbNEkqO%hvYDpWUa2RaTCAfuxFIlj)hNlF$k0";
      let auth = format!("{bare},{server},{without}");
      let stored = Sha256::digest(client_key);
      let sig = hmac(stored.as_slice(), auth.as_bytes());
      let mut proof = client_key;
      for (b, s) in proof.iter_mut().zip(sig) {
         *b ^= s;
      }
      assert_eq!(
         STANDARD.encode(proof),
         "dHzbZapWIk4jUhN+Ute9ytag9zjfMHgsqmmiz7AndVQ="
      );
   }
}
