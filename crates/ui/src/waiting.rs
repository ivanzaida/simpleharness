use std::collections::BTreeMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use lurq::app::App;
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::app::theme::IconSize;
use lurq::components::{self, Column};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::{ScrollState, ShrinkLimit};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::ButtonSize;
use simpleharness_link::later::Times;
use simpleharness_link::visible::written_out;

use crate::chat::Page;
use crate::clock::Clock;
use crate::controls::scrolled::WheelWithin;
use crate::controls::{icon_button, scroll, tip};
use crate::i18n::{Part, Words};
use crate::keys::{CTRL_ENTER, Keys};
use crate::motion::{OPENS, grows, unfolds};
use crate::pane::{begin, in_one_line, joined};
use crate::reply::{self, leads};
use crate::rows::{LEAST_OF_A_NAME, Tip, cut, noted};
use crate::signals::set;
use crate::theme::{Radius, Shade, Space, Type, height, icon};
use crate::woken::wide;
use crate::words;

const ALL: Dimension = Dimension::Pct(100.0);
/// With more than three a part of one more is seen, by which one knows that there are others.
const MOST: f32 = 3.5 * height::FIELD;
const READ_OUT: usize = 60;
const SYMBOL: f32 = 14.0;
const BUTTON: f32 = 28.0;
const RESTS: Duration = Duration::from_secs(2);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
  pub number: u64,
  pub agent: String,
  pub from: Option<Sender>,
  /// Empty if there are only pictures.
  pub words: String,
  pub pictures: usize,
  pub goes: Goes,
  pub can_go_now: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Sender {
  Chat(Arc<str>),
  Helper(Arc<str>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Goes {
  Now,
  OnceItHasAWorktree,
  AfterStep,
  AfterTurn {
    agent: String,
  },
  NotSent {
    why: Option<Arc<str>>,
  },
  /// Whether the agent has it can stay unsure until its turn ends.
  Asked {
    agent: String,
  },
  Planned {
    times: Times,
  },
  /// It was for a time that is over, in milliseconds since 1970, and somebody has to send it now.
  Missed {
    was_for: u64,
    why: Option<Missed>,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Missed {
  ComputerWasOff,
  Said(Arc<str>),
}

impl Goes {
  fn is_waiting(&self) -> bool {
    !matches!(self, Self::Planned { .. })
  }

  fn repeats(&self) -> bool {
    matches!(self, Self::Planned { times } if times.every.is_some())
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  SendNow,
  Change,
  Remove,
}

impl Press {
  fn name(self) -> &'static str {
    match self {
      Self::SendNow => "send",
      Self::Change => "change",
      Self::Remove => "remove",
    }
  }
}

/// Whoever hears it also says where the focus goes on.
pub type OnPress = Arc<dyn Fn(u64, Press) + Send + Sync>;

#[derive(Clone)]
pub struct Waiting {
  pub id: Arc<str>,
  pub messages: Arc<[Message]>,
  pub ctrl_enter_sends: Option<u64>,
  /// Not while the page that it stands on only comes to know what waits there.
  pub moves: bool,
  /// Made once, in `create`: a new one in each `render` would render all rows each time.
  pub on_press: OnPress,
  pub on_link: reply::OnPress,
}

impl PartialEq for Waiting {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.messages, self.ctrl_enter_sends) == (&other.id, &other.messages, other.ctrl_enter_sends)
      && self.moves == other.moves
      && Arc::ptr_eq(&self.on_press, &other.on_press)
      && Arc::ptr_eq(&self.on_link, &other.on_link)
  }
}

impl From<Waiting> for Element {
  fn from(waiting: Waiting) -> Self {
    Element::component_keyed::<Rows>(waiting.id.clone(), waiting)
  }
}

/// As long as the pointer is over the rows, one that goes leaves its place empty, so that no other comes under the next press.
#[derive(Default)]
struct Places {
  is_pointed: AtomicBool,
  kept: Mutex<Kept>,
}

#[derive(Default)]
struct Kept {
  places: Vec<u64>,
  there: Vec<u64>,
}

impl Places {
  fn kept(&self) -> MutexGuard<'_, Kept> {
    self.kept.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn is_empty(&self) -> bool {
    self.kept().places.is_empty()
  }

  fn is_new(&self, number: u64) -> bool {
    !self.kept().places.contains(&number)
  }

  fn take(&self, there: Vec<u64>) -> Vec<u64> {
    let mut kept = self.kept();
    kept.places = match self.is_pointed.load(Ordering::Relaxed) {
      true => with_places_left(&kept.places, &there),
      false => there.clone(),
    };
    kept.there = there;
    kept.places.clone()
  }

  fn has_empty(&self) -> bool {
    let kept = self.kept();
    kept.places.len() > kept.there.len()
  }

  fn closes(&self) -> bool {
    let has_empty = self.has_empty();
    let mut kept = self.kept();
    kept.places = kept.there.clone();
    has_empty
  }
}

fn with_places_left(before: &[u64], there: &[u64]) -> Vec<u64> {
  let mut places = there.to_vec();
  let mut next = 0;
  for number in before {
    match places.iter().position(|place| place == number) {
      Some(at) => next = at + 1,
      None => {
        places.insert(next, *number);
        next += 1;
      }
    }
  }
  places
}

struct Rows {
  places: Arc<Places>,
  scrolled: ScrollState,
  /// Has the focus once the row that had it goes: an Enter that was meant for it must press nothing else.
  rest: ElementRef,
  /// Until the next frame. The row can go before the focus has gone on from it, and lurq hears only who asks for the focus last.
  is_just_pressed: Arc<AtomicBool>,
  buttons: Mutex<BTreeMap<u64, Buttons>>,
  closed: Signal<()>,
  rested: Timeout,
}

impl Component for Rows {
  type Props = Waiting;

  fn create(ctx: &mut Ctx) -> Self {
    let (places, closed) = (Arc::<Places>::default(), ctx.signal(()));
    let rested = ctx.create_timeout(RESTS, closes(&places, &closed));
    Self {
      places,
      scrolled: ScrollState::new(),
      rest: ElementRef::new(),
      is_just_pressed: Arc::default(),
      buttons: Mutex::default(),
      closed,
      rested,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Waiting {
      id,
      messages,
      ctrl_enter_sends,
      moves,
      on_press,
      on_link,
    } = ctx.props::<Waiting>().clone();
    let new = messages.iter().rposition(|message| self.places.is_new(message.number));
    let is_first = self.places.is_empty();
    let places = self
      .places
      .take(messages.iter().map(|message| message.number).collect());
    if let Some(new) = new {
      // Those that are planned stand below, and what was sent just now is among the others.
      let waiting = messages.iter().filter(|message| message.goes.is_waiting()).count();
      let shown = if is_first { waiting.saturating_sub(1) } else { new };
      let place = places.iter().position(|place| *place == messages[shown].number);
      self.brings_into_view(place.unwrap_or_default());
    }
    match self.places.has_empty() {
      true => self.rested.restart(),
      false => self.rested.cancel(),
    }
    if self.loses_the_row_with_the_focus(&messages) && !self.is_just_pressed.load(Ordering::Relaxed) {
      ctx.focus(&self.rest);
    }
    let rest = components::Row::new()
      .absolute_position(0.0, 0.0)
      .size(0.0, 0.0)
      .tab_index(-1)
      .ref_element(self.rest.clone());
    let whole = Column::new().width(ALL).child(rest);
    if places.is_empty() {
      // It hears of no pointer that leaves it.
      self.places.is_pointed.store(false, Ordering::Relaxed);
      return whole.id(id).child(unfolds("rows", None).moves(moves));
    }
    let rows = places.into_iter().map(|number| {
      let id = format!("{id}-{number}");
      match messages.iter().find(|message| message.number == number) {
        Some(message) => {
          let row = RowProps {
            id: id.as_str().into(),
            message: message.clone(),
            has_ctrl_enter: ctrl_enter_sends == Some(number),
            buttons: self.buttons_of(number),
            is_just_pressed: self.is_just_pressed.clone(),
            on_press: on_press.clone(),
            on_link: on_link.clone(),
          };
          Element::component_keyed::<Row>(id, row)
        }
        None => components::Row::new().key(id).height(height::FIELD).into(),
      }
    });
    let rows = Column::new()
      .width(ALL)
      .padding(Space::Xs)
      .with_children(rows.collect::<Vec<Element>>());
    let points = {
      let (places, rested) = (self.places.clone(), self.rested.clone());
      move |_| {
        if places.has_empty() {
          rested.restart();
        }
      }
    };
    let (comes, leaves) = (self.places.clone(), closes(&self.places, &self.closed));
    let leaving = self.places.clone();
    let card = Column::new()
      .id(id)
      .width(ALL)
      .rounded(Radius::Xl)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .describe("a11y_role", "list")
      .describe("a11y_name", Words::of(ctx).t("waiting.messages"))
      .on_mouse_enter(move || comes.is_pointed.store(true, Ordering::Relaxed))
      .on_mouse_move(points)
      .on_mouse_leave(move || {
        leaving.is_pointed.store(false, Ordering::Relaxed);
        leaves();
      })
      .child(
        scroll(rows)
          .max_height(MOST)
          .scroll_state(self.scrolled.clone())
          .on_scroll(WheelWithin::takes(ctx)),
      );
    let card = Column::new().width(ALL).padding_bottom(Space::Sm).child(card);
    let card = grows("card", card).within(OPENS).moves(moves);
    whole.child(unfolds("rows", Some(card.into())).moves(moves))
  }

  fn after_layout(&self) {
    self.is_just_pressed.store(false, Ordering::Relaxed);
  }
}

impl Rows {
  fn buttons(&self) -> MutexGuard<'_, BTreeMap<u64, Buttons>> {
    self.buttons.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn buttons_of(&self, number: u64) -> Buttons {
    self.buttons().entry(number).or_default().clone()
  }

  /// Not asked by the row as it goes: with all of them, as another chat is opened, that would take the focus from where the page
  /// has just put it.
  fn loses_the_row_with_the_focus(&self, there: &[Message]) -> bool {
    let is_gone = |number: &u64| !there.iter().any(|message| message.number == *number);
    let gone: Vec<_> = self.buttons().extract_if(.., |number, _| is_gone(number)).collect();
    let mut buttons = gone.iter().flat_map(|(_, buttons)| buttons);
    buttons.any(|button| button.focus_signal().get_untracked())
  }

  fn brings_into_view(&self, place: usize) {
    let top = Space::Xs.px() + place as f32 * height::FIELD;
    let bottom = top + height::FIELD + Space::Xs.px();
    let seen = self.scrolled.scroll_y();
    if top < seen + Space::Xs.px() {
      self.scrolled.set_scroll_pending(0.0, top - Space::Xs.px());
    } else if bottom > seen + MOST {
      self.scrolled.set_scroll_pending(0.0, bottom - MOST);
    }
  }
}

fn closes(places: &Arc<Places>, closed: &Signal<()>) -> impl Fn() + Send + Sync + use<> {
  let (places, closed) = (places.clone(), closed.clone());
  move || {
    if places.closes() {
      closed.set(());
    }
  }
}

type Buttons = [ElementRef; 3];

#[derive(Clone)]
struct RowProps {
  id: Arc<str>,
  message: Message,
  has_ctrl_enter: bool,
  buttons: Buttons,
  is_just_pressed: Arc<AtomicBool>,
  on_press: OnPress,
  on_link: reply::OnPress,
}

impl PartialEq for RowProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.message, self.has_ctrl_enter) == (&other.id, &other.message, other.has_ctrl_enter)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
      && Arc::ptr_eq(&self.on_link, &other.on_link)
  }
}

