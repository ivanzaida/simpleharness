pub mod room;
pub mod shortcuts;
pub mod size;
pub mod title_bar;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::{KeyboardEvent, MouseButton, MouseEvent};
use lurq::components::{Column, Row, Stack};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::menu::OnPage;
use simpleharness_ui::sidebar;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{NOT_NOW, Radius, Shade, Space};
use simpleharness_ui::window::{Around, Edge, chrome, title_bar};

use crate::chat::{Chat, ChatProps};
use crate::desk::Desk;
use crate::first_start::FirstStart;
use crate::frame::room::focus::way_in;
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
    let layout = Layout::new(ctx, &desk);
    ctx.provide(layout);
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
      let (measure, keep, corners) = (
        ctx.mount::<Measure>(()),
        ctx.mount::<Keep>(()),
        ctx.mount::<Corners>(()),
      );
      let middle = ctx.mount::<Middle>(());
      let beginning = way_in(self.desk.places.beginning(), &ctx.focus_handle());
      let page = Column::new()
        .size(ALL, ALL)
        .child(beginning)
        .child(measure)
        .child(keep)
        .child(corners);
      page.child(middle).into()
    };
    let window = self
      .around
      .window(ctx, chrome(title_bar), page)
      .background(Shade::Frame);
    self.shortcuts.on(&self.desk, window)
  }
}

/// By itself, because it renders with whatever happens to the window.
struct Corners {
  desk: Desk,
  edge: Edge,
}

impl Component for Corners {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      edge: Edge::of(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    self.edge.set_rounded(self.desk.outside.rounds(&ctx.window()));
    Column::new()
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
    layout.focus().enters(ctx);
    let (view, laid_over) = (layout.view(), layout.laid_over().get());
    let chat = desk.known.shown().get();
    // Before the runner was ever there the sidebar has nothing that could be pressed, and is dimmed by itself.
    let is_off = desk.known.is_away() && view != View::NothingYet;
    let (has_sidebar, has_details) = (layout.has_sidebar(), layout.has_details());
    let is_shown = has_sidebar || laid_over == Some(Part::Sidebar);
    let sidebar = mount_sidebar(ctx, view, is_off, is_shown);
    let (sidebar, sidebar_over) = beside_or_over(sidebar, has_sidebar);
    let is_shown = has_details || laid_over == Some(Part::Details);
    let details = mount_details(ctx, &chat, view, is_off, is_shown);
    let (details, details_over) = beside_or_over(details, has_details);
    let sidebar = sidebar.map(|sidebar| {
      Column::new()
        .id("place-of-sidebar")
        .size(sidebar::WIDTH, ALL)
        .flex_shrink(0.0)
        .child(sidebar)
    });
    let details = details.map(|details| {
      Column::new()
        .id("place-of-details")
        .size(DETAILS, ALL)
        .flex_shrink(0.0)
        .child(details)
    });
    let hears = {
      let (pages, chat) = (desk.pages.clone(), chat.clone());
      move |event: KeyboardEvent| {
        if event.focus_within {
          pages.keyboard_goes_on_in(&chat);
        }
      }
    };
    let panel = Row::new()
      .id("page")
      .on_key_down(hears)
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
        let chat = ctx.mount_keyed::<Chat>(&key, ChatProps { chat: chat.clone() });
        panel.child(chat).with_children(details)
      }
    };
    let stands = layout.fit().get().panes;
    // Nobody misses those that come and go while there is no room for them, so nothing renders with them then.
    let has_panes = desk.side.panes().with_untracked(|panes| !panes.is_empty());
    let has_hidden = has_panes && view == View::NewChat;
    let panes = mount_panes(ctx, &chat, stands, has_hidden);
    let over = laid_over.and_then(|part| {
      let (key, holds) = match part {
        Part::Details => ("details-over", details_over?),
        Part::Sidebar | Part::Panes => ("sidebar-over", sidebar_over?),
      };
      let has_panes_beside = matches!(stands, Some(Stands::Beside(_)));
      let laid_over = LaidOver { part, has_panes_beside };
      Some(ctx.mount_keyed_with::<PlaceOver>(key, laid_over, vec![holds]))
    });
    let beside = match stands {
      Some(Stands::Beside(width)) => GAP + width + GAP,
      _ => GAP,
    };
    let page = Row::new()
      .size(ALL, ALL)
      .padding_left(if has_sidebar { 0.0 } else { GAP })
      .padding_right(beside)
      .padding_bottom(GAP)
      .with_children(sidebar)
      .child(panel);
    let (pressed, clicked, desk) = (layout.clone(), layout.clone(), desk.clone());
    // In a row lurq would give a press on what lies over the page to that below it as well.
    Stack::new()
      .width(ALL)
      .flex(1.0)
      .min_height(0.0)
      .ref_element(layout.page().clone())
      .on_mouse_down(move |event: MouseEvent| {
        if event.button != MouseButton::Middle {
          pressed.is_pressed((event.x, event.y));
        }
        let chat = desk.known.shown().get_untracked();
        let at = (event.x, event.y);
        let was_in_the_page = desk.pages.lose_the_keyboard_to_a_press(&chat, &desk.keys, at);
        // lurq moves the focus for the left button alone, and what is typed next would go on into the page.
        let is_led = event.button == MouseButton::Left || event.default_prevented();
        if was_in_the_page && !is_led {
          desk.places.to_message_box();
        }
      })
      .on_click(move |event: MouseEvent| {
        if !event.from_keyboard {
          clicked.is_clicked();
        }
      })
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

