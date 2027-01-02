mod beside;
mod coloured;
mod language;
mod lines;
mod note;
mod painted;
mod reading;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, VirtualizedList};
use lurq::node::Element;
use lurq::node::dimension::Dimension;

pub(crate) use self::beside::{Beside, Built, Colours, Job, up_to};
pub(crate) use self::coloured::{Coloured, LARGEST, Run, pieces};
pub(crate) use self::language::Language;
pub(crate) use self::lines::{Item, LONGEST, Line, Opens, Place, Sign, Texts, copied, list, parts, text_of};
pub(crate) use self::note::{Ends, Note};
pub use self::painted::ColouredLines;
pub(crate) use self::painted::{painted, without_written_out};
pub(crate) use self::reading::{Reading, Stood};
use crate::i18n::Words;
use crate::kept::Kept;
use crate::theme::{Radius, Shade, Space};

pub(crate) const ALL: Dimension = Dimension::Pct(100.0);

/// As high as the lines that are drawn of a file while it is written.
const HIGH: f32 = 12.0 * lines::HIGH + 2.0 * Space::Sm.px();

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
  /// It fills the room that it is given, which has to have a height.
  InPane,
  /// In a frame, as high as its lines and no higher than a few of them. Then it scrolls.
  InChat,
}

impl Stands {
  pub(crate) fn frame(self) -> Column {
    match self {
      Self::InPane => Column::new().size(ALL, ALL),
      Self::InChat => Column::new()
        .width(ALL)
        .rounded(Radius::Lg)
        .background(Shade::Frame)
        .border_inside(1.0, Shade::Line)
        .clip(),
    }
  }

  pub(crate) fn kept<T: Clone + Default + Send + Sync + 'static>(self, ctx: &mut Ctx, id: &str) -> T {
    match self {
      Self::InPane => Kept::of(ctx).get(id, T::default),
      Self::InChat => T::default(),
    }
  }

  pub(crate) fn holds<'c, T>(self, list: VirtualizedList<'c, T>, high: f32) -> VirtualizedList<'c, T> {
    match self {
      Self::InPane => list.width(ALL).flex(1.0),
      Self::InChat => list.width(ALL).max_height(high),
    }
  }
}

#[derive(Clone, PartialEq)]
pub struct File {
  pub id: Arc<str>,
  /// The language of the text is known by it.
  pub label: Arc<str>,
  pub text: Arc<str>,
  /// So many bytes come after `text`.
  pub missing: u64,
  pub stands: Stands,
}

impl From<File> for Element {
  fn from(file: File) -> Self {
    Element::component_keyed::<FileView>(file.id.clone(), file)
  }
}

struct FileView {
  reading: Reading,
  colours: Colours,
}

impl Component for FileView {
  type Props = File;

  fn create(ctx: &mut Ctx) -> Self {
    let (id, stands) = (ctx.props::<File>().id.clone(), ctx.props::<File>().stands);
    let stood = stands.kept(ctx, &id);
    Self {
      reading: Reading::provide(ctx, id, stood),
      colours: Colours::of(Built::InView),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let file = ctx.props::<File>().clone();
    let items = Arc::new(items(&file));
    let (coloured, rest) = self.colours.follow(Language::of_file(&file.label), &file.text);
    let text = Arc::new(Whole {
      text: file.text,
      coloured,
    });
    let words = Words::of(ctx);
    let list = list(ctx, &self.reading, &items, text.clone(), |list| {
      file.stands.holds(list, HIGH)
    });
    self
      .reading
      .region(file.stands.frame(), &file.label, move || copied(&words, &items, &*text))
      .child(list)
      .with_children(rest)
  }
}

struct Whole {
  text: Arc<str>,
  coloured: Option<Arc<Coloured>>,
}

impl Texts for Whole {
  fn of(&self, _: Sign) -> &str {
    &self.text
  }

  fn coloured(&self, _: Sign) -> Option<&Coloured> {
    self.coloured.as_deref()
  }
}

fn items(file: &File) -> Vec<Item> {
  let mut items = vec![Item::Edge("top", Space::Sm)];
  let mut begins = 0;
  for (at, line) in file.text.split_inclusive('\n').enumerate() {
    let bytes = begins..begins + text_of(line).len();
    begins += line.len();
    items.push(Item::Line(Line::cut(&file.text, Sign::Same, at, at, bytes)));
  }
  if file.text.is_empty() && file.missing == 0 {
    items.push(Item::note(0, Note::EmptyFile));
  }
  if file.missing > 0 {
    items.push(Item::note(0, Note::GoesOn { bytes: file.missing }));
  }
  items.push(Item::Edge("bottom", Space::Sm));
  items
}
