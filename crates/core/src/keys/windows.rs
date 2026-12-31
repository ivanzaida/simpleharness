//! One entry holds 2,560 bytes. The further parts of a longer value are written first, under a mark that is new each
//! time, so that the one write of the first part puts the whole new value in place of the old one.

use std::io;
use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::ptr;
use std::slice;
use std::thread::sleep;
use std::time::Duration;

use simpleharness_link::told;
use simpleharness_link::told::Told;
use windows_sys::Win32::Foundation::{ERROR_NOT_FOUND, WAIT_ABANDONED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows_sys::Win32::Security::Credentials::{
  CRED_MAX_CREDENTIAL_BLOB_SIZE, CRED_PERSIST_LOCAL_MACHINE, CRED_TYPE_GENERIC, CREDENTIALW, CredDeleteW,
  CredEnumerateW, CredFree, CredReadW, CredWriteW,
};
use windows_sys::Win32::System::Threading::{CreateMutexW, ReleaseMutex, WaitForSingleObject};

use super::{Keys, unique};
use crate::secret::Secret;
use crate::tools::log::hash;

const ENTRY: usize = CRED_MAX_CREDENTIAL_BLOB_SIZE as usize;
const SPLIT: &str = "split";
/// In milliseconds.
const PATIENCE: u32 = 60_000;
/// Measured on Windows 11, an entry that comes back does so within 10 ms.
const COMES_BACK: Duration = Duration::from_millis(50);
const ATTEMPTS: usize = 20;

pub struct WindowsKeys {
  prefix: String,
}

impl Default for WindowsKeys {
  fn default() -> Self {
    Self::under("simpleharness/")
  }
}

impl WindowsKeys {
  pub fn under(prefix: &str) -> Self {
    Self { prefix: prefix.into() }
  }

  /// Windows takes `A` and `a` for one name when it reads, and for two when it writes.
  fn target(&self, name: &str) -> String {
    let mut target = format!("{}{name}", self.prefix);
    if name.chars().any(char::is_uppercase) {
      target.push('~');
      target.push_str(&hash(name.as_bytes())[..16]);
    }
    target
  }
}

impl Keys for WindowsKeys {
  fn read(&self, name: &str) -> io::Result<Option<Secret>> {
    let _turn = Turn::take()?;
    let target = self.target(name);
    let Some(first) = read_entry(&target)? else {
      return Ok(None);
    };
    let mut value = first.value;
    if let Some((mark, count)) = split(&first.comment) {
      for number in 2..=count {
        let part = read_entry(&part(&target, mark, number))?;
        value.extend(part.ok_or_else(|| damaged(told!("keys.part_missing")))?.value);
      }
    }
    // The error of `from_utf8` would hold the value.
    let value = String::from_utf8(value).map_err(|_| damaged(told!("keys.not_text")))?;
    Ok(Some(Secret::new(value)))
  }

  fn write(&self, name: &str, secret: &Secret) -> io::Result<()> {
    let _turn = Turn::take()?;
    let target = self.target(name);
    let value = secret.reveal().as_bytes();
    let (first, rest) = value.split_at(value.len().min(ENTRY));
    let rest: Vec<_> = rest.chunks(ENTRY).collect();
    let mark = unique()?;
    let comment = match rest.len() {
      0 => String::new(),
      more => format!("{SPLIT} {mark} {}", more + 1),
    };

    let mut parts = (2..).zip(&rest);
    let written = parts
      .try_for_each(|(number, value)| write_entry(&part(&target, &mark, number), "", value))
      .and_then(|()| write_entry(&target, &comment, first));
    if let Err(error) = written {
      // The old value is still there, and its parts too.
      let _ = remove_parts(&target, |found| found == mark);
      return Err(error);
    }
    remove_parts(&target, |found| found != mark)
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    let _turn = Turn::take()?;
    let target = self.target(name);
    let left = || {
      let first = read_entry(&target)?.map(|_| target.clone());
      Ok(first.into_iter().chain(parts(&target, |_| true)?).collect())
    };
    remove_for_good(left, remove_entry)
  }
}

/// On Windows 11 two that use the Credential Manager at the same moment can undo a removal, and nobody is told.
/// The turn belongs to the thread that has taken it, and has to be dropped there.
struct Turn(OwnedHandle);

impl Turn {
  fn take() -> io::Result<Self> {
    let name = wide(r"Local\simpleharness-keys")?;
    // SAFETY: the name ends with a zero, and there are no attributes.
    let turn = unsafe { CreateMutexW(ptr::null(), 0, name.as_ptr()) };
    if turn.is_null() {
      return Err(io::Error::last_os_error());
    }
    // SAFETY: it was opened just now, and nobody else closes it.
    let turn = unsafe { OwnedHandle::from_raw_handle(turn) };
    // SAFETY: it is open.
    match unsafe { WaitForSingleObject(turn.as_raw_handle(), PATIENCE) } {
      // Abandoned means that the one before us has crashed. Whatever it was at, a value is the old or the new one.
      WAIT_OBJECT_0 | WAIT_ABANDONED => Ok(Self(turn)),
      WAIT_TIMEOUT => Err(io::ErrorKind::TimedOut.into()),
      _ => Err(io::Error::last_os_error()),
    }
  }
}

impl Drop for Turn {
  fn drop(&mut self) {
    // SAFETY: this thread has it.
    unsafe { ReleaseMutex(self.0.as_raw_handle()) };
  }
}

fn part(target: &str, mark: &str, number: usize) -> String {
  format!("{target}#{mark}.{number}")
}

fn split(comment: &str) -> Option<(&str, usize)> {
  let (mark, count) = comment.strip_prefix(SPLIT)?.trim_start().split_once(' ')?;
  Some((mark, count.parse().ok()?))
}

fn parts(target: &str, is_meant: impl Fn(&str) -> bool) -> io::Result<Vec<String>> {
  let beginning = format!("{target}#");
  let mut found = names(&beginning)?;
  found.retain(|name| {
    let mark = name.strip_prefix(&beginning).and_then(|end| end.split_once('.'));
    mark.is_some_and(|(mark, _)| is_meant(mark))
  });
  Ok(found)
}

fn remove_parts(target: &str, is_meant: impl Fn(&str) -> bool) -> io::Result<()> {
  if parts(target, &is_meant)?.is_empty() {
    return Ok(());
  }
  remove_for_good(|| parts(target, &is_meant), remove_entry)
}

/// Another program that only reads some entry at the same moment can bring back one that Windows has said is removed,
/// or hide one that was written just now. So only a look after a pause counts.
fn remove_for_good(
  left: impl Fn() -> io::Result<Vec<String>>,
  remove: impl Fn(&str) -> io::Result<()>,
) -> io::Result<()> {
  for _ in 0..ATTEMPTS {
    for name in left()? {
      remove(&name)?;
    }
    sleep(COMES_BACK);
    if left()?.is_empty() {
      return Ok(());
    }
  }
  Err(io::ErrorKind::TimedOut.into())
}

struct Entry {
  value: Vec<u8>,
  comment: String,
}

struct Given<T>(*mut T);

impl<T> Drop for Given<T> {
  fn drop(&mut self) {
    // SAFETY: it comes from `CredReadW` or `CredEnumerateW`, and nothing refers to it any more.
    unsafe { CredFree(self.0.cast()) }
  }
}

fn read_entry(target: &str) -> io::Result<Option<Entry>> {
  let target = wide(target)?;
  let mut found: *mut CREDENTIALW = ptr::null_mut();
  // SAFETY: the name ends with a zero, and `found` is a place for one pointer.
  if unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) } == 0 {
    return missing_is(None);
  }
  let found = Given(found);
  // SAFETY: Windows has filled it in, and it stays until `found` is dropped.
  let entry = unsafe { &*found.0 };
  let value = match entry.CredentialBlobSize as usize {
    0 => Vec::new(),
    // SAFETY: that many bytes are there.
    length => unsafe { slice::from_raw_parts(entry.CredentialBlob, length) }.to_vec(),
  };
  // SAFETY: a text of Windows, or null.
  let comment = unsafe { text(entry.Comment) };
  Ok(Some(Entry { value, comment }))
}

