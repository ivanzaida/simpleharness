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
use simpleharness_ui::kept::Kept;
use simpleharness_ui::pane::{File, Item, List, NotApplied, Picked, Room, Says, Sum, nothing, pane};
use simpleharness_ui::signals::set;

use super::all_lines;
use crate::chat::approval::is_answered;
use crate::chat::asking::asked_by;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::{Pane, Places, Proposal, Proposing, Side};
use crate::side::panes::OnePaneProps;
use crate::story::{Asked, Edit};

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
  is_not_applied: bool,
}

impl Placed {
  fn became(&self, became: &Became) -> Self {
    let mut row = self.clone();
    match became {
      Became::Unknown => {}
      Became::AppliedBy(agent) => row.file.applied_by = Some(agent.clone()),
      Became::NotApplied => row.is_not_applied = true,
    }
    row
  }
}

enum Became {
  Unknown,
  AppliedBy(Arc<str>),
  NotApplied,
}

impl Item for Placed {
  type Key = usize;

  fn key(&self) -> usize {
    self.place
  }

  fn says(&self, room: Room, words: &Words) -> Says {
    match self.preview {
      Preview::Edit if self.is_not_applied => NotApplied(self.file.clone()).says(room, words),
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
      is_not_applied: false,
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

#[derive(Clone)]
struct Looks {
  of: Option<Arc<Asked>>,
  preview: Preview,
  parts: Arc<[Part]>,
  all: Signal<Option<All>>,
  chosen: Signal<Option<usize>>,
}

impl Looks {
  /// The same number is not enough: what is allowed here has to be what was compared.
  fn of(kept: &Kept, asked: Option<Arc<Asked>>) -> Self {
    let Some(asked) = asked else {
      return Self::at(None);
    };
    let before = kept.find::<Self>("looks");
    let is_it = |looks: &Self| looks.of.as_ref().is_some_and(|of| of.question == asked.question);
    before.filter(is_it).unwrap_or_else(|| {
      let looks = Self::at(Some(asked));
      kept.put("looks", looks.clone());
      looks
    })
  }

  fn at(asked: Option<Arc<Asked>>) -> Self {
    let (preview, parts): (_, Arc<[Part]>) = match asked.as_ref().map(|asked| &asked.question) {
      Some(Question::Approval(asks)) => (Preview::Edit, Part::all_of(asks).into()),
      Some(Question::ToRun(request)) => {
        let preview = match request.since {
          None => Preview::Code,
          Some(_) => Preview::CodeChanges,
        };
        let part = |change: &FileChange| Part {
          change: Arc::new(change.clone()),
          is_special: false,
          shown: match preview {
            Preview::Code => Shown::source(),
            Preview::Edit | Preview::CodeChanges => Shown::default(),
          },
        };
        (preview, request.code.iter().map(part).collect())
      }
      _ => (Preview::Edit, Arc::default()),
    };
    Self {
      of: asked,
      preview,
      parts,
      all: Signal::new(None),
      chosen: Signal::new(None),
    }
  }
}

pub struct Proposed {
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
  side: Side,
  has_focus: Arc<AtomicBool>,
}

/// Also of one that was answered while another chat was shown.
fn asked_in(chat: &OpenChat, question: u64) -> Option<Arc<Asked>> {
  let waits = chat.asked.get_untracked();
  let waits = waits.iter().find(|asked| asked.number == question);
  waits.cloned().or_else(|| {
    let decided = chat.decided.get_untracked()?;
    (decided.asked.number == question).then(|| decided.asked.clone())
  })
}

pub fn title_of(chat: &OpenChat, question: u64) -> &'static str {
  let asked = asked_in(chat, question);
  match asked.as_ref().map(|asked| &asked.question) {
    Some(Question::ToRun(request)) if request.since.is_none() => "approval.code",
    _ => "panes.changes",
  }
}

impl Proposed {
  fn became(&self, words: &Words) -> Became {
    let decided = self.of.decided.get();
    let Some(decided) = decided.filter(|decided| decided.asked.number == self.question) else {
      return Became::Unknown;
    };
    let who = &decided.asked.who;
    match decided.edit {
      Edit::Allowed => Became::Unknown,
      Edit::Applied => {
        Became::AppliedBy(asked_by(words, &self.of, who).map_or_else(|| who.agent.as_str().into(), Into::into))
      }
      Edit::NotApplied => Became::NotApplied,
    }
  }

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
    let (desk, props) = (Desk::of(ctx), ctx.props::<OnePaneProps>().clone());
    let kept = props.provide_kept(ctx, &desk);
    let OnePaneProps { chat, pane } = props;
    let question = match pane {
      Pane::Proposed { question } => question,
      _ => unreachable!("the other panes have a component of their own"),
    };
    let Looks {
      preview,
      parts,
      all,
      chosen,
      ..
    } = Looks::of(&kept, asked_in(&chat, question));
    let proposing = Arc::new(desk.side.proposes());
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
    let has_focus = Arc::<AtomicBool>::default();
    ctx.on_effect({
      let (chat, places, has_focus) = (chat.clone(), desk.places.clone(), has_focus.clone());
      let waited = AtomicBool::new(true);
      move || {
        let waits = chat
          .asked
          .with(|asked| asked.iter().any(|asked| asked.number == question));
        // The pane stays, and nothing in it hears what they type next.
        if !waits && waited.swap(false, Ordering::Relaxed) && is_answered(&chat, question) {
          let had_focus = has_focus.swap(false, Ordering::Relaxed);
          if had_focus {
            places.to_message_box();
          }
        }
      }
    });
    Self {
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
      side: desk.side.clone(),
      has_focus,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let (all, chosen) = (self.all.get(), self.chosen.get());
    let note = words.t_count("panes.files", self.parts.len());
    let lines = all.as_ref().map(|all| all.lines);
    let (waiting, files) = match self.preview {
      Preview::Edit => ("panes.comparing", "panes.proposed_files"),
      Preview::Code => ("panes.opening_code", "approval.code"),
      Preview::CodeChanges => ("panes.comparing", "approval.code"),
    };
    let sum = Sum {
      note: Some(note),
      lines,
    };
    let Some(All { rows, .. }) = all else {
      let is_long = self.waiting.state().with(|state| state.is_fulfilled());
      let says = is_long.then(|| nothing(&words.t(waiting)));
      let below = Column::new().size(ALL, ALL).child(self.comparing()).with_children(says);
      return self.around(pane(sum).below(below));
    };
    let became = self.became(&words);
    let rows: Arc<[Placed]> = rows.iter().map(|row| row.became(&became)).collect();
    let chosen = chosen.or_else(|| rows.first().map(|row| row.place));
    let below = chosen.and_then(|place| self.parts.get(place));
    let pane = pane(sum).list(List {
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
    // The next change takes the focus over with the place.
    let another = |shown: &Pane| matches!(shown, Pane::Proposed { .. });
    let goes_on = self
      .side
      .opened()
      .with_untracked(|opened| opened.shown().is_some_and(another));
    if self.has_focus.load(Ordering::Relaxed) && !goes_on && is_answered(&self.of, self.question) {
      self.places.to_message_box();
    }
  }
}