struct Row {
  row: ElementRef,
  width: Signal<f32>,
}

impl Component for Row {
  type Props = RowProps;

  fn create(_: &mut Ctx) -> Self {
    let (row, width) = (ElementRef::new(), Signal::new(0.0));
    row.observe_rect_before_paint({
      let width = width.clone();
      move |row| set(&width, row.width)
    });
    Self { row, width }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RowProps {
      id, message, on_link, ..
    } = ctx.props::<RowProps>().clone();
    let words = Words::of(ctx);
    let symbol = match &message.from {
      Some(Sender::Chat(_)) => "messages-square",
      Some(Sender::Helper(_)) | None => words::agent_symbol(&message.agent),
    };
    let symbol = icon(symbol).size(IconSize::Sm).color(if message.from.is_some() {
      Shade::Soft
    } else {
      Shade::Text
    });
    let pictures = (message.pictures > 0).then(|| words.t_count("waiting.pictures", message.pictures));
    let text = match &message.from {
      Some(Sender::Chat(from) | Sender::Helper(from)) => {
        let values = [("who", from.as_ref()), ("message", message.words.as_str())];
        words.t_args("waiting.from", values)
      }
      None => message.words.as_str().into(),
    };
    let line = in_one_line(&text);
    let says = (!message.words.trim().is_empty()).then(|| linked(ctx, &id, &text, &line, &on_link));
    let about = components::Row::new()
      .flex_full(1.0, 1.0, None)
      .min_width(0.0)
      .shrink_limit(ShrinkLimit::Content)
      .shrink_then(2, ShrinkLimit::MinSize)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .with_children(says)
      .with_children(pictures.as_deref().map(|many| noted(many, Type::Label, Shade::Soft)));
    // The arrow comes and goes, so all that is always there is mounted before it.
    let controls = self.controls(ctx, &words);
    let goes = self.goes(ctx, &words, &message, &line, pictures.as_deref());
    components::Row::new()
      .id(id)
      .ref_element(self.row.clone())
      .width(ALL)
      .height(height::FIELD)
      .padding_left(Space::Sm)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .describe("a11y_role", "listitem")
      .child(symbol)
      .child(about)
      .child(goes)
      .child(controls)
  }
}

