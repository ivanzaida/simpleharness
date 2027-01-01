use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::visible::written_out;
use simpleharness_link::worktree::{Look, Stand, WorktreeId};
use simpleharness_ui::controls::{main, quiet, spinner};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{card, row};

use super::losses::{Asked, Losses, Told, commits, has_grown, is_at_a_branch, unmerged};
use super::menu::{Elsewhere, listed};
use crate::apart::Apart;
use crate::chat::mail::title_or_new;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Again;
use crate::place::{Opened, Place};
use crate::side::worktree::{branch_or_commit, busy, name, whole};

#[derive(Clone, PartialEq)]
pub struct RemoveWorktreeProps {
  pub opened: Opened,
  pub worktree: WorktreeId,
  pub chat: ChatId,
}

pub struct RemoveWorktree {
  desk: Desk,
  asked: Asked<Arc<Look>>,
  errand: Errand,
  /// There nothing else says which chat it is.
  is_in_settings: bool,
  _is_there: Memo<bool>,
}

impl Component for RemoveWorktree {
  type Props = RemoveWorktreeProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let RemoveWorktreeProps { opened, worktree, chat } = ctx.props::<RemoveWorktreeProps>().clone();
    let is_there = {
      let chats = desk.known.chats().clone();
      ctx.memo(move || chats.with(|chats| listed(chats, chat).is_some()))
    };
    let (own, dialogs) = (is_there.clone(), desk.dialogs.clone());
    ctx.on_effect(move || {
      // Another window can have deleted the chat.
      if !own.get() {
        dialogs.close(&opened);
      }
    });
    let (asked, errand) = (Asked::new(), Errand::default());
    let asks = {
      let (desk, asked) = (desk.clone(), asked.clone());
      move || {
        asked.asks(&desk, Ask::LookAtWorktree(worktree), |reply| match reply {
          Reply::Worktree(look) => Some(Arc::from(look)),
          _ => None,
        });
      }
    };
    ctx.on_effect({
      let (desk, asks) = (desk.clone(), asks.clone());
      move || {
        if desk.known.is_there() {
          asks();
        }
      }
    });
    ctx.on_effect({
      let errand = errand.clone();
      move || {
        if has_grown(&errand) {
          asks();
        }
      }
    });
    let is_in_settings = matches!(desk.places.now().get_untracked(), Place::Settings(_));
    Self {
      desk,
      asked,
      errand,
      is_in_settings,
      _is_there: is_there,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RemoveWorktreeProps { opened, worktree, chat } = ctx.props::<RemoveWorktreeProps>().clone();
    let words = Words::of(ctx);
    let (is_removing, is_away) = (self.errand.is_busy(), self.desk.known.is_away());
    let presses = self.desk.keys.presses();
    let (look, cannot_look) = match self.asked.told() {
      Told::Is(look) => (Some(look), None),
      Told::NotYet => (None, None),
      Told::No(refusal) => (None, Some(refusal)),
    };
    let losses = look.as_ref().map(|look| Losses::of(&words, [&**look], false));
    let is_free = look.as_ref().is_some_and(|look| look.busy.is_none());
    let is_in_the_way = losses.as_ref().is_none_or(|losses| !losses.in_the_way.is_empty());
    let seen = losses
      .as_ref()
      .and_then(|losses| losses.seen.get(&worktree).cloned())
      .unwrap_or_default();
    let is_gone = look
      .as_ref()
      .is_some_and(|look| matches!(look.stand, Stand::Gone | Stand::Replaced));
    // There it only leaves the list, also if the folder was lost after this was opened.
    let ask = match is_gone && self.is_in_settings {
      true => Ask::ForgetWorktree(worktree),
      false => Ask::RemoveWorktree { worktree, seen },
    };
    let remove = quiet(&words.t("common.remove"))
      .id("remove")
      .loading(is_removing)
      .disabled(is_away || !self.asked.is_there() || !is_free || is_in_the_way)
      .on_click(presses.once(
        &format!("remove-{}", self.asked.number_of_answer()),
        self.removes(chat, worktree, ask, opened.clone()),
      ));
    let cancel = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    let of = self.is_in_settings.then(|| Of::chat(&words, &self.desk, chat));
    let card_of_branch = match &look {
      Some(look) => Some(branch(&words, look, of.as_ref())),
      None if cannot_look.is_some() => None,
      None => Some(row(&words.t("worktrees.looks")).leading(spinner()).into()),
    };
    let what_goes = look.as_deref().map(|look| {
      let loses_it_too = loses_it_too(&words, look, chat);
      let what_goes = [Some(what_stays(&words, look, of.as_ref())), loses_it_too];
      says(&what_goes.into_iter().flatten().collect::<Vec<_>>().join(" "))
    });
    let why = self.errand.refused().or(cannot_look);
    question(ctx, &opened, &words.t("worktrees.remove.title"))
      .id("remove-worktree")
      .children(card_of_branch.map(|branch| card().child(branch)))
      .children(what_goes)
      .children(losses.map(|losses| losses.drawn("lost-file")).unwrap_or_default())
      .children(why.map(|why| refused(&words.told(&why.told))))
      .footer(buttons([
        remove,
        main(&words.t("common.cancel"))
          .id("cancel")
          .on_click(presses.once("cancel", cancel)),
      ]))
  }
}