fn write_entry(target: &str, comment: &str, value: &[u8]) -> io::Result<()> {
  let mut target = wide(target)?;
  let mut comment = wide(comment)?;
  let entry = CREDENTIALW {
    Type: CRED_TYPE_GENERIC,
    TargetName: target.as_mut_ptr(),
    Comment: comment.as_mut_ptr(),
    CredentialBlobSize: u32::try_from(value.len()).map_err(io::Error::other)?,
    // Windows only reads it.
    CredentialBlob: value.as_ptr().cast_mut(),
    // Not `ENTERPRISE`: that would take it along to other computers of a company.
    Persist: CRED_PERSIST_LOCAL_MACHINE,
    ..CREDENTIALW::default()
  };
  // SAFETY: both texts end with a zero, the value is as long as it says, and all of it outlives the call.
  match unsafe { CredWriteW(&entry, 0) } {
    0 => Err(io::Error::last_os_error()),
    _ => Ok(()),
  }
}

fn remove_entry(target: &str) -> io::Result<()> {
  let target = wide(target)?;
  // SAFETY: the name ends with a zero.
  match unsafe { CredDeleteW(target.as_ptr(), CRED_TYPE_GENERIC, 0) } {
    0 => missing_is(()),
    _ => Ok(()),
  }
}