fn linked(ctx: &mut Ctx, id: &str, text: &str, line: &str, on_link: &reply::OnPress) -> Element {
  let mut joined = String::new();
  let mut pages = Vec::new();
  // A quoted file name cannot extend across a line break, even when the row shows a space there.
  for part in text.lines().map(str::trim).filter(|part| !part.is_empty()) {
    if !joined.is_empty() {
      joined.push(' ');
    }
    let start = joined.len();
    for (at, what) in leads::mentions(part, 0) {
      if let leads::Mention::Page(page) = what {
        pages.push((start + at.start..start + at.end, page));
      }
    }
    joined.push_str(part);
  }
  let plain = |s: &str| cut(s, Type::Label).name().color(Shade::Text);
  if pages.is_empty() {
    return plain(line).into();
  }
  let mut row = components::Row::new()
    .min_width(0.0)
    .flex_shrink(1.0)
    .align_items(Alignment::Center);
  let mut from = 0;
  for (number, (at, page)) in pages.into_iter().enumerate() {
    if from < at.start {
      row = row.child(plain(&written_out(&joined[from..at.start])));
    }
    let id = format!("{id}-page-{number}");
    let whole = written_out(&joined[at.clone()]);
    let page = Page::new(ctx, &id, &page, &whole, on_link);
    row = row.child(page.draw(ctx, &whole, 0, true, true, Type::Label));
    from = at.end;
  }
  if from < joined.len() {
    row = row.child(plain(&written_out(&joined[from..])));
  }
  row.into()
}

