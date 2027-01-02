use std::fs::File;
use std::io::{self, Read};
#[cfg(unix)]
use std::os::unix::fs::FileExt;
#[cfg(windows)]
use std::os::windows::fs::FileExt;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use simpleharness_link::task::Printed;
use tokio::sync::watch;

use super::terminal::clean;
use crate::hidden::Covered;
use crate::secrets::Covers;

/// What is printed between the beginning and what came last is overwritten once there is more.
const BEGINNING: u64 = 1024 * 1024;
const RECENT: u64 = 63 * 1024 * 1024;
const MOST_TOLD: usize = 32 * 1024;
/// A command in JavaScript does not pay for each word.
const MOST_FOR_A_SCRIPT: usize = 1024 * 1024;
/// Colours and progress bars take much of what is not told.
const LOOKED_AT_FOR_EACH: usize = 8;
const LESS: &str = "If you need them, let the command print less, or write into a file and search that.";
const PIECE: usize = 64 * 1024;
/// So much tells whether a secret is shortened in front, `...4711`.
const BEFORE: u64 = 3;

pub struct Output {
  /// Nothing gets into the file but through this, so whoever reads it reads no secret.
  covered: Mutex<Covered>,
  covers: Arc<Covers>,
  file: Mutex<File>,
  /// `printed` grows only while the file is locked.
  progress: watch::Sender<Progress>,
  beginning: u64,
  recent: u64,
}

#[derive(Clone, Copy, Debug, Default)]
pub struct Progress {
  pub printed: u64,
  pub closed: bool,
  broken: bool,
}

pub(super) struct Part {
  pub from: u64,
  pub bytes: Vec<u8>,
  pub progress: Progress,
  before_gap: bool,
}

impl Part {
  pub fn end(&self) -> u64 {
    self.from + self.bytes.len() as u64
  }

  pub fn is_last(&self) -> bool {
    self.progress.closed && self.end() == self.progress.printed
  }

  /// A character that is cut at its end is left to the next part, unless the rest of it will never be there.
  fn of_whole_characters(mut self) -> Self {
    if !self.is_last() && !self.before_gap {
      self.bytes.truncate(whole(&self.bytes));
    }
    self
  }

  fn text(&self) -> String {
    String::from_utf8_lossy(&self.bytes).into_owned()
  }
}

fn write_at(file: &File, bytes: &[u8], place: u64) -> io::Result<usize> {
  #[cfg(windows)]
  return file.seek_write(bytes, place);
  #[cfg(unix)]
  file.write_at(bytes, place)
}

fn read_at(file: &File, bytes: &mut [u8], place: u64) -> io::Result<usize> {
  #[cfg(windows)]
  return file.seek_read(bytes, place);
  #[cfg(unix)]
  file.read_at(bytes, place)
}

impl Output {
  pub fn new(covers: Arc<Covers>) -> io::Result<Self> {
    Self::with_room(BEGINNING, RECENT, covers)
  }

  fn with_room(beginning: u64, recent: u64, covers: Arc<Covers>) -> io::Result<Self> {
    Ok(Self {
      covered: Mutex::new(Covered::new(covers.whole().clone())),
      covers,
      file: Mutex::new(tempfile::tempfile()?),
      progress: watch::Sender::new(Progress::default()),
      beginning,
      recent,
    })
  }

  /// Blocks until nobody can write into the pipe any more.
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

  pub fn close(&self) {
    let mut covered = self.covered();
    self.write(&covered.end());
    self.progress.send_modify(|progress| progress.closed = true);
  }

  /// It blocks.
  pub(super) fn add(&self, bytes: &[u8]) {
    self.covers.renew_here();
    let mut covered = self.covered();
    self.write(&covered.add(bytes));
  }

