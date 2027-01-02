use std::sync::atomic::{AtomicBool, Ordering};

use lurq::components::Column;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_ui::motion::{OPENS, grows, unfolds};
use simpleharness_ui::theme::Space;

use crate::chat::transcript::{TranscriptProps, reading_of};
use crate::known::{OpenChat, Opening};

/// What the chat had when it was opened is there with its page, however late the runner tells of it.
#[derive(Default)]
pub struct WasOpen(AtomicBool);

impl WasOpen {
  pub fn moves(&self, chat: &OpenChat) -> bool {
    let is_open = chat.opening.with(|opening| *opening == Opening::There);
    self.0.swap(is_open, Ordering::Relaxed) && moves_for_the_reader(chat)
  }
}

pub fn moves_for_the_reader(chat: &OpenChat) -> bool {
  let reading = reading_of(&TranscriptProps {
    chat: chat.clone(),
    helper: None,
  });
  !reading.is_away().get_untracked()
}

/// It has to be drawn with nothing `inside` as well. The distance to what stands below goes with it.
pub fn comes(id: &str, inside: Option<Element>, moves: bool) -> Element {
  let inside = inside.map(|inside| {
    let inside = Column::new()
      .width(Dimension::Pct(100.0))
      .padding_bottom(Space::Sm)
      .child(inside);
    grows("inside", inside).within(OPENS).moves(moves).into()
  });
  unfolds(id, inside).moves(moves).into()
}
