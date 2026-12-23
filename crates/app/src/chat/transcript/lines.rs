use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseEvent, ScrollEvent};
use lurq::components::{Column, Stack, VirtualizedList};
use lurq::core::Memo;
use lurq::layout::StackAlignment;
use lurq::node::Element;
use lurq::node::padding::Padding;
use simpleharness_ui::chat::to_the_end;
use simpleharness_ui::controls::focus;
use simpleharness_ui::reply::Pressed;
use simpleharness_ui::theme::Space;

use super::reading::Reading;
use super::row::{LineRow, OnPress, RowProps, about};
use super::{ALL, TranscriptProps};
use crate::desk::Desk;
use crate::place::Pane;
use crate::story::{Key, Line, Says};

#[derive(Clone)]
pub enum Item {
  Line { line: Arc<Line>, at: usize, above: Space },
  Bottom(Space),
}

impl Item {
  pub fn key(&self) -> Option<Key> {
    match self {
      Self::Line { line, .. } => Some(line.key),
      Self::Bottom(_) => None,
    }
  }

  fn name(&self) -> String {
    self.key().map_or_else(|| "bottom".to_owned(), |key| key.to_string())
  }

  fn height(&self, reading: &Reading) -> f32 {
    match self {
      Self::Bottom(space) => space.px(),
      Self::Line { line, above, .. } => {
        let known = reading.height(line.key);
        known.unwrap_or_else(|| above.px() + about(&line.says))
      }
    }
  }

  fn space(&self) -> Space {
    match self {
      Self::Line { above, .. } => *above,
      Self::Bottom(space) => *space,
    }
  }
}

/// A row finds its line by itself, so that a further piece of a text is no other list.
impl PartialEq for Item {
  fn eq(&self, other: &Self) -> bool {
    (self.key(), self.space()) == (other.key(), other.space())
  }
}

fn items(lines: &[Arc<Line>], is_helper: bool) -> Vec<Item> {
  let (first, bottom) = if is_helper {
    (Space::Md, Space::Md)
  } else {
    (Space::Xl, Space::Lg)
  };
  let rows = lines.iter().enumerate().map(|(at, line)| Item::Line {
    line: line.clone(),
    at,
    above: match &line.says {
      _ if at == 0 => first,
      Says::You { .. } | Says::Agent(_) | Says::Task(_) => first,
      _ => Space::Sm,
    },
  });
  rows.chain([Item::Bottom(bottom)]).collect()
}

/// Behind the last text only the plan can stand while the text goes on.
fn growing(lines: &[Arc<Line>]) -> Option<Key> {
  let last = lines.iter().rev().find(|line| !matches!(line.says, Says::Plan(_)))?;
  matches!(last.says, Says::Text(_)).then_some(last.key)
}

pub struct Lines {
  of: TranscriptProps,
  reading: Reading,
  items: Memo<Arc<Vec<Item>>>,
  growing: Memo<Option<Key>>,
  on_press: OnPress,
  on_end: Arc<dyn Fn() + Send + Sync>,
}

impl Component for Lines {
  type Props = TranscriptProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, of) = (Desk::of(ctx), ctx.props::<TranscriptProps>().clone());
    let whose = of.helper.map_or(Key::Entry(0), |helper| Key::Several(helper.into()));
    let reading = of.chat.own::<Reading>(whose).get_untracked();
    reading.comes_back();
    ctx.provide(reading.clone());
    let items = {
      let of = of.clone();
      ctx.memo(move || Arc::new(items(&of.lines(), of.helper.is_some())))
    };
    let growing = {
      let of = of.clone();
      ctx.memo(move || {
        let (lines, goes_on) = (of.lines(), of.goes_on());
        growing(&lines).filter(|_| goes_on)
      })
    };
    if of.helper.is_none() {
      let reading = reading.clone();
      ctx.watch(&of.chat.sending, move |is_sending| {
        if *is_sending {
          reading.to_the_end();
        }
      });
    }
    let on_press = Arc::new(move |pressed| match pressed {
      Pressed::Page(url) => desk.show(&url),
      Pressed::File(path) => desk.side.open(Pane::File { path }),
    });
    let on_end = {
      let (reading, focus) = (reading.clone(), ctx.focus_handle());
      Arc::new(move || {
        reading.to_the_end();
        // The button is gone then.
        focus.focus(reading.region());
      })
    };
    Self {
      of,
      reading,
      items,
      growing,
      on_press,
      on_end,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let bar = ctx.theme().scrollbar().clone();
    let [turned, estimated, pressed, keyed] = [(); 4].map(|()| self.reading.clone());
    let row = RowProps {
      of: self.of.clone(),
      item: Item::Bottom(Space::Sm),
      reading: self.reading.clone(),
      growing: self.growing.clone(),
      on_press: self.on_press.clone(),
    };
    let items = self.items.get();
    let is_new = |item: &&Item| item.key().is_none_or(|key| self.reading.height(key).is_none());
    let new = items.iter().rev().take_while(is_new);
    let comes = new.map(|item| item.height(&self.reading)).sum();
    let list = VirtualizedList::new_shared(ctx, items)
      .with_scroll_state(self.reading.scroll().clone())
      .scrollbar(bar)
      .overscan_px(self.reading.beside(comes))
      .estimate_height(move |item| item.height(&estimated))
      .on_scroll(move |event: ScrollEvent| turned.turns(event.delta_y))
      .width(ALL)
      .flex(1.0)
      .mount_keyed::<LineRow, _, _, _>(Item::name, move |item| RowProps {
        item: item.clone(),
        ..row.clone()
      });
    let (id, name) = match self.of.helper {
      None => ("lines".to_owned(), "What was said and done"),
      Some(helper) => (format!("lines-of-{helper}"), "What the helper did"),
    };
    let end = ToTheEndProps {
      id: format!("{id}-end").into(),
      reading: self.reading.clone(),
      on_press: self.on_end.clone(),
    };
    let region = Column::new()
      .id(id)
      .size(ALL, ALL)
      .ref_element(self.reading.region().clone())
      .tab_index(0)
      .describe("a11y_role", "region")
      .describe("a11y_name", name)
      .focus_visible(|style| style.outline(focus().offset(-2.0)))
      .on_key_down(move |event: KeyboardEvent| {
        if event.focus_within && keyed.takes_key(&event) {
          event.stop_propagation();
          event.prevent_default();
        }
      })
      .on_mouse_down(move |event: MouseEvent| pressed.takes_press(&event))
      .child(list);
    Stack::new()
      .size(ALL, ALL)
      .stack_align(StackAlignment::BottomCenter)
      .child(region)
      .child(ctx.mount_keyed::<ToTheEnd>("end", end))
  }

  fn after_layout(&self) {
    self.reading.settle();
  }
}

#[derive(Clone)]
struct ToTheEndProps {
  id: Arc<str>,
  reading: Reading,
  on_press: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for ToTheEndProps {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.reading) == (&other.id, &other.reading) && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

struct ToTheEnd;

impl Component for ToTheEnd {
  type Props = ToTheEndProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ToTheEndProps { id, reading, on_press } = ctx.props::<ToTheEndProps>().clone();
    if !reading.is_away().get() {
      return Column::new();
    }
    let button = to_the_end().id(&*id).on_click(move |_| on_press());
    // Its shadow reaches further than it does.
    Column::new()
      .overflow_visible()
      .padding(Padding::new().bottom(Space::Md))
      .child(button.mount(ctx))
  }
}
