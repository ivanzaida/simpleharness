use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::NavigationCommand;
use lurq::components::{Column, Row};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::settings::Project;
use simpleharness_link::visible::written_out;
use simpleharness_ui::dot::Dot;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::IS_A_MAC;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::title_bar::{self, Button, Press, State, Title, WindowButton, WindowButtons};
use simpleharness_ui::window::HasLights;

use crate::chats::menu::{ChatMenu, ChatMenuProps};
use crate::chats::rename::{NameField, NameFieldProps};
use crate::closing;
use crate::computers::Computers;
use crate::desk::Desk;
use crate::frame::room::{Layout, Part, View};
use crate::frame::shortcuts::step;
use crate::known::OpenChat;
use crate::place::{Dialog, NamedAt, Renaming};
use crate::way::Computer;

const ID: &str = "title-bar";

pub struct TitleBar {
  desk: Desk,
  layout: Layout,
  menu: Handle,
  has_lights: HasLights,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for TitleBar {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, layout) = (Desk::of(ctx), Layout::of(ctx));
    let on_press = {
      let (computers, layout) = (Computers::of_window(ctx), layout.clone());
      Arc::new(move |press: Press| match press.button {
        Button::Sidebar => layout.press(Part::Sidebar, &press),
        Button::Back => drop(step(&computers, NavigationCommand::Back)),
        Button::Forward => drop(step(&computers, NavigationCommand::Forward)),
        Button::Details => layout.press(Part::Details, &press),
        Button::Panes => layout.press(Part::Panes, &press),
      })
    };
    Self {
      menu: Handle::new(ctx),
      has_lights: HasLights::of(ctx),
      desk,
      layout,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Self { desk, layout, .. } = self;
    let (view, laid_over) = (layout.view(), layout.laid_over().get());
    let is_away = desk.known.is_away();
    let leads = desk.places.leads().get();
    let can_go = match desk.computer {
      Computer::THIS => view != View::NothingYet && !is_away,
      _ => true,
    };
    let can_lead = |is_there: bool| match is_there && can_go {
      true => State::AtRest,
      false => State::Dimmed,
    };
    let bar = title_bar::TitleBar::<Dialog>::new(ID, self.on_press.clone())
      .beside_sidebar(layout.has_sidebar())
      .sidebar_over(laid_over == Some(Part::Sidebar))
      .beside_lights(self.has_lights.get())
      .before_title(layout.sliding().before_title())
      .button(Button::Back, can_lead(leads.back))
      .button(Button::Forward, can_lead(leads.forward));
    let panes = || match desk.side.opened().with(|opened| opened.is_open) {
      true => State::Marked,
      false => State::AtRest,
    };
    let words = Words::of(ctx);
    let whole = Column::new().width(Dimension::Pct(100.0));
    let bar = match view {
      View::NothingYet => bar,
      View::Settings => {
        let title = Title::of(&words.t("frame.settings"));
        bar.title(on_its_computer(desk, title).symbol("settings"))
      }
      View::NoProject | View::Removed => bar.title(on_its_computer(desk, Title::of(&words.t("frame.no_project")))),
      View::NewChat => {
        let title = Title::of(&words.t("frame.new_chat"));
        let bar = bar.button(Button::Panes, panes());
        bar.title(within(&words, desk, &desk.known.shown().get(), title))
      }
      View::Chat => {
        let chat = desk.known.shown().get();
        let details = match layout.has_details() || laid_over == Some(Part::Details) {
          true => State::Marked,
          false => State::AtRest,
        };
        let bar = bar.button(Button::Details, details).button(Button::Panes, panes());
        let bar = bar.dot(dot(desk, &chat));
        let (Some(id), Some(listed)) = (chat.number.get(), chat.listed.get()) else {
          return whole.child(bar);
        };
        let title = Title::of(&words.chat_name(&listed.chat))
          .archived(listed.chat.put_away)
          .menu(&self.menu)
          .menu_disabled(is_away);
        let here = Renaming {
          chat: id,
          at: NamedAt::TitleBar,
        };
        let field = (desk.places.renaming().get() == Some(here)).then(|| {
          let props = NameFieldProps { chat: id, at: here.at };
          Element::component_keyed::<NameField>(format!("field-{id}"), props)
        });
        let menu = ChatMenuProps {
          chat: id,
          handle: self.menu.clone(),
          at: here.at,
        };
        let menu = ctx.mount_keyed::<ChatMenu>(&format!("menu-{id}"), menu);
        let title = within(&words, desk, &chat, title);
        return whole.child(bar.title(title).renaming(field)).child(menu);
      }
    };
    whole.child(bar)
  }
}

fn dot(desk: &Desk, chat: &OpenChat) -> Option<Dot> {
  let (is_open, has_an_unseen_change, has_a_new_task) =
    (desk.side.opened()).with(|opened| (opened.is_open, opened.has_an_unseen_change, opened.has_a_new_task));
  match has_an_unseen_change {
    _ if is_open => None,
    true => Some(Dot::Needs),
    false => (has_a_new_task || desk.pages.has_a_new_one_in(chat)).then_some(Dot::New),
  }
}

/// Also of a project that was removed: a chat of it can still be open.
fn within(words: &Words, desk: &Desk, chat: &OpenChat, title: Title) -> Title {
  match chat.project.get() {
    Some(folder) => {
      let project = Project {
        folder,
        ..Project::default()
      };
      let project = written_out(project.name());
      match desk.known.elsewhere() {
        Some(computer) => {
          let names = [("project", &*project), ("computer", &*written_out(computer))];
          title.in_project(&words.t_args("devices.there", names))
        }
        None => title.in_project(&project),
      }
    }
    None => on_its_computer(desk, title),
  }
}

fn on_its_computer(desk: &Desk, title: Title) -> Title {
  match desk.known.elsewhere() {
    Some(computer) => title.in_project(&written_out(computer)).symbol("monitor-smartphone"),
    None => title,
  }
}

/// By themselves, because they render with whatever happens to the window.
pub struct ButtonsOfWindow {
  has_lights: HasLights,
  on_press: Arc<dyn Fn(WindowButton) + Send + Sync>,
}

impl Component for ButtonsOfWindow {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    Self {
      has_lights: HasLights::of(ctx),
      on_press: Arc::new(move |button| match button {
        WindowButton::Minimize => desk.window.set_minimized(true),
        WindowButton::Maximize => desk.window.set_maximized(true),
        WindowButton::Restore => desk.window.set_maximized(false),
        WindowButton::Close => closing::ask(&desk),
      }),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let are_lights = self.has_lights.get();
    let buttons = WindowButtons {
      id: ID.into(),
      is_maximized: ctx.window().info().is_maximized,
      are_lights,
      on_press: self.on_press.clone(),
    };
    Row::new().with_children((are_lights || !IS_A_MAC).then_some(buttons))
  }
}
