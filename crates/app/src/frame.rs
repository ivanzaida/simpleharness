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
use simpleharness_ui::keys::Listening;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::{self, Radius, Shade, Space, height};

use crate::chat::{Chat, ChatProps};
use crate::desk::Desk;
use crate::dialogs::Host;
use crate::first_start::FirstStart;
use crate::frame::title_bar::TitleBar;
use crate::known::Connection;
use crate::place::Place;
use crate::runner_gone::RunnerPage;
use crate::settings::{Settings, SettingsProps, SettingsSidebar};
use crate::side::details::{Details, DetailsProps};
use crate::side::panes::{Panes, PanesProps};
use crate::sidebar::Sidebar;

const ALL: Dimension = Dimension::Pct(100.0);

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
    // First, for it changes what all the others are drawn with.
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
      // lurq hangs layers in the order of the tree. Beside the window the dialogs would come behind `keys`, which then hears
      // a key before what stands in them.
      .content(
        Column::new()
          .size(ALL, ALL)
          .child(ctx.mount::<Middle>(()))
          .child(ctx.mount::<Host>(())),
      )
      .overlay(keys.last());
    let all = Column::new().size(ALL, ALL).background(Shade::Frame);
    keys
      .first(all)
      .child(look)
      .child(window.mount(ctx))
      .child(ctx.mount::<Front>(()))
  }
}

/// No effect: that would run on the thread that has changed the settings. If it changes the look while a field of lurq is
/// drawn, the two wait for each other and the window stands still.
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

/// By itself, because it renders with whatever happens to the window.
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
