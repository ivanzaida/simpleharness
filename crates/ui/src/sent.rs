mod fold;
mod json;

use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Text};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, ButtonPart};
use serde_json::Value;
use simpleharness_link::turn::ToolAnswer;
use simpleharness_link::visible::written_out;

use self::fold::{Fold, ROWS};
use crate::controls::plain;
use crate::copy::copy;
use crate::i18n::Words;
use crate::keys::Keys;
use crate::motion::{HoldsStill, reaches};
use crate::reply::block::{boxed, lines};
use crate::theme::{Shade, Space, Type, height};

const ALL: Dimension = Dimension::Pct(100.0);

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
  pub sent: Arc<Value>,
  /// `None` while it is awaited.
  pub back: Option<Arc<ToolAnswer>>,
}

pub fn sent(id: &str, of: Sent) -> Element {
  let call = Call { id: id.into(), of };
  Element::component_keyed::<Halves>(call.id.clone(), call)
}

pub fn script(id: &str, code: &str) -> Element {
  half(id, "sent.script", code, 0)
}

pub fn command(id: &str, command: &str) -> Element {
  half(id, "sent.command", command.trim_end_matches(['\r', '\n']), 0)
}

/// Its pictures are not counted: they stand beside it.
pub fn came_back(id: &str, back: &ToolAnswer) -> Element {
  half(id, "sent.came_back", &json::indented(&back.text), 0)
}

fn half(id: &str, heading: &'static str, text: &str, pictures: usize) -> Element {
  let half = Half {
    id: id.into(),
    heading,
    text: line_by_line(text).into(),
    pictures,
  };
  Element::component_keyed::<HalfBox>(half.id.clone(), half)
}

#[derive(Clone, PartialEq)]
struct Call {
  id: Arc<str>,
  of: Sent,
}

struct Halves;

impl Component for Halves {
  type Props = Call;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Call { id, of } = ctx.props::<Call>().clone();
    let back = of.back.as_ref().map(|back| {
      let text = json::indented(&back.text);
      half(&format!("{id}-back"), "sent.came_back", &text, back.images.len())
    });
    let sent = half(&format!("{id}-sent"), "sent.sent", &json::said(&of.sent), 0);
    Column::new()
      .id(id.clone())
      .width(Dimension::Pct(100.0))
      .spacing(Space::Sm)
      .child(sent)
      .with_children(back)
  }
}

fn line_by_line(text: &str) -> String {
  let lines = text
    .split('\n')
    .map(|line| written_out(line.strip_suffix('\r').unwrap_or(line)));
  lines.collect::<Vec<_>>().join("\n")
}

#[derive(Clone, PartialEq)]
struct Half {
  id: Arc<str>,
  heading: &'static str,
  text: Arc<str>,
  pictures: usize,
}

struct HalfBox {
  rows: Signal<usize>,
  /// Not 0 while it folds: all of them have to be drawn until then.
  folds_from: Arc<AtomicUsize>,
  turns: Ref<u64>,
  folded: ElementRef,
  button: ElementRef,
  holds: Option<HoldsStill>,
  on_there: Arc<dyn Fn() + Send + Sync>,
}

impl Component for HalfBox {
  type Props = Half;

  fn create(ctx: &mut Ctx) -> Self {
    let (folds_from, redraws) = (Arc::new(AtomicUsize::new(0)), ctx.signal(0_u32));
    let on_there = {
      let folds_from = folds_from.clone();
      Arc::new(move || {
        if folds_from.swap(0, Ordering::Relaxed) != 0 {
          redraws.update(|times| *times = times.wrapping_add(1));
        }
      })
    };
    Self {
      rows: ctx.signal(ROWS),
      folds_from,
      turns: Ref::new(0),
      folded: ElementRef::new(),
      button: ElementRef::new(),
      holds: ctx.use_context(),
      on_there,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Half {
      id,
      heading,
      text,
      pictures,
    } = ctx.props::<Half>().clone();
    let (words, rows) = (Words::of(ctx), self.rows.get());
    let fold = Fold::of(&text, rows);
    let quiet = |text: &str| Text::new(text).variant(Type::Caption.wrapped()).color(Shade::Soft);
    let copies = (!text.is_empty()).then(|| copy(&format!("{id}-copy"), text.clone()));
    let mut body = Vec::new();
    if !text.is_empty() {
      let drawn = self.folds_from.load(Ordering::Relaxed);
      let shown = match drawn > rows {
        true => Fold::of(&text, drawn).shown,
        false => fold.shown,
      };
      let all = Column::new()
        .width(ALL)
        .align_items(Alignment::Start)
        .with_children(lines(&shown));
      let high = (rows == ROWS).then(|| self.folded.height());
      let all = reaches("lines", self.turns.get(), high, all, self.on_there.clone());
      let measured = (rows.max(drawn) > ROWS).then(|| self.measured(&Fold::of(&text, ROWS).shown));
      let all = Column::new().width(ALL).overflow_visible().child(all);
      body.push(all.with_children(measured).into());
    }
    match pictures {
      0 if text.is_empty() => body.push(quiet(&words.t("sent.nothing")).into()),
      0 => {}
      many => body.push(quiet(&words.t_count("sent.pictures", many)).into()),
    }
    let (keys, folding) = (Keys::of(ctx), format!("{id}-more"));
    let more = |label: &str, rows: usize| {
      let (shows, turns, folds_from) = (self.rows.clone(), self.turns.clone(), self.folds_from.clone());
      let (holds, button) = (self.holds.clone(), self.button.clone());
      let turn = move || {
        let before = shows.get_untracked();
        folds_from.store(if rows == ROWS { before } else { 0 }, Ordering::Relaxed);
        if let Some(holds) = holds.as_ref().filter(|_| rows == ROWS) {
          holds.folds(&button);
        }
        turns.update(|turns| *turns += 1);
        shows.set(rows);
      };
      folds(&words.t(label))
        .id(&*folding)
        .on_click(keys.presses().once(&folding, turn))
    };
    let button = match fold.is_whole {
      false => Some(more("common.show_more", fold.rows_after_press)),
      true if rows > ROWS => Some(more("common.show_less", ROWS)),
      true => None,
    };
    let note = fold.hidden_note.map(|note| {
      Column::new()
        .padding_left(Space::Md)
        .padding_right(Space::Md)
        .padding_top(Space::Xs)
        .child(quiet(&note))
    });
    // Its word stands under the text, and what is around the word further left.
    let button = button.map(|button| {
      Column::new()
        .padding_left(Space::Sm)
        .padding_top(Space::Xs)
        .ref_element(self.button.clone())
        .child(button)
    });
    boxed(&words.t(heading), copies, body)
      .id(id)
      .align_items(Alignment::Start)
      .with_children(note)
      .with_children(button)
  }
}

impl HalfBox {
  /// How high it is once it is folded depends on how wide it is by then.
  fn measured(&self, folded: &str) -> Element {
    let folded = Text::new(folded).variant(Type::Code.wrapped());
    Column::new()
      .key("measured")
      .absolute_position(0.0, 0.0)
      .width(ALL)
      .opacity(0.0)
      .inert(true)
      .ref_element(self.folded.clone())
      .child(folded)
      .into()
  }
}

pub(crate) fn folds(label: &str) -> Button {
  plain(label)
    .style(ButtonPart::Root, |part| {
      part.height(height::PANE_BUTTON).padding_x(Space::Xs)
    })
    .style(ButtonPart::Label, |part| {
      part.typography(Type::Caption).foreground(Shade::Soft)
    })
}
