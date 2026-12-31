use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use simpleharness_link::chat::ChatId;

use crate::known::lock;

const FOLDER: &str = "chats";
const BOOK: &str = "book.json";
const BEING_WRITTEN: &str = "book.new";
const LOCK: &str = "book.lock";
const OF_A_CHAT: &str = "chat-";
/// The numbers of chats are those of one runner, and a window can be one onto another computer.
pub const THIS_COMPUTER: &str = "here";

/// `None` as long as nobody knows where the data are.
pub type Folder = Box<dyn Fn() -> Option<PathBuf> + Send + Sync>;

/// Which profile of the browser belongs to which chat. Several windows share it.
pub struct Profiles {
  folder: Folder,
  computer: String,
  own: Mutex<Own>,
}

#[derive(Default)]
struct Own {
  /// What was last read, for a folder in which nothing can be read or written.
  book: Book,
  /// Of all that this window has asked for. As long as one has the file, no other window deletes the profile.
  held: HashMap<String, Option<File>>,
  is_over: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Book {
  /// By the name of the profile. A chat that has not begun has no number yet.
  chats: BTreeMap<String, Option<OfRunner>>,
  to_delete: BTreeSet<String>,
  has_none_of_projects: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct OfRunner {
  computer: String,
  chat: ChatId,
}

impl Profiles {
  pub fn new(folder: impl Fn() -> Option<PathBuf> + Send + Sync + 'static, computer: &str) -> Self {
    Self {
      folder: Box::new(folder),
      computer: computer.to_owned(),
      own: Mutex::default(),
    }
  }

  fn numbered(&self, chat: ChatId) -> OfRunner {
    OfRunner {
      computer: self.computer.clone(),
      chat,
    }
  }

  /// Without a number always a new one.
  pub fn of(&self, chat: Option<ChatId>) -> String {
    let chat = chat.map(|chat| self.numbered(chat));
    self.change(|own, folder| {
      let is_it = |of: &Option<OfRunner>| chat.is_some() && *of == chat;
      let there = own.book.chats.iter().find(|(_, of)| is_it(of));
      let name = match there {
        Some((name, _)) => name.clone(),
        None => {
          let name = own.book.new_name();
          own.book.chats.insert(name.clone(), chat);
          name
        }
      };
      own.holds(&name, folder);
      name
    })
  }

  /// `None` for a chat that did not begin after all, and is a new one again.
  pub fn belongs_to(&self, name: &str, chat: Option<ChatId>) {
    let chat = chat.map(|chat| self.numbered(chat));
    self.change(|own, _| {
      if own.book.chats.get(name).is_none_or(|before| *before == chat) {
        return;
      }
      if chat.is_some() {
        let others = own.book.chats.values_mut().filter(|of| **of == chat);
        others.for_each(|of| *of = None);
      }
      own.book.chats.insert(name.to_owned(), chat);
    });
  }

  /// Those that nobody needs any more, also from before: a window can have been closed before they were deleted.
  pub fn without_a_chat(&self, is_there: impl Fn(ChatId) -> bool) -> Vec<String> {
    self.change(|own, folder| {
      let is_over = |(name, of): (&String, &Option<OfRunner>)| match of {
        Some(of) => of.computer == self.computer && !is_there(of.chat),
        None => !own.held.contains_key(name),
      };
      let over: Vec<_> = own.book.chats.iter().filter(|(name, of)| is_over((name, of))).collect();
      let over: Vec<String> = over.into_iter().map(|(name, _)| name.clone()).collect();
      for name in over {
        own.held.remove(&name);
        if folder.is_none_or(|folder| is_free(folder, &name)) {
          own.book.chats.remove(&name);
          own.book.to_delete.insert(name);
        }
      }
      own.book.to_delete.iter().cloned().collect()
    })
  }

  pub fn to_delete(&self) -> Vec<String> {
    self.change(|own, _| own.book.to_delete.iter().cloned().collect())
  }

  pub fn is_deleted(&self, name: &str) {
    self.change(|own, folder| {
      if own.book.to_delete.remove(name)
        && let Some(folder) = folder
      {
        let _ = fs::remove_file(file_of(folder, name));
      }
    });
  }

  /// One of a chat that stands nowhere, such as after somebody has deleted the book.
  pub fn is_nobodys(&self, name: &str) -> bool {
    self.change(|own, folder| {
      name.starts_with(OF_A_CHAT)
        && !own.book.chats.contains_key(name)
        && !own.held.contains_key(name)
        && folder.is_none_or(|folder| is_free(folder, name))
    })
  }

  /// Where nobody can see which are there. It is done once.
  pub fn deletes_those_of_projects(&self, names: impl IntoIterator<Item = String>) {
    self.change(|own, _| {
      if !own.book.has_none_of_projects {
        own.book.has_none_of_projects = true;
        own.book.to_delete.extend(names);
      }
    });
  }

  /// The folder can be moved then, which an open file would prevent.
  pub fn ends(&self) {
    let mut own = lock(&self.own);
    own.is_over = true;
    own.held.values_mut().for_each(|held| *held = None);
  }

  pub fn begins_again(&self) {
    lock(&self.own).is_over = false;
    self.change(|own, folder| {
      let names: Vec<_> = own.held.keys().cloned().collect();
      names.iter().for_each(|name| own.holds(name, folder));
    });
  }

  fn change<T>(&self, change: impl FnOnce(&mut Own, Option<&Path>) -> T) -> T {
    let mut own = lock(&self.own);
    let folder = (self.folder)()
      .filter(|_| !own.is_over)
      .map(|folder| folder.join(FOLDER));
    let locked = folder.as_deref().and_then(|folder| {
      let locked = is_locked(folder);
      locked
        .map_err(|error| tracing::warn!("the profiles of the chats cannot be kept: {error}"))
        .ok()
    });
    let folder = folder.filter(|_| locked.is_some());
    let mut before = None;
    if let Some(folder) = &folder {
      match read(&folder.join(BOOK)) {
        Ok(book) => {
          before = book.clone();
          own.book = book.unwrap_or_default();
        }
        Err(error) => tracing::warn!("the profiles of the chats cannot be read: {error}"),
      }
    }
    let answer = change(&mut own, folder.as_deref());
    if let Some(folder) = &folder
      && before.as_ref() != Some(&own.book)
      && let Err(error) = write(folder, &own.book)
    {
      tracing::warn!("the profiles of the chats cannot be written: {error}");
    }
    answer
  }
}

impl Own {
  fn holds(&mut self, name: &str, folder: Option<&Path>) {
    let held = self.held.entry(name.to_owned()).or_default();
    if held.is_none()
      && let Some(folder) = folder
    {
      *held = opened(&file_of(folder, name))
        .ok()
        .filter(|file| file.lock_shared().is_ok());
    }
  }
}

impl Book {
  /// No other one ever gets it, or a new chat would find what is left of an old one.
  fn new_name(&self) -> String {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();
    let mut number = now.as_nanos();
    loop {
      let name = format!("{OF_A_CHAT}{number:x}");
      if !self.chats.contains_key(&name) && !self.to_delete.contains(&name) {
        return name;
      }
      number += 1;
    }
  }
}

fn file_of(folder: &Path, name: &str) -> PathBuf {
  folder.join(format!("{name}.lock"))
}

fn opened(file: &Path) -> io::Result<File> {
  OpenOptions::new()
    .read(true)
    .write(true)
    .create(true)
    .truncate(false)
    .open(file)
}

fn is_locked(folder: &Path) -> io::Result<File> {
  fs::create_dir_all(folder)?;
  let file = opened(&folder.join(LOCK))?;
  file.lock()?;
  Ok(file)
}

fn is_free(folder: &Path, name: &str) -> bool {
  opened(&file_of(folder, name)).is_ok_and(|file| file.try_lock().is_ok())
}

/// Of one that nobody can make sense of nothing can be kept either.
fn read(file: &Path) -> io::Result<Option<Book>> {
  match fs::read(file) {
    Ok(text) => Ok(serde_json::from_slice(&text).ok()),
    Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
    Err(error) => Err(error),
  }
}

fn write(folder: &Path, book: &Book) -> io::Result<()> {
  let new = folder.join(BEING_WRITTEN);
  fs::write(&new, serde_json::to_vec_pretty(book)?)?;
  fs::rename(new, folder.join(BOOK))
}

#[cfg(test)]
mod tests {
  use super::*;

  fn window_in(folder: &Path) -> Profiles {
    window_onto(folder, THIS_COMPUTER)
  }

  fn window_onto(folder: &Path, computer: &str) -> Profiles {
    let folder = folder.to_owned();
    Profiles::new(move || Some(folder.clone()), computer)
  }

  #[test]
  fn browser_profile_of_a_chat_is_the_same_in_each_window_and_stays_so() {
    let folder = tempfile::tempdir().unwrap();
    let (one, other) = (window_in(folder.path()), window_in(folder.path()));
    let name = one.of(Some(7));
    assert_eq!(one.of(Some(7)), name);
    assert_eq!(other.of(Some(7)), name);
    assert_ne!(other.of(Some(8)), name);
    let on_another_computer = window_onto(folder.path(), "0123456789abcdef0123456789abcdef");
    assert_ne!(
      on_another_computer.of(Some(7)),
      name,
      "it is another chat with this number"
    );
    drop((one, other));
    assert_eq!(window_in(folder.path()).of(Some(7)), name);
  }

  #[test]
  fn browser_profile_of_a_new_chat_goes_with_it() {
    let folder = tempfile::tempdir().unwrap();
    let (one, other) = (window_in(folder.path()), window_in(folder.path()));
    let (name, another) = (one.of(None), one.of(None));
    assert_ne!(name, another);
    assert_eq!(other.without_a_chat(|_| true), [""; 0], "the window with it is open");
    one.belongs_to(&name, Some(7));
    assert_eq!(other.of(Some(7)), name);
    one.belongs_to(&name, None);
    assert_ne!(other.of(Some(7)), name, "it did not begin after all");
    drop((one, other));
    let mut left = vec![name, another];
    left.sort();
    assert_eq!(window_in(folder.path()).without_a_chat(|_| true), left);
  }

  #[test]
  fn browser_profile_goes_with_its_chat_once_no_window_has_it() {
    let folder = tempfile::tempdir().unwrap();
    let (one, other) = (window_in(folder.path()), window_in(folder.path()));
    let on_another_computer = window_onto(folder.path(), "0123456789abcdef0123456789abcdef");
    let (name, stays) = (one.of(Some(7)), one.of(Some(8)));
    let elsewhere = on_another_computer.of(Some(7));
    let is_there = |chat| chat != 7;
    assert_eq!(other.without_a_chat(is_there), [""; 0]);
    assert_eq!(one.without_a_chat(is_there), [name.as_str()]);
    assert_eq!(
      other.to_delete(),
      [name.as_str()],
      "nobody has said yet that it is gone"
    );
    other.is_deleted(&name);
    assert_eq!(one.without_a_chat(is_there), [""; 0]);
    assert_ne!(one.of(Some(7)), name);
    assert_eq!(one.of(Some(8)), stays);
    assert_eq!(on_another_computer.of(Some(7)), elsewhere);
  }

  #[test]
  fn browser_profiles_let_go_of_their_folder_while_it_is_moved() {
    let all = tempfile::tempdir().unwrap();
    let (folder, moved) = (all.path().join("web"), all.path().join("moved"));
    let window = window_in(&folder);
    let name = window.of(Some(7));
    // The runner copies the folder while another window can be open.
    let held = file_of(&folder.join(FOLDER), &name);
    assert_eq!(fs::copy(&held, all.path().join("copy")).unwrap(), 0);
    window.ends();
    fs::rename(&folder, &moved).unwrap();
    assert_eq!(window.of(Some(7)), name);
    assert!(!folder.exists());
    fs::rename(&moved, &folder).unwrap();
    window.begins_again();
    assert_eq!(window_in(&folder).without_a_chat(|_| false), [""; 0], "it has it again");
  }

  #[test]
  fn browser_profiles_do_without_a_folder_and_with_a_broken_book() {
    let nowhere = Profiles::new(|| None, THIS_COMPUTER);
    let name = nowhere.of(Some(7));
    assert_eq!(nowhere.of(Some(7)), name);
    assert_eq!(nowhere.without_a_chat(|_| false), [name]);

    let folder = tempfile::tempdir().unwrap();
    let name = window_in(folder.path()).of(Some(7));
    fs::write(folder.path().join(FOLDER).join(BOOK), "{\"chats\": 7").unwrap();
    let window = window_in(folder.path());
    let new = window.of(Some(7));
    assert_ne!(new, name);
    assert!(window.is_nobodys(&name) && !window.is_nobodys(&new) && !window.is_nobodys("yours"));
  }
}
