use std::ops::Range;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::{Duration, Instant};

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::app::events::{EditCommand, KeyboardEvent, TextInputEvent};
use lurq::components::{CaretInfo, InputToken, InputTokenStyle, InputTokens, TextInputController};
use lurq::core::{ElementRef, Memo, RectObserver, Signal};
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::ui::MenuKeys;
use simpleharness_link::project::Named;

use super::slash::{Counted, Counts, Edit, How, Slash};
use super::{MessageBox, Press};
use crate::command_menu::{self, Command, Offers, Row, Shown, Takes, Unfolded, command_menu};
use crate::file_menu::{Names, file_menu};
use crate::keys::SignalId;
use crate::menu::{Handle, menu};
use crate::reply::leads::{Mention, mentions};
use crate::signals::set;
use crate::theme::Shade;
use crate::words::named::{Word, word_at, written};
use crate::words::slash;

/// lurq ends a step of Ctrl+Z after such a pause.
const PAUSE: Duration = Duration::from_secs(1);

/// There is one field and one caret, so a file and a command are never looked for at the same time.
#[derive(Clone)]
pub(super) struct Naming {
  pub field: TextInputController,
  id_of_files: Arc<str>,
  id_of_commands: Arc<str>,
  names: Signal<Option<Names>>,
  slash: Option<Slash>,
  letters_of_command: Signal<Option<Arc<str>>>,
  unfolded: Unfolded,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  handle: Handle,
  keys: MenuKeys,
  looks: Arc<Mutex<Looks>>,
}

#[derive(Default)]
struct Looks {
  goes_on: Option<GoesOn>,
  text: Option<Signal<String>>,
  dismissed: Option<Sign>,
  /// As in the last [`GoesOn`]: a press on a line closes the menu, and with that all has ended, before it says so.
  stood_behind_the_sign: Option<usize>,
  drawn_last: Option<(Arc<str>, Offers)>,
  counted: Option<(SignalId, Memo<Option<Counted>>)>,
  enters: Option<Arc<dyn Fn() + Send + Sync>>,
  typed_last: Option<Typed>,
}

struct Typed {
  does: Does,
  until: usize,
  at: Instant,
}

/// What lurq puts into one step of Ctrl+Z.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Does {
  Insert,
  Backspace,
  Delete,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Sign {
  File,
  Command,
}

struct GoesOn {
  sign: Sign,
  word: Word,
  stood_behind_the_sign: Option<usize>,
  is_shown: bool,
  enter_waits: bool,
  /// Then the caret can be anywhere, and none of its lines can be taken.
  only_says_why_not: bool,
}

impl GoesOn {
  fn is_the_same(&self, sign: Sign, word: &Word) -> bool {
    self.sign == sign && self.word.with_sign.start == word.with_sign.start
  }
}

enum Chosen {
  File(Named),
  Command(Command),
}

