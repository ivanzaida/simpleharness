use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use lurq::core::{Effect, Signal};
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Refusal;
use simpleharness_link::terminal::{Answer, Input, Runs, Shell, Size, Terminal, TerminalId, Wish};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::signals::{set, until};
use simpleharness_ui::terminal::{Closes, Does, Screen};
use tokio::runtime::Handle;
use tokio::sync::Notify;
use tokio_util::task::AbortOnDropHandle;

use crate::known::connection::refusal;
use crate::known::{Connection, Known, OpenChat, lock};
use crate::place::{Dialogs, Pane, Places, Side};
use crate::side::browser::HasKeyboard;
use crate::web::keyboard::Keyboard;

const PAUSE: Duration = Duration::from_secs(1);
/// Until the tab was there once nobody knows how much room it has.
const USUAL: Size = Size { columns: 80, rows: 24 };

#[derive(Clone)]
pub struct Terminals(Arc<Inner>);

struct Inner {
  known: Known,
  side: Side,
  places: Places,
  dialogs: Dialogs,
  keys: Keys,
  clock: Clock,
  runtime: Handle,
  of_chats: Mutex<HashMap<u64, Arc<OfChat>>>,
  looking: Mutex<Option<Looking>>,
  rules: Mutex<Vec<Effect>>,
  closes: Arc<()>,
  why_not_closed: Signal<Option<Told>>,
}

pub struct OfChat {
  chat: OpenChat,
  screen: Signal<Screen>,
  refused: Signal<Option<Told>>,
  closing: Signal<Option<Runs>>,
  /// The answer that something runs can be here before the news of it, and what was told earlier says nothing against it.
  has_told_that_it_runs: AtomicBool,
  times_kept: AtomicU64,
  size: Mutex<Option<Size>>,
  tab: Mutex<Tab>,
  is_starting: AtomicBool,
  /// What is typed while one is asked for, and goes only to the one that comes of it.
  early: Mutex<Option<Vec<Input>>>,
  /// What the runner tells meanwhile comes of this, and the answer says what becomes of the tab.
  is_leaving: AtomicBool,
  has_focus: AtomicBool,
  keyboard: Keyboard,
  led: Signal<u64>,
  led_before: AtomicU64,
  scrolls: Notify,
  told_anew: AtomicU64,
}

