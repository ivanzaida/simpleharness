use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::app::events::{KeyboardEvent, TextInputEvent};
use lurq::components::{CaretInfo, InputToken, InputTokenStyle, InputTokens, TextInputController};
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::ui::MenuKeys;
use simpleharness_link::project::Named;

use super::{MessageBox, Press};
use crate::file_menu::{Names, file_menu};
use crate::menu::{Handle, menu};
use crate::theme::Shade;
use crate::words::named::{Word, names_in, word_at, written};

#[derive(Clone)]
pub(super) struct Naming {
  pub field: TextInputController,
  id: Arc<str>,
  names: Signal<Option<Names>>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  handle: Handle,
  keys: MenuKeys,
  looks: Arc<Mutex<Looks>>,
}

#[derive(Default)]
struct Looks {
  goes_on: Option<GoesOn>,
  text: Option<Signal<String>>,
  is_dismissed: bool,
}

struct GoesOn {
  word: Word,
  is_shown: bool,
  enter_waits: bool,
}

impl PartialEq for Naming {
  fn eq(&self, other: &Self) -> bool {
    Arc::ptr_eq(&self.looks, &other.looks)
  }
}

impl Naming {
  pub fn new(ctx: &mut Ctx) -> Self {
    let message = ctx.props::<MessageBox>().clone();
    let field = TextInputController::new();
    let naming = Self {
      id: message.part("files").into(),
      names: message.names,
      on_press: message.on_press,
      handle: Handle::new(ctx),
      keys: MenuKeys::new(field.element_ref().clone()),
      looks: Arc::default(),
      field,
    };
    ctx.on_effect({
      let naming = naming.clone();
      move || {
        // By a press beside it, or because another one was opened.
        if !naming.handle.is_open() && naming.is_shown() {
          naming.ends();
        }
      }
    });
    naming
  }

  pub fn anchor(&self) -> &ElementRef {
    self.handle.button()
  }

  /// Another draft gets another one, and with the one before ends what was looked for in it.
  pub fn menu(&self, text: &Signal<String>) -> Element {
    Element::component_keyed::<Files>(format!("files-{}", text.id()), self.clone())
  }

  fn is_shown(&self) -> bool {
    self.looks().goes_on.as_ref().is_some_and(|goes_on| goes_on.is_shown)
  }

  /// lurq tells of an edit before it is made, and of the caret only once all is laid out.
  pub fn hears_edit(&self, event: &TextInputEvent) {
    let Ok(selection) = self.field.selection() else { return };
    let selected = selection.range();
    let (before, after) = (event.value.with_untracked(String::len), &*event.new_value);
    let caret = match &*event.keyboard.key {
      "Delete" => selected.start,
      _ => (after.len() + selected.end).saturating_sub(before),
    };
    let new = after.get(selected.start..caret).unwrap_or_default();
    let is_command = event.keyboard.ctrl || event.keyboard.meta;
    let is_by_hand = !is_command && !matches!(&*event.keyboard.code, "Paste" | "InsertText");
    let begins = {
      let mut looks = self.looks();
      looks.is_dismissed &= !new.contains('@');
      looks.text = Some(event.value.clone());
      is_by_hand && !looks.is_dismissed && new.ends_with(goes_on_a_name)
    };
    self.looks_for(word_at(after, caret), begins);
  }

  pub fn hears_caret(&self, caret: &CaretInfo) {
    let text = {
      let looks = self.looks();
      looks.goes_on.as_ref().and(looks.text.clone())
    };
    let Some(text) = text else { return };
    let word = match caret.selected() {
      None => text.with_untracked(|text| word_at(text, caret.selection.caret)),
      Some(_) => None,
    };
    self.looks_for(word, false);
  }

  fn looks_for(&self, word: Option<Word>, begins: bool) {
    let mut looks = self.looks();
    let before = looks.goes_on.as_ref();
    let same = before.filter(|before| {
      word
        .as_ref()
        .is_some_and(|word| word.with_sign.start == before.word.with_sign.start)
    });
    let Some(word) = word.filter(|_| begins || same.is_some()) else {
      drop(looks);
      return self.ends();
    };
    let is_asked = same.is_some_and(|same| same.word.letters == word.letters);
    let letters = word.letters.as_str().into();
    looks.goes_on = Some(GoesOn {
      is_shown: before.is_some_and(|before| before.is_shown),
      enter_waits: is_asked && before.is_some_and(|before| before.enter_waits),
      word,
    });
    drop(looks);
    if !is_asked {
      (self.on_press)(Press::LooksFor(Some(letters)));
    }
  }

