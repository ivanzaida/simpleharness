use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::core::Effect;
use simpleharness_ui::menu::Handle;

use crate::desk::Desk;
use crate::known::OpenChat;

pub struct AfterChoice {
  menu: Handle,
  has_chosen: Arc<AtomicBool>,
  to_message_box: Arc<dyn Fn() + Send + Sync>,
  _closes: Effect,
}

impl AfterChoice {
  pub fn new(desk: &Desk, chat: &OpenChat, menu: &Handle) -> Self {
    let has_chosen = Arc::new(AtomicBool::new(false));
    let to_message_box: Arc<dyn Fn() + Send + Sync> = {
      let (places, asked) = (desk.places.clone(), chat.asked.clone());
      Arc::new(move || {
        if asked.with_untracked(|asked| asked.is_empty()) {
          places.to_message_box();
        }
      })
    };
    let closes = {
      let (menu, has_chosen, to_message_box) = (menu.clone(), has_chosen.clone(), to_message_box.clone());
      Effect::new(move || {
        if !menu.is_open() && has_chosen.swap(false, Ordering::Relaxed) && !menu.was_closed_with_esc() {
          to_message_box();
        }
      })
    };
    Self {
      menu: menu.clone(),
      has_chosen,
      to_message_box,
      _closes: closes,
    }
  }

  /// A switch and some of the efforts that one types leave the menu open, and then the focus stays in it until it is closed.
  pub fn chosen(&self) -> impl Fn() + Send + Sync + 'static {
    let (menu, has_chosen) = (self.menu.clone(), self.has_chosen.clone());
    let to_message_box = self.to_message_box.clone();
    move || match menu.is_open() {
      true => has_chosen.store(true, Ordering::Relaxed),
      false => to_message_box(),
    }
  }
}
