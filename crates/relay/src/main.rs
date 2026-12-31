use std::path::PathBuf;
use std::time::Duration;
use std::{env, io};

use simpleharness_relay::Relay;
use simpleharness_relay::list::{List, own_keys};
use tokio::net::TcpListener;
use tokio::time::sleep;

#[tokio::main]
async fn main() -> io::Result<()> {
  let folder = PathBuf::from(env::var_os("RELAY_DATA").unwrap_or_else(|| "data".into()));
  let name = env::var("RELAY_NAME").unwrap_or_else(|_| "localhost:8080".into());
  let port = env::var("RELAY_LISTENS").unwrap_or_else(|_| "127.0.0.1:8080".into());
  std::fs::create_dir_all(&folder)?;
  let relay = Relay::new(name, List::load(&folder)?, own_keys(&folder)?);
  let codes = relay.clone();
  tokio::spawn(async move {
    loop {
      if let Some(line) = codes.new_first_code() {
        println!("no device is connected yet. For the first one, within 10 minutes: {line}");
      }
      sleep(Duration::from_secs(1)).await;
    }
  });
  println!("the relay listens at {port}");
  axum::serve(TcpListener::bind(port).await?, relay.router())
    .with_graceful_shutdown(ends())
    .await
}

async fn ends() {
  #[cfg(unix)]
  {
    use tokio::signal::unix::{SignalKind, signal};
    if let Ok(mut ends) = signal(SignalKind::terminate()) {
      tokio::select! {
        _ = ends.recv() => std::process::exit(0),
        _ = tokio::signal::ctrl_c() => std::process::exit(0),
      }
    }
  }
  let _ = tokio::signal::ctrl_c().await;
  std::process::exit(0);
}
