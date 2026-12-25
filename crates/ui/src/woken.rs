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
use crate::explained::scrolls;
use crate::i18n::{Part, Words};
use crate::keys::Keys;
use crate::pane::joined;
use crate::signals::set;
use crate::step::{Frame, Opens, can_hold_a_card, cut, marks, whole_if_one_is_cut, whole_under_the_pointer};
use crate::theme::{Shade, Space, Type, icon};

const ALL: Dimension = Dimension::Pct(100.0);
const SYMBOL: f32 = 14.0;
const CHEVRON: f32 = 12.0;
const BEFORE_WORDS: f32 = SYMBOL + Space::Sm.px();
const AROUND_TEXTS: f32 = BEFORE_WORDS + 2.0 * Space::Sm.px() + CHEVRON + Space::Xs.px();
const READABLE: f32 = 176.0;
const LEAST: f32 = 64.0;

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
  pub command: Arc<str>,
  pub happened: Happened,
  pub opens: Opens,
  pub untold: Option<Untold>,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl PartialEq for Woken {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.command, &self.happened, self.opens) == (&other.id, &other.command, &other.happened, other.opens)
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
    let (room, command) = (self.width.get(), written_out(&joined(&woken.command)).into_owned());
    let (app, command) = (ctx.app_ref(), wide(ctx.app_ref(), &command, Type::Code));
    let needs = AROUND_TEXTS + command + happened.wide(app);
    if room > 0.0 && needs > room {
      happened.cut_what_was_printed(app, room - AROUND_TEXTS - command.min(READABLE));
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
    let (says, why) = said_of(&words, untold);
    let button = button(ctx, &words, &woken, untold);
    let has_room = why.is_none() && needs + Space::Lg.px() + wide_of_note(ctx, &says, &button.0) <= room;
    let is_beside = has_room && matches!(untold.why, Why::NotTold { .. });
    let row = match is_beside {
      true => Row::new(),
      false => Row::new().width(ALL).wrap(),
    };
    let note = row
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .describe("a11y_role", "status")
      .child(note(&says, Shade::Soft))
      .with_children(why.map(|why| note(&why, Shade::Attention)))
      .child(button.1);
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

  fn wide(&self, app: &App) -> f32 {
    let pieces = self.pieces.iter();
    pieces.map(|piece| wide(app, &piece.text, Type::Label)).sum()
  }

  /// lurq would keep the room of the letter that does not fit any more, and the closing quote would stand too far away.
  fn cut_what_was_printed(&mut self, app: &App, room: f32) {
    let all = self.wide(app);
    let Some(line) = self.pieces.iter_mut().find(|piece| piece.is_printed) else {
      return;
    };
    let wide = |text: &str| wide(app, text, Type::Label);
    let room = (room - all + wide(&line.text)).max(LEAST);
    if wide(&line.text) <= room {
      return;
    }
    let cut = |end: usize| format!("{}…", line.text[..end].trim_end());
    let ends: Vec<usize> = line.text.char_indices().map(|(at, _)| at).collect();
    let many = ends.partition_point(|end| wide(&cut(*end)) <= room);
    line.text = cut(ends[many.saturating_sub(1)]);
    self.is_cut = true;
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
  let shown = written_out(&joined(&woken.command)).into_owned();
  let is_open = matches!(
    woken.opens,
    Opens::Below { is_open: true } | Opens::Pane { is_open: true }
  );
  let symbol = icon("square-terminal").size(IconSize::Sm);
  let symbol = if is_open { symbol.color(Shade::Text) } else { symbol };
  let command_id = format!("{}-command", woken.id);
  let command = cut(Text::new(&shown).variant(Type::Code).nowrap());
  let command = whole_under_the_pointer(ctx, &command_id, &woken.command, true, command, |text, scrolls| {
    let command = Row::new()
      .flex_shrink(1.0)
      .shrink_limit(ShrinkLimit::ContentOr(LEAST))
      .child(text);
    can_hold_a_card(&command_id, &shown, command, scrolls)
  });
  let note = happened.drawn(ctx, &format!("{}-note", woken.id));
  let inside = [symbol.into(), command, note]
    .into_iter()
    .chain(marks(woken.opens, false, is_open));
  let inside = inside.collect();
  let on_press = woken.on_press.clone();
  let frame = Frame {
    id: format!("{}-line", woken.id).into(),
    name: format!("{shown} {}", happened.whole),
    opens: woken.opens,
    shade: if is_open { Shade::Text } else { Shade::Soft },
    on_press: (woken.opens != Opens::Nothing).then(|| Arc::new(move || on_press(Press::Opens)) as _),
  };
  frame.around(ctx, inside)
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

fn button(ctx: &mut Ctx, words: &Words, woken: &Woken, untold: &Untold) -> (Arc<str>, Element) {
  let label = match &untold.why {
    Why::NotTold {
      other_account: Some(account),
      ..
    } => words.t_args("woken.tell_with", [("account", written_out(account))]),
    Why::NotTold { .. } => words.t("woken.tell_now"),
    Why::WentOnAlone { .. } => words.t("woken.go_on"),
  };
  let id = format!("{}-tell", woken.id);
  let on_press = woken.on_press.clone();
  let button = Button::new(&label)
    .variant(ButtonVariant::Ghost)
    .size(ButtonSize::Sm)
    .id(&*id)
    .ref_element(untold.button.clone())
    .loading(untold.tells == Tells::Already)
    .disabled(untold.tells == Tells::NotNow)
    .on_click(Keys::of(ctx).presses().once(&id, move || on_press(Press::Tells)));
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

fn wide(app: &App, text: &str, of: Type) -> f32 {
  app.measure_text(text, &of.style()).width
}

fn wide_of_note(ctx: &Ctx, says: &str, label: &str) -> f32 {
  let wide = |text: &str, of: Type| wide(ctx.app_ref(), text, of);
  wide(says, Type::Label) + Space::Sm.px() + wide(label, Type::Name) + 2.0 * Space::Sm.px()
}