impl Row {
  fn goes(&self, ctx: &mut Ctx, words: &Words, message: &Message, line: &str, pictures: Option<&str>) -> Element {
    let says = match &message.goes {
      goes @ (Goes::Planned { .. } | Goes::Missed { .. }) => {
        let time = AtItsTimeProps {
          goes: goes.clone(),
          width_of_row: self.width.clone(),
          beside: least_beside_the_time(ctx.app_ref(), message, line, pictures),
        };
        return ctx.mount_keyed::<AtItsTime>("time", time);
      }
      Goes::Now => words.t("waiting.now"),
      Goes::OnceItHasAWorktree => words.t("waiting.once_it_has_a_worktree"),
      Goes::AfterStep => words.t("waiting.after_step"),
      Goes::AfterTurn { agent } => words.t_args("waiting.after_turn", [("agent", written_out(agent))]),
      Goes::NotSent { .. } => words.t("waiting.not_sent"),
      Goes::Asked { agent } => words.t_args("waiting.asked", [("agent", written_out(agent))]),
    };
    match &message.goes {
      Goes::NotSent { why: Some(why) } => tip(why).mount(ctx, noted(&says, Type::Label, Shade::Soft)),
      _ => cut(&says, Type::Label).detail().into(),
    }
  }

  fn controls(&self, ctx: &mut Ctx, words: &Words) -> components::Row {
    let RowProps {
      id,
      message,
      has_ctrl_enter,
      buttons,
      is_just_pressed,
      on_press,
      ..
    } = ctx.props::<RowProps>().clone();
    let has_no_button = matches!(message.from, Some(Sender::Helper(_)));
    if has_no_button {
      return components::Row::new().width(Space::Xs.px());
    }
    let is_from_another = message.from.is_some();
    let begins = match message.words.trim().is_empty() {
      true => words.t_count("waiting.pictures", message.pictures),
      false => begin(&joined(&message.words), READ_OUT).into(),
    };
    let is_asked = matches!(message.goes, Goes::Asked { .. });
    let (presses, keys) = (Keys::of(ctx).presses().clone(), words.t(CTRL_ENTER));
    let mut button = |press: Press, symbol, label, says: Arc<str>| {
      let (id, number) = (format!("{id}-{}", press.name()), message.number);
      let (is_just_pressed, on_press) = (is_just_pressed.clone(), on_press.clone());
      let hears = presses.once(&id, move || {
        is_just_pressed.store(true, Ordering::Relaxed);
        on_press(number, press);
      });
      let by_key = (has_ctrl_enter && press == Press::SendNow).then_some(("keys", &*keys));
      let values: Vec<_> = [("begins", &*begins)].into_iter().chain(by_key).collect();
      icon_button(symbol, &words.t_args(label, values))
        .size(ButtonSize::Xs)
        .disabled(is_asked)
        .tooltip(tip(&says))
        .ref_element(buttons[press as usize].clone())
        .on_click(hears)
        .id(id)
        .mount(ctx)
    };
    let (change, remove, removes) = match &message.goes {
      goes if goes.repeats() => (
        "waiting.change_planned",
        "waiting.stop_series",
        "waiting.stop_repeating",
      ),
      Goes::Planned { .. } => ("waiting.change_planned", "waiting.remove_planned", "common.remove"),
      Goes::Missed { .. } => (
        "waiting.change_planned",
        "waiting.remove_planned",
        "waiting.remove_this_one",
      ),
      _ => ("waiting.change_message", "waiting.remove_message", "common.remove"),
    };
    let changes = (!is_from_another).then(|| button(Press::Change, "pencil", change, words.t("waiting.change")));
    let removes = button(Press::Remove, "x", remove, words.t(removes));
    let sends = message.can_go_now.then(|| {
      let steers = matches!(message.goes, Goes::AfterTurn { .. });
      let symbol = if steers { "corner-left-up" } else { "arrow-up" };
      let with_keys = |says| words.t_args(says, [("keys", &*keys)]);
      let (label, says) = match (steers, has_ctrl_enter) {
        (true, true) => ("waiting.steer_message_by_key", with_keys("waiting.steer_by_key")),
        (true, false) => {
          let agent = [("agent", written_out(&message.agent))];
          ("waiting.steer_message", words.t_args("waiting.steer", agent))
        }
        (false, true) => ("waiting.send_message_now_by_key", with_keys("waiting.send_now_by_key")),
        (false, false) => ("waiting.send_message_now", words.t("waiting.send_now")),
      };
      button(Press::SendNow, symbol, label, says)
    });
    components::Row::new()
      .with_children(sends)
      .with_children(changes)
      .child(removes)
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Holds {
  Page,
  Computer,
  Search,
  Site,
  Command(String),
  Server(String),
  Question,
}

#[derive(Clone)]
pub struct UnreadLine {
  pub number: u64,
  pub agent: String,
  pub asking: bool,
  pub held: Option<Holds>,
  pub on_press: OnPress,
}

impl PartialEq for UnreadLine {
  fn eq(&self, other: &Self) -> bool {
    (self.number, &self.agent, self.asking, &self.held) == (other.number, &other.agent, other.asking, &other.held)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<UnreadLine> for Element {
  fn from(line: UnreadLine) -> Self {
    Element::component_keyed::<Unread>(format!("unread-{}", line.number), line)
  }
}

struct Unread;

impl Component for Unread {
  type Props = UnreadLine;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let UnreadLine {
      number,
      agent,
      asking,
      held,
      on_press,
    } = ctx.props::<UnreadLine>().clone();
    let words = Words::of(ctx);
    let by = ("agent", written_out(&agent));
    let says = match held {
      _ if asking => words.t_args("waiting.asked", [by]),
      None => words.t_args("waiting.unread", [by]),
      Some(Holds::Page) => words.t_args("waiting.held_by_page", [by]),
      Some(Holds::Computer) => words.t_args("waiting.held_by_computer", [by]),
      Some(Holds::Search) => words.t_args("waiting.held_by_search", [by]),
      Some(Holds::Site) => words.t_args("waiting.held_by_site", [by]),
      Some(Holds::Command(name)) => words.t_args("waiting.held_by_command", [by, ("command", written_out(&name))]),
      Some(Holds::Server(name)) => words.t_args("waiting.held_by_server", [by, ("server", written_out(&name))]),
      Some(Holds::Question) => words.t_args("waiting.held_by_question", [by]),
    };
    let presses = Keys::of(ctx).presses().clone();
    let id = format!("unread-{number}");
    let mut button = |press: Press, symbol, label| {
      let id = format!("{id}-{}", press.name());
      let on_press = on_press.clone();
      let label = words.t(label);
      crate::under_message::button_under_message(symbol, &label, &label)
        .disabled(asking)
        .on_click(presses.once(&id, move || on_press(number, press)))
        .id(id)
        .mount(ctx)
    };
    components::Row::new()
      .id(id.clone())
      .height(crate::under_message::HIGH)
      .spacing(Space::Xxs)
      .align_items(Alignment::Center)
      .child(
        components::Row::new()
          .padding_right(Space::Xs)
          .child(noted(&says, Type::Caption, Shade::Soft)),
      )
      .child(button(Press::Change, "pencil", "waiting.unread_change"))
      .child(button(Press::Remove, "x", "waiting.unread_remove"))
  }
}

fn least_beside_the_time(app: &App, message: &Message, line: &str, pictures: Option<&str>) -> f32 {
  let gap = Space::Sm.px();
  let words = wide(app, line, Type::Label).min(LEAST_OF_A_NAME);
  let pictures = pictures.map_or(0.0, |many| gap + wide(app, many, Type::Label));
  let buttons = if message.can_go_now { 3.0 } else { 2.0 };
  4.0 * gap + SYMBOL + words + pictures + buttons * BUTTON
}

#[derive(Clone)]
struct AtItsTimeProps {
  goes: Goes,
  width_of_row: Signal<f32>,
  beside: f32,
}

impl PartialEq for AtItsTimeProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.goes, self.beside) == (&other.goes, other.beside) && self.width_of_row.id() == other.width_of_row.id()
  }
}

