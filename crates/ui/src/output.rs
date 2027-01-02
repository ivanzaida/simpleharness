mod reader;

use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Text};
use lurq::core::{ElementRef, Memo, Signal};
use lurq::layout::quad::RichTextSpan;
use lurq::layout::text_style::TextStyle;
use lurq::node::Element;
use lurq::node::padding::Padding;

use self::reader::{Item, Page, Reader};
use crate::code::{ALL, Reading, Stands};
use crate::controls::scrolled::NEAR;
use crate::copy::copy;
use crate::i18n::Words;
use crate::reply::block::heading;
use crate::theme::{Shade, Space, Type};

const LINE: f32 = 18.0;

pub const HIGH: f32 = 10.0 * LINE;

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Printed {
  pub pieces: Vec<Arc<str>>,
  pub bytes_before: u64,
  pub bytes_not_kept: u64,
  /// Until the runner has answered it is not known whether nothing was printed.
  pub is_there: bool,
  pub is_over: bool,
  pub is_gone: bool,
}

impl Printed {
  /// An output only ever grows, so another text is another output and has a signal of its own.
  pub fn whole(text: impl Into<Arc<str>>) -> Signal<Self> {
    Signal::new(Self {
      pieces: vec![text.into()],
      is_there: true,
      is_over: true,
      ..Self::default()
    })
  }
}

/// It begins at its end and stays there while more comes.
#[derive(Clone)]
pub struct Output {
  pub id: Arc<str>,
  pub label: Arc<str>,
  /// Stands above it, beside a button that copies all of it.
  pub heading: Option<Arc<str>>,
  pub printed: Signal<Printed>,
  pub stands: Stands,
}

impl PartialEq for Output {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.label, &self.heading, self.stands) == (&other.id, &other.label, &other.heading, other.stands)
      && self.printed.id() == other.printed.id()
  }
}

impl From<Output> for Element {
  fn from(output: Output) -> Self {
    Element::component_keyed::<OutputView>(format!("{} {}", output.id, output.printed.id()), output)
  }
}

pub fn in_place_of_output(id: &str, says: &str) -> Element {
  let says = Text::new(says).variant(Type::Caption.wrapped()).color(Shade::Soft);
  Stands::InChat
    .frame()
    .id(id)
    .padding_horizontal(beside(Stands::InChat))
    .padding_vertical(Space::Sm)
    .child(says)
    .into()
}

struct OutputView {
  reading: Reading,
  items: Memo<Arc<Vec<Item>>>,
}

impl Component for OutputView {
  type Props = Output;

  fn create(ctx: &mut Ctx) -> Self {
    let Output {
      id, printed, stands, ..
    } = ctx.props::<Output>().clone();
    let stood = stands.kept(ctx, &id);
    // Read anew, an output whose beginning is gone would have its pages begin at other lines.
    let reader: Arc<Mutex<Reader>> = stands.kept(ctx, &format!("{id} {}", printed.id()));
    let reading = Reading::provide(ctx, id, stood);
    reading.scroll.set_sticks_to_end(true);
    // A memo is worked out by whoever writes its signal, which is not the window's thread.
    let items = ctx.memo(move || {
      let mut reader = reader.lock().unwrap_or_else(PoisonError::into_inner);
      printed.with(|printed| reader.read(printed))
    });
    Self { reading, items }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let output = ctx.props::<Output>().clone();
    let (items, stands, is_below_heading) = (self.items.get(), output.stands, output.heading.is_some());
    let scroll = &self.reading.scroll;
    let end = scroll.content_height() - scroll.viewport_height();
    if end - scroll.scroll_target().1 <= NEAR {
      // By itself lurq stays there neither if everything has fitted before, nor if something above is gone.
      scroll.scroll_to_bottom_pending();
    }
    self.reading.keeps_only(items.iter().map(Item::key));
    let before = self.reading.clone();
    let about = move |item: &Item| {
      let before = before.height_before(item.key());
      before.unwrap_or_else(|| about_so_high(item, stands))
    };
    let list = self.reading.list(ctx, &items).estimate_height(about);
    let list = stands
      .holds(list, HIGH)
      .mount_keyed::<Lines, _, _, _>(Item::key, move |item| Drawn {
        item: item.clone(),
        stands,
        is_below_heading,
      });
    let words = Words::of(ctx);
    let around = around(stands);
    let mut frame = stands.frame().padding_bottom(around);
    frame = match &output.heading {
      Some(says) => {
        let copy = copy(&format!("{}-copy", output.id), reader::copied(&words, &items).into());
        frame.child(heading(says, Some(copy), beside(stands)))
      }
      None => frame.padding_top(around),
    };
    self
      .reading
      .region(frame, &output.label, move || reader::copied(&words, &items))
      .child(list)
  }
}

fn about_so_high(item: &Item, stands: Stands) -> f32 {
  match item {
    Item::Top | Item::Bottom => edge(stands),
    Item::Says(_) => LINE,
    Item::Page(page) => page.about_so_many_lines() as f32 * LINE,
  }
}

/// Ten whole lines are in a frame at its beginning and at its end only if the room around them does not scroll with them.
fn around(stands: Stands) -> f32 {
  match stands {
    Stands::InPane => 0.0,
    Stands::InChat => Space::Sm.px(),
  }
}

fn edge(stands: Stands) -> f32 {
  match stands {
    Stands::InPane => Space::Md.px(),
    Stands::InChat => 0.0,
  }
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
  key: String,
  element: ElementRef,
  reading: Reading,
}

impl Component for Lines {
  type Props = Drawn;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      key: ctx.props::<Drawn>().item.key(),
      element: ElementRef::new(),
      reading: Reading::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Drawn {
      item,
      stands,
      is_below_heading,
    } = ctx.props::<Drawn>().clone();
    let row = Column::new()
      .ref_element(self.element.clone())
      .width(ALL)
      .padding(Padding::horizontal(beside(stands)));
    match item {
      Item::Top if is_below_heading => row,
      Item::Top | Item::Bottom => row.height(edge(stands)),
      Item::Says(says) => {
        let says = says.text(&Words::of(ctx));
        row.child(Text::new(&says).variant(Type::Caption.wrapped()).color(Shade::Soft))
      }
      Item::Page(page) => {
        let mut lines = Column::new().width(ALL).min_height(LINE).child(colored(ctx, &page));
        if self.reading.is_all() {
          lines = lines.background(Shade::Selection);
        }
        row.child(lines)
      }
    }
  }

  fn after_layout(&self) {
    self.reading.is_laid_out(&self.key, &self.element);
  }
}

fn colored(ctx: &Ctx, page: &Page) -> Text {
  let theme = ctx.theme();
  let style = theme.typography_style(Type::Code.wrapped());
  let words = Words::of(ctx);
  let spans = page.runs(&words).map(|(text, shade)| {
    let color = theme.palette_color(shade);
    RichTextSpan::new(&*text, TextStyle { color, ..style.clone() })
  });
  Text::rich(spans).selectable(true)
}
