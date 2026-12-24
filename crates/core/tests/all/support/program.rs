use std::time::Duration;

use serde_json::Value;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpListener;
use tokio::net::tcp::{OwnedReadHalf, OwnedWriteHalf};
use tokio::time::timeout;

const SOON: Duration = Duration::from_secs(60);

/// Programs that write what the test says.
pub struct Programs(TcpListener);

impl Programs {
  pub async fn new() -> Self {
    Self(TcpListener::bind(("127.0.0.1", 0)).await.unwrap())
  }

  /// For a `.cmd` file. It ends with its input, as Claude Code does, or when its [`Program`] is dropped.
  pub fn line(&self) -> String {
    self.script(
      "$in = [Console]::OpenStandardInput().CopyToAsync($test); \
       $out = $test.CopyToAsync([Console]::OpenStandardOutput()); \
       [void][Threading.Tasks.Task]::WaitAny([Threading.Tasks.Task[]]@($in, $out))",
    )
  }

  /// For one whose input was read before.
  pub fn line_without_input(&self) -> String {
    self.script("$test.CopyTo([Console]::OpenStandardOutput())")
  }

  fn script(&self, does: &str) -> String {
    let port = self.0.local_addr().unwrap().port();
    format!(
      "powershell -NoProfile -NonInteractive -InputFormat None -Command \
       \"$test = [Net.Sockets.TcpClient]::new('127.0.0.1', {port}).GetStream(); {does}\"\r\n"
    )
  }

  pub async fn next(&self) -> Program {
    let program = timeout(SOON, self.0.accept()).await;
    let (hears, says) = program.expect("a program in time").unwrap().0.into_split();
    Program {
      hears: BufReader::new(hears),
      says,
    }
  }
}

pub struct Program {
  hears: BufReader<OwnedReadHalf>,
  says: OwnedWriteHalf,
}

impl Program {
  pub async fn says(&mut self, line: Value) {
    self.says.write_all(format!("{line}\n").as_bytes()).await.unwrap();
  }

  /// `None` once it is over, whether by itself or not.
  pub async fn hears(&mut self) -> Option<Value> {
    let mut line = String::new();
    let read = timeout(SOON, self.hears.read_line(&mut line)).await;
    match read.expect("a line in time") {
      Ok(1..) => Some(serde_json::from_str(&line).unwrap()),
      Ok(0) | Err(_) => None,
    }
  }
}
