use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rustls::crypto::CryptoProvider;
use rustls::crypto::aws_lc_rs::{default_provider, kx_group};
use rustls::{ClientConfig, RootCertStore};
use secret::keys::{Keys, Public};
use secret::session::Opening;
use secret::wire::{KNOWN, LONGEST, NO, message};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config};

use crate::Any;

const PATIENCE: Duration = Duration::from_secs(15);
/// The relay pings every 25 seconds.
const SILENT: Duration = Duration::from_secs(60);

pub struct Line(WebSocketStream<MaybeTlsStream<TcpStream>>);

impl Line {
  pub async fn new(relay: &str) -> Any<Self> {
    let is_here = relay.starts_with("127.0.0.1:");
    let address = format!("{}://{relay}/connect", if is_here { "ws" } else { "wss" });
    let provider = CryptoProvider {
      kx_groups: vec![kx_group::X25519MLKEM768],
      ..default_provider()
    };
    let roots = RootCertStore {
      roots: webpki_roots::TLS_SERVER_ROOTS.to_vec(),
    };
    let tls = ClientConfig::builder_with_provider(Arc::new(provider))
      .with_protocol_versions(&[&rustls::version::TLS13])?
      .with_root_certificates(roots)
      .with_no_client_auth();
    let limits = WebSocketConfig::default()
      .max_message_size(Some(LONGEST))
      .max_frame_size(Some(LONGEST));
    let connects = connect_async_tls_with_config(address, Some(limits), true, Some(Connector::Rustls(Arc::new(tls))));
    Ok(Self(timeout(PATIENCE, connects).await??.0))
  }

  pub async fn known(relay: &str, keys: &Keys, relay_key: &Public) -> Any<Self> {
    let mut line = Self::new(relay).await?;
    let mut opening = Opening::again(keys, relay_key, true)?;
    line.say(KNOWN, &[&keys.public().id(), &opening.says()?]).await?;
    opening.hears(&line.known_says().await?)?;
    let mut session = opening.done()?;
    for piece in session.seal(b"here")? {
      line.say(KNOWN, &[&piece]).await?;
    }
    match session.open(&line.known_says().await?)?.as_deref() {
      Some(b"welcome") => Ok(line),
      _ => Err("the relay does not say welcome".into()),
    }
  }

  async fn known_says(&mut self) -> Any<Vec<u8>> {
    let heard = timeout(PATIENCE, self.hear()).await??;
    match heard.split_first() {
      Some((&KNOWN, rest)) => Ok(rest.to_vec()),
      Some((&NO, why)) => Err(String::from_utf8_lossy(why).into()),
      _ => Err("the relay says something unknown".into()),
    }
  }

  pub async fn say(&mut self, kind: u8, parts: &[&[u8]]) -> Any<()> {
    let message = Message::Binary(message(kind, parts).into());
    Ok(timeout(PATIENCE, self.0.send(message)).await??)
  }

  /// Can be dropped and called again.
  pub async fn hear(&mut self) -> Any<Vec<u8>> {
    loop {
      match timeout(SILENT, self.0.next()).await.map_err(|_| "nothing came for a minute")? {
        Some(Ok(Message::Binary(bytes))) => return Ok(bytes.into()),
        Some(Ok(Message::Close(_))) | None => return Err("the relay has closed it".into()),
        Some(Ok(_)) => {}
        Some(Err(error)) => return Err(error.into()),
      }
    }
  }
}