struct Answer {
  letters: Arc<str>,
  is_shown: bool,
  is_reading: bool,
  first: Option<Chosen>,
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
      id_of_files: message.part("files").into(),
      id_of_commands: message.part("commands").into(),
      names: message.names,
      slash: ctx.use_context::<Slash>(),
      letters_of_command: Signal::new(None),
      unfolded: Unfolded::default(),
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
    Element::component_keyed::<Found>(format!("files-{}", text.id()), self.clone())
  }

  fn is_shown(&self) -> bool {
    self.looks().goes_on.as_ref().is_some_and(|goes_on| goes_on.is_shown)
  }

  /// One for each draft, and the same for all that render with it.
  pub fn counted(&self, text: &Signal<String>) -> Option<Memo<Option<Counted>>> {
    let Slash(commands) = self.slash.clone()?;
    let mut looks = self.looks();
    if let Some((_, counted)) = looks.counted.as_ref().filter(|(of, _)| *of == text.id()) {
      return Some(counted.clone());
    }
    let own = text.clone();
    let counted = Memo::new(move || {
      own.with(|text| {
        let counts = commands.counts(text)?;
        Some(Counted::of(text, counts))
      })
    });
    looks.counted = Some((text.id(), counted.clone()));
    Some(counted)
  }

  pub fn counted_in_render(&self, text: &Signal<String>) -> Option<Counted> {
    self.counted(text)?.get()
  }

  pub fn can_go(&self, text: &Signal<String>) -> bool {
    let counted = self.counted(text).and_then(|counted| counted.get());
    counted.is_none_or(|counted| counted.can_go)
  }

  pub fn why_not(&self, ctx: &mut Ctx, counts: &Counts) -> Option<Arc<str>> {
    let Slash(commands) = self.slash.as_ref().filter(|_| !counts.is_possible)?;
    commands.why_not(ctx, &counts.id)
  }

  fn that_is_not_possible(&self, text: &Signal<String>) -> Option<Word> {
    let counts = self.counted(text)?.get()?.counts;
    text.with_untracked(|text| {
      let at = slash::begins_at(text).filter(|_| !counts.is_possible)?;
      let letters = &text[at + slash::SIGN.len_utf8()..counts.until_byte];
      Some(Word {
        with_sign: at..counts.until_byte,
        letters: letters.to_owned(),
      })
    })
  }

  pub fn says_why_not(&self, text: &Signal<String>) {
    let Some(word) = self.that_is_not_possible(text) else {
      return;
    };
    self.looks().text = Some(text.clone());
    self.looks_for(Some((Sign::Command, word)), None, true);
    if let Some(goes_on) = &mut self.looks().goes_on {
      goes_on.only_says_why_not = true;
    }
  }

  pub fn enters_if_nothing_is_found(&self, enters: Arc<dyn Fn() + Send + Sync>) {
    self.looks().enters = Some(enters);
  }

  fn word_at(&self, text: &str, caret: usize, behind: Option<usize>) -> Option<(Sign, Word)> {
    let command = self
      .slash
      .as_ref()
      .and_then(|_| slash::name_at(text, caret, behind))
      .map(|word| (Sign::Command, word));
    command.or_else(|| {
      let word = word_at(text, caret)?;
      let in_page = mentions(text, 0)
        .into_iter()
        .any(|(at, what)| matches!(what, Mention::Page(_)) && at.contains(&word.with_sign.start));
      (!in_page).then_some((Sign::File, word))
    })
  }

  /// lurq tells of an edit before it is made, and of the caret only once all is laid out.
  pub fn hears_edit(&self, event: &TextInputEvent) {
    let selection = self.field.selection();
    let Ok(selection) = selection else { return };
    let selected = selection.range();
    let after = &*event.new_value;
    let caret = caret_after(event, &selected);
    let new = after.get(selected.start..caret).unwrap_or_default();
    let is_begun_now = slash::begins_at(after).is_some_and(|at| (selected.start..caret).contains(&at));
    let behind = match is_begun_now {
      true => Some(after.len() - caret),
      false => self.behind(),
    };
    let found = self.word_at(after, caret, behind);
    let begins = {
      let mut looks = self.looks();
      let is_a_sign_again = match looks.dismissed {
        Some(Sign::File) => new.contains('@'),
        Some(Sign::Command) => new.contains(slash::SIGN),
        None => false,
      };
      if is_a_sign_again {
        looks.dismissed = None;
      }
      looks.text = Some(event.value.clone());
      let sign = found.as_ref().map(|(sign, _)| *sign);
      let goes_on = |last: char| goes_on_a_name(last) || sign == Some(Sign::Command) && matches!(last, ':' | '.');
      is_by_hand(&event.keyboard) && looks.dismissed != sign && new.ends_with(goes_on)
    };
    self.looks_for(found, behind, begins);
  }

  /// Once for each edit, for it goes on from the one before.
  pub fn how(&self, event: &TextInputEvent) -> How {
    let selected = self.field.selection().ok().map(|selection| selection.range());
    let before = event.value.with_untracked(String::len);
    let (now, keyboard) = (Instant::now(), &event.keyboard);
    let typed = selected.clone().and_then(|selected| {
      Some(Typed {
        does: does(keyboard, &selected)?,
        until: caret_after(event, &selected),
        at: now,
      })
    });
    let does = typed.as_ref().map(|typed| typed.does);
    let typed_before = std::mem::replace(&mut self.looks().typed_last, typed);
    match (keyboard.edit_command(), selected) {
      (Some(EditCommand::Undo | EditCommand::Redo), _) => How::BringsBack,
      (_, None) => How::Writes {
        in_place_of: 0..before,
        goes_on_typing: false,
      },
      (_, Some(selected)) => {
        let caret = caret_after(event, &selected);
        let end = (before + caret).saturating_sub(event.new_value.len());
        let goes_on = |typed: Typed| {
          Some(typed.does) == does && typed.until == selected.start && now.duration_since(typed.at) < PAUSE
        };
        How::Writes {
          goes_on_typing: selected.is_empty() && typed_before.is_some_and(goes_on),
          in_place_of: selected.start.min(caret)..end,
        }
      }
    }
  }

  pub fn tells_of_edit(&self, event: &TextInputEvent, how: How) {
    let Some(Slash(commands)) = &self.slash else { return };
    event.value.with_untracked(|before| {
      commands.hears_edit(&Edit {
        before,
        after: &event.new_value,
        how,
      });
    });
  }

  pub fn hears_caret(&self, caret: &CaretInfo) {
    let text = {
      let mut looks = self.looks();
      let stands_behind = |typed: &mut Typed| caret.selected().is_none() && caret.selection.caret == typed.until;
      looks.typed_last.take_if(|typed| !stands_behind(typed));
      looks.goes_on.as_ref().and(looks.text.clone())
    };
    let Some(text) = text else { return };
    let behind = self.behind();
    let found = match caret.selected() {
      None => text.with_untracked(|text| self.word_at(text, caret.selection.caret, behind)),
      Some(_) => None,
    };
    self.looks_for(found, behind, false);
  }

  fn behind(&self) -> Option<usize> {
    let looks = self.looks();
    looks.goes_on.as_ref().and_then(|goes_on| goes_on.stood_behind_the_sign)
  }

  fn looks_for(&self, found: Option<(Sign, Word)>, behind: Option<usize>, begins: bool) {
    let goes_on = {
      let looks = self.looks();
      let is_same = |(sign, word): &(Sign, Word)| {
        let before = looks.goes_on.as_ref();
        before.is_some_and(|before| before.is_the_same(*sign, word))
      };
      found.as_ref().is_some_and(is_same)
    };
    if !goes_on {
      self.ends();
    }
    let Some((sign, word)) = found.filter(|_| begins || goes_on) else {
      return;
    };
    let letters: Arc<str> = word.letters.as_str().into();
    let is_asked = {
      let mut looks = self.looks();
      let before = looks.goes_on.as_ref();
      let is_asked = before.is_some_and(|before| before.word.letters == word.letters);
      let behind = behind.filter(|_| sign == Sign::Command);
      looks.goes_on = Some(GoesOn {
        is_shown: before.is_some_and(|before| before.is_shown),
        enter_waits: is_asked && before.is_some_and(|before| before.enter_waits),
        stood_behind_the_sign: behind,
        only_says_why_not: false,
        sign,
        word,
      });
      looks.stood_behind_the_sign = behind;
      is_asked
    };
    match sign {
      Sign::File if !is_asked => (self.on_press)(Press::LooksFor(Some(letters))),
      Sign::File => {}
      Sign::Command => {
        if let (false, Some(Slash(commands))) = (goes_on, &self.slash) {
          commands.looks_again();
        }
        set(&self.letters_of_command, Some(letters));
      }
    }
  }

  fn answer(&self, sign: Sign) -> Option<Answer> {
    match sign {
      Sign::File => self.names.get_untracked().map(|names| Answer {
        // While more is read, nothing found means nothing yet.
        is_shown: !names.files.is_empty() || !names.is_reading,
        // Of files the first ones that were read are as good as all.
        is_reading: false,
        first: names.files.first().cloned().map(Chosen::File),
        letters: names.letters,
      }),
      Sign::Command => self.looks().drawn_last.as_ref().map(|(letters, offers)| Answer {
        letters: letters.clone(),
        is_shown: offers.has_something(),
        is_reading: offers.is_reading,
        first: offers.first().cloned().map(Chosen::Command),
      }),
    }
  }

  fn is_answered(&self) {
    let Some(sign) = self.looks().goes_on.as_ref().map(|goes_on| goes_on.sign) else {
      return;
    };
    let (answer, lets_enter_act) = (self.answer(sign), self.lets_enter_act());
    let mut looks = self.looks();
    let Some(goes_on) = &mut looks.goes_on else { return };
    goes_on.enter_waits &= lets_enter_act;
    let is_shown = answer.as_ref().is_some_and(|answer| answer.is_shown);
    let was_shown = std::mem::replace(&mut goes_on.is_shown, is_shown);
    let is_it = |answer: &Answer| !answer.is_reading && *answer.letters == *goes_on.word.letters;
    let is_waited_for = goes_on.enter_waits && answer.as_ref().is_some_and(is_it);
    let only_says_why_not = goes_on.only_says_why_not;
    let enters = looks.enters.clone();
    drop(looks);
    match answer.and_then(|answer| answer.first) {
      Some(_) if only_says_why_not => self.ends(),
      Some(first) if is_waited_for => self.takes(&first),
      None if is_waited_for && !is_shown && sign == Sign::Command => {
        self.ends();
        enters.iter().for_each(|enters| enters());
      }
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
    let goes_on = {
      let looks = self.looks();
      looks.goes_on.as_ref().map(|goes_on| (goes_on.sign, goes_on.is_shown))
    };
    let Some((sign, is_shown)) = goes_on.filter(|_| is_plain && is_free) else {
      return;
    };
    let mut is_for_the_box = !is_shown;
    match &*event.key {
      "Escape" => {
        self.looks().dismissed = Some(sign);
        self.ends();
      }
      // Whether it is a command or a path is known only with the list.
      "Enter" if !is_shown && sign == Sign::Command && self.awaits_the_list() => {
        self.waits_with_enter();
        is_for_the_box = false;
      }
      _ if !is_shown => {}
      "Enter" if sign == Sign::Command && self.has_only_what_is_not_possible() => {}
      "Enter" | "Tab" => self.takes_the_marked(sign),
      _ if self.keys.key_down(event) => {}
      _ => return,
    }
    // What is not to be seen yet takes no key from the box.
    if is_for_the_box {
      return;
    }
    event.stop_propagation();
    event.prevent_default();
  }

  fn has_only_what_is_not_possible(&self) -> bool {
    let text = self.looks().text.clone();
    self.keys.active().is_none() && text.is_some_and(|text| self.that_is_not_possible(&text).is_some())
  }

  fn awaits_the_list(&self) -> bool {
    let is_reading = self.answer(Sign::Command).is_some_and(|answer| answer.is_reading);
    is_reading || self.awaits_these_letters(Sign::Command)
  }

  fn awaits_these_letters(&self, sign: Sign) -> bool {
    let answered = self.answer(sign).map(|answer| answer.letters);
    let looks = self.looks();
    let letters = looks.goes_on.as_ref().map(|goes_on| &*goes_on.word.letters);
    letters != Some(answered.as_deref().unwrap_or_default())
  }

  fn lets_enter_act(&self) -> bool {
    let slash = self.slash.as_ref();
    slash.is_none_or(|Slash(commands)| commands.lets_enter_act())
  }

  fn waits_with_enter(&self) {
    if !self.lets_enter_act() {
      return;
    }
    if let Some(goes_on) = &mut self.looks().goes_on {
      goes_on.enter_waits = true;
    }
  }

  fn takes_the_marked(&self, sign: Sign) {
    if self.awaits_these_letters(sign) {
      return self.waits_with_enter();
    }
    let marked = self.keys.active();
    match sign {
      Sign::File => {
        let names = self.names.get_untracked().unwrap_or_default();
        match names.files.get(marked.unwrap_or_default()) {
          Some(named) => self.takes_file(named),
          None => self.ends(),
        }
      }
      Sign::Command => {
        let Some((letters, offers)) = self.looks().drawn_last.clone() else {
          return;
        };
        let rows = command_menu::rows(&offers, &letters, &self.unfolded);
        match marked.and_then(|marked| rows.get(marked)) {
          Some(Row::Command { command, .. }) if command.takes == Takes::Acts && !self.lets_enter_act() => {}
          Some(Row::Command { command, .. }) => self.takes_command(command),
          Some(Row::More(hides)) => self.unfolded.shows_more(&letters, hides),
          None => self.ends(),
        }
      }
    }
  }

  fn takes(&self, chosen: &Chosen) {
    match chosen {
      Chosen::File(named) => self.takes_file(named),
      Chosen::Command(command) => self.takes_command(command),
    }
  }

  fn takes_file(&self, named: &Named) {
    let text = self.looks().text.clone();
    self.ends();
    let (Some(text), Ok(selection)) = (text, self.field.selection()) else {
      return;
    };
    let text = text.get_untracked();
    let Some(Word { with_sign, .. }) = word_at(&text, selection.caret) else {
      return;
    };
    let end = with_space(&text, with_sign.end).unwrap_or(with_sign.end);
    if self.field.select(with_sign.start, end).is_ok() {
      let name = written(&named.path, named.is_folder);
      // An input method that still composes keeps the field to itself.
      let _ = self.field.replace_selection(&format!("{name} "));
    }
  }

  /// `false` where an input method composes, for the field is its own then.
  pub fn takes_suggestion(&self, end: usize, rest: &str) -> bool {
    self.field.select(end, end).is_ok() && self.field.replace_selection(rest).is_ok()
  }

  fn takes_command(&self, command: &Command) {
    let (text, behind) = {
      let looks = self.looks();
      (looks.text.clone(), looks.stood_behind_the_sign)
    };
    self.ends();
    let (Some(text), Ok(selection)) = (text, self.field.selection()) else {
      return;
    };
    let text = text.get_untracked();
    if let Some(Word { with_sign, .. }) = slash::name_at(&text, selection.caret, behind) {
      let has_own_space = behind.is_none() || command.takes == Takes::Stands;
      let end = with_space(&text, with_sign.end).filter(|_| has_own_space);
      let place = with_sign.start..end.unwrap_or(with_sign.end);
      self.puts(&text, place, command.takes, &command.id, &command.name);
    }
  }

  pub fn has_acted(&self, text: &Signal<String>) -> bool {
    if !self.lets_enter_act() {
      return false;
    }
    let counted = self.counted(text).and_then(|counted| counted.get());
    let Some(Counted { counts, can_go: true }) = counted.filter(Counted::acts) else {
      return false;
    };
    let text = text.get_untracked();
    if let Some(at) = slash::begins_at(&text) {
      let end = with_space(&text, counts.until_byte).unwrap_or(counts.until_byte);
      self.ends();
      self.puts(&text, at..end, counts.takes, &counts.id, "");
    }
    true
  }

  /// As one edit, which Ctrl+Z takes back. Where an input method composes nothing happens, for the field is its own then.
  fn puts(&self, text: &str, place: Range<usize>, takes: Takes, id: &Arc<str>, name: &str) {
    let Some(Slash(commands)) = &self.slash else { return };
    let has_words = !text[place.end..].trim().is_empty();
    if self.field.select(place.start, place.end).is_err() {
      return;
    }
    match takes {
      Takes::Stands => {
        let _ = self.field.replace_selection(&format!("{}{name} ", slash::SIGN));
        commands.is_taken(id);
      }
      Takes::Acts => {
        let _ = self.field.replace_selection("");
        commands.is_taken(id);
      }
      Takes::Becomes => {
        let gap = if has_words { "\n\n" } else { "" };
        let _ = self.field.replace_selection(&format!("{}{gap}", commands.becomes(id)));
      }
    }
  }

  pub fn ends(&self) {
    let was_looking = {
      let mut looks = self.looks();
      looks.drawn_last = None;
      looks.goes_on.take().map(|goes_on| goes_on.sign)
    };
    self.handle.close();
    match was_looking {
      Some(Sign::File) => (self.on_press)(Press::LooksFor(None)),
      Some(Sign::Command) => {
        set(&self.letters_of_command, None);
        self.unfolded.forget();
      }
      None => {}
    }
  }

  fn looks(&self) -> MutexGuard<'_, Looks> {
    self.looks.lock().unwrap_or_else(PoisonError::into_inner)
  }

  pub fn in_blue(&self) -> impl Fn(&str) -> InputTokens + Send + Sync + use<> {
    let slash = self.slash.clone();
    move |text| {
      let counts = slash.as_ref().and_then(|Slash(commands)| commands.counts(text));
      let command = counts.and_then(|counts| Some(slash::begins_at(text)?..counts.until_byte));
      let behind = command.as_ref().map_or(0, |command| command.end);
      let blue = InputTokenStyle::new(Shade::Link, Color::new(0, 0, 0, 0));
      let all = command
        .into_iter()
        .chain(mentions(text, behind).into_iter().map(|(at, _)| at));
      let all = all.map(|name| InputToken::new(name, blue.clone())).collect();
      InputTokens::new(text, all).expect("names follow one another, each within its line")
    }
  }
}

