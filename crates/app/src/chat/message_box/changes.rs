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
use simpleharness_ui::theme::Space;

use crate::desk::Desk;
use crate::known::OpenChat;
use crate::place::{OpenPane, Pane, Side};

#[derive(Clone, PartialEq)]
pub struct ChangesLineProps {
  pub chat: OpenChat,
}

pub struct ChangesLine {
  desk: Desk,
  is_said_beside: Memo<bool>,
}

impl Component for ChangesLine {
  type Props = ChangesLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let side = desk.side.clone();
    Self {
      desk,
      is_said_beside: ctx.memo(move || is_said_beside(&side)),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let files = ctx.props::<ChangesLineProps>().chat.files.get();
    if files.is_empty() || self.is_said_beside.get() {
      return Column::new();
    }
    let known = files.iter().filter_map(|file| file.lines);
    let lines = known.fold(Lines::default(), |all, own| Lines {
      added: all.added + own.added,
      removed: all.removed + own.removed,
    });
    let desk = self.desk.clone();
    let control = desk.keys.presses().control("changes-line");
    let line = changes_line(&Words::of(ctx), "changes-line", files.len(), lines, move || {
      if control.hears() {
        desk.side.open(Pane::Changes { file: None });
        // The line is gone then.
        desk.places.to_message_box();
      }
    });
    Column::new()
      .width(Dimension::Pct(100.0))
      .padding(Padding::new().bottom(Space::Sm))
      .child(line)
  }
}

fn is_said_beside(side: &Side) -> bool {
  let (is_wanted, has_room, panes) = (side.details().get(), side.room().get().details, side.panes().get());
  // A proposed change stands in the same pane.
  let is_open = |open: &OpenPane| matches!(open.pane, Pane::Changes { .. } | Pane::Proposed { .. });
  (is_wanted && has_room && panes.is_empty()) || panes.iter().any(is_open)
}