  fn write(&self, mut bytes: &[u8]) {
    let file = self.file();
    let mut progress = self.progress();
    while !bytes.is_empty() && !progress.broken {
      let (place, room) = self.place(progress.printed);
      let part = &bytes[..room.min(bytes.len() as u64) as usize];
      match write_at(&file, part, place) {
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
    // Not the whole of it: it may have been closed meanwhile.
    self.progress.send_modify(|now| {
      now.printed = progress.printed;
      now.broken = progress.broken;
    });
  }

  /// The part begins later than `from` if that is no longer kept.
  pub(super) fn read(&self, from: u64, most: usize) -> io::Result<Part> {
    let file = self.file();
    let progress = self.progress();
    let printed = progress.printed;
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
    let before_gap = end < printed && end <= from + most as u64;
    let end = end.min(from + most as u64);
    let mut bytes = vec![0; (end - from) as usize];
    let mut done = 0;
    while done < bytes.len() {
      let (place, room) = self.place(from + done as u64);
      let part = room.min((bytes.len() - done) as u64) as usize;
      match read_at(&file, &mut bytes[done..done + part], place)? {
        0 => return Err(io::ErrorKind::UnexpectedEof.into()),
        read => done += read,
      }
    }
    Ok(Part {
      from,
      bytes,
      progress,
      before_gap,
    })
  }

  pub async fn next(self: &Arc<Self>, from: u64) -> io::Result<Printed> {
    self.next_piece(from, PIECE).await
  }

  async fn next_piece(self: &Arc<Self>, from: u64, mut most: usize) -> io::Result<Printed> {
    let mut after = from;
    loop {
      self.more(after).await;
      let output = self.clone();
      let read = tokio::task::spawn_blocking(move || output.shown(from, most));
      let printed = read.await.map_err(io::Error::other)??;
      if printed.over || printed.next > printed.from {
        return Ok(printed);
      }
      // There is only the beginning of a character or of a secret, and that can be longer than a piece.
      match printed.from + (most as u64) < printed.total {
        true => most *= 2,
        false => after = printed.total,
      }
    }
  }

  /// Ends before what could be the beginning of a secret, which is read again with what follows.
  fn shown(&self, from: u64, most: usize) -> io::Result<Printed> {
    // Only here, for whoever follows a quiet program can have waited for hours.
    self.covers.renew_here();
    let part = self.read(from, most)?;
    let before = self.read(part.from.saturating_sub(BEFORE), part.from.min(BEFORE) as usize)?;
    let before = if before.end() == part.from {
      before.bytes
    } else {
      Vec::new()
    };
    let mut covered = Covered::behind(self.covers.whole().clone(), before);
    let mut text = covered.add(&part.bytes);
    let mut next = part.end();
    if part.is_last() || part.before_gap {
      text.extend(covered.end());
    } else {
      let cut = text.len() - whole(&text);
      text.truncate(text.len() - cut);
      next -= (covered.waiting().len() + cut) as u64;
    }
    Ok(Printed {
      from: part.from,
      text: String::from_utf8_lossy(&text).into_owned(),
      next,
      total: part.progress.printed,
      over: part.is_last(),
    })
  }

  fn place(&self, at: u64) -> (u64, u64) {
    match at.checked_sub(self.beginning) {
      None => (at, self.beginning - at),
      Some(after) => {
        let round = after % self.recent;
        (self.beginning + round, self.recent - round)
      }
    }
  }

  fn covered(&self) -> MutexGuard<'_, Covered> {
    self.covered.lock().unwrap_or_else(PoisonError::into_inner)
  }

  /// What a program has written over and over can be a value only now.
  pub(super) fn clean(&self, text: &str) -> String {
    self.covers.whole().text(clean(text))
  }

  fn file(&self) -> MutexGuard<'_, File> {
    self.file.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn progress(&self) -> Progress {
    *self.progress.borrow()
  }

  pub fn printed(&self) -> u64 {
    self.progress().printed
  }

  pub fn size(&self) -> u64 {
    self.progress().printed.min(self.beginning + self.recent)
  }

  pub async fn more(&self, from: u64) {
    let mut progress = self.progress.subscribe();
    // Its sender is in here, so this cannot fail.
    let _ = progress.wait_for(|now| now.printed > from || now.closed).await;
  }

  pub async fn closed(&self) {
    let _ = self.progress.subscribe().wait_for(|now| now.closed).await;
  }

  pub fn told(&self, from: u64) -> io::Result<(String, u64)> {
    self.told_up_to(from, MOST_TOLD)
  }

  pub fn told_to_a_script(&self) -> io::Result<String> {
    self.told_up_to(0, MOST_FOR_A_SCRIPT).map(|(told, _)| told)
  }

  fn told_up_to(&self, from: u64, most: usize) -> io::Result<(String, u64)> {
    let looked_at = LOOKED_AT_FOR_EACH * most;
    let (head, tail) = (|text| head(text, most / 2), |text| tail(text, most / 2));
    let mut first = self.read(from, 2 * looked_at)?;
    let Progress { printed, broken, .. } = first.progress;
    let next;
    let mut told;
    if first.from == from && first.end() == printed {
      let all = first.of_whole_characters();
      next = all.end();
      told = self.clean(&all.text());
      if told.len() > most {
        told = cut_to(&told, most, LESS);
      }
    } else {
      first.bytes.truncate(looked_at);
      let last = self
        .read(printed.saturating_sub(looked_at as u64), looked_at)?
        .of_whole_characters();
      next = last.end();
      let (first, last) = (self.clean(&first.text()), self.clean(&last.text()));
      let (head, tail) = (head(&first), tail(&last));
      let shown = (head.len() + tail.len()) as u64;
      told = shortened(head, (printed - from).saturating_sub(shown), tail, LESS);
    }
    if broken {
      told.push_str("\n[What it printed after this is lost: the disk took no more of it.]");
    }
    Ok((told, next))
  }
}

fn whole(bytes: &[u8]) -> usize {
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

fn head(text: &str, most: usize) -> &str {
  let most = &text[..text.floor_char_boundary(most)];
  match most.rfind('\n') {
    Some(end) if end > most.len() / 2 && most.len() < text.len() => &most[..=end],
    _ => most,
  }
}

fn tail(text: &str, most: usize) -> &str {
  let most = &text[text.ceil_char_boundary(text.len().saturating_sub(most))..];
  match most.find('\n') {
    Some(end) if end < most.len() / 2 && most.len() < text.len() => &most[end + 1..],
    _ => most,
  }
}

/// As much as is told of the output of a command, with the beginning and the end.
pub(crate) fn cut(text: &str, advice: &str) -> String {
  match text.len() > MOST_TOLD {
    true => cut_to(text, MOST_TOLD, advice),
    false => text.into(),
  }
}

fn cut_to(text: &str, most: usize, advice: &str) -> String {
  let (head, tail) = (head(text, most / 2), tail(text, most / 2));
  shortened(head, (text.len() - head.len() - tail.len()) as u64, tail, advice)
}

fn shortened(head: &str, missing: u64, tail: &str, advice: &str) -> String {
  let missing = match missing {
    ..1_048_576 => format!("{} KB", missing.div_ceil(1024)),
    _ => format!("{:.1} MB", missing as f64 / 1_048_576.0),
  };
  format!(
    "{}\n\n[{missing} are left out here. {advice}]\n\n{tail}",
    head.trim_end_matches('\n')
  )
}

#[cfg(test)]
mod tests {
  use std::time::Duration;

  use super::*;
  use crate::secret::Secret;

  #[test]
  fn commands_output_is_kept_at_both_ends() {
    let output = Output::with_room(10, 20, Arc::default()).unwrap();
    let letters: Vec<u8> = (b'a'..=b'z').cycle().take(97).collect();
    for part in letters[..25].chunks(7) {
      output.add(part);
    }
    let read = |from: u64, most: usize| {
      let part = output.read(from, most).unwrap();
      (part.from, part.bytes)
    };
    assert_eq!(read(0, 100), (0, letters[..25].to_vec()));
    assert_eq!(read(8, 4), (8, letters[8..12].to_vec()));
    for part in letters[25..].chunks(24) {
      output.add(part);
    }
    // 97 bytes: 10 to 77 are gone.
    assert_eq!(output.size(), 30);
    assert_eq!(read(3, 100), (3, letters[3..10].to_vec()));
    assert_eq!(read(10, 100), (77, letters[77..].to_vec()));
    assert_eq!(read(80, 5), (80, letters[80..85].to_vec()));
    assert_eq!(read(97, 5), (97, Vec::new()));
    assert_eq!(read(200, 5), (97, Vec::new()));
  }

  #[tokio::test]
  async fn commands_output_is_followed_over_what_is_gone() {
    let output = Arc::new(Output::with_room(10, 21, Arc::default()).unwrap());
    let follow = async |mut from: u64, end: u64| {
      let mut pieces = Vec::new();
      while from < end || end == u64::MAX {
        let next = tokio::time::timeout(Duration::from_secs(60), output.next(from));
        let piece = next.await.expect("the next piece").unwrap();
        from = piece.next;
        pieces.push((piece.from, piece.text));
        if piece.over {
          break;
        }
      }
      pieces
    };
    // Three bytes each: the fourth begins at 9, and of the last one there is only the beginning.
    let printed = "€".repeat(40).into_bytes();
    output.add(&printed[..119]);
    let before = (0, "€€€\u{fffd}".to_owned());
    // 98 to 119 are left.
    let after = |last: &str| (98, format!("\u{fffd}€€€€€€{last}"));
    assert_eq!(follow(0, 117).await, [before.clone(), after("")]);
    assert_eq!(follow(9, 117).await, [(9, "\u{fffd}".into()), after("")]);

    let (rest, ()) = tokio::join!(follow(117, 120), async {
      tokio::task::yield_now().await;
      output.add(&printed[119..]);
    });
    assert_eq!(rest, [(117, "€".into())]);
    output.close();
    let after = (99, "€".repeat(7));
    assert_eq!(follow(0, u64::MAX).await, [before, after.clone()]);
    assert_eq!(follow(9, u64::MAX).await, [(9, "\u{fffd}".into()), after]);
  }

  #[tokio::test]
  async fn commands_output_keeps_no_secret_that_no_command_has_had() {
    const PIECE: usize = 8;
    let covers = Arc::<Covers>::default();
    let output = Arc::new(Output::new(covers.clone()).unwrap());
    let reads = async |mut from: u64, expected: &str| {
      let mut text = String::new();
      while text != expected {
        let next = tokio::time::timeout(Duration::from_secs(60), output.next_piece(from, PIECE));
        let piece = next.await.expect("the next piece").unwrap();
        text.push_str(&piece.text);
        assert!(expected.starts_with(&text), "{text}");
        from = piece.next;
      }
      from
    };
    // Printed before anybody knew that it is one.
    output.add("got made-up/T\u{f6}ken.4711 ...ken.4711, made-up/T".as_bytes());
    covers.whole().add_any(&Secret::new("made-up/T\u{f6}ken.4711"));
    let from = reads(0, "got [hidden] ...[hidden], ").await;
    output.add(b"ree, ");
    let from = reads(from, "made-up/Tree, ").await;

    output.add("made-up/T\u{f6}".as_bytes());
    output.add(b"ken.4711 and made-up/T");
    output.close();
    reads(from, "[hidden] and [hidden]").await;
    let kept = output.read(from, 100).unwrap().text();
    assert_eq!(kept, "[hidden] and [hidden]");
  }

  #[test]
  fn commands_output_is_told_from_both_ends() {
    let output = Output::new(Arc::default()).unwrap();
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
    let output = Output::new(Arc::default()).unwrap();
    output.add(b"a\xe2\x82");
    assert_eq!(output.told(0).unwrap(), ("a".into(), 1));
    output.add(b"\xac");
    assert_eq!(output.told(1).unwrap(), ("€".into(), 4));
  }
}
