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
use simpleharness_link::later::OneOf;
use simpleharness_link::visible::written_out;

use crate::clock::Clock;
use crate::controls::{scroll, tip};
use crate::i18n::{Part, Words};
use crate::motion::unfolds;
use crate::output;
use crate::pane::in_one_line;
use crate::signals::set;
use crate::step::{Frame, Opens, cut, marks};
use crate::theme::{Shade, Space, Type, icon};
use crate::woken::{AROUND_TEXTS, BEFORE_WORDS, wide};
use crate::words::beginning_that_fits;

const ALL: Dimension = Dimension::Pct(100.0);
const LEAST: f32 = 64.0;

#[derive(Clone)]
pub struct OwnMessage {
  pub id: Arc<str>,
  pub agent: Arc<str>,
  pub words: Arc<str>,
  pub one_of: Option<OneOf>,
  pub went_at_in_ms: u64,
  pub is_open: bool,
  /// Made once, in `create`.
  pub on_press: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for OwnMessage {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.agent, &self.words) == (&other.id, &other.agent, &other.words)
      && (self.one_of, self.went_at_in_ms, self.is_open) == (other.one_of, other.went_at_in_ms, other.is_open)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<OwnMessage> for Element {
  fn from(own: OwnMessage) -> Self {
    Element::component_keyed::<Line>(own.id.clone(), own)
  }
}

struct Line {
  clock: Clock,
  room: ElementRef,
  width: Signal<f32>,
}

impl Component for Line {
  type Props = OwnMessage;

  fn create(ctx: &mut Ctx) -> Self {
    let (room, width) = (ElementRef::new(), ctx.signal(0.0));
    room.observe_rect_before_paint({
      let width = width.clone();
      move |room| set(&width, room.width)
    });
    Self {
      clock: Clock::of(ctx),
      room,
      width,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let own = ctx.props::<OwnMessage>().clone();
    let words = Words::of(ctx);
    let mut said = Said::of(&words, &own);
    let room = self.width.get();
    if room > 0.0 {
      said.cut_the_name(ctx.app_ref(), room - AROUND_TEXTS);
    }
    let went_at = words.in_full(own.went_at_in_ms, &self.clock.zone());
    let line = said.line(ctx, &own);
    let line = tip(&went_at).mount(ctx, line);
    let below = own.is_open.then(|| {
      let all = Text::new(&written_out(&own.words))
        .variant(Type::Label.wrapped())
        .color(Shade::Soft)
        .selectable(true);
      let all = scroll(all)
        .id(format!("{}-words", own.id))
        .label(&said.whole)
        .max_height(output::HIGH);
      Column::new().width(ALL).padding_left(BEFORE_WORDS).child(all)
    });
    Column::new()
      .width(ALL)
      .overflow_visible()
      .align_items(Alignment::Start)
      .ref_element(self.room.clone())
      .child(line)
      .child(unfolds("below", below.map(Element::from)).above(Space::Sm.px()))
  }
}

struct Said {
  words: String,
  planned_by: Vec<Piece>,
  whole: String,
}

struct Piece {
  text: String,
  is_name: bool,
}

impl Said {
  fn of(words: &Words, own: &OwnMessage) -> Self {
    let (line, agent) = (in_one_line(&own.words), written_out(&own.agent).into_owned());
    let (parts, number, all) = match own.one_of {
      None => (words.t_parts("own_message.planned"), String::new(), String::new()),
      Some(OneOf { number, all }) => (
        words.t_parts("own_message.planned_one_of"),
        words.number(number as usize),
        words.number(all as usize),
      ),
    };
    let (mut whole, mut planned_by) = (String::new(), Vec::<Piece>::new());
    for part in parts {
      let (text, is_name) = match part {
        Part::Place(name) if name == "words" => {
          whole.push_str(&line);
          continue;
        }
        Part::Place(name) if name == "agent" => (agent.clone(), true),
        Part::Place(name) if name == "number" => (number.clone(), false),
        Part::Place(_) => (all.clone(), false),
        Part::Text(text) => (text, false),
      };
      whole.push_str(&text);
      match planned_by.last_mut() {
        Some(before) if !before.is_name && !is_name => before.text.push_str(&text),
        _ => planned_by.push(Piece { text, is_name }),
      }
    }
    // The line has a gap of its own between the two.
    if let Some(first) = planned_by.first_mut() {
      first.text = first.text.trim_start().to_owned();
    }
    Self {
      words: line,
      planned_by,
      whole,
    }
  }

  fn cut_the_name(&mut self, app: &App, room: f32) {
    let wide = |text: &str| wide(app, text, Type::Label);
    let words = wide(&self.words).min(LEAST);
    let others = self.planned_by.iter().filter(|piece| !piece.is_name);
    let others: f32 = others.map(|piece| wide(&piece.text)).sum();
    for name in self.planned_by.iter_mut().filter(|piece| piece.is_name) {
      name.text = beginning_that_fits(&name.text, |name| wide(name) <= room - words - others);
    }
  }

  fn line(&self, ctx: &mut Ctx, own: &OwnMessage) -> Element {
    let text = |says: &str| cut(Text::new(says).variant(Type::Label).nowrap());
    let words = Row::new()
      .flex_shrink(1.0)
      .shrink_limit(ShrinkLimit::ContentOr(LEAST))
      .shrink_then(2, ShrinkLimit::MinSize)
      .child(text(&self.words));
    let planned_by = self.planned_by.iter().map(|piece| text(&piece.text).color(Shade::Soft));
    let planned_by = Row::new()
      .flex_shrink(1.0)
      .shrink_order(1)
      .with_children(planned_by.collect::<Vec<Text>>());
    let symbol = icon("clock").size(IconSize::Sm);
    let symbol = if own.is_open { symbol.color(Shade::Soft) } else { symbol };
    let opens = Opens::Below { is_open: own.is_open };
    let inside = [symbol.into(), words.into(), planned_by.into()].into_iter();
    let frame = Frame {
      id: format!("{}-line", own.id).into(),
      name: self.whole.clone(),
      opens,
      shade: if own.is_open { Shade::Text } else { Shade::Soft },
      keeps_the_focus: false,
      on_press: Some(own.on_press.clone()),
    };
    frame.around(ctx, inside.chain(marks(opens, false, own.is_open, true)).collect())
  }
}