fn names(beginning: &str) -> io::Result<Vec<String>> {
  let filter = wide(&format!("{beginning}*"))?;
  let mut count = 0;
  let mut found: *mut *mut CREDENTIALW = ptr::null_mut();
  // SAFETY: the filter ends with a zero, and the other two are places for one number and one pointer.
  if unsafe { CredEnumerateW(filter.as_ptr(), 0, &mut count, &mut found) } == 0 {
    return missing_is(Vec::new());
  }
  let found = Given(found);
  // SAFETY: that many pointers are there, each to an entry, until `found` is dropped.
  let entries = unsafe { slice::from_raw_parts(found.0, count as usize) };
  // SAFETY: as above, and each has a name.
  Ok(
    entries
      .iter()
      .map(|entry| unsafe { text((**entry).TargetName) })
      .collect(),
  )
}

/// It reads the error of the last call to Windows, so there can be no other one in between.
fn missing_is<T>(answer: T) -> io::Result<T> {
  let error = io::Error::last_os_error();
  match error.raw_os_error() {
    Some(code) if code.cast_unsigned() == ERROR_NOT_FOUND => Ok(answer),
    _ => Err(error),
  }
}

fn wide(text: &str) -> io::Result<Vec<u16>> {
  if text.contains('\0') {
    return Err(io::ErrorKind::InvalidInput.into());
  }
  Ok(text.encode_utf16().chain([0]).collect())
}

/// # Safety
/// `text` is null or ends with a zero.
unsafe fn text(text: *const u16) -> String {
  if text.is_null() {
    return String::new();
  }
  // SAFETY: up to the zero everything belongs to the text.
  let units = unsafe {
    let length = (0..).take_while(|&at| *text.add(at) != 0).count();
    slice::from_raw_parts(text, length)
  };
  String::from_utf16_lossy(units)
}

fn damaged(how: Told) -> io::Error {
  io::Error::new(io::ErrorKind::InvalidData, how)
}

#[cfg(test)]
mod tests {
  use std::cell::Cell;
  use std::sync::mpsc::{TryRecvError, channel};
  use std::time::Instant;

  use simpleharness_link::told::Value;

  use super::*;

  struct Place(WindowsKeys);

  impl Place {
    fn new() -> Self {
      Self(WindowsKeys::under(&format!(
        "simpleharness-test/{}/",
        unique().unwrap()
      )))
    }

    fn names(&self) -> Vec<String> {
      let _turn = Turn::take().unwrap();
      names(&self.0.prefix).unwrap()
    }