fn does(keyboard: &KeyboardEvent, selected: &Range<usize>) -> Option<Does> {
  let has_other = keyboard.ctrl || keyboard.alt || keyboard.meta;
  match &*keyboard.key {
    // Of what an input method writes the key is the text.
    "Backspace" | "Delete" if !keyboard.composing => {
      let deletes = match &*keyboard.key {
        "Delete" => Does::Delete,
        _ => Does::Backspace,
      };
      (selected.is_empty() && !has_other).then_some(deletes)
    }
    _ => is_by_hand(keyboard).then_some(Does::Insert),
  }
}

fn is_by_hand(keyboard: &KeyboardEvent) -> bool {
  let is_command = keyboard.ctrl || keyboard.meta || keyboard.edit_command().is_some();
  !is_command && !matches!(&*keyboard.code, "Paste" | "InsertText")
}

fn caret_after(event: &TextInputEvent, selected: &Range<usize>) -> usize {
  let before = event.value.with_untracked(String::len);
  match &*event.keyboard.key {
    // Of what an input method writes the key is the text.
    "Delete" if !event.keyboard.composing => selected.start,
    _ => (event.new_value.len() + selected.end).saturating_sub(before),
  }
}

fn with_space(text: &str, end: usize) -> Option<usize> {
  text[end..].starts_with(' ').then_some(end + 1)
}

