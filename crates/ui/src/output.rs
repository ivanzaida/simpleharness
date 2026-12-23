mod reader;

use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Stack, Text, VirtualizedList};
use lurq::core::{Memo, Signal};
use lurq::layout::StackAlignment;
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use lurq::node::Element;
use lurq::node::padding::Padding;

use self::reader::{Item, Page, Reader};
use crate::code::{ALL, Reading, Stands};
use crate::copy::copy;
use crate::rows::cut;
use crate::theme::{Shade, Space, Type};

const LINE: f32 = 18.0;

const HIGH: f32 = 10.0 * LINE + 2.0 * Space::Sm.px();

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Printed {
  pub pieces: Vec<Arc<str>>,
  /// So many bytes came before `pieces` and are not kept.
  pub before: u64,
  /// Until the runner has answered it is not known whether nothing was printed.
  pub is_there: bool,
  pub is_over: bool,
  pub is_gone: bool,
}

/// It begins at its end and stays there while more comes.
#[derive(Clone)]
pub struct Output {
  pub id: Arc<str>,
  pub label: Arc<str>,
  /// The label stands above it then, beside a button that copies all of it.
  pub has_heading: bool,
  pub printed: Signal<Printed>,
  pub stands: Stands,
}

impl PartialEq for Output {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, self.has_heading, self.stands) == (&other.id, &other.label, other.has_heading, other.stands)
      && self.printed.id() == other.printed.id()
  }
}

impl From<Output> for Element {
  fn from(output: Output) -> Self {
    Element::component_keyed::<OutputView>(format!("{} {}", output.id, output.printed.id()), output)
  }
}

struct OutputView {
  reading: Reading,
  items: Memo<Arc<Vec<Item>>>,
}

impl Component for OutputView {
  type Props = Output;

  fn create(ctx: &mut Ctx) -> Self {
    let Output { id, printed, .. } = ctx.props::<Output>().clone();
    let reading = Reading::provide(ctx, id);
    reading.scroll.set_sticks_to_end(true);
    // A memo is worked out by whoever writes its signal, which is not the window's thread.
    let reader = Mutex::new(Reader::default());
    let items = ctx.memo(move || {
      let mut reader = reader.lock().unwrap_or_else(PoisonError::into_inner);
      printed.with(|printed| reader.read(printed))
    });
    Self { reading, items }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let output = ctx.props::<Output>().clone();
    let (items, stands) = (self.items.get(), output.stands);
    let scroll = &self.reading.scroll;
    if scroll.content_height() <= scroll.viewport_height() {
      // For lurq, what fits is not at its end, and would not stay there once it no longer fits.
      scroll.scroll_to_bottom_pending();
    }
    let bar = ctx.theme().scrollbar().clone();
    let list = VirtualizedList::new_shared(ctx, items.clone())
      .with_scroll_state(self.reading.scroll.clone())
      .scrollbar(bar)
      .estimate_height(|item| match item {
        Item::Top | Item::Bottom => Space::Sm.px(),
        Item::Says(_) => LINE,
        Item::Page(page) => page.about_so_many_lines() as f32 * LINE,
      });
    let list = stands
      .holds(list, HIGH)
      .mount_keyed::<Lines, _, _, _>(Item::key, move |item| Drawn {
        item: item.clone(),
        stands,
        is_below_heading: output.has_heading,
      });
    let mut frame = stands.frame();
    if output.has_heading {
      frame = frame.child(heading(&output, reader::copied(&items)));
    }
    self
      .reading
      .region(frame, &output.label, move || reader::copied(&items))
      .child(list)
  }
}

/// As it is drawn. The button is higher and lies over what is below.
const HEADING: f32 = 15.0 + Space::Sm.px();

fn heading(output: &Output, all: String) -> Element {
  let label = Row::new()
    .width(ALL)
    .padding(Padding::horizontal(beside(output.stands)).top(Space::Sm))
    .child(cut(&output.label, Type::Caption).color(Shade::Soft));
  let button = Row::new()
    .padding(Padding::new().top(1.0).right(Space::Xs))
    .child(copy(&format!("{}-copy", output.id), all.into()));
  Stack::new()
    .size(ALL, HEADING)
    .overflow_visible()
    .stack_align(StackAlignment::TopEnd)
    .child(label)
    .child(button)
    .into()
}

fn beside(stands: Stands) -> Space {
  match stands {
    Stands::InPane => Space::Lg,
    Stands::InChat => Space::Md,
  }
}

#[derive(Clone, PartialEq)]
struct Drawn {
  item: Item,
  stands: Stands,
  is_below_heading: bool,
}

struct Lines {
  reading: Reading,
}

impl Component for Lines {
  type Props = Drawn;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      reading: Reading::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Drawn {
      item,
      stands,
      is_below_heading,
    } = ctx.props::<Drawn>().clone();
    let edge = match stands {
      Stands::InPane => Space::Md,
      Stands::InChat => Space::Sm,
    };
    let row = Column::new().width(ALL).padding(Padding::horizontal(beside(stands)));
    match item {
      Item::Top if is_below_heading => row.height(Space::Xs.px()),
      Item::Top | Item::Bottom => row.height(edge.px()),
      Item::Says(says) => row.child(Text::new(&says).variant(Type::Caption.wrapped()).color(Shade::Soft)),
      Item::Page(page) => {
        let mut lines = Column::new().width(ALL).min_height(LINE).child(colored(ctx, &page));
        if self.reading.is_all() {
          lines = lines.background(Shade::Selection);
        }
        row.child(lines)
      }
    }
  }
}

fn colored(ctx: &Ctx, page: &Page) -> Text {
  let theme = ctx.theme();
  let style = theme.typography_style(Type::Code.wrapped());
  let spans = page.runs().map(|(text, shade)| {
    let color = theme.palette_color(shade);
    RichTextSpan::new(text, TextStyle { color, ..style.clone() })
  });
  Text::rich(spans).selectable(true)
}
