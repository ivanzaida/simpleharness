use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FutureHandle};
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::approval::{Approval, FileChange, Need};
use simpleharness_link::changes::{How, Lines};
use simpleharness_link::chat::Question;
use simpleharness_link::visible::name_read_back;
use simpleharness_ui::diff::{Diff, Shown};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{File, Item, List, Picked, Room, Says, nothing, pane};
use simpleharness_ui::signals::set;

use super::all_lines;
use crate::chat::approval::is_answered;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::{Pane, Places, Proposal, Proposing, Side};
use crate::side::panes::{OnePaneProps, Top};

const ALL: Dimension = Dimension::Pct(100.0);
/// Most changes are compared before anybody sees that they are awaited.
const MOMENT: Duration = Duration::from_millis(300);

#[derive(Clone, Copy, PartialEq)]
enum Preview {
  Edit,
  Code,
  CodeChanges,
}

struct Part {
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
      change: Arc::new(change.clone()),
      is_special: is_special(&change.path),
      shown: Shown::default(),
    };
    asks.changes.iter().map(part).collect()
  }

  fn diff(&self) -> Diff {
    Diff {
      id: "proposed-change".into(),
      label: self.change.path.as_str().into(),
      change: self.change.clone(),
      moved_from: None,
      is_proposed: true,
      shown: self.shown.clone(),
    }
  }

  fn file(&self) -> File {
    File {
      path: name_read_back(&self.change.path).into(),
      from: None,
      how: match (&self.change.before, &self.change.after) {
        (None, _) => How::New,
        (_, None) => How::Deleted,
        _ => How::Changed,
      },
      lines: self.shown.lines(),
      applied_by: None,
      instead_of_folder: None,
    }
  }
}

/// Told from the others by its place in the approval, for two paths can read the same.
#[derive(Clone, PartialEq)]
struct Placed {
  place: usize,
  file: File,
  preview: Preview,
}

impl Item for Placed {
  type Key = usize;

  fn key(&self) -> usize {
    self.place
  }

  fn says(&self, room: Room, words: &Words) -> Says {
    match self.preview {
      Preview::Edit => self.file.says(room, words),
      Preview::Code | Preview::CodeChanges => self.file.without_status(words),
    }
  }
}

#[derive(Clone)]
struct All {
  rows: Arc<[Placed]>,
  lines: Lines,
}

impl All {
  fn of(parts: &[Part], preview: Preview) -> Self {
    let mut first: Vec<(usize, &Part)> = parts.iter().enumerate().collect();
    first.sort_by_key(|(_, part)| !(part.is_special || part.shown.has_cut()));
    let rows = first.into_iter().map(|(place, part)| Placed {
      place,
      file: part.file(),
      preview,
    });
    let rows: Arc<[Placed]> = rows.collect();
    Self {
      lines: all_lines(rows.iter().filter_map(|row| row.file.lines)),
      rows,
    }
  }
}

struct Watched {
  of: OpenChat,
  question: u64,
  preview: Preview,
  parts: Arc<[Part]>,
  all: Signal<Option<All>>,
  in_front: Signal<OpenChat>,
  side: Side,
}

impl Watched {
  fn proposal(&self) -> Option<Proposal> {
    if self.all.with_untracked(Option::is_none) {
      let mut parts = self.parts.iter();
      if self.parts.is_empty() || !parts.all(|part| part.shown.is_there(&part.change)) {
        return None;
      }
      // Only once: later a line that the person opens would change the order under the pointer.
      self.all.set(Some(All::of(&self.parts, self.preview)));
    }
    let lines = self.all.with_untracked(|all| all.as_ref().map(|all| all.lines))?;
    let question = self.question;
    let is_seen = self.in_front.with(|chat| *chat == self.of) && self.side.shows(&Pane::Proposed { question });
    is_seen.then(|| Proposal {
      question,
      lines,
      cut: self.parts.iter().any(|part| part.shown.has_cut()),
    })
  }
}

pub struct Proposed {
  top: Top,
  of: OpenChat,
  question: u64,
  preview: Preview,
  parts: Arc<[Part]>,
  all: Signal<Option<All>>,
  chosen: Signal<Option<usize>>,
  waiting: FutureHandle<(), ()>,
  on_press: Arc<dyn Fn(Picked<usize>) + Send + Sync>,
  proposing: Arc<Proposing>,
  places: Places,
  has_focus: Arc<AtomicBool>,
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

