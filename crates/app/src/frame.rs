//! The window from edge to edge: what stands where, and what fits.

pub mod room;
pub mod shortcuts;
pub mod size;
pub mod title_bar;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{ChromeBorderPolicy, ChromeTitleBar, Column, Row, WindowChrome};
use lurq::core::Memo;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::Theme;

use crate::chat::{Chat, ChatProps};
use crate::desk::Desk;
use crate::dialogs::Host;
use crate::first_start::FirstStart;
use crate::frame::title_bar::TitleBar;
use crate::keys::Listening;
use crate::known::Connection;
use crate::place::Place;
use crate::runner_gone::RunnerPage;
use crate::settings::{Settings, SettingsProps, SettingsSidebar};
use crate::side::details::{Details, DetailsProps};
use crate::side::panes::{Panes, PanesProps};
use crate::sidebar::Sidebar;
use crate::signals::set;
use crate::theme::{self, Radius, Shade, Space, height};

const ALL: Dimension = Dimension::Pct(100.0);

/// The outermost component. It gives the desk to all others, and draws what the system would draw around the window.
pub struct Frame {
  desk: Desk,
  _shortcuts: Vec<Listening>,
}

impl Component for Frame {
  type Props = Desk;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = ctx.props::<Desk>().clone();
    ctx.provide(desk.clone());
    Self {
      desk,
      _shortcuts: shortcuts::listen(ctx),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let keys = &self.desk.keys;
    // Before everything that is drawn with it.
    let look = ctx.mount::<Look>(());
    let title_bar = ChromeTitleBar::new()
      .height(height::TITLE_BAR)
      .background(Shade::Frame)
      .draw(|_, _| Element::component::<TitleBar>(()));
    let window = WindowChrome::new()
      .title_bar(title_bar)
      .border(ChromeBorderPolicy::Visible {
        size: 1.0,
        color: Shade::Line.into(),
      })
      .content(ctx.mount::<Middle>(()))
      // lurq hangs the title bar behind the page and everything else, and this behind the title bar.
      .overlay(keys.last());
    let all = Column::new().size(ALL, ALL).background(Shade::Frame);
    keys
      .first(all)
      .child(look)
      .child(window.mount(ctx))
      .child(ctx.mount::<Host>(()))
      .child(ctx.mount::<Front>(()))
  }
}

/// Shows nothing. It gives the window the look that the settings say, dark or light, and does so while it is drawn: that is
/// on the window's own thread. An effect runs on the one that has changed the settings, which hears the runner's news. If
/// that changes the look while a field of lurq is being drawn, the two wait for each other and the window stands still.
pub struct Look {
  theme: Memo<Theme>,
}

impl Component for Look {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let settings = Desk::of(ctx).known.settings().clone();
    Self {
      theme: ctx.memo(move || settings.with(|settings| settings.general.theme)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    theme::show(ctx.app_ref().theme(), self.theme.get());
    Column::new()
  }
}

/// Shows nothing. It says whether the window is in front, and is a component of its own because it renders with whatever
/// happens to the window.
struct Front {
  desk: Desk,
}

impl Component for Front {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let is_focused = ctx.window().info().is_focused;
    set(self.desk.places.in_front(), is_focused);
    if !is_focused {
      self.desk.keys.let_go();
    }
    Column::new()
  }
}

/// All that is below the title bar.
struct Middle {
  desk: Desk,
  has_project: Memo<bool>,
  has_panes: Memo<bool>,
}

impl Component for Middle {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let (settings, panes) = (desk.known.settings().clone(), desk.side.panes().clone());
    Self {
      desk,
      has_project: ctx.memo(move || settings.with(|settings| !settings.projects.is_empty())),
      has_panes: ctx.memo(move || panes.with(|panes| !panes.is_empty())),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Self { desk, .. } = self;
    let row = Row::new().size(ALL, ALL);
    let known = &desk.known;
    if !known.has_begun().get() {
      // Nothing is known yet. That it cannot be is said alone in the middle.
      let gone = matches!(known.connection().get(), Connection::Gone { .. });
      return row.with_children(gone.then(|| ctx.mount_keyed::<RunnerPage>("gone", ())));
    }
    let place = desk.places.now().get();
    let sidebar = match (&place, desk.side.sidebar().get()) {
      (_, false) => None,
      (Place::Settings(_), true) => Some(ctx.mount_keyed::<SettingsSidebar>("settings-sidebar", ())),
      (_, true) => Some(ctx.mount_keyed::<Sidebar>("sidebar", ())),
    };
    let panel = Row::new()
      .id("page")
      .flex(1.0)
      .min_width(0.0)
      .height(ALL)
      .rounded(Radius::Xl)
      .background(Shade::Panel);
    let chat = known.shown().get();
    let has_project = self.has_project.get();
    let mut beside = None;
    let panel = match place {
      Place::Settings(page) => panel.child(ctx.mount_keyed::<Settings>("settings", SettingsProps { page })),
      _ if !has_project => panel.child(ctx.mount_keyed::<FirstStart>("first-start", ())),
      _ => {
        let key = format!("chat-{}", chat.identity);
        let props = ChatProps { chat: chat.clone() };
        let panel = panel.child(ctx.mount_keyed::<Chat>(&key, props));
        let has_begun = chat.number.get().is_some();
        if self.has_panes.get() {
          let key = format!("panes-{}", chat.identity);
          beside = Some(ctx.mount_keyed::<Panes>(&key, PanesProps { chat }));
          panel
        } else {
          let shows = has_begun && desk.side.details().get();
          let details = shows.then(|| {
            let key = format!("details-{}", chat.identity);
            ctx.mount_keyed::<Details>(&key, DetailsProps { chat })
          });
          panel.with_children(details)
        }
      }
    };
    row
      .spacing(Space::Sm)
      .padding_right(Space::Sm)
      .padding_bottom(Space::Sm)
      .with_children(sidebar)
      .child(panel)
      .with_children(beside)
  }
}
