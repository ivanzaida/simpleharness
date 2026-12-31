use std::path::PathBuf;
use std::time::Duration;
use std::{env, io};

use simpleharness_relay::Relay;
use simpleharness_relay::list::{List, own_keys};
use tokio::net::TcpListener;
use tokio::time::sleep;

const START_OVER: &str = "start-over";

#[tokio::main]
async fn main() -> io::Result<()> {
  let folder = PathBuf::from(env::var_os("RELAY_DATA").unwrap_or_else(|| "data".into()));
  let name = env::var("RELAY_NAME").unwrap_or_else(|_| "localhost:8080".into());
  let port = env::var("RELAY_LISTENS").unwrap_or_else(|_| "127.0.0.1:8080".into());
  std::fs::create_dir_all(&folder)?;
  // The relay that runs has the list, so this only tells it.
  let wanted = folder.join(START_OVER);
  if env::args().nth(1).as_deref() == Some(START_OVER) {
    std::fs::write(wanted, "")?;
    println!("the relay removes all devices now, and writes a new code into its log");
    return Ok(());
  }
  let relay = Relay::new(name, List::load(&folder)?, own_keys(&folder)?);
  let codes = relay.clone();
  tokio::spawn(async move {
    loop {
      if std::fs::remove_file(&wanted).is_ok()
        && let Err(error) = codes.starts_over()
      {
        eprintln!("this can't be saved, and holds only until the relay ends: {error}");
      }
      if let Some(line) = codes.new_first_code() {
        println!("for the first device, within 10 minutes: {line}");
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
