use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::visible::written_out;
use simpleharness_link::worktree::{Look, WorktreeId};
use simpleharness_ui::controls::{main, quiet, spinner};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{card, row};

use super::losses::{Asked, Losses, Told, commits, has_grown, is_at_a_branch, unmerged};
use super::menu::{Elsewhere, listed};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Again;
use crate::place::Opened;
use crate::side::worktree::{busy, from, name, whole};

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
    Self {
      desk,
      asked,
      errand,
      _is_there: is_there,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RemoveWorktreeProps { opened, worktree, chat } = ctx.props::<RemoveWorktreeProps>().clone();
    let words = Words::of(ctx);
    let (is_removing, is_away) = (self.errand.is_busy(), self.desk.known.is_away());
    let presses = self.desk.keys.presses();
    let look = match self.asked.told() {
      Told::Is(look) => Some(look),
      Told::NotYet | Told::No(_) => None,
    };
    let losses = look.as_ref().map(|look| Losses::of(&words, [&**look], false));
    let is_free = look.as_ref().is_some_and(|look| look.busy.is_none());
    let is_in_the_way = losses.as_ref().is_none_or(|losses| !losses.in_the_way.is_empty());
    let seen = losses
      .as_ref()
      .and_then(|losses| losses.seen.get(&worktree).cloned())
      .unwrap_or_default();
    let remove = quiet(&words.t("common.remove"))
      .id("remove")
      .loading(is_removing)
      .disabled(is_away || !self.asked.is_there() || !is_free || is_in_the_way)
      .on_click(presses.once(
        &format!("remove-{}", self.asked.number()),
        self.removes(chat, worktree, seen, opened.clone()),
      ));
    let cancel = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    let why = self.errand.refused().or(match self.asked.told() {
      Told::No(refusal) => Some(refusal),
      Told::NotYet | Told::Is(_) => None,
    });
    question(ctx, &opened, &words.t("worktrees.remove.title"))
      .id("remove-worktree")
      .child(card().child(match &look {
        Some(look) => branch(&words, look),
        None => row(&words.t("worktrees.looks")).leading(spinner()).into(),
      }))
      .children(look.as_deref().map(|look| says(&what_stays(&words, look))))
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
    seen: String,
    opened: Opened,
  ) -> impl Fn() + Send + Sync + use<> {
    let (desk, errand) = (self.desk.clone(), self.errand.clone());
    move || {
      let (dialogs, known, asks) = (desk.dialogs.clone(), desk.known.clone(), opened.clone());
      let is_seen = {
        let (all, opened) = (desk.dialogs.all().clone(), opened.clone());
        move || all.with_untracked(|all| all.contains(&opened))
      };
      let seen = seen.clone();
      Elsewhere::of(&desk, chat).ask(&errand, Ask::RemoveWorktree { worktree, seen }, is_seen, move || {
        dialogs.close(&asks);
        known.looks_at_worktree(worktree, Again::AtOnce);
      });
    }
  }
}

fn branch(words: &Words, look: &Look) -> Element {
  let row = row(&written_out(&name(&look.worktree, Some(look)))).symbol("git-branch");
  let from = from(&look.worktree.from).map(|from| words.t_args("under_box.from", [("branch", written_out(&from))]));
  let row = match look.busy.map(|own| busy(words, own)).or(from) {
    Some(says) => row.detail(&*says),
    None => row,
  };
  match commits(words, look) {
    Some(commits) => row.note(&*commits).into(),
    None => row.into(),
  }
}

fn what_stays(words: &Words, look: &Look) -> Arc<str> {
  let branch = name(&look.worktree, Some(look));
  match unmerged(look) {
    0 => words.t("worktrees.remove.nothing_stays"),
    many if is_at_a_branch(look) => {
      let branch = [("branch", written_out(&branch))];
      words.t_count_args("worktrees.remove.commits_stay", whole(many), branch)
    }
    many => words.t_count("worktrees.remove.commits_get_a_branch", whole(many)),
  }
}
