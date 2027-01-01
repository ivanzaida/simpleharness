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
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{NOT_NOW, Radius, Shade, Space};
use simpleharness_ui::window::{Around, chrome, title_bar, with_buttons};
use tokio_util::task::AbortOnDropHandle;

use crate::chat::transcript::SeenLast;
use crate::chat::{Chat, ChatProps};
use crate::computers::{Computers, mount_on, mount_on_offstage};
use crate::desk::Desk;
use crate::first_start::FirstStart;
use crate::frame::room::focus::way_in;
use crate::frame::room::over::{BelowDetails, LaidOver, PlaceOfPanes, PlaceOver};
use crate::frame::room::sliding::{Beside, FROM_THE_LEFT, FROM_THE_RIGHT};
use crate::frame::room::{GAP, Layout, Measure, Part, Stands, View};
use crate::frame::shortcuts::Shortcuts;
use crate::frame::size::Keep;
use crate::frame::title_bar::{ButtonsOfWindow, TitleBar};
use crate::known::OpenChat;
use crate::place::{Dialog, Place};
use crate::runner_gone::{RemovedPage, RunnerLine, RunnerLineProps, RunnerPage};
use crate::settings::servers::import;
use crate::settings::{Settings, SettingsProps, SettingsSidebar};
use crate::side::details::{Details, DetailsProps};
use crate::side::panes::{Panes, PanesProps};
use crate::sidebar::Sidebar;
use crate::storage;
use crate::updates;

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST_PAGE: f32 = 800.0;

pub struct Frame {
  computers: Computers,
  around: Around<Dialog>,
  shortcuts: Shortcuts,
  _offers: AbortOnDropHandle<()>,
}

impl Component for Frame {
  type Props = Computers;

  fn create(ctx: &mut Ctx) -> Self {
    let computers = ctx.props::<Computers>().clone();
    let here = computers.here().clone();
    let around = here.around();
    around.provide(ctx);
    ctx.provide(here.clone());
    ctx.provide(computers.clone());
    let layout = Layout::new(ctx, &computers);
    ctx.provide(layout);
    updates::closes_and_shows_what_changed(ctx, &here);
    storage::follows_the_move(ctx, &here);
    let offers = import::offers_at_start(&here);
    Self {
      _offers: offers,
      around,
      shortcuts: Shortcuts::of(&computers),
      computers,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let title_bar = title_bar::<Dialog>(Element::component::<TitleBarInFront>(()));
    let title_bar = with_buttons(title_bar, Element::component::<ButtonsOfWindow>(()));
    let page = |ctx: &mut Ctx| {
      let (measure, keep) = (ctx.mount::<Measure>(()), ctx.mount::<Keep>(()));
      let middle = ctx.mount::<Middle>(());
      let beginning = ctx.mount::<Beginning>(());
      let page = Column::new().size(ALL, ALL).child(beginning).child(measure).child(keep);
      page.child(middle).into()
    };
    let window = self
      .around
      .window(ctx, chrome(title_bar), page)
      .background(Shade::Frame);
    let is_used = {
      let computers = self.computers.clone();
      move || computers.is_used()
    };
    let (by_mouse, by_key) = (is_used.clone(), is_used);
    let window = window.on_mouse_move(move |_| by_mouse()).on_key_down(move |_| by_key());
    self.shortcuts.on(&self.computers, window)
  }
}

struct TitleBarInFront(Layout);

impl Component for TitleBarInFront {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self(Layout::of(ctx))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    mount_on::<TitleBar>(ctx, "title-bar", &self.0.desk(), ())
  }
}

struct Beginning(Layout);

impl Component for Beginning {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self(Layout::of(ctx))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    way_in(self.0.desk().places.beginning(), &ctx.focus_handle())
  }
}

struct Middle {
  computers: Computers,
  layout: Layout,
  seen_last: SeenLast,
}

