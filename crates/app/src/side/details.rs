mod browser;
pub mod context;
mod environment;
mod held;
mod servers;
mod usage;
pub(super) mod work;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use simpleharness_ui::details::{OnPress, Press, column};
use simpleharness_ui::i18n::Words;

use self::browser::BrowserOfChat;
use self::context::ContextOfChat;
use self::environment::EnvironmentOfChat;
use self::held::HeldOfChat;
use self::servers::{HelpedServers, ServersOfChat};
use self::usage::UsageOfChat;
use self::work::{ChangesOfChat, HelpersOfChat, TasksOfChat};
use crate::desk::Desk;
use crate::known::{OpenChat, SignInTo};
use crate::place::{Dialog, Page, Pane, Place};
use crate::story::Key;

#[derive(Clone, PartialEq)]
pub struct DetailsProps {
  pub chat: OpenChat,
}

pub struct Details {
  on_press: OnPress,
}

impl Component for Details {
  type Props = DetailsProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, words) = (Desk::of(ctx), Words::of(ctx));
    let chat = ctx.props::<DetailsProps>().chat.clone();
    Self {
      on_press: Arc::new(move |press, at| does(&desk, &words, &chat, press, at)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let card = CardProps {
      chat: ctx.props::<DetailsProps>().chat.clone(),
      on_press: self.on_press.clone(),
    };
    column([
      ctx.mount_keyed::<EnvironmentOfChat>("environment", card.clone()),
      ctx.mount_keyed::<BrowserOfChat>("browser", card.clone()),
      ctx.mount_keyed::<ChangesOfChat>("changes", card.clone()),
      ctx.mount_keyed::<ContextOfChat>("context", card.clone()),
      ctx.mount_keyed::<UsageOfChat>("usage", card.clone()),
      ctx.mount_keyed::<HelpersOfChat>("helpers", card.clone()),
      ctx.mount_keyed::<TasksOfChat>("tasks", card.clone()),
      ctx.mount_keyed::<HeldOfChat>("held", card.clone()),
      ctx.mount_keyed::<ServersOfChat>("servers", card),
    ])
  }
}

#[derive(Clone)]
pub struct CardProps {
  chat: OpenChat,
  on_press: OnPress,
}

impl PartialEq for CardProps {
  fn eq(&self, other: &Self) -> bool {
    self.chat == other.chat && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

/// lurq leaves neither room nor a gap for what is placed over a column.
fn no_card() -> Element {
  Column::new().absolute_position(0.0, 0.0).into()
}

fn card_if_any(card: Option<impl Into<Element>>) -> Element {
  card.map_or_else(no_card, Into::into)
}

/// A pane takes the place of the cards, and after it they are to be as they were.
#[derive(Clone)]
struct Kept {
  shows_all_agents: Signal<bool>,
  shows_all_pages: Signal<bool>,
  shows_usage: Signal<bool>,
  shows_all_helpers: Signal<bool>,
  shows_all_tasks: Signal<bool>,
  shows_all_held: Signal<bool>,
  shows_all_servers: Signal<bool>,
  helped: HelpedServers,
}

impl Default for Kept {
  fn default() -> Self {
    let folded = || Signal::new(false);
    Self {
      shows_all_agents: folded(),
      shows_all_pages: folded(),
      shows_usage: folded(),
      shows_all_helpers: folded(),
      shows_all_tasks: folded(),
      shows_all_held: folded(),
      shows_all_servers: folded(),
      helped: HelpedServers::default(),
    }
  }
}

impl Kept {
  fn with(chat: &OpenChat) -> Self {
    chat.own::<Self>(Key::Entry(0)).get_untracked()
  }
}

fn does(desk: &Desk, words: &Words, chat: &OpenChat, press: Press, at: &ElementRef) {
  // Whoever uses the mouse goes on where they are.
  let opens = |pane| match at.focus_visible_within_signal().get_untracked() {
    true => desk.side.lead_into(pane, at),
    false => desk.side.open(pane),
  };
  match press {
    Press::Project => {
      let settings = desk.known.settings().get_untracked();
      let folder = chat.project.get_untracked();
      // It can have been removed since, and then it has no page.
      if let Some(folder) = folder.filter(|folder| settings.project(folder).is_some()) {
        desk.places.go(Place::Settings(Page::Project(folder)));
      }
    }
    Press::Instructions => {
      let around = chat.surroundings.get_untracked();
      if let Some(path) = around.and_then(|around| around.instructions.first().cloned()) {
        opens(Pane::File { path });
      }
    }
    Press::AddInstructions => {
      environment::asks_for_instructions(desk, chat, words.t("details.request_for_instructions"));
    }
    Press::Browser => {
      desk.pages.show(chat);
      opens(Pane::Browser);
    }
    Press::Page(number) => {
      desk.pages.bring_to_front(chat, number);
      opens(Pane::Browser);
    }
    Press::Changes => opens(Pane::Changes { file: None }),
    Press::Usage => desk.places.go(Place::Settings(Page::Usage)),
    Press::Helpers => opens(Pane::Helpers { helper: None }),
    Press::Helper(number) => opens(Pane::Helpers { helper: Some(number) }),
    Press::Tasks => opens(Pane::Tasks { task: None }),
    Press::Task(id) => opens(Pane::Tasks { task: Some(id) }),
    Press::Held(file) => desk.dialogs.open(Dialog::ReleaseFile { file }),
    Press::Servers => desk.places.go(Place::Settings(Page::Servers)),
    Press::SignIn(name) => Kept::with(chat).helped.signs_in(desk, &name),
    Press::Reconnect(name) => Kept::with(chat).helped.reconnects(desk, name),
    Press::Cancel(name) => desk.known.cancel(&SignInTo::Server(name.to_string())),
  }
}