    fn read(&self, name: &str) -> Option<String> {
      self.0.read(name).unwrap().map(|secret| secret.reveal().to_owned())
    }

    fn write(&self, name: &str, value: &str) {
      self.0.write(name, &Secret::new(value)).unwrap();
    }
  }

  impl Drop for Place {
    fn drop(&mut self) {
      let _turn = Turn::take();
      let _ = remove_for_good(|| names(&self.0.prefix), remove_entry);
    }
  }

  fn long(length: usize) -> String {
    let numbers = (0u32..).flat_map(|number| format!("{number}ü").into_bytes());
    let mut bytes: Vec<u8> = numbers.take(length).collect();
    while str::from_utf8(&bytes).is_err() {
      bytes.pop();
    }
    let mut text = String::from_utf8(bytes).unwrap();
    text.extend(std::iter::repeat_n('x', length - text.len()));
    text
  }

  #[test]
  fn settings_keys_come_back_as_they_were_whatever_their_length() {
    let place = Place::new();
    assert_eq!(place.read("a"), None);
    place.0.remove("a").unwrap();
    for (length, entries) in [
      (0, 1),
      (1, 1),
      (2560, 1),
      (2561, 2),
      (5120, 2),
      (5121, 3),
      (20_000, 8),
      (30, 1),
    ] {
      let value = long(length);
      assert_eq!(value.len(), length);
      place.write("a", &value);
      assert_eq!(place.read("a"), Some(value), "{length}");
      assert_eq!(place.names().len(), entries, "{length}");
    }
    place.write("a", &long(9000));
    place.0.remove("a").unwrap();
    assert_eq!(place.read("a"), None);
    assert_eq!(place.names(), Vec::<String>::new());
  }

  #[test]
  fn settings_keys_of_other_names_stay_as_they_are() {
    let place = Place::new();
    let names = [
      "mcp/https://x.dev/a",
      "mcp/https://x.dev/A",
      "mcp/https://x.dev/a/b",
      "mcp/https://x.dev/*",
      "mcp/https://x.dev/a?b=%2A&c",
    ];
    for name in names {
      place.write(name, &long(6000));
    }
    for name in names {
      place.write(name, name);
    }
    for (at, name) in names.iter().enumerate() {
      for left in &names[at..] {
        assert_eq!(place.read(left).as_deref(), Some(*left), "after {at}");
      }
      place.0.remove(name).unwrap();
      assert_eq!(place.read(name), None);
    }
    assert_eq!(place.names(), Vec::<String>::new());
    assert!(place.0.write("a\0b", &Secret::new("x")).is_err());
  }

  #[test]
  fn settings_keys_left_by_a_crash_do_no_harm_and_go() {
    let place = Place::new();
    let value = long(6000);
    place.write("a", &value);
    let target = place.0.target("a");
    let turn = Turn::take().unwrap();
    write_entry(&part(&target, "0123456789abcdef", 2), "", b"left").unwrap();
    drop(turn);
    assert_eq!(place.read("a"), Some(value.clone()));
    place.write("a", &value);
    assert_eq!(place.names().len(), 3);
    assert_eq!(place.read("a"), Some(value));

    let gone = place.names().into_iter().find(|name| name.ends_with(".3")).unwrap();
    let turn = Turn::take().unwrap();
    let left = || Ok(read_entry(&gone)?.map(|_| gone.clone()).into_iter().collect());
    remove_for_good(left, remove_entry).unwrap();
    drop(turn);
    let error = place.0.read("a").unwrap_err();
    assert_eq!(error.kind(), io::ErrorKind::InvalidData);
    place.0.remove("a").unwrap();
    assert_eq!(place.names(), Vec::<String>::new());
  }

  #[test]
  fn settings_say_with_a_key_that_a_value_is_damaged() {
    let beginning = "what Windows Credential Manager has under this name cannot be used:";
    for (how, end) in [
      (told!("keys.part_missing"), "a part of it is missing"),
      (told!("keys.not_text"), "it is not text"),
    ] {
      let error = damaged(how.clone());
      assert_eq!(error.kind(), io::ErrorKind::InvalidData);
      assert_eq!(error.to_string(), format!("{beginning} {end}"));
      assert_eq!(Value::from(&error), Value::Told(how));
    }
  }

