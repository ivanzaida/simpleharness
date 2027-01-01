use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::messages::{Ask, Refusal};
use simpleharness_link::visible::written_out;
use simpleharness_link::worktree::{Busy, Kept, Look, MadeWithGit, Stage, Stand};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::menu::Handle;
use simpleharness_ui::worktree::{Listed, ListedPicks, PickOfListed, Stands};

use super::{Beats, looks_anew, stir, stirs_in};
use crate::chat::mail::title_or_new;
use crate::computers::key_on;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Again, Known};
use crate::place::{Dialog, Place};
use crate::settings::lines::Lines;
use crate::side::worktree::{busy, name, short, stands, stands_made, whole};

fn files_not_committed(stand: Option<&Stand>) -> usize {
  match stand {
    Some(Stand::There(contents)) => whole(contents.uncommitted.count),
    _ => 0,
  }
}

#[derive(Clone, PartialEq)]
pub struct KeptLineProps {
  pub kept: Kept,
  pub is_lost: bool,
}

pub struct KeptLine {
  desk: Desk,
  /// `None` until the project has answered.
  is_project_there: Memo<Option<bool>>,
  title: Memo<Option<String>>,
  look: Signal<Option<Arc<Look>>>,
  menu: Handle,
  restoring: Errand,
  removing: Errand,
  on_pick: Arc<dyn Fn(PickOfListed) + Send + Sync>,
}

impl Component for KeptLine {
  type Props = KeptLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let Kept {
      project,
      worktree,
      chat,
      ..
    } = ctx.props::<KeptLineProps>().kept.clone();
    let (id, menu) = (worktree.id, Handle::new(ctx));
    Lines::of(ctx).are_led_to(&key_on(&desk, &id.to_string()), [menu.button().clone()]);
    let look = desk.known.worktree(id);
    let is_project_there = {
      let told = desk.known.worktrees_in(&project);
      ctx.memo(move || told.with(|told| told.as_ref().map(Result::is_ok)))
    };
    let title = {
      let known = desk.known.clone();
      ctx.memo(move || known.title_of(chat))
    };
    let stirs = {
      let (chats, look) = (desk.known.chats().clone(), look.clone());
      ctx.memo(move || {
        let in_it = look.with(|look| look.as_ref().map(|look| look.chats.clone()).unwrap_or_default());
        chats.with(|chats| stir(chats, |shown| shown.chat.id == chat || in_it.contains(&shown.chat.id)))
      })
    };
    let (is_there, beats) = (is_project_there.clone(), Beats::of(ctx));
    looks_anew(
      ctx,
      &desk,
      beats,
      move || (is_there.get() == Some(true), stirs.get()),
      {
        let is_there = is_project_there.clone();
        move |known, again| {
          if is_there.get() == Some(true) {
            known.looks_at_worktree(id, again);
          }
        }
      },
    );
    let (restoring, removing) = (Errand::default(), Errand::default());
    let on_pick = {
      let (desk, look) = (desk.clone(), look.clone());
      let (restoring, removing) = (restoring.clone(), removing.clone());
      move |pick| match pick {
        PickOfListed::OpenChat => desk.places.go(Place::Chat(chat)),
        PickOfListed::OpenFolder => {
          if let Some(folder) = folder(&desk.known, id) {
            desk.outside.open_folder(&folder);
          }
        }
        PickOfListed::CopyPath => {
          if let Some(folder) = folder(&desk.known, id) {
            desk.window.copy_to_clipboard(&folder);
          }
        }
        PickOfListed::Restore => {
          removing.forget();
          asks(&desk, &restoring, &project, id, Ask::RestoreWorktree(id), |_| {});
        }
        PickOfListed::Remove => {
          let is_gone = look.with_untracked(|look| {
            let stand = look.as_ref().map(|look| &look.stand);
            matches!(stand, Some(Stand::Gone | Stand::Replaced))
          });
          if is_gone {
            restoring.forget();
            asks(&desk, &removing, &project, id, Ask::ForgetWorktree(id), move |known| {
              known.has_removed_worktree(id)
            });
          } else {
            desk.dialogs.open(Dialog::RemoveWorktree { worktree: id, chat });
          }
        }
      }
    };
    Self {
      desk,
      is_project_there,
      title,
      look,
      menu,
      restoring,
      removing,
      on_pick: Arc::new(on_pick),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let KeptLineProps { kept, is_lost } = ctx.props::<KeptLineProps>().clone();
    let words = Words::of(ctx);
    let is_project_gone = self.is_project_there.get() == Some(false);
    let look = self.look.get().filter(|_| !is_project_gone);
    let look = look.as_deref();
    // The list can be newer than the look.
    let (stands, why_unseen) = stands(&words, &kept.worktree, look, false);
    let stand = look
      .map(|look| &look.stand)
      .filter(|_| kept.worktree.stage == Stage::Made);
    let is_busy = match kept.worktree.stage {
      Stage::Making => Some(Busy::Making),
      _ => look.and_then(|look| look.busy),
    };
    let says_busy = is_busy.map(|is_busy| busy(&words, is_busy));
    let title = title_or_new(&words, &self.title.get().unwrap_or_default());
    let title = written_out(&title);
    let whose = match &kept.name_of_helper {
      Some(helper) => {
        let named = [("name", written_out(helper)), ("chat", title)];
        words.t_args("worktrees.page.of_helper", named)
      }
      None => title.as_ref().into(),
    };
    let refused: Option<Refusal> = self.restoring.refused().or(self.removing.refused());
    let branch = name(&kept.worktree, look);
    let has_folder = !kept.worktree.folder.is_empty();
    let is_here = has_folder && !is_lost && !is_project_gone;
    Listed {
      id: key_on(&self.desk, &format!("worktree-{}", kept.worktree.id)).into(),
      name: if branch.is_empty() {
        words.t("worktrees.new")
      } else {
        branch
      },
      whose,
      stands,
      files_not_committed: files_not_committed(stand),
      is_running: matches!(is_busy, Some(Busy::Making | Busy::Working)),
      is_restoring: self.restoring.is_busy(),
      refused: refused.map(|refusal| words.told(&refusal.told)),
      picks: ListedPicks {
        is_made_with_git: false,
        has_folder,
        can_open_folder: is_here && self.desk.known.elsewhere().is_none(),
        why_unseen,
        why_not_removed: match is_project_gone {
          true => Some(words.t("worktrees.unseen")),
          false => says_busy.clone(),
        },
      },
      busy: says_busy,
      menu: self.menu.clone(),
      on_pick: self.on_pick.clone(),
    }
  }
}