/// By itself, because "tomorrow" is "today" at midnight.
struct AtItsTime {
  clock: Clock,
}

impl Component for AtItsTime {
  type Props = AtItsTimeProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self { clock: Clock::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AtItsTimeProps {
      goes,
      width_of_row,
      beside,
    } = ctx.props::<AtItsTimeProps>().clone();
    let words = Words::of(ctx);
    let (now, zone) = (self.clock.by_the_minute(), self.clock.zone());
    let (parts, more) = match goes {
      Goes::Planned { times } => {
        let whole = words.planned_with_the_next(&times, now, &zone);
        let (width, end) = (width_of_row.get(), words.planned_end(&times, now, &zone));
        let has_room = width == 0.0 || beside + wide(ctx.app_ref(), &whole, Type::Label) <= width;
        let (says, more) = match has_room || times.every.is_none() {
          true => (whole, end),
          false => {
            let lines: Vec<_> = [Some(whole), end].into_iter().flatten().collect();
            (words.planned(&times, now, &zone), Some(lines.join("\n").into()))
          }
        };
        (vec![(says.to_string(), Shade::Soft)], more)
      }
      Goes::Missed { was_for, why } => {
        let why = why.map(|why| match why {
          Missed::ComputerWasOff => words.t("waiting.computer_was_off"),
          Missed::Said(why) => why,
        });
        (was_for_then(&words, &words.for_time(was_for, now, &zone)), why)
      }
      _ => return Element::from(Column::new()),
    };
    let has = if more.is_some() { Tip::Never } else { Tip::WhenCut };
    let parts = parts.into_iter().map(|(says, shade)| match shade {
      Shade::Attention => noted(&says, Type::Label, shade).into(),
      _ => Element::from(cut(&says, Type::Label).color(shade).tip(has)),
    });
    let line = components::Row::new()
      .min_width(0.0)
      .flex_shrink(1.0)
      // After the last of the words, which give way with the order 2.
      .shrink_order(3)
      .spacing(Space::Xs)
      .align_items(Alignment::Center)
      .with_children(parts.collect::<Vec<_>>());
    match more {
      Some(more) => tip(&more).mount(ctx, line),
      None => line.into(),
    }
  }
}

/// "not sent" is a part of its own, for it is never cut.
fn was_for_then(words: &Words, when: &str) -> Vec<(String, Shade)> {
  let mut parts: Vec<(String, Shade)> = Vec::new();
  for part in words.t_parts("waiting.was_for") {
    let (says, shade) = match part {
      Part::Text(text) => (text, Shade::Soft),
      Part::Place(name) if name == "when" => (when.to_owned(), Shade::Soft),
      Part::Place(_) => (words.t("waiting.not_sent").to_string(), Shade::Attention),
    };
    match parts.last_mut() {
      Some((before, same)) if *same == shade => before.push_str(&says),
      _ => parts.push((says, shade)),
    }
  }
  for (says, _) in &mut parts {
    *says = says.trim().to_owned();
  }
  parts.retain(|(says, _)| !says.is_empty());
  parts
}
