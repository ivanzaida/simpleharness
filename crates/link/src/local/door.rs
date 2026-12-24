//! Between the programs of windows. Whoever is started with the address of a chat hands it to a window that is open, and only
//! the number of the chat goes through here.

use std::io;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::time::Duration;

use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{NamedPipeClient, NamedPipeServer};
use tokio::time::{Instant, sleep, timeout, timeout_at};
use windows_sys::Win32::System::Pipes::GetNamedPipeServerProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;

use super::pipe::{Pipe, Reached, address, reach};
use super::{PAUSE, aside};
use crate::chat::ChatId;

/// A window that is only just being made takes it a moment later.
const PATIENCE: Duration = Duration::from_secs(5);
const TAKEN: u8 = 1;
/// No chat has this number.
const NO_CHAT: ChatId = 0;

pub struct Door(Pipe);

impl Door {
  /// For a window that a person has opened, beside those that are open already. Any of them can hear of a chat, and once one
  /// has gone the others still do.
  pub async fn beside_others(folder: &Path) -> io::Result<Self> {
    Pipe::beside_others(of_windows(folder).await?).map(Self)
  }

  /// `None` if a window that is open has taken it. Of two programs that are started at once, one gets the door.
  pub async fn or_hand_over(folder: &Path, chat: Option<ChatId>) -> io::Result<Option<Self>> {
    let address = of_windows(folder).await?;
    let deadline = Instant::now() + PATIENCE;
    while Instant::now() < deadline {
      match reach(&address).map_err(io::Error::other)? {
        Reached::Runner(window) => {
          if hands_over(window, chat, deadline).await {
            return Ok(None);
          }
        }
        Reached::Busy => {}
        Reached::Nobody => {
          if let Some(first) = Pipe::first(&address)? {
            return Ok(Some(Self(first)));
          }
        }
      }
      sleep(PAUSE).await;
    }
    // A window that hangs has it, and the person has pressed to see something.
    Pipe::beside_others(address).map(|door| Some(Self(door)))
  }

  /// `None` if the window is only to come to the front.
  pub async fn next(&mut self) -> Option<ChatId> {
    loop {
      let program = self.0.next().await;
      if let Ok(Ok(chat)) = timeout(PATIENCE, hears(program)).await {
        return (chat != NO_CHAT).then_some(chat);
      }
    }
  }
}

async fn of_windows(folder: &Path) -> io::Result<String> {
  let folder = folder.to_owned();
  let runner = aside(move || address(&folder)).await?;
  Ok(format!("{runner}-window"))
}

async fn hears(mut program: NamedPipeServer) -> io::Result<ChatId> {
  let mut chat = [0; size_of::<ChatId>()];
  program.read_exact(&mut chat).await?;
  program.write_all(&[TAKEN]).await?;
  // If we closed it first, the program could not read the answer any more.
  tokio::spawn(async move {
    let _ = timeout(PATIENCE, program.read_u8()).await;
  });
  Ok(ChatId::from_le_bytes(chat))
}

async fn hands_over(mut window: NamedPipeClient, chat: Option<ChatId>, deadline: Instant) -> bool {
  lets_come_to_the_front(&window);
  let taken = async {
    window.write_all(&chat.unwrap_or(NO_CHAT).to_le_bytes()).await?;
    window.read_u8().await
  };
  matches!(timeout_at(deadline, taken).await, Ok(Ok(TAKEN)))
}

/// Windows lets only a program come to the front that the person has just used. That is the one they have started by their
/// press, and it can pass this on.
fn lets_come_to_the_front(window: &NamedPipeClient) {
  let mut process = 0;
  // SAFETY: the pipe is open, and Windows writes one number.
  unsafe {
    if GetNamedPipeServerProcessId(window.as_raw_handle(), &mut process) != 0 {
      AllowSetForegroundWindow(process);
    }
  }
}

#[cfg(test)]
mod tests {
  use tokio::io::AsyncWriteExt;

  use super::*;

  const SOON: Duration = Duration::from_secs(60);

  async fn soon<T>(what: impl Future<Output = T>) -> T {
    timeout(SOON, what).await.expect("in time")
  }

  async fn hands(folder: &Path, chat: Option<ChatId>) -> Option<Door> {
    soon(Door::or_hand_over(folder, chat)).await.unwrap()
  }

  #[tokio::test]
  async fn door_hands_a_chat_to_the_window_that_is_open() {
    let folder = tempfile::tempdir().unwrap();
    let mut window = hands(folder.path(), Some(1)).await.expect("nobody else is there");
    for chat in [Some(12), None, Some(u64::MAX)] {
      let (handed, heard) = tokio::join!(hands(folder.path(), chat), soon(window.next()));
      assert!(handed.is_none());
      assert_eq!(heard, chat);
    }
    let elsewhere = tempfile::tempdir().unwrap();
    assert!(hands(elsewhere.path(), Some(1)).await.is_some());
    drop(window);
    assert!(hands(folder.path(), Some(1)).await.is_some());
  }

  #[tokio::test]
  async fn door_goes_to_one_of_those_that_are_started_at_once() {
    let folder = tempfile::tempdir().unwrap();
    let path = folder.path().to_owned();
    let starts = (1..=8).map(|chat| {
      let path = path.clone();
      tokio::spawn(async move {
        let door = Door::or_hand_over(&path, Some(chat)).await.unwrap();
        let Some(mut door) = door else { return Vec::new() };
        let mut heard = vec![chat];
        while heard.len() < 8 {
          heard.extend(soon(door.next()).await);
        }
        heard
      })
    });
    let mut windows = Vec::new();
    for start in starts.collect::<Vec<_>>() {
      let heard = soon(start).await.unwrap();
      if !heard.is_empty() {
        windows.push(heard);
      }
    }
    let [heard] = &mut *windows else { panic!("{windows:?}") };
    heard.sort_unstable();
    assert_eq!(*heard, (1..=8).collect::<Vec<_>>());
  }

  #[tokio::test]
  async fn door_is_kept_open_by_the_windows_that_stay() {
    let folder = tempfile::tempdir().unwrap();
    let first = Door::beside_others(folder.path()).await.unwrap();
    let mut second = Door::beside_others(folder.path()).await.unwrap();
    drop(first);
    let (handed, heard) = tokio::join!(hands(folder.path(), Some(3)), soon(second.next()));
    assert!(handed.is_none());
    assert_eq!(heard, Some(3));
  }

  #[tokio::test]
  async fn door_passes_over_who_goes_without_a_whole_number() {
    let folder = tempfile::tempdir().unwrap();
    let mut window = Door::beside_others(folder.path()).await.unwrap();
    let address = of_windows(folder.path()).await.unwrap();
    let Ok(Reached::Runner(mut other)) = reach(&address) else {
      panic!("nobody is there")
    };
    other.write_all(&[7]).await.unwrap();
    drop(other);
    let (handed, heard) = tokio::join!(hands(folder.path(), Some(4)), soon(window.next()));
    assert!(handed.is_none());
    assert_eq!(heard, Some(4));
  }
}