fn folder(known: &Known, id: u64) -> Option<String> {
  let all = known.all_worktrees().get_untracked()?;
  let own = all.iter().find(|kept| kept.worktree.id == id)?;
  Some(own.worktree.folder.clone())
}

fn asks(desk: &Desk, errand: &Errand, project: &str, id: u64, ask: Ask, then: impl FnOnce(&Known) + Send + 'static) {
  let (known, project) = (desk.known.clone(), project.to_owned());
  let own = known.clone();
  let asked = async move {
    let answer = known.ask(ask).await;
    // Also after a refusal: it can have been refused because somebody else was first.
    known.looks_for_all_worktrees(Again::AtOnce);
    known.looks_through_project(&project, Again::AtOnce);
    known.looks_at_worktree(id, Again::AtOnce);
    answer
  };
  errand.run(desk, asked, move |_| then(&own));
}

#[derive(Clone, PartialEq)]
pub struct MadeLineProps {
  pub project: Arc<str>,
  pub made: MadeWithGit,
}

pub struct MadeLine {
  desk: Desk,
  stand: Signal<Option<Arc<Stand>>>,
  menu: Handle,
  on_pick: Arc<dyn Fn(PickOfListed) + Send + Sync>,
}

impl Component for MadeLine {
  type Props = MadeLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let MadeLineProps { project, made } = ctx.props::<MadeLineProps>().clone();
    let stand = desk.known.made_with_git(&project, &made.folder);
    let folder = made.folder;
    let (stirs, beats) = (stirs_in(ctx, &desk, project.clone()), Beats::of(ctx));
    looks_anew(ctx, &desk, beats, move || stirs.get(), {
      let folder = folder.clone();
      move |known, again| known.looks_at_made_with_git(&project, &folder, again)
    });
    let on_pick = {
      let desk = desk.clone();
      move |pick| match pick {
        PickOfListed::OpenFolder => desk.outside.open_folder(&folder),
        PickOfListed::CopyPath => desk.window.copy_to_clipboard(&folder),
        PickOfListed::OpenChat | PickOfListed::Restore | PickOfListed::Remove => {}
      }
    };
    Self {
      desk,
      stand,
      menu: Handle::new(ctx),
      on_pick: Arc::new(on_pick),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (words, made) = (Words::of(ctx), ctx.props::<MadeLineProps>().made.clone());
    let stand = self.stand.get();
    let (stands, why_unseen) = match stand.as_deref() {
      Some(stand) => stands_made(&words, stand, false),
      None => (Stands::NotKnown, None),
    };
    Listed {
      id: key_on(&self.desk, &format!("made-with-git-{}", made.folder)).into(),
      name: made.branch.as_deref().unwrap_or_else(|| short(&made.commit)).into(),
      whose: words.t("worktrees.page.made_with_git"),
      files_not_committed: files_not_committed(stand.as_deref()),
      busy: None,
      is_running: false,
      is_restoring: false,
      refused: None,
      picks: ListedPicks {
        is_made_with_git: true,
        has_folder: true,
        can_open_folder: !matches!(stands, Stands::Lost { .. }) && self.desk.known.elsewhere().is_none(),
        why_unseen,
        why_not_removed: None,
      },
      stands,
      menu: self.menu.clone(),
      on_pick: self.on_pick.clone(),
    }
  }
}
