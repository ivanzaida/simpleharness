use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::events::{HistoryEvent, NavigationCommand, NavigationSource};
use lurq::components::Column;
use simpleharness_ui::keys::Listening;

use crate::desk::Desk;
use crate::place::{Dialog, Page, Place};

const STEPS: [&str; 4] = ["Alt+Left", "Alt+Right", "BrowserBack", "BrowserForward"];

pub struct Shortcuts {
  is_for_the_page: Arc<AtomicBool>,
  _listening: Vec<Listening>,
}

impl Shortcuts {
  pub fn of(desk: &Desk) -> Self {
    let on = |key: &str, acts: fn(&Desk) -> bool| {
      let desk = desk.clone();
      desk.keys.clone().listen(key, move || can_act(&desk) && acts(&desk))
    };
    let is_for_the_page = Arc::new(AtomicBool::new(false));
    let mut listening = vec![
      on("Ctrl+N", |desk| {
        let has_project = has_project(desk);
        if has_project {
          desk.new_chat();
        }
        has_project
      }),
      on("Ctrl+K", |desk| {
        let has_project = has_project(desk);
        if has_project {
          desk.dialogs.open(Dialog::Search);
        }
        has_project
      }),
      on("Ctrl+,", |desk| {
        // Whoever is there already stays on the page that they look at.
        if !matches!(desk.places.now().get_untracked(), Place::Settings(_)) {
          desk.places.go(Place::Settings(Page::General));
        }
        true
      }),
    ];
    // lurq goes back with these by itself, also from behind a menu. Here one hears whether they were for the page.
    listening.extend(STEPS.map(|key| {
      let is_for_the_page = is_for_the_page.clone();
      desk.keys.listen(key, move || {
        is_for_the_page.store(true, Ordering::Relaxed);
        false
      })
    }));
    Self {
      is_for_the_page,
      _listening: listening,
    }
  }

  pub fn on(&self, desk: &Desk, window: Column) -> Column {
    let steps = || {
      let (desk, is_for_the_page) = (desk.clone(), self.is_for_the_page.clone());
      move |event: HistoryEvent| {
        let is_for_the_page = is_for_the_page.swap(false, Ordering::Relaxed);
        let has_dialog = desk.dialogs.all().with_untracked(|open| !open.is_empty());
        if !has_dialog && (is_for_the_page || event.source() != NavigationSource::Key) {
          step(&desk, event.command());
        }
      }
    };
    window.on_history_back(steps()).on_history_forward(steps())
  }
}

pub fn step(desk: &Desk, command: NavigationCommand) {
  let leads = desk.places.leads().get_untracked();
  match command {
    _ if !can_act(desk) => return,
    NavigationCommand::Back if leads.back => desk.places.back(),
    NavigationCommand::Forward if leads.forward => desk.places.forward(),
    _ => return,
  }
  if !matches!(desk.places.now().get_untracked(), Place::Settings(_)) {
    desk.places.to_message_box();
  }
}

fn can_act(desk: &Desk) -> bool {
  desk.known.has_begun().get_untracked() && !desk.known.is_away()
}

fn has_project(desk: &Desk) -> bool {
  !desk.known.settings().get_untracked().projects.is_empty()
}