/// With what ends a sentence no menu opens over a name that has long been there.
fn goes_on_a_name(sign: char) -> bool {
  sign.is_alphanumeric() || matches!(sign, '@' | '"' | '/' | '\\' | '_' | '-' | '~' | '+' | '#' | '$')
}

struct Found {
  naming: Naming,
  hears_answer: Timeout,
  on_file: Arc<dyn Fn(&Named) + Send + Sync>,
  on_command: Arc<dyn Fn(&Command) + Send + Sync>,
  resized: Signal<f32>,
  _measuring: RectObserver,
}

impl Component for Found {
  type Props = Naming;

  fn create(ctx: &mut Ctx) -> Self {
    let naming = ctx.props::<Naming>().clone();
    let (hears, takes, takes_command) = (naming.clone(), naming.clone(), naming.clone());
    let resized = Signal::new(0.0);
    let measuring = naming.anchor().add_rect_observer_before_paint({
      let resized = resized.clone();
      move |anchor| set(&resized, anchor.width)
    });
    Self {
      naming,
      hears_answer: ctx.create_timeout(Duration::ZERO, move || hears.is_answered()),
      on_file: Arc::new(move |named| takes.takes_file(named)),
      on_command: Arc::new(move |command| takes_command.takes_command(command)),
      resized,
      _measuring: measuring,
    }
  }

