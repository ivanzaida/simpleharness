//! Offers a server one way of agreeing on keys at a time, and says which of them it takes.

use std::error::Error;
use std::net::TcpStream;
use std::sync::Arc;

use rustls::crypto::aws_lc_rs::{default_provider, kx_group};
use rustls::crypto::{CryptoProvider, SupportedKxGroup};
use rustls::{ClientConfig, ClientConnection, RootCertStore};

fn main() {
  let host = std::env::args().nth(1).expect("the name of a server");
  let all = vec![kx_group::X25519MLKEM768, kx_group::X25519, kx_group::SECP256R1];
  for one in &all {
    println!("only {:?}: {}", one.name(), said(connect(&host, vec![*one])));
  }
  println!("free to choose: {}", said(connect(&host, all)));
}

fn said(result: Result<String, Box<dyn Error>>) -> String {
  result.unwrap_or_else(|error| format!("refused, {error}"))
}

fn connect(host: &str, kx_groups: Vec<&'static dyn SupportedKxGroup>) -> Result<String, Box<dyn Error>> {
  let provider = CryptoProvider {
    kx_groups,
    ..default_provider()
  };
  let roots = RootCertStore {
    roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
  };
  let config = ClientConfig::builder_with_provider(Arc::new(provider))
    .with_safe_default_protocol_versions()?
    .with_root_certificates(roots)
    .with_no_client_auth();
  let mut connection = ClientConnection::new(Arc::new(config), host.to_owned().try_into()?)?;
  let mut socket = TcpStream::connect((host, 443))?;
  while connection.is_handshaking() {
    connection.complete_io(&mut socket)?;
  }
  let group = connection.negotiated_key_exchange_group().map(|group| group.name());
  Ok(format!("{:?}, {group:?}", connection.protocol_version()))
}
