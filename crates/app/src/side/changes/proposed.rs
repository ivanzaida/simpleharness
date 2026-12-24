use std::pin::pin;
use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::approval::{Approval, FileChange, Need};
use simpleharness_link::changes::{How, Lines};
use simpleharness_link::chat::Question;
use simpleharness_link::visible::written_out;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::diff::{Diff, Shown};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{File, List, Picked, pane};
use simpleharness_ui::signals::set;
use tokio_util::task::AbortOnDropHandle;

use super::{OnPress, all_lines};
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::{Pane, Proposal, Side};
use crate::side::panes::{OnePaneProps, Top};

/// Most changes are compared before anybody sees that they are awaited.
const MOMENT: Duration = Duration::from_millis(300);

struct Part {
  path: Arc<str>,
  change: Arc<FileChange>,
  is_special: bool,
  shown: Shown,
}

impl Part {
  fn all_of(asks: &Approval) -> Vec<Self> {
    let is_special = |path: &str| {
      let mut needs = asks.needs.iter();
      needs.any(|need| matches!(need, Need::Change { path: own, special: Some(_), .. } if own == path))
    };
    let part = |change: &FileChange| Self {
      path: change.path.as_str().into(),
      change: Arc::new(change.clone()),
      is_special: is_special(&change.path),
      shown: Shown::default(),
    };
    asks.changes.iter().map(part).collect()
  }

  fn diff(&self) -> Diff {
    Diff {
      id: "proposed-change".into(),
      label: written_out(&self.path).into(),
      change: self.change.clone(),
      moved_from: None,
      is_proposed: true,
      shown: self.shown.clone(),
    }
  }

  fn row(&self) -> File {
    File {
      path: self.path.clone(),
      from: None,
      how: match (&self.change.before, &self.change.after) {
        (None, _) => How::New,
        (_, None) => How::Deleted,
        _ => How::Changed,
      },
      lines: self.shown.lines(),
      applied_by: None,
    }
  }
}

#[derive(Clone, PartialEq)]
enum Compared {
  NotYet { is_long: bool },
  Are(All),
}

#[derive(Clone, PartialEq)]
struct All {
  rows: Arc<[File]>,
  lines: Lines,
  /// It is not if one of them could not be compared, or if there is none.
  is_whole: bool,
}

async fn compare(parts: Arc<[Part]>, clock: Clock, to: Signal<Compared>) {
  {
    let mut comparing = pin!(async {
      for part in &*parts {
        part.diff().compare().await;
      }
    });
    tokio::select! {
      biased;
      () = &mut comparing => {}
      () = clock.after(MOMENT) => {
        to.set(Compared::NotYet { is_long: true });
        comparing.await;
      }
    }
  }
  let mut first: Vec<&Part> = parts.iter().collect();
  first.sort_by_key(|part| !(part.is_special || part.shown.has_cut()));
  let rows: Arc<[File]> = first.iter().map(|part| part.row()).collect();
  to.set(Compared::Are(All {
    lines: all_lines(rows.iter().filter_map(|row| row.lines)),
    rows,
    is_whole: !parts.is_empty() && parts.iter().all(|part| part.shown.is_there(&part.change)),
  }));
}

pub struct Proposed {
  top: Top,
  of: Of,
  parts: Arc<[Part]>,
  compared: Signal<Compared>,
  chosen: Signal<Option<Arc<str>>>,
  on_press: OnPress,
  _comparing: AbortOnDropHandle<()>,
}

impl Component for Proposed {
  type Props = OnePaneProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, OnePaneProps { chat, open, .. }) = (Desk::of(ctx), ctx.props::<OnePaneProps>().clone());
    let question = match open.pane {
      Pane::Proposed { question } => question,
      _ => unreachable!("the other panes have a component of their own"),
    };
    let asked = chat.asked.get_untracked();
    let asked = asked.iter().find(|asked| asked.number == question);
    let parts: Arc<[Part]> = match asked.map(|asked| &asked.question) {
      Some(Question::Approval(asks)) => Part::all_of(asks).into(),
      _ => Arc::default(),
    };
    let (compared, chosen) = (ctx.signal(Compared::NotYet { is_long: false }), ctx.signal(None));
    let cut = {
      let parts = parts.clone();
      // It counts them all, for a memo follows only what it read the first time.
      ctx.memo(move || parts.iter().filter(|part| part.shown.has_cut()).count() > 0)
    };
    let of = Of {
      side: desk.side.clone(),
      shown: desk.known.shown().clone(),
      chat: chat.identity,
      question,
    };
    ctx.on_effect({
      let (of, compared, pane) = (of.clone(), compared.clone(), open.pane.clone());
      move || {
        let (is_in_front, is_open, cut) = (of.shown.with(|chat| of.is(chat)), of.side.shows(&pane), cut.get());
        let lines = compared.with(|compared| match compared {
          Compared::Are(all) if all.is_whole => Some(all.lines),
          _ => None,
        });
        match lines.filter(|_| is_in_front && is_open) {
          Some(lines) => set(of.side.shown(), Some(Proposal { question, lines, cut })),
          None => of.forget(),
        }
      }
    });
    let comparing = compare(parts.clone(), desk.clock.clone(), compared.clone());
    Self {
      top: Top::new(&desk, &open.pane),
      of,
      parts,
      compared,
      on_press: {
        let chosen = chosen.clone();
        Arc::new(move |picked| {
          if let Picked::Chosen(path) = picked {
            set(&chosen, Some(path));
          }
        })
      },
      chosen,
      _comparing: AbortOnDropHandle::new(desk.runtime().spawn(comparing)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePaneProps>().clone();
    let words = Words::of(ctx);
    let (compared, chosen) = (self.compared.get(), self.chosen.get());
    let lines = match &compared {
      Compared::Are(all) => Some(all.lines),
      Compared::NotYet { .. } => None,
    };
    let note = words.t_count("panes.files", self.parts.len()).to_string();
    let heading = self.top.heading(&props, &words.t("panes.changes"), Some(note), lines);
    let rows = match compared {
      Compared::Are(all) => all.rows,
      Compared::NotYet { is_long: true } => return pane(heading).empty(&words.t("panes.comparing")),
      Compared::NotYet { is_long: false } => return pane(heading),
    };
    let chosen = chosen.or_else(|| rows.first().map(|row| row.path.clone()));
    let below = self.parts.iter().find(|part| Some(&part.path) == chosen.as_ref());
    let list = List {
      id: "proposed-file".into(),
      label: words.t("panes.proposed_files"),
      items: rows,
      chosen,
      is_whole: true,
      on_press: self.on_press.clone(),
    };
    match below {
      Some(below) => pane(heading).list(list).below(below.diff()),
      None => pane(heading).list(list),
    }
  }

  fn on_unmounted(&self) {
    // Another chat, whose question can have the same number, has said by now what it shows.
    if self.of.shown.with_untracked(|chat| self.of.is(chat)) {
      self.of.forget();
    }
  }
}

#[derive(Clone)]
struct Of {
  side: Side,
  shown: Signal<OpenChat>,
  chat: u64,
  question: u64,
}

impl Of {
  fn is(&self, chat: &OpenChat) -> bool {
    chat.identity == self.chat
  }

  fn forget(&self) {
    let is_it = |shown: &Option<Proposal>| shown.is_some_and(|shown| shown.question == self.question);
    if self.side.shown().with_untracked(is_it) {
      self.side.shown().set(None);
    }
  }
}
