use std::cmp::Reverse;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Ref, Signal};
use lurq::node::Element;
use simpleharness_link::chat::ChatId;
use simpleharness_link::helper::WorktreeOfChat;
use simpleharness_link::messages::{Ask, Reply, Shown};
use simpleharness_link::visible::written_out;
use simpleharness_link::worktree::{Look, Stage, Stand, WorktreeId};
use simpleharness_ui::controls::{main, quiet, spinner};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{Entry, card, row};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::{Ago, split_path};
use simpleharness_ui::worktree::DeletedToo;

use super::losses::{Asked, Losses, Told, commits_stay, deleted, has_grown, is_at_a_branch, unmerged, works};
use super::menu::{Elsewhere, busy, listed};
use crate::closing::with_state;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Busy, OpenChat, Opening};
use crate::place::{Opened, Place};
use crate::story::last_turn_is_over;

/// Of a chat without a worktree the answer is mostly there before anybody could read that it is waited for.
const AT_ONCE: Duration = Duration::from_millis(500);

#[derive(Clone, PartialEq)]
pub struct DeleteChatProps {
  pub opened: Opened,
  pub chat: ChatId,
}

pub struct DeleteChat {
  desk: Desk,
  shown: Memo<Option<Arc<Shown>>>,
  worktrees: Asked<Arc<[WorktreeOfChat]>>,
  takes_long: Signal<bool>,
  /// `None` for a chat that is not open: only the runner knows who works in that.
  at_work: Signal<Option<AtWork>>,
  errand: Errand,
  before: Ref<AsRead>,
}

#[derive(Clone, Default)]
struct AsRead {
  shown: Option<Arc<Shown>>,
  busy: Option<Busy>,
  at_work: Option<AtWork>,
}

