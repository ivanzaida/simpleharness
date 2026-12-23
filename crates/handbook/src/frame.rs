use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text, WindowControlContent, WindowControlKind, WindowControls};
use lurq::core::{Memo, Signal};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::Length;
use simpleharness_link::settings::Theme;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::{scroll, segments, symbol};
use simpleharness_ui::dialogs::{Dialogs, Own};
use simpleharness_ui::keys::Keys;
use simpleharness_ui::rows::row;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{Radius, Shade, Space, Type};
use simpleharness_ui::window::{Around, chrome, pressable, title_bar};

use crate::pages::{self, Page};

const ALL: Dimension = Dimension::Pct(100.0);
const LIST: f32 = 200.0;
const LOOKS: f32 = 160.0;

#[derive(Clone)]
pub struct Book {
  pub around: Around<Own>,
  theme: Signal<Theme>,
  page: Signal<&'static Page>,
}

impl PartialEq for Book {
  fn eq(&self, other: &Self) -> bool {
    self.page.id() == other.page.id()
  }
}

impl Book {
  pub fn new(clock: Clock) -> Self {
    let (dialogs, theme) = (Dialogs::default(), Signal::new(Theme::default()));
    let around = Around {
      clock,
      keys: Keys::new(dialogs.clone(), Signal::new(true)),
      dialogs,
      theme: Memo::new({
        let theme = theme.clone();
        move || theme.get()
      }),
    };
    Self {
      around,
      theme,
      page: Signal::new(pages::first()),
    }
  }
}

pub struct Frame {
  book: Book,
}

impl Component for Frame {
  type Props = Book;

  fn create(ctx: &mut Ctx) -> Self {
    let book = ctx.props::<Book>().clone();
    book.around.provide(ctx);
    Self { book }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let title = Row::new()
      .flex(1.0)
      .padding_horizontal(Space::Lg)
      .child(Text::new("Handbook").variant(Type::Name));
    let looks = Row::new()
      .width(LOOKS)
      .padding_right(Space::Sm)
      .child(Element::component::<Looks>(self.book.clone()));
    let holds = Row::new()
      .width(ALL)
      .align_items(Alignment::Center)
      .child(title)
      .child(pressable::<Own>(looks));
    let title_bar = title_bar::<Own>(holds).controls(controls());
    let page = |ctx: &mut Ctx| {
      Row::new()
        .size(ALL, ALL)
        .padding_right(Space::Sm)
        .padding_bottom(Space::Sm)
        .child(ctx.mount::<List>(self.book.clone()))
        .child(ctx.mount::<Open>(self.book.clone()))
        .into()
    };
    self
      .book
      .around
      .window(ctx, chrome(title_bar), page)
      .background(Shade::Frame)
  }
}

fn controls() -> WindowControls {
  let kinds = [
    (WindowControlKind::Minimize, "minus"),
    (WindowControlKind::Maximize, "square"),
    (WindowControlKind::Restore, "copy"),
    (WindowControlKind::Close, "x"),
  ];
  kinds.into_iter().fold(WindowControls::new(), |controls, (kind, name)| {
    controls.content(
      kind,
      WindowControlContent::element(move |shade| symbol(name).color(shade).into()),
    )
  })
}

struct Looks;

impl Component for Looks {
  type Props = Book;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let theme = ctx.props::<Book>().theme.clone();
    let now = theme.get();
    segments(
      ctx,
      "Look",
      now,
      [(Theme::Dark, "Dark"), (Theme::Light, "Light")],
      move |chosen| {
        set(&theme, *chosen);
      },
      |look| look.id("look"),
    )
  }
}

struct List;

impl Component for List {
  type Props = Book;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let page = ctx.props::<Book>().page.clone();
    let open = page.get();
    let groups = pages::filled().map(|(heading, pages)| {
      let rows = pages.map(|listed| {
        let page = page.clone();
        row(listed.title)
          .id(format!("page-{}", listed.name))
          .selected(listed == open)
          .on_click(move |_| set(&page, listed))
      });
      let heading = Row::new()
        .padding_horizontal(Space::Sm)
        .padding_bottom(Space::Xs)
        .child(Text::new(heading).variant(Type::Caption).color(Shade::Soft));
      Column::new().child(heading).with_children(rows)
    });
    let list = Column::new()
      .id("list")
      .width(ALL)
      .spacing(Space::Lg)
      .padding(Space::Sm)
      .with_children(groups);
    Column::new()
      .width(LIST)
      .height(ALL)
      .child(scroll(list).height(Length::Fill))
  }
}

struct Open;

impl Component for Open {
  type Props = Book;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let page = ctx.props::<Book>().page.get();
    let shown = Column::new()
      .id("page")
      .width(ALL)
      .spacing(Space::Xl)
      .align_items(Alignment::Start)
      .padding(Space::Section)
      .child(Text::new(page.title).variant(Type::Heading))
      .child(ctx.mount_keyed::<Shown>(page.name, page));
    let scrolls = scroll(shown)
      .id("scrolls")
      .label(page.title)
      .height(Length::Fill)
      .key(page.name);
    Column::new()
      .flex(1.0)
      .min_width(0.0)
      .height(ALL)
      .rounded(Radius::Xl)
      .background(Shade::Panel)
      .child(scrolls)
  }
}

/// Mounted anew for each page: what a page keeps belongs to a place in it, and would be found again in the next one.
struct Shown;

impl Component for Shown {
  type Props = &'static Page;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let page = *ctx.props::<&'static Page>();
    page.draw(ctx)
  }
}
