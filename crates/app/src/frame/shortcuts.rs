use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::events::{HistoryEvent, NavigationCommand, NavigationSource};
use lurq::components::Column;
use simpleharness_ui::keys::{BACK, FORWARD, Listening};

use crate::desk::Desk;
use crate::place::{Dialog, Page, Pane, Place};

const STEPS: [&str; 4] = [BACK, FORWARD, "BrowserBack", "BrowserForward"];

pub struct Shortcuts {
  is_for_the_page: Arc<AtomicBool>,
  _listening: Vec<Listening>,
}

impl Shortcuts {
  pub fn of(desk: &Desk) -> Self {
    let on = |key: &str, needs_project: bool, acts: fn(&Desk)| {
      let desk = desk.clone();
      desk.keys.clone().listen(key, move || {
        let can = can_act(&desk) && (!needs_project || has_project(&desk));
        if can {
          acts(&desk);
        }
        can
      })
    };
    let is_for_the_page = Arc::new(AtomicBool::new(false));
    let mut listening = vec![
      on("Ctrl+N", true, Desk::new_chat),
      on("Ctrl+K", true, search),
      on("Ctrl+,", false, |desk| {
        // Whoever is there already stays on the page that they look at.
        if !matches!(desk.places.now().get_untracked(), Place::Settings(_)) {
          desk.places.go(Place::Settings(Page::General));
        }
      }),
    ];
    listening.push({
      let desk = desk.clone();
      desk.keys.clone().listen("F6", move || leads_into_the_browser(&desk))
    });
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
        if !desk.dialogs.is_open() && (is_for_the_page || event.source() != NavigationSource::Key) {
          let has_moved = step(&desk, event.command());
          if has_moved && event.source() == NavigationSource::Key {
            desk.places.to_entry();
          }
        }
      }
    };
    window.on_history_back(steps()).on_history_forward(steps())
  }
}

fn leads_into_the_browser(desk: &Desk) -> bool {
  let is_on_page = !matches!(desk.places.now().get_untracked(), Place::Settings(_));
  let opened = desk.side.opened().get_untracked();
  let has_page = is_on_page && opened.is_open && opened.tabs.contains(&Pane::Browser);
  if has_page {
    if !desk.side.is_open(&Pane::Browser) {
      desk.side.goes_to(Pane::Browser);
    }
    let chat = desk.known.shown().get_untracked();
    desk.pages.of(&chat).leads_the_keyboard_to_the_page();
  }
  has_page
}

pub fn search(desk: &Desk) {
  desk.dialogs.open(Dialog::Search);
}

pub fn step(desk: &Desk, command: NavigationCommand) -> bool {
  let leads = desk.places.leads().get_untracked();
  match command {
    _ if !can_act(desk) => return false,
    NavigationCommand::Back if leads.back => desk.places.back(),
    NavigationCommand::Forward if leads.forward => desk.places.forward(),
    _ => return false,
  }
  if !matches!(desk.places.now().get_untracked(), Place::Settings(_)) {
    desk.places.to_message_box();
  }
  true
}

pub fn can_act(desk: &Desk) -> bool {
  desk.known.has_begun().get_untracked() && !desk.known.is_away()
}

fn has_project(desk: &Desk) -> bool {
  !desk.known.settings().get_untracked().projects.is_empty()
}