impl Component for DeleteChat {
  type Props = DeleteChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let DeleteChatProps { opened, chat } = ctx.props::<DeleteChatProps>().clone();
    let shown = {
      let chats = desk.known.chats().clone();
      ctx.memo(move || chats.with(|chats| listed(chats, chat)))
    };
    let (own, dialogs) = (shown.clone(), desk.dialogs.clone());
    ctx.on_effect(move || {
      // Another window can delete it too.
      if own.get().is_none() {
        dialogs.close(&opened);
      }
    });
    let (worktrees, errand) = (Asked::new(), Errand::default());
    let asks = {
      let (desk, worktrees) = (desk.clone(), worktrees.clone());
      move || {
        worktrees.asks(&desk, Ask::WorktreesOfChat(chat), |reply| match reply {
          Reply::WorktreesOfChat(all) => Some(all.into()),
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
    let at_work = ctx.signal(None);
    ctx.on_effect({
      let (known, at_work) = (desk.known.clone(), at_work.clone());
      move || set(&at_work, who_works(&known.shown().get(), chat))
    });
    let takes_long = ctx.signal(false);
    ctx
      .create_timeout(AT_ONCE, {
        let takes_long = takes_long.clone();
        move || set(&takes_long, true)
      })
      .start();
    Self {
      desk,
      shown,
      worktrees,
      takes_long,
      at_work,
      errand,
      before: ctx.create_ref(AsRead::default()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let DeleteChatProps { opened, chat } = ctx.props::<DeleteChatProps>().clone();
    let words = Words::of(ctx);
    let (is_deleting, is_away) = (self.errand.is_busy(), self.desk.known.is_away());
    // What runs in it is stopped before the runner answers, and the question would change under the eyes of the person.
    let as_read = match is_deleting {
      true => self.before.get(),
      false => self.now(),
    };
    let AsRead { shown, busy, at_work } = as_read.clone();
    let (worktrees, cannot_look) = match self.worktrees.told() {
      Told::Is(worktrees) => (Some(worktrees), None),
      Told::NotYet => (None, None),
      Told::No(refusal) => (None, Some(refusal)),
    };
    let own = shown.as_deref().map(|shown| What {
      words: &words,
      shown,
      busy,
      worktrees: worktrees.as_deref().unwrap_or_default(),
    });
    let what_goes = own.as_ref().map(|own| match worktrees {
      Some(_) => own.goes(at_work),
      None => own.goes_whatever_is_found(at_work),
    });
    let losses = own.as_ref().map(What::losses).unwrap_or_default();
    let looks = worktrees.is_none() && cannot_look.is_none();
    let looks = looks && (self.takes_long.get() || shown.as_deref().is_some_and(has_worktree));
    let looks = looks.then(|| card().child(row(&words.t("worktrees.looks")).leading(spinner())));
    let deleted = own.as_ref().and_then(What::deleted_too);
    let goes_too = own.as_ref().and_then(What::goes_with_them);
    let chat_row = shown
      .as_deref()
      .map(|shown| card().child(self.row(&words, shown, busy)));
    let why = self.errand.refused().or(cannot_look);
    let is_refused = why.map(|refusal| refused(&words.told(&refusal.told)));
    let is_ready = worktrees.is_some() && self.worktrees.is_there() && losses.in_the_way.is_empty();
    let presses = self.desk.keys.presses();
    let deletes = self.deletes(chat, as_read, losses.seen.clone(), opened.clone());
    let delete = quiet(&words.t("common.delete"))
      .id("delete")
      .loading(is_deleting)
      .disabled(is_away || !is_ready)
      .on_click(presses.once(&format!("delete-{}", self.worktrees.number_of_answer()), deletes));
    let cancel = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      move || dialogs.close(&opened)
    };
    question(ctx, &opened, &words.t("search.delete.title"))
      .id("delete-chat")
      .children(chat_row)
      .children(what_goes.map(|what_goes| says(&what_goes)))
      .children(looks)
      .children(deleted)
      .children(losses.drawn("lost-file"))
      .children(goes_too.map(|goes_too| says(&goes_too)))
      .children(is_refused)
      .footer(buttons([
        delete,
        main(&words.t("common.cancel"))
          .id("cancel")
          .on_click(presses.once("cancel", cancel)),
      ]))
  }
}

fn has_worktree(shown: &Shown) -> bool {
  let worktree = shown.chat.worktree.as_ref();
  worktree.is_some_and(|worktree| worktree.stage == Stage::Made)
}

#[derive(Clone, Copy, PartialEq)]
struct AtWork {
  helpers: usize,
  agent: bool,
}

fn who_works(open: &OpenChat, chat: ChatId) -> Option<AtWork> {
  let is_it = open.number.get() == Some(chat) && open.opening.get() == Opening::There;
  is_it.then(|| AtWork {
    helpers: open
      .helpers
      .with(|helpers| helpers.iter().filter(|helper| helper.works()).count()),
    agent: !open.lines.with(|lines| last_turn_is_over(lines)),
  })
}

struct What<'a> {
  words: &'a Words,
  shown: &'a Shown,
  busy: Option<Busy>,
  worktrees: &'a [WorktreeOfChat],
}

impl What<'_> {
  fn going(&self) -> Vec<&WorktreeOfChat> {
    let own = self.shown.chat.worktree.as_ref().map(|own| own.id);
    let mut going: Vec<_> = self.worktrees.iter().filter(|own| own.look.chats.len() <= 1).collect();
    going.sort_by_key(|of| {
      let id = of.look.worktree.id;
      let is_of_a_helper_at_work = of.helper.is_some() && of.look.busy.is_some();
      let newest_first = of.made_by_chat.then_some(Reverse(id));
      (!is_of_a_helper_at_work, Some(id) != own, !of.made_by_chat, newest_first)
    });
    going
  }

  fn losses(&self) -> Losses {
    let going = self.going();
    Losses::of(self.words, going.iter().map(|own| &own.look), going.len() > 1)
  }

  fn deleted_too(&self) -> Option<DeletedToo> {
    let worktrees: Arc<[_]> = self.going().into_iter().map(|own| deleted(self.words, own)).collect();
    (!worktrees.is_empty()).then(|| DeletedToo {
      id: "deleted-worktree".into(),
      worktrees,
    })
  }

  fn goes(&self, at_work: Option<AtWork>) -> String {
    let words = self.words;
    if self.worktrees.is_empty() {
      return self.goes_without_worktrees();
    }
    let known = self
      .worktrees
      .iter()
      .filter(|own| own.helper.is_some() && works(&own.look));
    let known = known.count();
    let at_work = at_work.unwrap_or(AtWork {
      helpers: known,
      agent: known == 0,
    });
    let helpers = if self.busy.is_some() { at_work.helpers } else { 0 };
    let is_gone = match helpers {
      0 => words.t("worktrees.delete.all_is_gone"),
      helpers => words.t_count("worktrees.delete.helpers_stop", helpers),
    };
    let staying = self.worktrees.len() - self.going().len();
    let stays = (staying > 0).then(|| match self.worktrees.len() {
      1 => words.t("worktrees.delete.worktree_stays"),
      _ => words.t_count("worktrees.delete.some_stay", staying),
    });
    let says = [Some(is_gone), self.stops(at_work.agent), stays, self.planned()];
    says.into_iter().flatten().collect::<Vec<_>>().join(" ")
  }

  fn goes_with_them(&self) -> Option<String> {
    let going = self.going();
    let has_a_folder = going
      .iter()
      .any(|own| !matches!(own.look.stand, Stand::Gone | Stand::Replaced | Stand::NotMade));
    let ignored = has_a_folder.then(|| self.words.t("worktrees.delete.ignored_too"));
    let commits = match &*going {
      [own] => self.commits_of(&own.look),
      going => {
        let is_unmerged = going.iter().any(|own| unmerged(&own.look) > 0);
        is_unmerged.then(|| self.words.t("worktrees.delete.unmerged_stay"))
      }
    };
    let says: Vec<_> = ignored.into_iter().chain(commits).collect();
    (!says.is_empty()).then(|| says.join(" "))
  }

  fn goes_whatever_is_found(&self, at_work: Option<AtWork>) -> String {
    let says = [
      Some(self.words.t("worktrees.delete.all_is_gone")),
      self.stops(at_work.is_some_and(|at_work| at_work.agent)),
      self.planned(),
    ];
    says.into_iter().flatten().collect::<Vec<_>>().join(" ")
  }

  fn stops(&self, agent: bool) -> Option<Arc<str>> {
    match self.busy? {
      Busy::Waits | Busy::Works => agent.then(|| self.words.t("worktrees.delete.agent_stops")),
      Busy::Runs(commands) => {
        let commands = usize::try_from(commands).unwrap_or(usize::MAX);
        Some(self.words.t_count("worktrees.delete.commands_stop", commands))
      }
    }
  }

  fn planned(&self) -> Option<Arc<str>> {
    let is_planned = self.shown.chat.next_planned.is_some();
    is_planned.then(|| self.words.t("worktrees.delete.planned"))
  }

  fn commits_of(&self, look: &Look) -> Option<Arc<str>> {
    commits_stay(self.words, unmerged(look), is_at_a_branch(look))
  }

  fn goes_without_worktrees(&self) -> String {
    let words = self.words;
    let what_goes = match self.busy {
      None => words.t("search.delete.all_is_gone"),
      Some(Busy::Waits | Busy::Works) => words.t("search.delete.agent_stops"),
      Some(Busy::Runs(commands)) => {
        let commands = usize::try_from(commands).unwrap_or(usize::MAX);
        words.t_count("search.delete.command_stops", commands)
      }
    };
    let what_goes = match self.shown.chat.next_planned.is_some() {
      true => words.t_args("search.delete.with_the_planned", [("what_goes", what_goes)]),
      false => what_goes,
    };
    what_goes.to_string()
  }
}

impl DeleteChat {
  fn now(&self) -> AsRead {
    let shown = self.shown.get();
    AsRead {
      busy: shown.as_deref().and_then(|shown| busy(&self.desk.known, shown)),
      at_work: self.at_work.get(),
      shown,
    }
  }

  fn row(&self, words: &Words, shown: &Shown, busy: Option<Busy>) -> Entry {
    let chat = &shown.chat;
    let project = written_out(split_path(&chat.project).0);
    let row = row(&words.chat_name(chat)).detail(project);
    match busy {
      Some(busy) => with_state(row, busy, words),
      None => row.note(&*words.ago(Ago::of(chat.changed, self.desk.clock.by_the_minute()))),
    }
  }

  fn deletes(
    &self,
    chat: ChatId,
    as_read: AsRead,
    seen: BTreeMap<WorktreeId, String>,
    opened: Opened,
  ) -> impl Fn() + Send + Sync + use<> {
    let (desk, errand, before) = (self.desk.clone(), self.errand.clone(), self.before.clone());
    move || {
      before.set(as_read.clone());
      let elsewhere = Elsewhere::of(&desk, chat);
      let (places, dialogs, asks) = (desk.places.clone(), desk.dialogs.clone(), opened.clone());
      let is_seen = {
        let (all, opened) = (desk.dialogs.all().clone(), opened.clone());
        move || all.with_untracked(|all| all.contains(&opened))
      };
      let ask = match seen.is_empty() {
        true => Ask::Delete(chat),
        false => Ask::DeleteWithWorktrees {
          chat,
          seen: seen.clone(),
        },
      };
      elsewhere.ask(&errand, ask, is_seen, move || {
        dialogs.close(&asks);
        places.forget(|place| *place == Place::Chat(chat));
      });
    }
  }
}