  fn is_answered(&self) {
    let names = self.names.get_untracked();
    let names = names.as_ref();
    let mut looks = self.looks();
    let Some(goes_on) = &mut looks.goes_on else { return };
    // While more is read, nothing found means nothing yet.
    let is_shown = names.is_some_and(|names| !names.files.is_empty() || !names.is_reading);
    let was_shown = std::mem::replace(&mut goes_on.is_shown, is_shown);
    let takes_first = goes_on.enter_waits && names.is_some_and(|names| *names.letters == *goes_on.word.letters);
    drop(looks);
    match names.and_then(|names| names.files.first()) {
      Some(first) if takes_first => self.takes(first),
      _ if !is_shown => self.handle.close(),
      _ if was_shown => {}
      // Opened in the same moment, it has not taken the focus yet, and this one would close it.
      _ if self.handle.is_another_open() => self.ends(),
      _ => self.handle.open(),
    }
  }

  pub fn hears_key(&self, event: &KeyboardEvent) {
    let is_plain = !(event.shift || event.ctrl || event.alt || event.meta);
    let is_free = !event.composing && !event.default_prevented();
    let shown = self.looks().goes_on.as_ref().map(|goes_on| goes_on.is_shown);
    let Some(is_shown) = shown.filter(|_| is_plain && is_free) else {
      return;
    };
    match &*event.key {
      "Escape" => {
        self.looks().is_dismissed = true;
        self.ends();
      }
      _ if !is_shown => {}
      "Enter" | "Tab" => self.takes_the_marked(),
      _ if self.keys.key_down(event) => {}
      _ => return,
    }
    // What is not to be seen yet takes no key from the box.
    if !is_shown {
      return;
    }
    event.stop_propagation();
    event.prevent_default();
  }

  fn takes_the_marked(&self) {
    let names = self.names.get_untracked().unwrap_or_default();
    {
      let mut looks = self.looks();
      let Some(goes_on) = &mut looks.goes_on else { return };
      if *names.letters != *goes_on.word.letters {
        goes_on.enter_waits = true;
        return;
      }
    }
    match names.files.get(self.keys.active().unwrap_or_default()) {
      Some(named) => self.takes(named),
      None => self.ends(),
    }
  }

  fn takes(&self, named: &Named) {
    let text = self.looks().text.clone();
    self.ends();
    let (Some(text), Ok(selection)) = (text, self.field.selection()) else {
      return;
    };
    let text = text.get_untracked();
    let Some(Word { with_sign, .. }) = word_at(&text, selection.caret) else {
      return;
    };
    let has_space = text[with_sign.end..].starts_with(' ');
    let end = with_sign.end + usize::from(has_space);
    if self.field.select(with_sign.start, end).is_ok() {
      let name = written(&named.path, named.is_folder);
      // An input method that still composes keeps the field to itself.
      let _ = self.field.replace_selection(&format!("{name} "));
    }
  }

  pub fn ends(&self) {
    let was_looking = self.looks().goes_on.take().is_some();
    self.handle.close();
    if was_looking {
      (self.on_press)(Press::LooksFor(None));
    }
  }

  fn looks(&self) -> MutexGuard<'_, Looks> {
    self.looks.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

/// With what ends a sentence no menu opens over a name that has long been there.
fn goes_on_a_name(sign: char) -> bool {
  sign.is_alphanumeric() || matches!(sign, '@' | '"' | '/' | '\\' | '_' | '-' | '~' | '+' | '#' | '$')
}

struct Files {
  naming: Naming,
  hears_answer: Timeout,
  on_choose: Arc<dyn Fn(&Named) + Send + Sync>,
}

impl Component for Files {
  type Props = Naming;

  fn create(ctx: &mut Ctx) -> Self {
    let naming = ctx.props::<Naming>().clone();
    let (hears, takes) = (naming.clone(), naming.clone());
    Self {
      naming,
      hears_answer: ctx.create_timeout(Duration::ZERO, move || hears.is_answered()),
      on_choose: Arc::new(move |named| takes.takes(named)),
    }
  }

  fn on_unmounted(&self) {
    self.naming.ends();
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Naming {
      id,
      names,
      handle,
      keys,
      ..
    } = &self.naming;
    let names = names.get().unwrap_or_default();
    // An answer comes on another thread, and lurq can lose a key or crash if the field is written there. A render is on the
    // window's own, and so is what it starts.
    self.hears_answer.restart();
    if !handle.is_open() {
      return menu(handle);
    }
    file_menu(ctx, id, handle, keys, &names, &self.on_choose)
  }
}

pub(super) fn names_in_blue(text: &str) -> InputTokens {
  let blue = InputTokenStyle::new(Shade::Link, Color::new(0, 0, 0, 0));
  let names = names_in(text).into_iter();
  let names = names
    .map(|name| InputToken::new(name.with_sign, blue.clone()))
    .collect();
  InputTokens::new(text, names).expect("names follow one another, each within its line")
}
