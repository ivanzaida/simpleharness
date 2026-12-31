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
use simpleharness_link::worktree::{Stage, WorktreeId};
use simpleharness_ui::controls::{main, quiet, spinner};
use simpleharness_ui::dialog::{buttons, question, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::rows::{Entry, card, row};
use simpleharness_ui::signals::set;
use simpleharness_ui::words::{Ago, split_path};

use super::losses::{Asked, Losses, Told, has_grown, is_at_a_branch, row_of, unmerged, works};
use super::menu::{Elsewhere, busy, listed};
use crate::closing::with_state;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Busy, OpenChat, Opening};
use crate::place::{Opened, Place};
use crate::side::worktree::name;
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
    let several = own.as_ref().and_then(What::several);
    let several = several.map(|rows| card().with_children(rows));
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
      .children(several)
      .children(what_goes.map(|what_goes| says(&what_goes)))
      .children(looks)
      .children(losses.drawn("lost-file"))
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
  fn going(&self) -> impl Iterator<Item = &WorktreeOfChat> {
    self.worktrees.iter().filter(|own| own.look.chats.len() <= 1)
  }

  fn has_only_its_own(&self) -> bool {
    matches!(self.worktrees, [WorktreeOfChat { helper: None, look, .. }] if look.worktree.id == self.own_id())
  }

  fn own_id(&self) -> WorktreeId {
    let own = self.shown.chat.worktree.as_ref();
    own.map_or(WorktreeId::MAX, |own| own.id)
  }

  fn losses(&self) -> Losses {
    Losses::of(self.words, self.going().map(|own| &own.look), !self.has_only_its_own())
  }

  fn several(&self) -> Option<Vec<Element>> {
    if self.worktrees.is_empty() || self.has_only_its_own() {
      return None;
    }
    let mut own: Vec<_> = self.worktrees.iter().collect();
    own.sort_by_key(|own| own.look.busy.is_none());
    Some(own.into_iter().map(|own| row_of(self.words, own)).collect())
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
    let going = self.going().count();
    let is_shared = going < self.worktrees.len();
    let mut says: Vec<Arc<str>> = self.stops(at_work.agent).into_iter().collect();
    if self.has_only_its_own() && going == 1 && helpers == 0 {
      says.push(words.t("worktrees.delete.with_its_folder"));
      says.extend(self.commits_of_its_own());
    } else {
      says.push(match helpers {
        0 => words.t("worktrees.delete.all_is_gone"),
        helpers => words.t_count("worktrees.delete.helpers_stop", helpers),
      });
      if going > 0 {
        says.push(words.t_count("worktrees.delete.folders", going));
      }
      if is_shared && self.has_only_its_own() {
        says.push(words.t("worktrees.delete.worktree_stays"));
      }
      if self.going().any(|own| unmerged(&own.look) > 0) {
        says.push(words.t("worktrees.delete.unmerged_stay"));
      }
    }
    says.extend(self.planned());
    says.join(" ")
  }

  fn goes_whatever_is_found(&self, at_work: Option<AtWork>) -> String {
    let says = [
      self.stops(at_work.is_some_and(|at_work| at_work.agent)),
      Some(self.words.t("worktrees.delete.all_is_gone")),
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

  fn commits_of_its_own(&self) -> Option<Arc<str>> {
    let look = &self.worktrees.first()?.look;
    let many = usize::try_from(unmerged(look)).unwrap_or(usize::MAX);
    let branch = name(&look.worktree, Some(look));
    let branch = [("branch", written_out(&branch))];
    (many > 0).then(|| match is_at_a_branch(look) {
      true => self.words.t_count_args("worktrees.delete.commits_stay", many, branch),
      false => self.words.t_count("worktrees.delete.commits_get_a_branch", many),
    })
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