  fn around(&self, pane: impl Into<Element>) -> Column {
    let [comes, goes] = [(); 2].map(|()| self.has_focus.clone());
    Column::new()
      .size(ALL, ALL)
      .on_focus(move || comes.store(true, Ordering::Relaxed))
      .on_blur(move || goes.store(false, Ordering::Relaxed))
      .child(pane)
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
    let (preview, parts): (_, Arc<[Part]>) = match asked.map(|asked| &asked.question) {
      Some(Question::Approval(asks)) => (Preview::Edit, Part::all_of(asks).into()),
      Some(Question::ToRun(request)) => {
        let preview = if request.since.is_none() {
          Preview::Code
        } else {
          Preview::CodeChanges
        };
        let parts = request
          .code
          .iter()
          .map(|change| Part {
            change: Arc::new(change.clone()),
            is_special: false,
            shown: if preview == Preview::Code {
              Shown::source()
            } else {
              Shown::default()
            },
          })
          .collect();
        (preview, parts)
      }
      _ => (Preview::Edit, Arc::default()),
    };
    let (all, chosen, proposing) = (ctx.signal(None), ctx.signal(None), Arc::new(desk.side.proposes()));
    // No memo: it stops reading at the first file that is not compared yet, and a memo follows only what its first run has read.
    ctx.on_effect({
      let watched = Watched {
        of: chat.clone(),
        question,
        preview,
        parts: parts.clone(),
        all: all.clone(),
        in_front: desk.known.shown().clone(),
        side: desk.side.clone(),
      };
      let proposing = proposing.clone();
      move || proposing.shows(watched.proposal())
    });
    Self {
      top: Top::new(&desk, &open.pane),
      of: chat,
      question,
      preview,
      parts,
      all,
      waiting: {
        let clock = desk.clock.clone();
        ctx.future((), move |()| {
          let moment = clock.after(MOMENT);
          async move {
            moment.await;
            Ok(())
          }
        })
      },
      on_press: {
        let chosen = chosen.clone();
        Arc::new(move |picked| {
          if let Picked::Chosen(place) = picked {
            set(&chosen, Some(place));
          }
        })
      },
      chosen,
      proposing,
      places: desk.places.clone(),
      has_focus: Arc::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let props = ctx.props::<OnePaneProps>().clone();
    let words = Words::of(ctx);
    let (all, chosen) = (self.all.get(), self.chosen.get());
    let note = words.t_count("panes.files", self.parts.len()).to_string();
    let lines = all.as_ref().map(|all| all.lines);
    let (title, waiting, files) = match self.preview {
      Preview::Edit => ("panes.changes", "panes.comparing", "panes.proposed_files"),
      Preview::Code => ("approval.code", "panes.opening_code", "approval.code"),
      Preview::CodeChanges => ("panes.changes", "panes.comparing", "approval.code"),
    };
    let heading = self.top.heading(&props, &words.t(title), Some(note), lines);
    let Some(All { rows, .. }) = all else {
      let is_long = self.waiting.state().with(|state| state.is_fulfilled());
      let says = is_long.then(|| nothing(&words.t(waiting)));
      let below = Column::new().size(ALL, ALL).child(self.comparing()).with_children(says);
      return self.around(pane(heading).below(below));
    };
    let chosen = chosen.or_else(|| rows.first().map(|row| row.place));
    let below = chosen.and_then(|place| self.parts.get(place));
    let pane = pane(heading).list(List {
      id: "proposed-file".into(),
      label: words.t(files),
      items: rows,
      chosen,
      is_whole: true,
      on_press: self.on_press.clone(),
    });
    self.around(match below {
      Some(below) => pane.below(below.diff()),
      None => pane,
    })
  }

  fn on_unmounted(&self) {
    self.proposing.ends();
    // Of a question that was withdrawn somebody may only be reading, and their Enter would send what is written.
    if self.has_focus.load(Ordering::Relaxed) && is_answered(&self.of, self.question) {
      self.places.to_message_box();
    }
  }
}
