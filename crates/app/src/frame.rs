pub mod room;
pub mod shortcuts;
pub mod size;
pub mod title_bar;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseEvent;
use lurq::components::{Column, Row, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::sidebar;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{NOT_NOW, Radius, Shade, Space};
use simpleharness_ui::window::{Around, chrome, title_bar};

use crate::chat::{Chat, ChatProps};
use crate::desk::Desk;
use crate::first_start::FirstStart;
use crate::frame::room::over::{LaidOver, PlaceOfPanes, PlaceOver};
use crate::frame::room::{DETAILS, GAP, Layout, Measure, Part, Stands, View};
use crate::frame::shortcuts::Shortcuts;
use crate::frame::size::Keep;
use crate::frame::title_bar::{ButtonsOfWindow, TitleBar};
use crate::known::OpenChat;
use crate::place::{Dialog, Place};
use crate::runner_gone::{RunnerLine, RunnerLineProps, RunnerPage};
use crate::settings::{Settings, SettingsProps, SettingsSidebar};
use crate::side::details::{Details, DetailsProps};
use crate::side::panes::{Panes, PanesProps};
use crate::sidebar::Sidebar;

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST_PAGE: f32 = 800.0;

pub struct Frame {
  desk: Desk,
  around: Around<Dialog>,
  shortcuts: Shortcuts,
}

impl Component for Frame {
  type Props = Desk;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = ctx.props::<Desk>().clone();
    let around = desk.around();
    around.provide(ctx);
    ctx.provide(desk.clone());
    ctx.provide(Layout::new(&desk));
    Self {
      around,
      shortcuts: Shortcuts::of(&desk),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let title_bar =
      title_bar::<Dialog>(Element::component::<TitleBar>(())).trailing(Element::component::<ButtonsOfWindow>(()));
    let page = |ctx: &mut Ctx| {
      let (measure, keep) = (ctx.mount::<Measure>(()), ctx.mount::<Keep>(()));
      let middle = ctx.mount::<Middle>(());
      let page = Column::new().size(ALL, ALL).child(measure).child(keep).child(middle);
      page.into()
    };
    let window = self
      .around
      .window(ctx, chrome(title_bar), page)
      .background(Shade::Frame);
    self.shortcuts.on(&self.desk, window)
  }
}

struct Middle {
  desk: Desk,
  layout: Layout,
}

impl Component for Middle {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      layout: Layout::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Self { desk, layout } = self;
    let (view, laid_over) = (layout.view(), layout.laid_over().get());
    let chat = desk.known.shown().get();
    // Before the runner was ever there the sidebar has nothing that could be pressed, and is dimmed by itself.
    let is_off = desk.known.is_away() && view != View::NothingYet;
    let has_sidebar = layout.has_sidebar();
    let sidebar = has_sidebar.then(|| {
      let sidebar = mount_sidebar(ctx, view, is_off);
      Column::new()
        .id("place-of-sidebar")
        .size(sidebar::WIDTH, ALL)
        .flex_shrink(0.0)
        .child(sidebar)
    });
    let panel = Row::new()
      .id("page")
      .flex(1.0)
      .min_width(0.0)
      .height(ALL)
      .rounded(Radius::Xl)
      .background(Shade::Panel);
    let panel = match view {
      View::NothingYet => panel
        .align_items(Alignment::Center)
        .justify(Justify::Center)
        .child(ctx.mount_keyed::<RunnerPage>("runner-page", ())),
      View::Settings | View::NoProject => {
        let page = match desk.places.now().get() {
          Place::Settings(page) => ctx.mount_keyed::<Settings>("settings", SettingsProps { page }),
          _ => ctx.mount_keyed::<FirstStart>("first-start", ()),
        };
        let page = Row::new().width(ALL).flex(1.0).min_height(0.0).child(page);
        let line = ctx.mount_keyed::<LineBelow>("runner-line", RunnerLineProps { chat: chat.clone() });
        panel.child(Column::new().size(ALL, ALL).child(page).child(line))
      }
      View::NewChat | View::Chat => {
        let key = format!("chat-{}", chat.identity);
        let details = layout.has_details().then(|| {
          let details = mount_details(ctx, &chat, is_off);
          Column::new()
            .id("place-of-details")
            .size(DETAILS, ALL)
            .flex_shrink(0.0)
            .child(details)
        });
        let chat = ctx.mount_keyed::<Chat>(&key, ChatProps { chat: chat.clone() });
        panel.child(chat).with_children(details)
      }
    };
    let stands = layout.fit().get().panes;
    let panes = stands.map(|stands| {
      let panes = ctx.mount_keyed::<Panes>(&format!("panes-{}", chat.identity), PanesProps { chat: chat.clone() });
      ctx.mount_keyed_with::<PlaceOfPanes>("place-of-panes", stands, vec![panes])
    });
    let over = laid_over.map(|part| {
      let (key, holds) = match part {
        Part::Details => ("details-over", mount_details(ctx, &chat, is_off)),
        Part::Sidebar | Part::Panes => ("sidebar-over", mount_sidebar(ctx, view, is_off)),
      };
      let has_panes_beside = matches!(stands, Some(Stands::Beside(_)));
      let laid_over = LaidOver { part, has_panes_beside };
      ctx.mount_keyed_with::<PlaceOver>(key, laid_over, vec![holds])
    });
    let beside = match stands {
      Some(Stands::Beside(width)) => GAP + width + GAP,
      _ => GAP,
    };
    let page = Row::new()
      .size(ALL, ALL)
      .spacing(GAP)
      .padding_left(if has_sidebar { 0.0 } else { GAP })
      .padding_right(beside)
      .padding_bottom(GAP)
      .with_children(sidebar)
      .child(panel);
    let pressed = layout.clone();
    // In a row lurq would give a press on what lies over the page to that below it as well.
    Stack::new()
      .width(ALL)
      .flex(1.0)
      .min_height(0.0)
      .ref_element(layout.page().clone())
      .on_mouse_down(move |_: MouseEvent| pressed.is_pressed())
      .child(page)
      .with_children(panes)
      .with_children(over)
  }
}

