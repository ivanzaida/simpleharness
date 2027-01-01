use std::sync::Arc;

use lurq::app::App;
use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::theme::IconSize;
use lurq::components::{Column, Row, Text};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, ButtonSize, ButtonVariant};
use simpleharness_link::visible::written_out;

use crate::controls::tip;
use crate::explained::{Explained, Holder, scrolls};
use crate::i18n::{Part, Words};
use crate::keys::Keys;
use crate::pane::joined;
use crate::signals::set;
use crate::step::{Frame, Opens, can_hold_a_card, cut, marks, whole_if_one_is_cut, whole_under_the_pointer};
use crate::theme::{Shade, Space, Type, icon};
use crate::words::{agent_symbol, beginning_that_fits};

const ALL: Dimension = Dimension::Pct(100.0);
const SYMBOL: f32 = 14.0;
const CHEVRON: f32 = 12.0;
pub(crate) const BEFORE_WORDS: f32 = SYMBOL + Space::Sm.px();
pub(crate) const AROUND_TEXTS: f32 = BEFORE_WORDS + 2.0 * Space::Sm.px() + CHEVRON + Space::Xs.px();
const READABLE: f32 = 176.0;
const LEAST: f32 = 64.0;
const BETWEEN_NOTES: &str = " · ";

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Happened {
  Ended {
    result: Option<String>,
    has_failed: bool,
    /// In milliseconds.
    after: u64,
  },
  Printed {
    line: String,
    more: usize,
  },
  HelperEnded {
    how: Became,
    commits: usize,
    not_committed: usize,
  },
  IsFree,
  Released,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Became {
  /// In milliseconds.
  Done {
    after: u64,
  },
  Stopped {
    why: Arc<str>,
  },
  StoppedByYou,
  StoppedWithTheTurn,
  CutOff,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Subject {
  Command(Arc<str>),
  Said(Explained),
  Helper { name: Arc<str>, agent: Arc<str> },
  File(Arc<str>),
}

impl Subject {
  fn name(&self) -> &str {
    match self {
      Self::Command(name) | Self::Helper { name, .. } | Self::File(name) => name,
      Self::Said(explained) => &explained.says,
    }
  }

  fn in_one_line(&self) -> String {
    match self {
      Self::Said(explained) => explained.says_in_one_line(),
      _ => written_out(&joined(self.name())).into_owned(),
    }
  }

  fn is_code(&self) -> bool {
    matches!(self, Self::Command(_))
  }

  fn is_of_a_command(&self) -> bool {
    matches!(self, Self::Command(_) | Self::Said(_))
  }

  fn drawn_as(&self) -> Type {
    match self {
      Self::Command(_) => Type::Code,
      Self::Said(_) => Type::Name,
      Self::Helper { .. } | Self::File(_) => Type::Label,
    }
  }

  fn symbol(&self) -> &'static str {
    match self {
      Self::Command(_) | Self::Said(_) => "square-terminal",
      Self::Helper { agent, .. } => agent_symbol(agent),
      Self::File(_) => "lock-open",
    }
  }

  fn part(&self) -> &'static str {
    match self {
      Self::Command(_) => "command",
      Self::Said(_) => "says",
      Self::Helper { .. } => "helper",
      Self::File(_) => "file",
    }
  }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Why {
  NotTold {
    why: Option<Arc<str>>,
    other_account: Option<Arc<str>>,
  },
  WentOnAlone {
    times: usize,
  },
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tells {
  AtAPress,
  Already,
  NotNow,
}

#[derive(Clone)]
pub struct Untold {
  pub agent: String,
  pub why: Why,
  pub tells: Tells,
  /// Of the button, made once: whoever has it gives the focus on when the agent has been told and the button goes.
  pub button: ElementRef,
}

impl PartialEq for Untold {
  fn eq(&self, other: &Self) -> bool {
    (&self.agent, &self.why, self.tells) == (&other.agent, &other.why, other.tells)
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Press {
  Opens,
  Tells,
}

#[derive(Clone)]
pub struct Woken {
  pub id: Arc<str>,
  pub of: Subject,
  pub happened: Happened,
  pub opens: Opens,
  pub untold: Option<Untold>,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for Woken {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.of, &self.happened, self.opens) == (&other.id, &other.of, &other.happened, other.opens)
      && self.untold == other.untold
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Woken> for Element {
  fn from(woken: Woken) -> Self {
    Element::component_keyed::<Line>(woken.id.clone(), woken)
  }
}

struct Line {
  room: ElementRef,
  width: Signal<f32>,
}

impl Component for Line {
  type Props = Woken;

  fn create(ctx: &mut Ctx) -> Self {
    let (room, width) = (ElementRef::new(), ctx.signal(0.0));
    room.observe_rect_before_paint({
      let width = width.clone();
      move |room| set(&width, room.width)
    });
    Self { room, width }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let woken = ctx.props::<Woken>().clone();
    let words = Words::of(ctx);
    let mut happened = Said::of(&words, &woken.happened);
    let (room, name) = (self.width.get(), woken.of.in_one_line());
    let (app, name) = (ctx.app_ref(), wide(ctx.app_ref(), &name, woken.of.drawn_as()));
    let needs = AROUND_TEXTS + name + happened.wide(app);
    if room > 0.0 && needs > room {
      happened.cut_what_was_printed(app, room - AROUND_TEXTS - name.min(READABLE));
    }
    let line = line(ctx, &woken, &happened);
    let whole = Column::new()
      .width(ALL)
      .overflow_visible()
      .align_items(Alignment::Start)
      .ref_element(self.room.clone());
    let Some(untold) = &woken.untold else {
      return whole.child(line);
    };
    let on_press = woken.on_press.clone();
    let note = Note::of(ctx, &woken.id, untold, Arc::new(move || on_press(Press::Tells)));
    let has_room = note.why.is_none() && needs + Space::Lg.px() + note.wide(ctx) <= room;
    let is_beside = has_room && matches!(untold.why, Why::NotTold { .. });
    let note = note.drawn(is_beside);
    match untold.why {
      _ if is_beside => whole.child(
        Row::new()
          .overflow_visible()
          .spacing(Space::Lg)
          .align_items(Alignment::Center)
          .child(line)
          .child(note),
      ),
      Why::NotTold { .. } => whole
        .child(line)
        .child(Column::new().width(ALL).padding_left(BEFORE_WORDS).child(note)),
      Why::WentOnAlone { .. } => whole.spacing(Space::Sm).child(line).child(note),
    }
  }
}

struct Said {
  pieces: Vec<Piece>,
  whole: String,
  is_cut: bool,
}

struct Piece {
  text: String,
  shade: Shade,
  is_printed: bool,
}

impl Said {
  fn of(words: &Words, happened: &Happened) -> Self {
    let (parts, shade, places) = match happened {
      Happened::Ended {
        result,
        has_failed,
        after,
      } => {
        let shade = if *has_failed { Shade::Attention } else { Shade::Soft };
        let (key, result) = match result {
          Some(result) => ("woken.ended_with", result.as_str()),
          None => ("woken.ended", ""),
        };
        let places = vec![("result", result.to_owned()), ("time", words.took(*after).to_string())];
        (words.t_parts(key), shade, places)
      }
      Happened::Printed { line, more } => {
        let line = written_out(&joined(line)).into_owned();
        let places = vec![("line", line), ("count", words.number(*more))];
        let parts = match more {
          0 => words.t_parts("woken.printed"),
          more => words.t_count_parts("woken.printed_more", *more),
        };
        (parts, Shade::Soft, places)
      }
      Happened::HelperEnded {
        how,
        commits,
        not_committed,
      } => return Self::of_helper(words, how, *commits, *not_committed),
      Happened::IsFree => (words.t_parts("woken.file.is_free"), Shade::Soft, Vec::new()),
      Happened::Released => (words.t_parts("woken.file.released"), Shade::Soft, Vec::new()),
    };
    let mut pieces: Vec<Piece> = Vec::new();
    for part in parts {
      let (text, shade, is_printed) = match part {
        Part::Text(text) => (text, Shade::Soft, false),
        Part::Place(name) => match places.iter().find(|(place, _)| *place == name) {
          Some((_, text)) => {
            let shade = if name == "result" { shade } else { Shade::Soft };
            (text.clone(), shade, name == "line")
          }
          None => continue,
        },
      };
      match pieces.last_mut() {
        Some(before) if before.shade == shade && !before.is_printed && !is_printed => before.text.push_str(&text),
        _ => pieces.push(Piece {
          text,
          shade,
          is_printed,
        }),
      }
    }
    if let Some(first) = pieces.first_mut() {
      first.text = first.text.trim_start().to_owned();
    }
    let whole = pieces.iter().map(|piece| piece.text.as_str()).collect();
    Self {
      pieces,
      whole,
      is_cut: false,
    }
  }

  fn of_helper(words: &Words, how: &Became, commits: usize, not_committed: usize) -> Self {
    let (key, why, after) = match how {
      Became::Done { after } => ("woken.helper.done", None, Some(*after)),
      Became::Stopped { why } => ("woken.helper.stopped", Some(why), None),
      Became::StoppedByYou => ("woken.helper.stopped_by_you", None, None),
      Became::StoppedWithTheTurn => ("woken.helper.stopped_with_the_turn", None, None),
      Became::CutOff => ("woken.helper.cut_off", None, None),
    };
    let said = words.t_parts(key).into_iter().map(|part| match part {
      Part::Text(text) => text,
      Part::Place(_) => String::new(),
    });
    let piece = |text: &str, shade| Piece {
      text: text.to_owned(),
      shade,
      is_printed: false,
    };
    let count = |key, many: usize| (many > 0).then(|| words.t_count(key, many));
    let left = [
      count("worktree.commits", commits),
      count("worktree.not_committed", not_committed),
      after.map(|after| words.took(after)),
    ];
    let mut pieces = vec![piece(said.collect::<String>().trim(), Shade::Soft)];
    let why = why.map(|why| piece(&written_out(why), Shade::Attention));
    let left = left.into_iter().flatten().map(|note| piece(&note, Shade::Soft));
    let mut add = |note: Piece| match pieces.last_mut().filter(|last| last.shade == note.shade) {
      Some(last) => last.text.push_str(&note.text),
      None => pieces.push(note),
    };
    for note in why.into_iter().chain(left) {
      add(piece(BETWEEN_NOTES, Shade::Soft));
      add(note);
    }
    Self {
      whole: pieces.iter().map(|piece| piece.text.as_str()).collect(),
      pieces,
      is_cut: false,
    }
  }

  fn wide(&self, app: &App) -> f32 {
    let pieces = self.pieces.iter();
    pieces.map(|piece| wide(app, &piece.text, Type::Label)).sum()
  }

  fn cut_what_was_printed(&mut self, app: &App, room: f32) {
    let all = self.wide(app);
    let Some(line) = self.pieces.iter_mut().find(|piece| piece.is_printed) else {
      return;
    };
    let wide = |text: &str| wide(app, text, Type::Label);
    let room = (room - all + wide(&line.text)).max(LEAST);
    let shown = beginning_that_fits(&line.text, |text| wide(text) <= room);
    self.is_cut = shown != line.text;
    line.text = shown;
  }

  fn drawn(&self, ctx: &mut Ctx, id: &str) -> Element {
    let labels: Vec<ElementRef> = self.pieces.iter().map(|_| ctx.element_ref()).collect();
    // lurq takes the room first from what has the lowest order, and that is the end.
    let orders = (0_i32..).map(|at| -at);
    let texts = self.pieces.iter().zip(&labels).zip(orders);
    let texts = texts.map(|((piece, label), order)| {
      let text = Text::new(&piece.text).variant(Type::Label).color(piece.shade).nowrap();
      cut(text).shrink_order(order).ref_element(label.clone())
    });
    let note = Row::new()
      .flex_shrink(1.0)
      .shrink_order(1)
      .with_children(texts.collect::<Vec<Text>>());
    let note = can_hold_a_card(id, &self.whole, note, scrolls(&self.whole));
    let labels = if self.is_cut { &[] } else { &*labels };
    whole_if_one_is_cut(ctx, id, &self.whole, false, labels, note)
  }
}

fn line(ctx: &mut Ctx, woken: &Woken, happened: &Said) -> Element {
  let (shown, is_of_a_command) = (woken.of.in_one_line(), woken.of.is_of_a_command());
  let is_open = matches!(
    woken.opens,
    Opens::Below { is_open: true } | Opens::Pane { is_open: true }
  );
  let symbol = icon(woken.of.symbol()).size(IconSize::Sm);
  let symbol = if is_open || !is_of_a_command {
    symbol.color(Shade::Text)
  } else {
    symbol
  };
  let name_id = format!("{}-{}", woken.id, woken.of.part());
  let text = cut(Text::new(&shown).variant(woken.of.drawn_as()).nowrap());
  let text = if is_of_a_command { text } else { text.color(Shade::Text) };
  let named = match &woken.of {
    Subject::Said(explained) => {
      let shown = shown.as_str().into();
      explained.mount(ctx, &name_id, Holder::Woke { shown }, text)
    }
    of => whole_under_the_pointer(ctx, &name_id, of.name(), of.is_code(), text, |text, scrolls| {
      can_hold_a_card(&name_id, &shown, holder().child(text), scrolls)
    }),
  };
  let note = happened.drawn(ctx, &format!("{}-note", woken.id));
  let inside = [symbol.into(), named, note]
    .into_iter()
    .chain(marks(woken.opens, false, is_open, true));
  let inside = inside.collect();
  let on_press = woken.on_press.clone();
  let frame = Frame {
    id: format!("{}-line", woken.id).into(),
    name: format!("{shown} {}", happened.whole),
    opens: woken.opens,
    shade: if is_open { Shade::Text } else { Shade::Soft },
    keeps_the_focus: false,
    on_press: (woken.opens != Opens::Nothing).then(|| Arc::new(move || on_press(Press::Opens)) as _),
  };
  frame.around(ctx, inside)
}

pub(crate) fn holder() -> Row {
  Row::new()
    .flex_shrink(1.0)
    .shrink_limit(ShrinkLimit::ContentOr(LEAST))
}

fn said_of(words: &Words, untold: &Untold) -> (Arc<str>, Option<Arc<str>>) {
  let agent = [("agent", written_out(&untold.agent))];
  match &untold.why {
    Why::NotTold { why, .. } => {
      let why = why.as_ref().map(|why| Arc::from(written_out(why)));
      (words.t_args("woken.not_told", agent), why)
    }
    Why::WentOnAlone { times } => (words.t_count_args("woken.went_on_alone", *times, agent), None),
  }
}

pub(crate) struct Note {
  says: Arc<str>,
  why: Option<Arc<str>>,
  label: Arc<str>,
  button: Element,
}

impl Note {
  pub fn of(ctx: &mut Ctx, id: &str, untold: &Untold, on_tell: Arc<dyn Fn() + Send + Sync>) -> Self {
    let words = Words::of(ctx);
    let (says, why) = said_of(&words, untold);
    let (label, button) = button(ctx, &words, id, untold, on_tell);
    Self {
      says,
      why,
      label,
      button,
    }
  }

  fn wide(&self, ctx: &Ctx) -> f32 {
    let wide = |text: &str, of: Type| wide(ctx.app_ref(), text, of);
    wide(&self.says, Type::Label) + Space::Sm.px() + wide(&self.label, Type::Name) + 2.0 * Space::Sm.px()
  }

  pub fn drawn(self, is_beside: bool) -> Row {
    let row = match is_beside {
      true => Row::new(),
      false => Row::new().width(ALL).wrap(),
    };
    row
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .describe("a11y_role", "status")
      .child(note(&self.says, Shade::Soft))
      .with_children(self.why.map(|why| note(&why, Shade::Attention)))
      .child(self.button)
  }
}

fn button(
  ctx: &mut Ctx,
  words: &Words,
  id: &str,
  untold: &Untold,
  on_tell: Arc<dyn Fn() + Send + Sync>,
) -> (Arc<str>, Element) {
  let label = match &untold.why {
    Why::NotTold {
      other_account: Some(account),
      ..
    } => words.t_args("woken.tell_with", [("account", written_out(account))]),
    Why::NotTold { .. } => words.t("woken.tell_now"),
    Why::WentOnAlone { .. } => words.t("woken.go_on"),
  };
  let id = format!("{id}-tell");
  let button = Button::new(&label)
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Sm)
    .id(&*id)
    .ref_element(untold.button.clone())
    .loading(untold.tells == Tells::Already)
    .disabled(untold.tells == Tells::NotNow)
    .on_click(Keys::of(ctx).presses().once(&id, move || on_tell()));
  let button = match untold.why {
    Why::NotTold { .. } => button.tooltip_when_cut(true),
    Why::WentOnAlone { times } => {
      let agent = [("agent", written_out(&untold.agent))];
      button.tooltip(tip(&words.t_count_args("woken.go_on_says", times, agent)))
    }
  };
  (label, button.mount(ctx))
}

fn note(says: &str, shade: Shade) -> Text {
  Text::new(says)
    .variant(Type::Label.wrapped())
    .color(shade)
    .max_width(ALL)
}

pub(crate) fn wide(app: &App, text: &str, of: Type) -> f32 {
  app.measure_text(text, &of.style()).width
}