  fn on_unmounted(&self) {
    self.naming.ends();
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Naming {
      id_of_files,
      id_of_commands,
      names,
      slash,
      letters_of_command,
      unfolded,
      handle,
      keys,
      looks,
      ..
    } = &self.naming;
    let (names, letters) = (names.get().unwrap_or_default(), letters_of_command.get());
    // What is offered is known only here, and what follows from it is written, which no render may do.
    self.hears_answer.restart();
    let offered = letters.zip(slash.as_ref()).map(|(letters, Slash(commands))| {
      let offers = commands.offers(ctx, &letters);
      (letters, offers)
    });
    if offered.is_some() {
      looks
        .lock()
        .unwrap_or_else(PoisonError::into_inner)
        .drawn_last
        .clone_from(&offered);
    }
    if !handle.is_open() {
      // With its keys, or they would be on the same line again when the same letters are typed the next time.
      return menu(handle).leaves_focus(keys);
    }
    match offered {
      Some((letters, offers)) => {
        // It tells of a change only, and this one can have come with another draft into a box that is there already.
        self.resized.get();
        let shown = Shown {
          letters,
          offers,
          unfolded: unfolded.clone(),
          room_of_the_box: handle.button().width(),
        };
        command_menu(ctx, id_of_commands, handle, keys, &shown, &self.on_command)
      }
      None => file_menu(ctx, id_of_files, handle, keys, &names, &self.on_file),
    }
  }
}
