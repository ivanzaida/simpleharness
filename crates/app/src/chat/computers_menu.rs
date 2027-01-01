use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::worktree::{Obstacle, Worktrees};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, menu};
use simpleharness_ui::rows::Reached;
use simpleharness_ui::under_box::{ComputerLine, computers_menu};

use crate::chat::after_choice::AfterChoice;
use crate::computers::{Computers, names};
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::other_version::reached;
use crate::projects;
use crate::side::worktree::{branch_or_commit, whole};

#[derive(Clone, PartialEq)]
pub struct ComputersMenuProps {
  pub chat: OpenChat,
  pub handle: Handle,
}

pub struct ComputersMenu {
  desk: Desk,
  computers: Computers,
  after_choice: AfterChoice,
}

impl Component for ComputersMenu {
  type Props = ComputersMenuProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, computers) = (Desk::of(ctx), Computers::of_window(ctx));
    let ComputersMenuProps { chat, handle } = ctx.props::<ComputersMenuProps>().clone();
    let after_choice = AfterChoice::new(&desk, &chat, &handle);
    ctx.on_effect({
      let (desk, computers) = (desk.clone(), computers.clone());
      move || {
        if handle.is_open() {
          let project = chat.project.get_untracked();
          for (desk, folder) in places(&computers, &desk, project.as_deref()) {
            desk.known.asks_for_worktrees_of(&folder);
          }
        }
      }
    });
    Self {
      desk,
      computers,
      after_choice,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let ComputersMenuProps { chat, handle } = ctx.props::<ComputersMenuProps>().clone();
    if !handle.is_open() {
      return menu(&handle).id("computers-menu");
    }
    let words = Words::of(ctx);
    let places = places(&self.computers, &self.desk, chat.project.get().as_deref());
    let lines = places.iter().map(|(desk, folder)| {
      let (branch_or_commit, uncommitted) = match desk.known.worktrees_of(folder).get().as_deref() {
        Some(Worktrees::Possible { from, uncommitted }) => (branch_or_commit(from), Some(whole(*uncommitted))),
        Some(Worktrees::Impossible(Obstacle::NoCommit { branch })) => (branch.as_deref().map(Arc::from), None),
        Some(Worktrees::Impossible(_)) | None => (None, None),
      };
      ComputerLine {
        id: format!("choose-computer-{}", desk.computer.0).into(),
        name: names::name(&words, desk),
        is_chosen: *desk == self.desk,
        is_offline: reached(&desk.known) == Reached::Offline,
        has_been_there: desk.known.has_begun().get(),
        branch_or_commit,
        uncommitted,
      }
    });
    let lines: Vec<_> = lines.collect();
    let (own, then) = (self.desk.clone(), self.after_choice.chosen());
    let then = Arc::new(then);
    let on_select = move |at: usize| {
      let (desk, folder) = &places[at];
      match *desk == own {
        true => then(),
        false => projects::begin_chat(desk, folder),
      }
    };
    computers_menu(&words, &handle, &lines, on_select)
  }
}

/// All computers that have this project, which is `folder` on the one of `desk`.
pub fn places(computers: &Computers, desk: &Desk, folder: Option<&str>) -> Vec<(Desk, Arc<str>)> {
  let Some(folder) = folder else {
    return Vec::new();
  };
  let projects = computers.projects().get();
  let Some(project) = projects.iter().find(|own| own.is_at(desk.computer, folder)) else {
    return Vec::new();
  };
  let places = project.places.iter();
  places
    .filter_map(|place| Some((computers.of(place.on)?, place.folder.clone())))
    .collect()
}
