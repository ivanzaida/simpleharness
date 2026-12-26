use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::node::Element;
use simpleharness_link::worktree::{Obstacle, Worktrees};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::{Handle, menu};
use simpleharness_ui::signals::set;
use simpleharness_ui::under_box::{CanHaveWorktree, Places, places_menu};

use crate::chat::after_choice::AfterChoice;
use crate::desk::Desk;
use crate::known::{Choice, OpenChat};
use crate::side::worktree::{branch_or_commit, whole, why_not};

#[derive(Clone, PartialEq)]
pub struct PlacesMenuProps {
  pub chat: OpenChat,
  pub handle: Handle,
}

pub struct PlacesMenu {
  desk: Desk,
  after_choice: AfterChoice,
}

impl Component for PlacesMenu {
  type Props = PlacesMenuProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let PlacesMenuProps { chat, handle } = ctx.props::<PlacesMenuProps>().clone();
    let after_choice = AfterChoice::new(&desk, &chat, &handle);
    ctx.on_effect({
      let desk = desk.clone();
      move || {
        // What was so when the chat was opened can be hours ago.
        if handle.is_open()
          && let Some(project) = chat.project.get_untracked()
        {
          desk.known.asks_for_worktrees_of(&project);
        }
      }
    });
    Self { desk, after_choice }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PlacesMenuProps { chat, handle } = ctx.props::<PlacesMenuProps>().clone();
    if !handle.is_open() {
      return menu(&handle).id("places-menu");
    }
    let words = Words::of(ctx);
    let branch = chat.surroundings.get().and_then(|around| around.branch.clone());
    let branch = branch.map(Arc::from);
    let (branch_or_commit, can_have_worktree) = match chat.choice_of_place(&self.desk.known) {
      Choice::None | Choice::NotYetKnown => (branch, CanHaveWorktree::Yes { uncommitted: None }),
      Choice::Is(worktrees) => match &*worktrees {
        Worktrees::Possible {
          from: beginning,
          uncommitted,
        } => {
          let uncommitted = Some(whole(*uncommitted));
          (branch_or_commit(beginning), CanHaveWorktree::Yes { uncommitted })
        }
        Worktrees::Impossible(obstacle) => {
          let own = match obstacle {
            Obstacle::NoCommit { branch } => branch.as_deref().map(Arc::from),
            _ => None,
          };
          let why = why_not(&words, obstacle);
          (own.or(branch), CanHaveWorktree::No { why })
        }
      },
    };
    let places = Places {
      branch_or_commit,
      in_worktree: chat.begins_in_worktree(&self.desk.known),
      can_have_worktree,
    };
    let then = Arc::new(self.after_choice.chosen());
    let on_select = move |in_worktree| {
      set(&chat.in_worktree, Some(in_worktree));
      then();
    };
    places_menu(&words, &handle, &places, on_select)
  }
}
