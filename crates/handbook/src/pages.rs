pub mod accounts;
pub mod agent_menu;
pub mod approval;
pub mod browser;
pub mod chat;
pub mod code;
pub mod colours;
pub mod command_menu;
pub mod controls;
pub mod details;
pub mod dialogs;
pub mod file_menu;
pub mod folders;
pub mod goal;
pub mod helper_task;
pub mod imports;
mod mail;
pub mod marks;
pub mod menus;
pub mod message_box;
pub mod motion;
pub mod name_value;
pub mod pane;
pub mod pictures;
pub mod proposed_plan;
pub mod questions;
pub mod replies;
pub mod rows;
pub mod search;
mod send_later;
pub mod servers;
pub mod settings;
pub mod settings_sidebar;
pub mod sidebar;
pub mod spacing;
pub mod symbols;
pub mod terminal;
mod time_list;
pub mod title_bar;
pub mod typography;
pub mod under_box;
pub mod update;
pub mod waiting;
mod woken;
mod worktree;

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::node::Element;

pub static PAGES: [(&str, &[Page]); 8] = [
  (
    "Foundations",
    &[
      colours::PAGE,
      typography::PAGE,
      spacing::PAGE,
      symbols::PAGE,
      motion::PAGE,
    ],
  ),
  ("Controls", &[controls::PAGE]),
  ("Rows", &[rows::PAGE, menus::PAGE, time_list::PAGE, agent_menu::PAGE]),
  (
    "Settings",
    &[
      dialogs::PAGE,
      folders::PAGE,
      settings::PAGE,
      accounts::PAGE,
      servers::PAGE,
      imports::PAGE,
      name_value::PAGE,
    ],
  ),
  ("Code", &[code::PAGE]),
  (
    "Chat",
    &[
      replies::PAGE,
      chat::PAGE,
      questions::PAGE,
      proposed_plan::PAGE,
      pictures::PAGE,
      message_box::PAGE,
      send_later::PAGE,
      waiting::PAGE,
      woken::PAGE,
      mail::PAGE,
      goal::PAGE,
      file_menu::PAGE,
      command_menu::PAGE,
      under_box::PAGE,
      approval::PAGE,
    ],
  ),
  (
    "Details and panes",
    &[
      details::PAGE,
      pane::PAGE,
      worktree::PAGE,
      browser::PAGE,
      terminal::PAGE,
      helper_task::PAGE,
      marks::PAGE,
    ],
  ),
  (
    "Window",
    &[
      title_bar::PAGE,
      sidebar::PAGE,
      settings_sidebar::PAGE,
      search::PAGE,
      update::PAGE,
    ],
  ),
];

pub struct Page {
  pub name: &'static str,
  pub title: &'static str,
  draws: Option<fn(&mut Ctx) -> Element>,
}

impl PartialEq for Page {
  fn eq(&self, other: &Self) -> bool {
    self.name == other.name
  }
}

impl Page {
  pub const fn of(name: &'static str, title: &'static str, draws: fn(&mut Ctx) -> Element) -> Self {
    Self {
      name,
      title,
      draws: Some(draws),
    }
  }

  /// It is in no list until it is one [`Page::of`] something.
  pub const fn empty(name: &'static str, title: &'static str) -> Self {
    Self {
      name,
      title,
      draws: None,
    }
  }

  pub fn is_empty(&self) -> bool {
    self.draws.is_none()
  }

  pub(crate) fn draw(&self, ctx: &mut Ctx) -> Element {
    match self.draws {
      Some(draws) => draws(ctx),
      None => Column::new().into(),
    }
  }
}

pub fn filled() -> impl Iterator<Item = (&'static str, impl Iterator<Item = &'static Page>)> {
  let is_filled = |page: &&Page| !page.is_empty();
  PAGES
    .iter()
    .filter(move |(_, pages)| pages.iter().any(|page| !page.is_empty()))
    .map(move |(heading, pages)| (*heading, pages.iter().filter(is_filled)))
}

pub(crate) fn first() -> &'static Page {
  let mut all = filled().flat_map(|(_, pages)| pages);
  all.next().expect("the pages of the foundations are filled")
}
