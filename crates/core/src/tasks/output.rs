//! What a command prints, kept in a file: it takes no memory, and can be read again from any position while it grows.

use std::fs::File;
use std::io::{self, Read};
use std::os::windows::fs::FileExt;
use std::sync::{Mutex, MutexGuard, PoisonError};

use tokio::sync::watch;

use super::terminal::clean;

/// So much of the beginning is always kept, and so much of what came last. What is between them goes once there is
/// more.
const BEGINNING: u64 = 1024 * 1024;
const RECENT: u64 = 63 * 1024 * 1024;
/// The most that a model gets at once, half of it from the beginning and half from the end.
const MOST_TOLD: usize = 32 * 1024;
/// How much is looked at for each half: with colours and progress bars there is less in it than it seems.
const LOOKED_AT: usize = 256 * 1024;

pub struct Output {
  /// Without a name for anybody else, and gone when it is closed, also after a crash.
  file: Mutex<File>,
  /// Changed only while the file is held.
  progress: watch::Sender<Progress>,
  beginning: u64,
  recent: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
  /// In bytes, all there ever was.
  pub printed: u64,
  /// Nothing will come any more.
  pub closed: bool,
  /// The file could not be written, so what came after this is lost.
  broken: bool,
}

impl Output {
  pub fn new() -> io::Result<Self> {
    Self::with_room(BEGINNING, RECENT)
  }

  fn with_room(beginning: u64, recent: u64) -> io::Result<Self> {
    Ok(Self {
      file: Mutex::new(tempfile::tempfile()?),
      progress: watch::Sender::new(Progress::default()),
      beginning,
      recent,
    })
  }

  /// Takes everything out of the pipe. It blocks until nobody can write into it any more.
  pub fn collect(&self, mut pipe: impl Read) {
    let mut buffer = vec![0; 64 * 1024];
    loop {
      match pipe.read(&mut buffer) {
        Ok(0) => break,
        Ok(read) => self.add(&buffer[..read]),
        Err(error) if error.kind() == io::ErrorKind::Interrupted => {}
        Err(error) => {
          tracing::warn!(%error, "the output of a command cannot be read any more");
          break;
        }
      }
    }
    self.close();
  }

  /// Nobody waits for more.
  pub fn close(&self) {
    self.progress.send_modify(|progress| progress.closed = true);
  }

  fn add(&self, mut bytes: &[u8]) {
    let file = self.file();
    let mut progress = self.progress();
    while !bytes.is_empty() && !progress.broken {
      let (place, room) = self.place(progress.printed);
      let part = &bytes[..room.min(bytes.len() as u64) as usize];
      match file.seek_write(part, place) {
        Ok(written @ 1..) => {
          progress.printed += written as u64;
          bytes = &bytes[written..];
        }
        failed => {
          tracing::error!(?failed, "the output of a command cannot be kept");
          progress.broken = true;
        }
      }
    }
    self.progress.send_replace(progress);
  }

  /// Up to `most` bytes from there on, and where they really begin: later, if that part is no longer kept.
  pub fn read(&self, from: u64, most: usize) -> io::Result<(u64, Vec<u8>)> {
    let file = self.file();
    let printed = self.progress().printed;
    let gone = self.beginning..printed.saturating_sub(self.recent);
    let from = if gone.contains(&from) {
      gone.end
    } else {
      from.min(printed)
    };
    let end = if from < gone.start && !gone.is_empty() {
      gone.start
    } else {
      printed
    };
    let end = end.min(from + most as u64);
    let mut bytes = vec![0; (end - from) as usize];
    let mut done = 0;
    while done < bytes.len() {
      let (place, room) = self.place(from + done as u64);
      let part = room.min((bytes.len() - done) as u64) as usize;
      match file.seek_read(&mut bytes[done..done + part], place)? {
        0 => return Err(io::ErrorKind::UnexpectedEof.into()),
        read => done += read,
      }
    }
    Ok((from, bytes))
  }

  /// Where in the file this byte is, and how many follow it there without a break.
  fn place(&self, at: u64) -> (u64, u64) {
    match at.checked_sub(self.beginning) {
      None => (at, self.beginning - at),
      Some(after) => {
        let round = after % self.recent;
        (self.beginning + round, self.recent - round)
      }
    }
  }

  fn file(&self) -> MutexGuard<'_, File> {
    self.file.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub fn progress(&self) -> Progress {
    *self.progress.borrow()
  }

  /// How much of the disk it takes.
  pub fn size(&self) -> u64 {
    self.progress().printed.min(self.beginning + self.recent)
  }

  /// Waits until there is something after this position, or never will be.
  pub async fn more(&self, from: u64) {
    let mut progress = self.progress.subscribe();
    // Its sender is in here, so this cannot fail.
    let _ = progress.wait_for(|now| now.printed > from || now.closed).await;
  }

  pub async fn closed(&self) {
    let _ = self.progress.subscribe().wait_for(|now| now.closed).await;
  }

  /// What a model reads of it from there on, and up to where that goes.
  pub fn told(&self, from: u64) -> io::Result<(String, u64)> {
    let Progress {
      printed,
      closed,
      broken,
    } = self.progress();
    let length = printed.saturating_sub(from);
    let (begin, mut first) = self.read(from, length.min(2 * LOOKED_AT as u64) as usize)?;
    let mut next = printed;
    let mut told;
    if begin == from && first.len() as u64 == length {
      if !closed {
        first.truncate(whole(&first));
        next = from + first.len() as u64;
      }
      told = clean(&String::from_utf8_lossy(&first));
      if told.len() > MOST_TOLD {
        let (head, tail) = (head(&told), tail(&told));
        told = shortened(head, (told.len() - head.len() - tail.len()) as u64, tail);
      }
    } else {
      first.truncate(LOOKED_AT);
      let (_, last) = self.read(printed - LOOKED_AT as u64, LOOKED_AT)?;
      let (first, last) = (
        clean(&String::from_utf8_lossy(&first)),
        clean(&String::from_utf8_lossy(&last)),
      );
      let (head, tail) = (head(&first), tail(&last));
      told = shortened(head, length - (head.len() + tail.len()) as u64, tail);
    }
    if broken {
      told.push_str("\n[What it printed after this is lost: the disk took no more of it.]");
    }
    Ok((told, next))
  }
}

