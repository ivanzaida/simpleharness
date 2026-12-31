use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{SystemTime, UNIX_EPOCH};

use serde::{Deserialize, Serialize};
use simpleharness_link::chat::ChatId;

use crate::known::lock;
use crate::web::rules::OF_A_PROJECT;

const FOLDER: &str = "chats";
const BOOK: &str = "book.json";
const BEING_WRITTEN: &str = "book.new";
const LOCK: &str = "book.lock";
const OF_A_CHAT: &str = "chat-";
/// The numbers of chats are those of one runner, and a window can be one onto another computer.
pub const THIS_COMPUTER: &str = "here";

/// `None` as long as nobody knows where the data are.
pub type Folder = Box<dyn Fn() -> Option<PathBuf> + Send + Sync>;

pub struct Profiles {
  folder: Folder,
  computer: String,
  own: Mutex<Own>,
}

#[derive(Default)]
struct Own {
  /// What was last read, for a folder in which nothing can be read or written.
  book: Book,
  /// What could not be written, until it can be.
  missed: OfChats,
  /// Of all that this window has asked for. As long as one has the file, no other window deletes the profile.
  held: HashMap<String, Option<File>>,
  is_over: bool,
}

type OfChats = BTreeMap<String, Option<OfRunner>>;

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
struct Book {
  /// By the name of the profile. A chat that has not begun has no number yet.
  chats: OfChats,
  to_delete: BTreeSet<String>,
  /// All that were ever to be deleted, or each window would clear them again.
  of_projects: BTreeSet<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
struct OfRunner {
  computer: String,
  chat: ChatId,
}

#[derive(Clone, Copy)]
struct Place<'a> {
  folder: Option<&'a Path>,
  /// Not while there is a book that cannot be read: a chat can stand in it that seems to have no profile.
  may_delete: bool,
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