impl RemoveWorktree {
  fn removes(
    &self,
    chat: ChatId,
    worktree: WorktreeId,
    ask: Ask,
    opened: Opened,
  ) -> impl Fn() + Send + Sync + use<> {
    let (desk, errand) = (self.desk.clone(), self.errand.clone());
    move || {
      let (dialogs, known, asks) = (desk.dialogs.clone(), desk.known.clone(), opened.clone());
      let is_seen = {
        let (all, opened) = (desk.dialogs.all().clone(), opened.clone());
        move || all.with_untracked(|all| all.contains(&opened))
      };
      Elsewhere::of(&desk, chat).ask(&errand, ask.clone(), is_seen, move || {
        known.has_removed_worktree(worktree);
        dialogs.close(&asks);
        known.looks_at_worktree(worktree, Again::AtOnce);
      });
    }
  }
}

struct Of {
  title: String,
  project: String,
}

impl Of {
  fn chat(words: &Words, desk: &Desk, chat: ChatId) -> Self {
    let shown = desk.known.chats().with(|chats| listed(chats, chat));
    let (title, project) = match &shown {
      Some(shown) => (&*shown.chat.title, &*shown.chat.project),
      None => ("", ""),
    };
    let settings = desk.known.settings().get();
    Self {
      title: written_out(&title_or_new(words, title)).into_owned(),
      project: written_out(&Apart::of(&settings.projects).name(project)).into_owned(),
    }
  }
}

fn branch(words: &Words, look: &Look, of: Option<&Of>) -> Element {
  let row = row(&written_out(&name(&look.worktree, Some(look)))).symbol("git-branch");
  let detail = match of {
    Some(of) => Some(of.project.as_str().into()),
    None => {
      let from = branch_or_commit(&look.worktree.from);
      from.map(|from| words.t_args("under_box.from", [("branch", written_out(&from))]))
    }
  };
  let row = match look.busy.map(|own| busy(words, own)).or(detail) {
    Some(says) => row.detail(&*says),
    None => row,
  };
  match commits(words, look) {
    Some(commits) => row.note(&*commits).into(),
    None => row.into(),
  }
}

fn what_stays(words: &Words, look: &Look, of: Option<&Of>) -> Arc<str> {
  let branch = name(&look.worktree, Some(look));
  let many = whole(unmerged(look));
  let branch = ("branch", written_out(&branch));
  match (of.map(|of| ("chat", of.title.as_str().into())), many) {
    (None, 0) => words.t("worktrees.remove.nothing_stays"),
    (None, many) if is_at_a_branch(look) => words.t_count_args("worktrees.remove.commits_stay", many, [branch]),
    (None, many) => words.t_count("worktrees.remove.commits_get_a_branch", many),
    (Some(chat), 0) => words.t_args("worktrees.remove.of_chat.nothing_stays", [chat]),
    (Some(chat), many) if is_at_a_branch(look) => {
      words.t_count_args("worktrees.remove.of_chat.commits_stay", many, [chat, branch])
    }
    (Some(chat), many) => words.t_count_args("worktrees.remove.of_chat.commits_get_a_branch", many, [chat]),
  }
}

fn loses_it_too(words: &Words, look: &Look, chat: ChatId) -> Option<Arc<str>> {
  let others = look.chats.iter().filter(|other| **other != chat).count();
  (others > 0).then(|| words.t_count("worktrees.remove.others_lose_it", others))
}