struct ChatsSidebar;

impl Component for ChatsSidebar {
  type Props = bool;

  fn create(ctx: &mut Ctx) -> Self {
    let is_on_page = Layout::of(ctx).shows_chats();
    ctx.provide(OnPage(is_on_page));
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let is_off = *ctx.props::<bool>();
    dimmed(ctx.mount::<Sidebar>(()), is_off)
  }
}

/// While it has no place it is kept offstage, as the details and the panes are: what was chosen in it and how far it was
/// scrolled is as it was once it is back.
fn mount_sidebar(ctx: &mut Ctx, view: View, is_off: bool, is_shown: bool) -> Option<Element> {
  let is_settings = view == View::Settings;
  let chats = ctx.mount_keyed_offstage::<ChatsSidebar>("sidebar", is_off, is_shown && !is_settings);
  let settings = is_settings.then(|| ctx.mount_keyed_offstage::<SettingsSidebar>("settings-sidebar", (), is_shown));
  is_shown.then(|| settings.unwrap_or(chats))
}

fn mount_details(ctx: &mut Ctx, chat: &OpenChat, view: View, is_off: bool, is_shown: bool) -> Option<Element> {
  let is_kept_for_later = view == View::Settings && chat.number.get().is_some();
  if view != View::Chat && !is_kept_for_later {
    return None;
  }
  let is_shown = is_shown && view == View::Chat;
  let key = format!("details-{}", chat.identity);
  let details = ctx.mount_keyed_offstage::<Details>(&key, DetailsProps { chat: chat.clone() }, is_shown);
  is_shown.then(|| dimmed(details, is_off).into())
}

fn mount_panes(ctx: &mut Ctx, chat: &OpenChat, stands: Option<Stands>, has_hidden: bool) -> Option<Element> {
  if stands.is_none() && !has_hidden {
    return None;
  }
  let key = format!("panes-{}", chat.identity);
  let panes = ctx.mount_keyed_offstage::<Panes>(&key, PanesProps { chat: chat.clone() }, stands.is_some());
  stands.map(|stands| ctx.mount_keyed_with::<PlaceOfPanes>("place-of-panes", stands, vec![panes]))
}

fn beside_or_over(part: Option<Element>, has_place: bool) -> (Option<Element>, Option<Element>) {
  match has_place {
    true => (part, None),
    false => (None, part),
  }
}

pub fn dimmed(what: Element, is_off: bool) -> Column {
  Column::new()
    .size(ALL, ALL)
    .opacity(if is_off { NOT_NOW } else { 1.0 })
    .inert(is_off)
    .child(what)
}