impl Component for Middle {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let seen_last = SeenLast::default();
    ctx.provide(seen_last.clone());
    Self {
      computers: Computers::of_window(ctx),
      layout: Layout::of(ctx),
      seen_last,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Self {
      computers,
      layout,
      seen_last,
    } = self;
    let desk = &layout.desk();
    layout.focus().enters(ctx);
    let (view, laid_over) = (layout.view(), layout.laid_over().get());
    if view != View::Chat {
      seen_last.is_nothing();
    }
    let chat = desk.known.shown().get();
    // Before the runner was ever there the sidebar has nothing that could be pressed, and is dimmed by itself.
    let is_off = desk.known.is_away() && view != View::NothingYet;
    // With others in it the list says of each of them for itself whether it is away.
    let is_list_off = is_off && computers.others().with(|others| others.is_empty());
    let (has_sidebar, has_details) = (layout.has_sidebar(), layout.has_details());
    let is_shown = has_sidebar || laid_over == Some(Part::Sidebar);
    let sidebar = mount_sidebar(ctx, view, is_list_off, is_shown);
    let (sidebar, sidebar_over) = beside_or_over(sidebar, has_sidebar);
    let (covers_details, are_laid_over) = (layout.covers_details(), laid_over == Some(Part::Details));
    let lie_over = are_laid_over && !has_details;
    let is_shown = has_details || covers_details || are_laid_over;
    let details = mount_details(ctx, desk, &chat, view, is_off, is_shown, lie_over);
    let (details, details_over) = beside_or_over(details, !lie_over);
    let details = details.map(|details| {
      let details = Column::new().width(ALL).flex(1.0).min_height(0.0).child(details);
      let below = ctx.mount_keyed::<BelowDetails>("below-details", ());
      Column::new().size(ALL, ALL).child(details).child(below).into()
    });
    let hears = {
      let (pages, terminals, chat) = (desk.pages.clone(), desk.terminals.clone(), chat.clone());
      move |event: KeyboardEvent| {
        if event.focus_within {
          pages.keyboard_goes_on_in(&chat);
          terminals.keyboard_goes_on_in(&chat);
        }
      }
    };
    let stands = layout.fit().get().panes;
    let beside = Beside {
      window: layout.window(),
      has_sidebar: sidebar.is_some(),
      has_details: details.is_some() || covers_details,
      covers_details,
      panes: stands,
    };
    let sliding = layout.sliding();
    let now = sliding.goes(ctx, beside, layout.is_reckoned_for(view, &chat));
    let panel = Row::new()
      .id("page")
      .ref_element(layout.panel().clone())
      .on_key_down(hears)
      .flex(1.0)
      .min_width(0.0)
      .height(ALL)
      .rounded(Radius::Xl)
      .background(Shade::Panel);
    let holds: Element = match view {
      View::NothingYet | View::Removed => {
        let page = match view {
          View::Removed => mount_on::<RemovedPage>(ctx, "removed-page", desk, ()),
          _ => mount_on::<RunnerPage>(ctx, "runner-page", desk, ()),
        };
        Row::new()
          .size(ALL, ALL)
          .align_items(Alignment::Center)
          .justify(Justify::Center)
          .child(page)
          .into()
      }
      View::Settings | View::NoProject => {
        let page = match desk.places.now().get() {
          Place::Settings(page) => mount_on::<Settings>(ctx, "settings", desk, SettingsProps { page }),
          _ => mount_on::<FirstStart>(ctx, "first-start", desk, ()),
        };
        let page = Row::new().width(ALL).flex(1.0).min_height(0.0).child(page);
        let line = mount_on::<LineBelow>(ctx, "runner-line", desk, RunnerLineProps { chat: chat.clone() });
        Column::new().size(ALL, ALL).child(page).child(line).into()
      }
      View::NewChat | View::Chat => {
        let key = format!("chat-{}", chat.identity);
        mount_on::<Chat>(ctx, &key, desk, ChatProps { chat: chat.clone() })
      }
    };
    let panel = panel.child(now.chat(holds)).child(now.details(ctx, details));
    // Nobody misses those that come and go while the pane is put away, so nothing renders with them then.
    let has_tabs = desk.side.opened().with_untracked(|opened| !opened.tabs.is_empty());
    let has_hidden = has_tabs && matches!(view, View::NewChat | View::Chat);
    let panes = mount_panes(ctx, desk, &chat, stands, has_hidden);
    let over = [
      (Part::Details, "details-over", FROM_THE_RIGHT, details_over),
      (Part::Sidebar, "sidebar-over", FROM_THE_LEFT, sidebar_over),
    ];
    let over = over.map(|(part, key, from, holds)| {
      let holds = holds.filter(|_| laid_over == Some(part)).map(|holds| {
        let laid_over = LaidOver {
          part,
          right_of_chat: beside.panes(),
        };
        ctx.mount_keyed_with::<PlaceOver>(key, laid_over, vec![holds])
      });
      now.over(ctx, &format!("room-of-{key}"), from, holds)
    });
    let page = Row::new()
      .size(ALL, ALL)
      .padding_bottom(GAP)
      .child(now.sidebar(ctx, sidebar))
      .child(panel)
      .child(now.beside_panes());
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
        desk.terminals.hears_a_press_at(&chat, at);
        let needs_focus = desk.pages.lose_the_keyboard_to_a_press(&chat, &desk.keys, at);
        if needs_focus && event.button != MouseButton::Left && !event.default_prevented() {
          desk.places.to_message_box();
        }
      })
      .on_click(move |event: MouseEvent| {
        if !event.from_keyboard {
          clicked.is_clicked();
        }
      })
      .child(page)
      .child(now.panes(ctx, panes))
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
      true => below.padding_bottom(Space::Md.px() - Space::Sm.px()),
      false => below,
    }
  }
}

/// It stands beside the chats of every computer, and is never built anew when one goes from the chat of one to that of another.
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

fn mount_details(
  ctx: &mut Ctx,
  desk: &Desk,
  chat: &OpenChat,
  view: View,
  is_off: bool,
  is_shown: bool,
  lie_over: bool,
) -> Option<Element> {
  let is_kept_for_later = view == View::Settings && chat.number.get().is_some();
  if view != View::Chat && !is_kept_for_later {
    return None;
  }
  let is_shown = is_shown && view == View::Chat;
  // One for each place: rendered anew while its old place still fades, lurq would draw it without its cards.
  let [beside, over] = [false, true].map(|is_over| {
    let key = format!("details-{}-{is_over}", chat.identity);
    let props = DetailsProps {
      chat: chat.clone(),
      lie_over: is_over,
    };
    mount_on_offstage::<Details>(ctx, &key, desk, props, is_shown && is_over == lie_over)
  });
  let details = if lie_over { over } else { beside };
  is_shown.then(|| {
    let details = dimmed(details, is_off);
    match lie_over {
      true => details.height(Dimension::Auto).flex_shrink(1.0).min_height(0.0).into(),
      false => details.into(),
    }
  })
}

fn mount_panes(
  ctx: &mut Ctx,
  desk: &Desk,
  chat: &OpenChat,
  stands: Option<Stands>,
  has_hidden: bool,
) -> Option<Element> {
  if stands.is_none() && !has_hidden {
    return None;
  }
  let key = format!("panes-{}", chat.identity);
  let panes = mount_on_offstage::<Panes>(ctx, &key, desk, PanesProps { chat: chat.clone() }, stands.is_some());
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
