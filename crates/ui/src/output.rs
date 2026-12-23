mod reader;

use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Stack, Text};
use lurq::core::{ElementRef, Memo, Ref, Signal};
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

/// So near to its end counts for lurq as there.
const NEAR: f32 = 2.0;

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
  rendered: Ref<Arc<Vec<Item>>>,
  /// lurq can render several times before it lays out, and only that moves the view.
  laid_out: Ref<Arc<Vec<Item>>>,
  /// A turn of the wheel ends as soon as lurq is sent there, so that the next render does not see where it went.
  goes_to_end: Ref<bool>,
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
    Self {
      reading,
      items,
      rendered: Ref::new(Arc::default()),
      laid_out: Ref::new(Arc::default()),
      goes_to_end: Ref::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let output = ctx.props::<Output>().clone();
    let (items, stands) = (self.items.get(), output.stands);
    let scroll = &self.reading.scroll;
    let end = scroll.content_height() - scroll.viewport_height();
    if end - scroll.scroll_target().1 <= NEAR {
      // By itself lurq stays there neither if everything has fitted before, nor if something above is gone.
      scroll.scroll_to_bottom_pending();
      self.goes_to_end.set(true);
    }
    let laid_out = self.laid_out.get();
    let moves_to = match self.goes_to_end.get() {
      true => end + come(&laid_out, &items),
      false => scroll.scroll_y() + gone(&laid_out, &items),
    };
    self.rendered.set(items.clone());
    let list = self
      .reading
      .list(ctx, &items)
      .overscan_px(self.reading.beside_once_at(moves_to))
      .estimate_height(about_so_high);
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

  fn after_layout(&self) {
    self.laid_out.set(self.rendered.get());
    self.goes_to_end.set(false);
    self.reading.after_layout();
  }
}

fn come(laid_out: &[Item], items: &[Item]) -> f32 {
  // The page that was the last one can have grown.
  let last = laid_out.iter().rev().find_map(Item::page);
  let come = items.iter().filter(|item| item.page() >= last);
  come.map(about_so_high).sum()
}

fn gone(laid_out: &[Item], items: &[Item]) -> f32 {
  let first = items.iter().find_map(Item::page);
  let gone = laid_out
    .iter()
    .filter(|item| item.page().is_some() && item.page() < first);
  gone.map(about_so_high).sum()
}

fn about_so_high(item: &Item) -> f32 {
  match item {
    Item::Top | Item::Bottom => Space::Sm.px(),
    Item::Says(_) => LINE,
    Item::Page(page) => page.about_so_many_lines() as f32 * LINE,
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
  row: Arc<ElementRef>,
}

impl Component for Lines {
  type Props = Drawn;

  fn create(ctx: &mut Ctx) -> Self {
    let (reading, row) = (Reading::of(ctx), Arc::new(ElementRef::new()));
    if let Item::Page(_) = ctx.props::<Drawn>().item {
      reading.has_row(&row);
    }
    Self { reading, row }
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
    let row = Column::new()
      .ref_element((*self.row).clone())
      .width(ALL)
      .padding(Padding::horizontal(beside(stands)));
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