/// How many of the bytes are whole characters: the last one may still be on its way.
pub fn whole(bytes: &[u8]) -> usize {
  let last = bytes
    .iter()
    .rev()
    .take(3)
    .position(|byte| byte & 0b1100_0000 != 0b1000_0000);
  let Some(behind) = last else { return bytes.len() };
  let length = match bytes[bytes.len() - 1 - behind] {
    0b1100_0000..=0b1101_1111 => 2,
    0b1110_0000..=0b1110_1111 => 3,
    0b1111_0000..=0b1111_0111 => 4,
    _ => 1,
  };
  if length > behind + 1 {
    bytes.len() - 1 - behind
  } else {
    bytes.len()
  }
}

/// The beginning of a text that is too long: whole lines if they are not too long themselves.
fn head(text: &str) -> &str {
  let most = &text[..text.floor_char_boundary(MOST_TOLD / 2)];
  match most.rfind('\n') {
    Some(end) if end > most.len() / 2 && most.len() < text.len() => &most[..=end],
    _ => most,
  }
}

fn tail(text: &str) -> &str {
  let most = &text[text.ceil_char_boundary(text.len().saturating_sub(MOST_TOLD / 2))..];
  match most.find('\n') {
    Some(end) if end < most.len() / 2 && most.len() < text.len() => &most[end + 1..],
    _ => most,
  }
}

fn shortened(head: &str, missing: u64, tail: &str) -> String {
  let missing = match missing {
    ..1_048_576 => format!("{} KB", missing.div_ceil(1024)),
    _ => format!("{:.1} MB", missing as f64 / 1_048_576.0),
  };
  format!(
    "{}\n\n[{missing} are left out here. If you need them, let the command print less, or write into a file and search \
     that.]\n\n{tail}",
    head.trim_end_matches('\n')
  )
}

#[cfg(test)]
mod tests {
  use super::*;

  #[test]
  fn commands_output_is_kept_at_both_ends() {
    let output = Output::with_room(10, 20).unwrap();
    let letters: Vec<u8> = (b'a'..=b'z').cycle().take(97).collect();
    for part in letters[..25].chunks(7) {
      output.add(part);
    }
    assert_eq!(output.read(0, 100).unwrap(), (0, letters[..25].to_vec()));
    assert_eq!(output.read(8, 4).unwrap(), (8, letters[8..12].to_vec()));
    for part in letters[25..].chunks(24) {
      output.add(part);
    }
    // 97 bytes: 10 to 77 are gone.
    assert_eq!(output.size(), 30);
    assert_eq!(output.read(3, 100).unwrap(), (3, letters[3..10].to_vec()));
    assert_eq!(output.read(10, 100).unwrap(), (77, letters[77..].to_vec()));
    assert_eq!(output.read(80, 5).unwrap(), (80, letters[80..85].to_vec()));
    assert_eq!(output.read(97, 5).unwrap(), (97, Vec::new()));
    assert_eq!(output.read(200, 5).unwrap(), (97, Vec::new()));
  }

  #[test]
  fn commands_output_is_told_from_both_ends() {
    let output = Output::new().unwrap();
    let line = |number: u32| format!("line {number}\n");
    let add = |from: u32, to: u32| output.add((from..to).map(line).collect::<String>().as_bytes());
    let check = |told: &str, first: u32, last: u32| {
      assert!(told.starts_with(&line(first)), "{}", &told[..100]);
      assert!(told.ends_with(&line(last)), "{}", &told[told.len() - 100..]);
      assert!(told.len() < MOST_TOLD + 200, "{} bytes", told.len());
      let (_, note) = told.split_once('[').unwrap();
      assert!(note.split_once(".]\n\nline ").is_some());
    };
    add(0, 1000);
    let (told, first) = output.told(0).unwrap();
    assert_eq!(told, (0..1000).map(line).collect::<String>());
    add(1000, 10_000);
    let (told, second) = output.told(first).unwrap();
    check(&told, 1000, 9999);
    assert!(told.contains("\n\n[56 KB are left out here."));
    // Longer than what is looked at.
    add(10_000, 300_000);
    let (told, third) = output.told(second).unwrap();
    check(&told, 10_000, 299_999);
    assert!(told.contains("\n\n[3.2 MB are left out here."));
    assert_eq!(output.told(third).unwrap(), (String::new(), third));
  }

  #[test]
  fn commands_output_waits_for_the_rest_of_a_character() {
    for (bytes, complete) in [
      (&b""[..], 0),
      (b"ab", 2),
      ("ü".as_bytes(), 2),
      (b"a\xc3", 1),
      (b"a\xe2\x82", 1),
      ("a€".as_bytes(), 4),
      (b"a\xf0\x9f\x98", 1),
      ("a😀".as_bytes(), 5),
      (b"\x82\x82\x82\x82", 4),
      (b"caf\xe9 au lait", 12),
    ] {
      assert_eq!(whole(bytes), complete, "{bytes:?}");
    }
    let output = Output::new().unwrap();
    output.add(b"a\xe2\x82");
    assert_eq!(output.told(0).unwrap(), ("a".into(), 1));
    output.add(b"\xac");
    assert_eq!(output.told(1).unwrap(), ("€".into(), 4));
  }
}