  pub fn of(&self, chat: Option<ChatId>) -> String {
    let chat = chat.map(|chat| self.numbered(chat));
    self.change(|own, place| {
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
      own.holds(&name, place.folder);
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
    self.change(|own, place| {
      if !place.may_delete {
        return Vec::new();
      }
      let is_over = |(name, of): (&String, &Option<OfRunner>)| match of {
        Some(of) => of.computer == self.computer && !is_there(of.chat),
        None => !own.held.contains_key(name),
      };
      let over: Vec<_> = own.book.chats.iter().filter(|(name, of)| is_over((name, of))).collect();
      let over: Vec<String> = over.into_iter().map(|(name, _)| name.clone()).collect();
      for name in over {
        own.held.remove(&name);
        if place.folder.is_none_or(|folder| is_free(folder, &name)) {
          own.book.chats.remove(&name);
          own.book.to_delete.insert(name);
        }
      }
      own.book.to_delete.iter().cloned().collect()
    })
  }

  pub fn to_delete(&self) -> Vec<String> {
    self.change(|own, place| match place.may_delete {
      true => own.book.to_delete.iter().cloned().collect(),
      false => Vec::new(),
    })
  }

  pub fn is_deleted(&self, name: &str) {
    self.change(|own, place| {
      if own.book.to_delete.remove(name)
        && let Some(folder) = place.folder
      {
        let _ = fs::remove_file(file_of(folder, name));
      }
    });
  }

  pub fn is_nobodys(&self, name: &str) -> bool {
    self.change(|own, place| {
      place.may_delete
        && is_of_a_chat(name)
        && !own.book.chats.contains_key(name)
        && !own.held.contains_key(name)
        && place.folder.is_none_or(|folder| is_free(folder, name))
    })
  }

  /// Where nobody can see which are there. It is done once for each.
  pub fn deletes_those_of_projects(&self, names: impl IntoIterator<Item = String>) {
    self.change(|own, _| {
      for name in names {
        if own.book.of_projects.insert(name.clone()) {
          own.book.to_delete.insert(name);
        }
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
    self.change(|own, place| {
      let names: Vec<_> = own.held.keys().cloned().collect();
      names.iter().for_each(|name| own.holds(name, place.folder));
    });
  }

  fn change<T>(&self, change: impl FnOnce(&mut Own, Place<'_>) -> T) -> T {
    let mut own = lock(&self.own);
    let folder = (self.folder)().map(|folder| folder.join(FOLDER));
    let is_nowhere = folder.is_none();
    let folder = folder.filter(|_| !own.is_over);
    let there = folder.as_deref().and_then(|folder| {
      let there = is_locked(folder).and_then(|locked| Ok((locked, read(&folder.join(BOOK))?)));
      there
        .map_err(|error| tracing::warn!("the profiles of the chats cannot be kept: {error}"))
        .ok()
    });
    let before = match &there {
      Some((_, book)) => {
        own.book = book.clone().unwrap_or_default();
        own.book.keeps_to_our_names();
        let missed = std::mem::take(&mut own.missed);
        own.book.takes(missed);
        book.as_ref().map(|book| book.chats.clone()).unwrap_or_default()
      }
      None => own.book.chats.clone(),
    };
    let place = Place {
      folder: folder.as_deref(),
      may_delete: is_nowhere || there.is_some(),
    };
    let answer = change(&mut own, place);
    let is_written = match (&folder, &there) {
      (Some(_), Some((_, book))) if book.as_ref() == Some(&own.book) => true,
      (Some(folder), Some(_)) => write(folder, &own.book)
        .map_err(|error| tracing::warn!("the profiles of the chats cannot be written: {error}"))
        .is_ok(),
      _ => false,
    };
    if !is_written {
      let own = &mut *own;
      let changed = own
        .book
        .chats
        .iter()
        .filter(|(name, of)| before.get(*name) != Some(*of));
      own.missed.extend(changed.map(|(name, of)| (name.clone(), of.clone())));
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
  /// Whoever can write in the file must not give a chat the sign-ins of the person, or have another folder deleted.
  fn keeps_to_our_names(&mut self) {
    self.chats.retain(|name, _| is_of_a_chat(name));
    let chats = &self.chats;
    self
      .to_delete
      .retain(|name| is_of_a_project(name) || is_of_a_chat(name) && !chats.contains_key(name));
  }

  /// A chat that has got another profile meanwhile, from another window, keeps that one.
  fn takes(&mut self, missed: OfChats) {
    for (name, of) in missed {
      let has_another = |(other, its): (&String, &Option<OfRunner>)| *other != name && *its == of;
      let of = of.clone().filter(|_| !self.chats.iter().any(has_another));
      self.to_delete.remove(&name);
      self.chats.insert(name, of);
    }
  }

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

fn is_of_a_chat(name: &str) -> bool {
  name.strip_prefix(OF_A_CHAT).is_some_and(is_a_number)
}

fn is_of_a_project(name: &str) -> bool {
  name.strip_prefix(OF_A_PROJECT).is_some_and(is_a_number)
}

fn is_a_number(text: &str) -> bool {
  (1..=32).contains(&text.len()) && text.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'))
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

fn read(file: &Path) -> io::Result<Option<Book>> {
  match fs::read(file) {
    Ok(text) => Ok(Some(serde_json::from_slice(&text)?)),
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

  /// Nothing can be opened or read where a folder has its name.
  fn while_a_folder_is_there(file: &Path, then: &mut dyn FnMut()) {
    let aside = file.with_extension("aside");
    fs::rename(file, &aside).unwrap();
    fs::create_dir(file).unwrap();
    then();
    fs::remove_dir(file).unwrap();
    fs::rename(aside, file).unwrap();
  }

  fn while_it_is_damaged(file: &Path, then: &mut dyn FnMut()) {
    const DAMAGED: &str = "{\"chats\": 7";
    let whole = fs::read(file).unwrap();
    fs::write(file, DAMAGED).unwrap();
    then();
    assert_eq!(fs::read_to_string(file).unwrap(), DAMAGED);
    fs::write(file, whole).unwrap();
  }

  #[test]
  fn browser_profiles_are_neither_deleted_nor_forgotten_while_the_book_cannot_be_read() {
    type Meanwhile = fn(&Path, &mut dyn FnMut());
    let ways: [(&str, Meanwhile); 3] = [
      (LOCK, while_a_folder_is_there),
      (BOOK, while_a_folder_is_there),
      (BOOK, while_it_is_damaged),
    ];
    for (file, meanwhile_it) in ways {
      let folder = tempfile::tempdir().unwrap();
      let book = folder.path().join(FOLDER).join(BOOK);
      let (name, over) = {
        let before = window_in(folder.path());
        (before.of(Some(7)), before.of(Some(8)))
      };
      let written = fs::read(&book).unwrap();
      let window = window_in(folder.path());
      let mut meanwhile = Vec::new();
      meanwhile_it(&folder.path().join(FOLDER).join(file), &mut || {
        assert!(!window.is_nobodys(&name), "{file}");
        assert_eq!(window.without_a_chat(|_| false), [""; 0], "{file}");
        assert_eq!(window.to_delete(), [""; 0], "{file}");
        meanwhile.extend([window.of(Some(7)), window.of(Some(9)), window.of(None)]);
        window.belongs_to(&meanwhile[2], Some(10));
        assert_eq!(window.of(Some(9)), meanwhile[1], "{file}");
      });
      assert_eq!(fs::read(&book).unwrap(), written, "{file}");

      assert_eq!(window.without_a_chat(|chat| chat != 8), [over.as_str()], "{file}");
      let other = window_in(folder.path());
      assert_eq!(other.of(Some(7)), name, "{file}");
      assert_eq!(other.of(Some(9)), meanwhile[1], "{file}");
      assert_eq!(other.of(Some(10)), meanwhile[2], "{file}");
      assert!(!other.is_nobodys(&meanwhile[0]), "a page can still be open with it");
    }
  }

  #[test]
  fn browser_profiles_of_a_changed_book_are_only_those_that_we_have_named() {
    let folder = tempfile::tempdir().unwrap();
    let kept = window_in(folder.path()).of(Some(9));
    let changed = serde_json::json!({
      "chats": {
        "yours": { "computer": THIS_COMPUTER, "chat": 7 },
        "chat-../../yours": { "computer": THIS_COMPUTER, "chat": 8 },
        &kept: { "computer": THIS_COMPUTER, "chat": 9 },
      },
      "to_delete": ["yours", "../Default", "chat-", "chat-1/../../..", "project-..", "C:\\", &kept, "chat-1f", "project-0a"],
    });
    fs::write(folder.path().join(FOLDER).join(BOOK), changed.to_string()).unwrap();
    let window = window_in(folder.path());
    assert_eq!(window.to_delete(), ["chat-1f", "project-0a"]);
    for chat in [7, 8] {
      assert!(is_of_a_chat(&window.of(Some(chat))));
    }
    assert_eq!(window.of(Some(9)), kept);
  }

  #[test]
  fn browser_profiles_of_projects_go_for_each_computer_and_only_once() {
    let folder = tempfile::tempdir().unwrap();
    let here = window_in(folder.path());
    let elsewhere = window_onto(folder.path(), "0123456789abcdef0123456789abcdef");
    let [one, other, later] = ["project-1", "project-2", "project-3"];
    here.deletes_those_of_projects([one.to_owned()]);
    elsewhere.deletes_those_of_projects([other.to_owned()]);
    assert_eq!(here.to_delete(), [one, other]);
    here.is_deleted(one);
    elsewhere.is_deleted(other);
    here.deletes_those_of_projects([one, other, later].map(str::to_owned));
    assert_eq!(here.to_delete(), [later]);
  }

  #[test]
  fn browser_profiles_do_without_a_folder_and_begin_a_new_book_where_none_is() {
    let nowhere = Profiles::new(|| None, THIS_COMPUTER);
    let name = nowhere.of(Some(7));
    assert_eq!(nowhere.of(Some(7)), name);
    assert_eq!(nowhere.without_a_chat(|_| false), [name]);

    let folder = tempfile::tempdir().unwrap();
    let name = window_in(folder.path()).of(Some(7));
    fs::remove_file(folder.path().join(FOLDER).join(BOOK)).unwrap();
    let window = window_in(folder.path());
    let new = window.of(Some(7));
    assert_ne!(new, name);
    assert!(window.is_nobodys(&name) && !window.is_nobodys(&new) && !window.is_nobodys("yours"));
  }
}
