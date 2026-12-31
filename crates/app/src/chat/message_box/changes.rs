use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Memo;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::node::padding::Padding;
use simpleharness_link::changes::Lines;
use simpleharness_ui::chat::changes_line;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{GOES, OPENS, TAKES_A_PLACE, unfolds};
use simpleharness_ui::theme::Space;

use crate::chat::comes::WasOpen;
use crate::desk::Desk;
use crate::frame::room::focus::lock;
use crate::frame::room::{Layout, Stands};
use crate::known::OpenChat;
use crate::place::{OpenPane, Pane, Side};

#[derive(Clone, PartialEq)]
pub struct ChangesLineProps {
  pub chat: OpenChat,
}

pub struct ChangesLine {
  desk: Desk,
  layout: Layout,
  beside: Memo<Beside>,
  was_said_beside: AtomicBool,
  was_open: WasOpen,
}

impl Component for ChangesLine {
  type Props = ChangesLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, layout) = (Desk::of(ctx), Layout::of(ctx));
    let beside = {
      let (side, layout, before) = (desk.side.clone(), layout.clone(), Mutex::new(None));
      ctx.memo(move || {
        let now = Stand::of(&side, &layout);
        let mut before = lock(&before);
        let (stood, told) = match *before {
          // The panes are told before the room that they take, and what fits then is still of the time before.
          Some((_, told)) if !now.is_reckoned => return told,
          Some(before) => before,
          None => (now, Beside::first(now)),
        };
        let told = match told.says_it == now.says_it {
          true => told,
          false => Beside {
            says_it: now.says_it,
            lasts: now.comes_after(stood),
          },
        };
        *before = Some((now, told));
        told
      })
    };
    Self {
      was_said_beside: AtomicBool::new(beside.get().says_it),
      desk,
      layout,
      beside,
      was_open: WasOpen::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<ChangesLineProps>().chat.clone();
    let (files, beside) = (chat.files.get(), self.beside.get());
    let moves = self.was_open.moves(&chat) && self.layout.sliding().is_calm();
    let goes_along = self.was_said_beside.swap(beside.says_it, Ordering::Relaxed) != beside.says_it;
    let is_there = !files.is_empty() && !beside.says_it;
    let line = is_there.then(|| {
      let known = files.iter().filter_map(|file| file.lines);
      let lines = known.fold(Lines::default(), |all, own| Lines {
        added: all.added + own.added,
        removed: all.removed + own.removed,
      });
      Column::new()
        .width(Dimension::Pct(100.0))
        .padding(Padding::new().bottom(Space::Sm))
        .child(self.line(&Words::of(ctx), files.len(), lines))
        .into()
    });
    unfolds("line", line)
      .within(beside.lasts.filter(|_| goes_along))
      .moves(moves)
  }
}

impl ChangesLine {
  fn line(&self, words: &Words, files: usize, lines: Lines) -> Element {
    let desk = self.desk.clone();
    let control = desk.keys.presses().control("changes-line");
    changes_line(words, "changes-line", files, lines, move || {
      if control.hears() {
        desk.side.open(Pane::Changes { file: None });
        // The line is gone then.
        desk.places.to_message_box();
      }
    })
  }
}

#[derive(Clone, Copy, PartialEq)]
struct Beside {
  says_it: bool,
  lasts: Option<Duration>,
}

impl Beside {
  fn first(now: Stand) -> Self {
    Self {
      says_it: now.says_it,
      lasts: None,
    }
  }
}

#[derive(Clone, Copy)]
struct Stand {
  says_it: bool,
  has_details: bool,
  panes: Option<Stands>,
  is_reckoned: bool,
}

impl Stand {
  fn of(side: &Side, layout: &Layout) -> Self {
    let (is_wanted, fit, panes): (_, _, Arc<[OpenPane]>) =
      (side.details().get(), layout.fit().get(), side.panes().get());
    // A proposed change stands in the same pane.
    let is_open = |open: &OpenPane| matches!(open.pane, Pane::Changes { .. } | Pane::Proposed { .. });
    let has_details = is_wanted && fit.details;
    Self {
      says_it: panes.is_empty() && has_details || panes.iter().any(is_open),
      has_details,
      panes: fit.panes,
      is_reckoned: fit.panes.is_some() != panes.is_empty(),
    }
  }

  /// As long as what moves beside the chat, and nothing where nothing does.
  fn comes_after(self, before: Self) -> Option<Duration> {
    let lies_over = |panes| matches!(panes, Some(Stands::Over { .. }));
    match (before.panes, self.panes) {
      (None, now) if lies_over(now) => Some(OPENS),
      (before, None) if lies_over(before) => Some(GOES),
      (None, None) if before.has_details == self.has_details => None,
      (Some(_), Some(_)) => None,
      _ => Some(TAKES_A_PLACE),
    }
  }
}