#[derive(Default)]
enum Tab {
  #[default]
  Gone,
  /// The chat stays as it is in this window as long as its terminal has a tab.
  Opens(#[expect(dead_code, reason = "only held")] Arc<()>),
  Shows(#[expect(dead_code, reason = "only held")] Arc<()>),
}

#[derive(Clone, Copy, PartialEq, Eq)]
struct LooksAt {
  identity: u64,
  chat: ChatId,
  terminal: TerminalId,
  told_anew: u64,
}

struct Looking {
  at: LooksAt,
  _asking: AbortOnDropHandle<()>,
}

impl HasKeyboard for OfChat {
  fn keyboard(&self) -> &Keyboard {
    &self.keyboard
  }

  fn asks_before_it_closes(&self) -> bool {
    self.closing.with(Option::is_some)
  }

  fn leads_the_keyboard_to_the_question(&self) {
    self.leads_the_keyboard_here();
  }
}

impl OfChat {
  fn new(chat: &OpenChat) -> Self {
    Self {
      chat: chat.clone(),
      screen: Signal::new(Screen::default()),
      refused: Signal::new(None),
      closing: Signal::new(None),
      has_told_that_it_runs: AtomicBool::new(false),
      times_kept: AtomicU64::new(0),
      size: Mutex::default(),
      tab: Mutex::default(),
      is_starting: AtomicBool::new(false),
      early: Mutex::default(),
      is_leaving: AtomicBool::new(false),
      has_focus: AtomicBool::new(false),
      keyboard: Keyboard::default(),
      led: Signal::new(0),
      led_before: AtomicU64::new(0),
      scrolls: Notify::new(),
      told_anew: AtomicU64::new(0),
    }
  }

  pub fn screen(&self) -> &Signal<Screen> {
    &self.screen
  }

  pub fn refused(&self) -> &Signal<Option<Told>> {
    &self.refused
  }

  pub fn closing(&self) -> &Signal<Option<Runs>> {
    &self.closing
  }

  /// Once for each time that it is asked for. Whoever reads this in `render` renders with each.
  pub fn is_led(&self) -> Option<u64> {
    let led = self.led.get();
    (self.led_before.swap(led, Ordering::Relaxed) != led).then_some(led)
  }

  pub fn has_the_focus(&self, has: bool) {
    self.has_focus.store(has, Ordering::Relaxed);
  }

  fn leads_the_keyboard_here(&self) {
    self.keyboard.comes_into_the_pane();
    self.led.update(|led| *led += 1);
  }

  fn has_a_tab(&self) -> bool {
    !matches!(*lock(&self.tab), Tab::Gone)
  }

  fn opens_a_tab(&self) {
    let mut tab = lock(&self.tab);
    if matches!(*tab, Tab::Gone) {
      *tab = Tab::Opens(self.chat.keep_open());
    }
  }

  fn keeps_what_is_typed(&self) {
    lock(&self.early).get_or_insert_default();
  }

  /// Whether there was something.
  fn forgets_what_was_typed(&self) -> bool {
    lock(&self.early).take().is_some_and(|typed| !typed.is_empty())
  }

  fn has_no_tab_any_more(&self) {
    let before = std::mem::take(&mut *lock(&self.tab));
    drop(before);
    self.forgets_what_was_typed();
    self.closing.set(None);
    set(&self.refused, None);
    self.screen.set(Screen::default());
    self.has_the_focus(false);
  }
}

impl Terminals {
  pub(crate) fn new(
    known: &Known,
    (side, places, dialogs): (&Side, &Places, &Dialogs),
    keys: &Keys,
    clock: Clock,
    runtime: Handle,
  ) -> Self {
    let terminals = Self(Arc::new(Inner {
      known: known.clone(),
      side: side.clone(),
      places: places.clone(),
      dialogs: dialogs.clone(),
      keys: keys.clone(),
      clock,
      runtime,
      of_chats: Mutex::default(),
      looking: Mutex::default(),
      rules: Mutex::default(),
      closes: Arc::default(),
      why_not_closed: Signal::new(None),
    }));
    let go_with_the_runner = {
      let (terminals, all) = (Arc::downgrade(&terminals.0), known.terminals().all().clone());
      Effect::new(move || {
        all.with(|_| ());
        if let Some(terminals) = terminals.upgrade().map(Self) {
          terminals.all_of_chats().iter().for_each(|own| terminals.settles(own));
        }
      })
    };
    let looks = {
      let (terminals, known) = (Arc::downgrade(&terminals.0), known.clone());
      let opened = side.opened().clone();
      Effect::new(move || {
        let (chat, is_in_front) = (
          known.shown().get(),
          opened.with(|opened| opened.shown() == Some(&Pane::Terminal)),
        );
        let (number, all) = (chat.number.get(), known.terminals().all().get());
        let told_anew = known.terminals().times_told_anew().get();
        let is_there = known.connection().with(|connection| *connection == Connection::There);
        let there = number.and_then(|number| Some((number, all.get(&number)?.id)));
        let at = there
          .filter(|_| is_in_front && is_there)
          .map(|(number, terminal)| LooksAt {
            identity: chat.identity,
            chat: number,
            terminal,
            told_anew,
          });
        if let Some(terminals) = terminals.upgrade().map(Self) {
          terminals.asks_only_in_front(is_in_front.then_some(chat.identity));
          terminals.looks_at(at);
        }
      })
    };
    lock(&terminals.0.rules).extend([go_with_the_runner, looks]);
    side.asks_whether_terminal_has_the_keys({
      let terminals = Arc::downgrade(&terminals.0);
      move || {
        let terminals = terminals.upgrade().map(Self);
        terminals.is_some_and(|terminals| terminals.has_the_keys(&terminals.0.known.shown().get_untracked()))
      }
    });
    terminals
  }

  pub(crate) fn why_not_closed(&self) -> &Signal<Option<Told>> {
    &self.0.why_not_closed
  }

  /// `None` while somebody still has what this gave before.
  pub(crate) fn looked_into_once(&self) -> Option<Arc<()>> {
    let closes = &self.0.closes;
    (Arc::strong_count(closes) == 1).then(|| closes.clone())
  }

  pub fn of(&self, chat: &OpenChat) -> Arc<OfChat> {
    let mut of_chats = lock(&self.0.of_chats);
    if let Some(own) = of_chats.get(&chat.identity) {
      return own.clone();
    }
    of_chats.retain(|_, own| Arc::strong_count(own) > 1 || own.has_a_tab());
    let own = Arc::new(OfChat::new(chat));
    of_chats.insert(chat.identity, own.clone());
    own
  }

  fn known_of(&self, chat: &OpenChat) -> Option<Arc<OfChat>> {
    lock(&self.0.of_chats).get(&chat.identity).cloned()
  }

  fn all_of_chats(&self) -> Vec<Arc<OfChat>> {
    lock(&self.0.of_chats).values().cloned().collect()
  }

  fn there(&self, own: &OfChat) -> Option<Arc<Terminal>> {
    let number = own.chat.number.get_untracked()?;
    self
      .0
      .known
      .terminals()
      .all()
      .with_untracked(|all| all.get(&number).cloned())
  }

  pub fn opens(&self, chat: &OpenChat) {
    let own = self.of(chat);
    own.opens_a_tab();
    own.leads_the_keyboard_here();
    self.settles(&own);
    self.starts_if_there_is_none(&own);
  }

  pub fn does(&self, own: &Arc<OfChat>, does: Does) {
    let to_it = |wish: fn(TerminalId) -> Wish| {
      if let (Some(chat), Some(there)) = (own.chat.number.get_untracked(), self.there(own)) {
        self.tells(chat, wish(there.id));
      }
    };
    match does {
      Does::Fits(size) => {
        *lock(&own.size) = Some(size);
        match (own.chat.number.get_untracked(), self.there(own)) {
          (Some(chat), Some(there)) => {
            let terminal = there.id;
            self.tells(chat, Wish::Resize { terminal, size });
          }
          _ if own.refused.with_untracked(Option::is_none) => self.starts_if_there_is_none(own),
          _ => {}
        }
      }
      Does::Types(input) => {
        let mut early = lock(&own.early);
        if let Some(typed) = &mut *early {
          typed.push(input);
        } else if let Some((chat, there)) = own.chat.number.get_untracked().zip(self.there(own)) {
          let terminal = there.id;
          self.tells(chat, Wish::Type { terminal, input });
        }
      }
      Does::Looks => own.scrolls.notify_one(),
      Does::TakeOver => to_it(Wish::TakeOver),
      Does::GiveBack => to_it(Wish::GiveBack),
      Does::StartAgain => {
        own.leads_the_keyboard_here();
        self.starts(own);
      }
      Does::ToBackground => self.to_background(own, false),
      Does::Closes(Closes::InBackground) => self.to_background(own, true),
      Does::Closes(Closes::Keep) => {
        own.times_kept.fetch_add(1, Ordering::Relaxed);
        own.closing.set(None);
      }
      Does::Closes(Closes::AndEnds) => self.ends(own, true),
    }
  }

  fn tells(&self, chat: ChatId, wish: Wish) {
    self
      .0
      .known
      .tells(simpleharness_link::messages::Ask::Terminal { chat, wish });
  }

  fn gives_what_was_typed(&self, own: &OfChat, chat: ChatId, to: &Terminal) {
    let mut early = lock(&own.early);
    let typed = early.take().unwrap_or_default();
    if matches!(to.shell, Shell::Works(_)) {
      for input in typed {
        let terminal = to.id;
        self.tells(chat, Wish::Type { terminal, input });
      }
    }
  }

  fn starts_if_there_is_none(&self, own: &Arc<OfChat>) {
    if own.has_a_tab() && self.there(own).is_none() {
      self.starts(own);
    }
  }

  fn starts(&self, own: &Arc<OfChat>) {
    let Some(size) = *lock(&own.size) else { return };
    own.keeps_what_is_typed();
    if own.is_starting.swap(true, Ordering::Relaxed) {
      return;
    }
    set(&own.refused, None);
    let (terminals, own) = (Arc::downgrade(&self.0), own.clone());
    let (known, starts) = (self.0.known.clone(), self.0.known.terminals().starts());
    self.0.known.spawn(async move {
      let _starts = starts;
      let opened = async {
        let chat = own.chat.begin_unsaid().await?;
        Ok((chat, known.wishes(chat, Wish::Open(size)).await?))
      };
      let opened: Result<(ChatId, Answer), Refusal> = opened.await;
      own.is_starting.store(false, Ordering::Relaxed);
      let Some(terminals) = terminals.upgrade().map(Self) else {
        return;
      };
      match opened {
        Ok((chat, Answer::Opened(opened))) => {
          let now = *lock(&own.size);
          if !own.has_a_tab() {
            let close = Wish::Close {
              terminal: opened.id,
              even_if_it_runs: true,
            };
            terminals.tells(chat, close);
          } else if let Some(now) = now.filter(|now| *now != size) {
            let terminal = opened.id;
            terminals.tells(chat, Wish::Resize { terminal, size: now });
          }
          terminals.gives_what_was_typed(&own, chat, &opened);
        }
        Ok(_) => _ = own.forgets_what_was_typed(),
        Err(why) => {
          own.forgets_what_was_typed();
          if own.has_a_tab() {
            own.refused.set(Some(why.told));
          }
        }
      }
    });
  }

  pub fn closes(&self, chat: &OpenChat) {
    let own = self.of(chat);
    if own.closing.with_untracked(Option::is_some) {
      own.leads_the_keyboard_here();
      return;
    }
    self.ends(&own, false);
  }

  fn ends(&self, own: &Arc<OfChat>, even_if_it_runs: bool) {
    let there = own.chat.number.get_untracked().zip(self.there(own));
    let Some((chat, there)) = there else {
      self.goes_by_a_press(own, None);
      return;
    };
    let close = Wish::Close {
      terminal: there.id,
      even_if_it_runs,
    };
    let times_kept = own.times_kept.load(Ordering::Relaxed);
    self.leaves(own, chat, close, move |terminals, own, answer| match answer {
      Answer::StillRuns(_) if own.times_kept.load(Ordering::Relaxed) != times_kept => {}
      Answer::StillRuns(runs) => terminals.asks_before(own, runs),
      _ => terminals.goes_by_a_press(own, None),
    });
  }

  fn to_background(&self, own: &Arc<OfChat>, closes: bool) {
    let there = own.chat.number.get_untracked().zip(self.there(own));
    let Some((chat, there)) = there else { return };
    let moves = Wish::ToBackground {
      terminal: there.id,
      closes,
    };
    if !closes && !own.is_leaving.load(Ordering::Relaxed) {
      own.keeps_what_is_typed();
    }
    self.leaves(own, chat, moves, move |terminals, own, answer| match answer {
      Answer::InBackground {
        task: Some(task),
        begun,
        ..
      } if closes => terminals.goes_by_a_press(own, Some(Pane::of_task(task, begun))),
      Answer::InBackground {
        task: Some(task),
        begun,
        begins: Some(begins),
      } => {
        terminals.gives_what_was_typed(own, chat, &begins);
        terminals
          .0
          .side
          .has_a_new_task(own.chat.here(), Pane::of_task(task, begun));
      }
      // Nothing runs in it any more.
      Answer::InBackground { .. } if closes => terminals.ends(own, false),
      _ => {
        if own.forgets_what_was_typed() {
          let why = refusal(told!("terminal_of_window.typed_for_nothing"));
          own.chat.refused.set(Some(why.into()));
        }
      }
    });
  }

  fn leaves(
    &self,
    own: &Arc<OfChat>,
    chat: ChatId,
    wish: Wish,
    then: impl FnOnce(&Self, &Arc<OfChat>, Answer) + Send + 'static,
  ) {
    if own.is_leaving.swap(true, Ordering::Relaxed) {
      return;
    }
    let (terminals, own, known) = (Arc::downgrade(&self.0), own.clone(), self.0.known.clone());
    let begins = matches!(wish, Wish::BringBack { .. } | Wish::ToBackground { closes: false, .. });
    let starts = begins.then(|| known.terminals().starts());
    self.0.known.spawn(async move {
      let answer = known.wishes(chat, wish).await;
      drop(starts);
      own.is_leaving.store(false, Ordering::Relaxed);
      let Some(terminals) = terminals.upgrade().map(Self) else {
        return;
      };
      match answer {
        Ok(answer) => then(&terminals, &own, answer),
        Err(mut why) => {
          own.closing.set(None);
          if own.forgets_what_was_typed() {
            why.told = told!("terminal_of_window.typed_for_nothing_why", why = why.told.whole());
          }
          own.chat.refused.set(Some(why.into()));
        }
      }
      terminals.settles(&own);
    });
  }

  fn asks_before(&self, own: &OfChat, runs: Runs) {
    if self.0.side.is_of(own.chat.here()) {
      self.0.side.goes_to(Pane::Terminal);
      own.has_told_that_it_runs.store(false, Ordering::Relaxed);
      own.closing.set(Some(runs));
    }
  }

  fn goes_by_a_press(&self, own: &OfChat, task: Option<Pane>) {
    if self.has_the_keys(&own.chat) {
      self.0.keys.have_lost_what_they_were_for();
    }
    let (side, here) = (&self.0.side, own.chat.here());
    if let Some(task) = task {
      side.opens_new_task_in(here, task);
    }
    side.closes_in(here, &Pane::Terminal);
    own.has_no_tab_any_more();
    if side.is_of(here) && !side.opened().get_untracked().is_open {
      self.0.places.to_message_box();
    }
  }

  pub fn brings_back(&self, chat: &OpenChat, task: u32) {
    let Some(number) = chat.number.get_untracked() else {
      return;
    };
    let own = self.of(chat);
    let size = lock(&own.size).unwrap_or(USUAL);
    let brings = Wish::BringBack { task, size };
    self.leaves(&own, number, brings, |terminals, own, answer| {
      if let Answer::Opened(_) = answer {
        own.closing.set(None);
        set(&own.refused, None);
        own.opens_a_tab();
        terminals.0.side.opens_in(own.chat.here(), Pane::Terminal);
        own.leads_the_keyboard_here();
      }
    });
  }

  /// With what the runner tells. Another window can have closed the terminal, and a new runner has none.
  fn settles(&self, own: &OfChat) {
    if own.is_leaving.load(Ordering::Relaxed) {
      return;
    }
    let there = self.there(own);
    let had_one = {
      let mut tab = lock(&own.tab);
      match (&*tab, &there) {
        (Tab::Opens(_), Some(_)) => {
          *tab = Tab::Shows(own.chat.keep_open());
          true
        }
        (Tab::Shows(_), _) => true,
        _ => false,
      }
    };
    let Some(there) = there else {
      if had_one && !own.is_starting.load(Ordering::Relaxed) {
        self.goes_by_itself(own);
      }
      return;
    };
    if own.closing.with_untracked(Option::is_some) {
      match &there.shell {
        Shell::Works(runs) if *runs != Runs::Nothing => {
          own.has_told_that_it_runs.store(true, Ordering::Relaxed);
          set(&own.closing, Some(runs.clone()));
        }
        Shell::Works(_) if !own.has_told_that_it_runs.load(Ordering::Relaxed) => {}
        _ => {
          let had_the_keys = self.has_the_keys(&own.chat);
          if had_the_keys && !self.is_below_a_dialog() {
            self.0.keys.have_lost_what_they_were_for();
          }
          own.closing.set(None);
          if had_the_keys {
            self.gives_the_keyboard_to_the_message_box();
          }
        }
      }
    }
  }

  fn goes_by_itself(&self, own: &OfChat) {
    let had_the_keys = self.has_the_keys(&own.chat);
    if had_the_keys && !self.is_below_a_dialog() {
      self.0.keys.have_lost_what_they_were_for();
    }
    self.0.side.closes_in(own.chat.here(), &Pane::Terminal);
    own.has_no_tab_any_more();
    if had_the_keys {
      // What is behind it nobody has pressed.
      self.gives_the_keyboard_to_the_message_box();
    }
  }

  fn is_below_a_dialog(&self) -> bool {
    self.0.dialogs.all().with_untracked(|all| !all.is_empty())
  }

  /// Not while a dialog has it: its Esc would not reach it any more.
  fn gives_the_keyboard_to_the_message_box(&self) {
    let places = self.0.places.clone();
    if !self.is_below_a_dialog() {
      places.to_message_box();
      return;
    }
    let dialogs = self.0.dialogs.clone();
    self.0.runtime.spawn(async move {
      until(dialogs.all(), |all| all.is_empty()).await;
      places.to_message_box();
    });
  }

  /// Whoever turns to something else does not want to close it now.
  fn asks_only_in_front(&self, identity: Option<u64>) {
    for own in self.all_of_chats() {
      if Some(own.chat.identity) != identity && own.closing.with_untracked(Option::is_some) {
        own.closing.set(None);
      }
    }
  }

  fn looks_at(&self, at: Option<LooksAt>) {
    let mut looking = lock(&self.0.looking);
    if looking.as_ref().map(|looking| looking.at) == at {
      return;
    }
    let own = at.and_then(|at| lock(&self.0.of_chats).get(&at.identity).cloned());
    let Some((at, own)) = at.zip(own) else {
      *looking = None;
      return;
    };
    let is_another = own.told_anew.swap(at.told_anew, Ordering::Relaxed) != at.told_anew;
    let asking = self.0.runtime.spawn(look(
      self.0.known.clone(),
      Arc::downgrade(&own),
      self.0.clock.clone(),
      at,
    ));
    *looking = Some(Looking {
      at,
      _asking: AbortOnDropHandle::new(asking),
    });
    drop(looking);
    if is_another {
      own.screen.set(Screen::default());
      if own.has_focus.load(Ordering::Relaxed) {
        own.leads_the_keyboard_here();
      }
    }
  }

  fn is_in_front_in(&self, chat: &OpenChat) -> bool {
    let shown = self.0.known.shown();
    let is_shown = shown.with_untracked(|shown| shown.identity == chat.identity) && self.0.places.are_shown();
    is_shown && self.0.side.is_of(chat.here()) && {
      let opened = self.0.side.opened();
      opened.with_untracked(|opened| opened.shown() == Some(&Pane::Terminal))
    }
  }

  fn has_the_keys(&self, chat: &OpenChat) -> bool {
    let own = self.known_of(chat);
    let has = |own: Arc<OfChat>| own.has_focus.load(Ordering::Relaxed) || own.keyboard.was_last_in_the_pane();
    own.is_some_and(has) && self.is_in_front_in(chat)
  }

  pub fn has_dismissed_the_question(&self, chat: &OpenChat) -> bool {
    let own = self.known_of(chat);
    let Some(own) = own.filter(|own| own.closing.with_untracked(Option::is_some)) else {
      return false;
    };
    self.does(&own, Does::Closes(Closes::Keep));
    own.leads_the_keyboard_here();
    true
  }

  pub fn leads_the_keyboard_into(&self, chat: &OpenChat) {
    self.of(chat).leads_the_keyboard_here();
  }

  pub fn keyboard_goes_on_in(&self, chat: &OpenChat) {
    if let Some(own) = self.known_of(chat) {
      own.keyboard.goes_on_in_the_chat();
    }
  }

  pub fn hears_a_press_at(&self, chat: &OpenChat, at: (f32, f32)) {
    if let Some(own) = self.known_of(chat) {
      own.keyboard.hears_a_press_at(at);
    }
  }
}

async fn look(known: Known, own: Weak<OfChat>, clock: Clock, at: LooksAt) {
  loop {
    let Some(own) = own.upgrade() else { return };
    let screen = own.screen.get_untracked();
    let look = screen.look(at.terminal);
    tokio::select! {
      answer = known.wishes(at.chat, Wish::Look(look)) => match answer {
        Ok(Answer::View(view)) => {
          screen.take(&look, *view);
          clock.gather().await;
        }
        Ok(_) => return,
        Err(_) => clock.after(PAUSE).await,
      },
      () = own.scrolls.notified() => {}
    }
  }
}