/// `RunnerLine` comes and goes and does not say so, and without it there is to be no gap.
struct LineBelow {
  line: ElementRef,
  is_there: Signal<bool>,
}

impl Component for LineBelow {
  type Props = RunnerLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (line, is_there) = (ElementRef::new(), ctx.signal(false));
    line.observe_rect_before_paint({
      let is_there = is_there.clone();
      move |rect| set(&is_there, rect.height > 0.0)
    });
    Self { line, is_there }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<RunnerLineProps>().clone();
    let line = Column::new()
      .id("line-below")
      .width(ALL)
      .max_width(WIDEST_PAGE)
      .ref_element(self.line.clone())
      .child(ctx.mount::<RunnerLine>(props));
    let below = Column::new()
      .width(ALL)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Xl)
      .child(line);
    match self.is_there.get() {
      true => below.padding_bottom(Space::Md),
      false => below,
    }
  }
}

fn mount_sidebar(ctx: &mut Ctx, view: View, is_off: bool) -> Element {
  match view {
    View::Settings => ctx.mount_keyed::<SettingsSidebar>("settings-sidebar", ()),
    _ => {
      let sidebar = ctx.mount_keyed::<Sidebar>("sidebar", ());
      dimmed(sidebar, is_off).into()
    }
  }
}

fn mount_details(ctx: &mut Ctx, chat: &OpenChat, is_off: bool) -> Element {
  let key = format!("details-{}", chat.identity);
  let details = ctx.mount_keyed::<Details>(&key, DetailsProps { chat: chat.clone() });
  dimmed(details, is_off).into()
}

pub fn dimmed(what: Element, is_off: bool) -> Column {
  Column::new()
    .size(ALL, ALL)
    .opacity(if is_off { NOT_NOW } else { 1.0 })
    .inert(is_off)
    .child(what)
}