  #[test]
  fn settings_keys_that_many_remove_at_once_do_not_come_back() {
    let place = Place::new();
    std::thread::scope(|scope| {
      for thread in 0..4 {
        let place = &place;
        scope.spawn(move || {
          for round in 0..8 {
            let names = [0, 1, 2].map(|name| format!("{thread}/{round}/{name}"));
            for name in &names {
              place.write(name, &long(3000));
            }
            for name in &names {
              assert_eq!(place.read(name), Some(long(3000)));
              place.0.remove(name).unwrap();
            }
          }
        });
      }
    });
    assert_eq!(place.names(), Vec::<String>::new());
  }

  /// It answers how often an entry was removed that comes back so many times, each time a moment after its removal.
  fn remove_what_comes_back(times: usize) -> (io::Result<()>, usize) {
    let removed_at = Cell::new(None::<Instant>);
    let removals = Cell::new(0);
    let left = || {
      let is_there = removed_at
        .get()
        .is_none_or(|at| removals.get() <= times && at.elapsed() >= Duration::from_millis(10));
      Ok(is_there.then(|| "a".to_owned()).into_iter().collect())
    };
    let result = remove_for_good(left, |name| {
      assert_eq!(name, "a");
      removed_at.set(Some(Instant::now()));
      removals.set(removals.get() + 1);
      Ok(())
    });
    (result, removals.get())
  }

  #[test]
  fn settings_keys_that_come_back_are_removed_again() {
    for times in [0, 1, 3, ATTEMPTS - 1] {
      let (result, removals) = remove_what_comes_back(times);
      result.unwrap();
      assert_eq!(removals, times + 1);
    }
  }

  #[test]
  fn settings_keys_that_come_back_every_time_are_an_error() {
    let (result, removals) = remove_what_comes_back(usize::MAX);
    assert_eq!(result.unwrap_err().kind(), io::ErrorKind::TimedOut);
    assert_eq!(removals, ATTEMPTS);
  }

  #[test]
  #[ignore = "can undo what other programs remove: only for a Windows account of its own"]
  fn live_settings_keys_stay_removed_while_another_program_reads() {
    let place = Place::new();
    place.write("other", "read all the time");
    let other = place.0.target("other");
    let (runs, over) = channel::<()>();
    std::thread::scope(|scope| {
      let _runs = runs;
      let other = &other;
      scope.spawn(move || {
        while over.try_recv() == Err(TryRecvError::Empty) {
          let _ = read_entry(other);
        }
      });
      let names: Vec<_> = (0..40).map(|name| name.to_string()).collect();
      for name in &names {
        place.write(name, &long(30_000));
        place.0.remove(name).unwrap();
      }
    });
    assert_eq!(place.names(), [other]);
  }

  #[test]
  fn settings_keys_are_generic_ones_of_this_computer_and_not_in_errors() {
    let place = Place::new();
    place.write("a", "a secret");
    let _turn = Turn::take().unwrap();
    let target = wide(&place.0.target("a")).unwrap();
    let mut found: *mut CREDENTIALW = ptr::null_mut();
    // SAFETY: as in `read_entry`.
    assert_ne!(
      unsafe { CredReadW(target.as_ptr(), CRED_TYPE_GENERIC, 0, &mut found) },
      0
    );
    let found = Given(found);
    // SAFETY: as in `read_entry`.
    let persist = unsafe { (*found.0).Persist };
    assert_eq!(persist, CRED_PERSIST_LOCAL_MACHINE);

    write_entry(&place.0.target("b"), "", b"a secret \xff").unwrap();
    let error = place.0.read("b").unwrap_err();
    assert!(!format!("{error} {error:?}").contains("a secret"), "{error:?}");
    assert_eq!(WindowsKeys::default().target("account/1"), "simpleharness/account/1");
  }
}
