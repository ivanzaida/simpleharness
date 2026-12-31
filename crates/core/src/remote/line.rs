use std::sync::Arc;
use std::time::Duration;

use futures_util::{SinkExt, StreamExt};
use rustls::crypto::CryptoProvider;
use rustls::crypto::aws_lc_rs::{default_provider, kx_group};
use rustls::{ClientConfig, RootCertStore};
use simpleharness_sealed::Refused;
use simpleharness_sealed::keys::{Keys, Public};
use simpleharness_sealed::session::Opening;
use simpleharness_sealed::wire::{KNOWN, LONGEST, NO, NOT_IN, message};
use tokio::net::TcpStream;
use tokio::time::timeout;
use tokio_tungstenite::tungstenite::protocol::WebSocketConfig;
use tokio_tungstenite::tungstenite::{self, Message};
use tokio_tungstenite::{Connector, MaybeTlsStream, WebSocketStream, connect_async_tls_with_config};

const PATIENCE: Duration = Duration::from_secs(15);
/// The relay pings every 25 seconds.
const SILENT: Duration = Duration::from_secs(60);

pub struct Line(WebSocketStream<MaybeTlsStream<TcpStream>>);

#[derive(Debug, thiserror::Error)]
pub enum LineError {
  #[error("this computer is not in the list of the relay")]
  NotIn,
  #[error("another device has removed this computer")]
  Removed,
  #[error("the relay has refused it")]
  No,
  #[error("the relay does not answer")]
  Silent,
  #[error("the relay has closed the connection")]
  Closed,
  #[error("the relay says something unknown")]
  Unknown,
  #[error("the keys of the relay are others")]
  Keys(#[from] Refused),
  #[error("the relay is not reached")]
  NotReached(#[from] tungstenite::Error),
  #[error("no TLS")]
  Tls(#[from] rustls::Error),
}

impl Line {
  pub async fn new(relay: &str) -> Result<Self, LineError> {
    // For the tests, where nothing leaves the computer. What is said is encrypted between the devices there as well.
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
    let (line, _) = timeout(PATIENCE, connects).await.map_err(|_| LineError::Silent)??;
    Ok(Self(line))
  }

  pub async fn known(relay: &str, keys: &Keys, relay_key: &Public) -> Result<Self, LineError> {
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
      _ => Err(LineError::Unknown),
    }
  }

  async fn known_says(&mut self) -> Result<Vec<u8>, LineError> {
    let heard = timeout(PATIENCE, self.hear()).await.map_err(|_| LineError::Silent)??;
    match heard.split_first() {
      Some((&KNOWN, rest)) => Ok(rest.to_vec()),
      _ => Err(LineError::Unknown),
    }
  }

  pub async fn say(&mut self, kind: u8, parts: &[&[u8]]) -> Result<(), LineError> {
    let message = Message::Binary(message(kind, parts).into());
    let said = timeout(PATIENCE, self.0.send(message)).await;
    Ok(said.map_err(|_| LineError::Silent)??)
  }

  /// Can be dropped and called again. A [`NO`] is an error.
  pub async fn hear(&mut self) -> Result<Vec<u8>, LineError> {
    loop {
      let heard = timeout(SILENT, self.0.next()).await.map_err(|_| LineError::Silent)?;
      match heard {
        Some(Ok(Message::Binary(bytes))) => match bytes.split_first() {
          Some((&NO, why)) if why == NOT_IN.as_bytes() => return Err(LineError::NotIn),
          Some((&NO, _)) => return Err(LineError::No),
          _ => return Ok(bytes.into()),
        },
        Some(Ok(Message::Close(_))) | None => return Err(LineError::Closed),
        Some(Ok(_)) => {}
        Some(Err(error)) => return Err(error.into()),
      }
    }
  }

  pub async fn close(mut self) {
    let _ = timeout(PATIENCE, self.0.close(None)).await;
  }
}
