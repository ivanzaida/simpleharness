use std::sync::{Arc, OnceLock};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FutureHandle};
use lurq::components::{Column, Row};
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::approval::{Approval, FileChange, Need};
use simpleharness_link::changes::{How, Lines};
use simpleharness_link::chat::Question;
use simpleharness_link::visible::written_out;
use simpleharness_ui::diff::{Diff, Shown};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{File, List, Picked, nothing, pane};
use simpleharness_ui::signals::set;

use super::{OnPress, all_lines};
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::{Pane, Proposal, Side};
use crate::side::panes::{OnePaneProps, Top};

const ALL: Dimension = Dimension::Pct(100.0);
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
struct All {
  rows: Arc<[File]>,
  lines: Lines,
}

impl All {
  fn of(parts: &[Part]) -> Self {
    let mut first: Vec<&Part> = parts.iter().collect();
    first.sort_by_key(|part| !(part.is_special || part.shown.has_cut()));
    let rows: Arc<[File]> = first.iter().map(|part| part.row()).collect();
    Self {
      lines: all_lines(rows.iter().filter_map(|row| row.lines)),
      rows,
    }
  }
}

pub struct Proposed {
  top: Top,
  of: Of,
  parts: Arc<[Part]>,
  all: Memo<Option<All>>,
  chosen: Signal<Option<Arc<str>>>,
  waiting: FutureHandle<(), ()>,
  on_press: OnPress,
}

impl Proposed {
  /// A change is compared only by the one that shows it, so all of them stand in the pane once, without room.
  fn comparing(&self) -> Row {
    let all = self.parts.iter().map(|part| Element::from(part.diff()));
    Row::new()
      .size(0.0, 0.0)
      .clip()
      .inert(true)
      .with_children(all.collect::<Vec<_>>())
  }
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
    // Both count them all, for a memo follows only what it has read the first time.
    let all = {
      let (parts, first) = (parts.clone(), OnceLock::new());
      ctx.memo(move || {
        // Later a line that the person opens would change the order under the pointer.
        if first.get().is_none() {
          let are_there = parts.iter().filter(|part| part.shown.is_there(&part.change)).count();
          if are_there == parts.len() && !parts.is_empty() {
            return Some(first.get_or_init(|| All::of(&parts)).clone());
          }
        }
        first.get().cloned()
      })
    };
    let cut = {
      let parts = parts.clone();
      ctx.memo(move || parts.iter().filter(|part| part.shown.has_cut()).count() > 0)
    };
    let of = Of {
      side: desk.side.clone(),
      shown: desk.known.shown().clone(),
      chat: chat.identity,
      question,
    };
    ctx.on_effect({
      let (of, all, pane) = (of.clone(), all.clone(), open.pane.clone());
      move || {
        let (is_in_front, is_open, cut) = (of.shown.with(|chat| of.is(chat)), of.side.shows(&pane), cut.get());
        let lines = all.with(|all| all.as_ref().map(|all| all.lines));
        match lines.filter(|_| is_in_front && is_open) {
          Some(lines) => set(of.side.shown(), Some(Proposal { question, lines, cut })),
          None => of.forget(),
        }
      }
    });
    let chosen = ctx.signal(None);
    Self {
      top: Top::new(&desk, &open.pane),
      of,
      parts,
      all,
      waiting: {
        let clock = desk.clock.clone();
        ctx.future((), move |()| {
          let clock = clock.clone();
          async move {
            clock.after(MOMENT).await;
            Ok(())
          }
        })
      },
      on_press: {
        let chosen = chosen.clone();
        Arc::new(move |picked| {
          if let Picked::Chosen(path) = picked {
            set(&chosen, Some(path));
          }
        })
      },
      chosen,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePaneProps>().clone();
    let words = Words::of(ctx);
    let (all, chosen) = (self.all.get(), self.chosen.get());
    let note = words.t_count("panes.files", self.parts.len()).to_string();
    let lines = all.as_ref().map(|all| all.lines);
    let heading = self.top.heading(&props, &words.t("panes.changes"), Some(note), lines);
    let Some(All { rows, .. }) = all else {
      let is_long = self.waiting.state().with(|state| state.is_fulfilled());
      let says = is_long.then(|| nothing(&words.t("panes.comparing")));
      return pane(heading).below(Column::new().size(ALL, ALL).child(self.comparing()).with_children(says));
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
