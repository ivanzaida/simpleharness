use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::events::{HistoryEvent, NavigationCommand, NavigationSource};
use lurq::components::Column;
use simpleharness_ui::keys::{BACK, FORWARD, Listening};

use crate::computers::Computers;
use crate::desk::Desk;
use crate::place::{Dialog, Page, Pane, Place};
use crate::way::Computer;

const STEPS: [&str; 4] = [BACK, FORWARD, "BrowserBack", "BrowserForward"];

pub struct Shortcuts {
  is_for_the_page: Arc<AtomicBool>,
  _listening: Vec<Listening>,
}

impl Shortcuts {
  pub fn of(computers: &Computers) -> Self {
    let keys = &computers.here().keys;
    let on = |key: &str, acts: fn(&Desk)| {
      let computers = computers.clone();
      keys.listen(key, move || {
        let desk = computers.front().get_untracked();
        let desk = if can_act(&desk) { desk } else { computers.here().clone() };
        let has_project = computers.projects().with_untracked(|projects| !projects.is_empty());
        let can = can_act(&desk) && has_project;
        if can {
          acts(&desk);
        }
        can
      })
    };
    let is_for_the_page = Arc::new(AtomicBool::new(false));
    let mut listening = vec![on("Ctrl+N", Desk::new_chat), on("Ctrl+K", search)];
    listening.push({
      let (here, now) = (computers.here().clone(), computers.way().now().clone());
      keys.listen("Ctrl+,", move || {
        let can = can_act(&here);
        // Whoever is there already stays on the page that they look at.
        if can && !matches!(now.get_untracked(), Place::Settings(_)) {
          here.places.go(Place::Settings(Page::General));
        }
        can
      })
    });
    listening.push({
      let front = computers.front().clone();
      keys.listen("F6", move || leads_into_the_pane(&front.get_untracked()))
    });
    // lurq goes back with these by itself, also from behind a menu. Here one hears whether they were for the page.
    listening.extend(STEPS.map(|key| {
      let is_for_the_page = is_for_the_page.clone();
      keys.listen(key, move || {
        is_for_the_page.store(true, Ordering::Relaxed);
        false
      })
    }));
    Self {
      is_for_the_page,
      _listening: listening,
    }
  }

  pub fn on(&self, computers: &Computers, window: Column) -> Column {
    let steps = || {
      let (computers, is_for_the_page) = (computers.clone(), self.is_for_the_page.clone());
      move |event: HistoryEvent| {
        let front = computers.front();
        let is_for_the_page = is_for_the_page.swap(false, Ordering::Relaxed);
        if !computers.here().dialogs.is_open() && (is_for_the_page || event.source() != NavigationSource::Key) {
          let has_moved = step(&computers, event.command());
          if has_moved && event.source() == NavigationSource::Key {
            front.get_untracked().places.to_entry();
          }
        }
      }
    };
    window.on_history_back(steps()).on_history_forward(steps())
  }
}

/// From the message box. A terminal behind another tab is no way to go, as long as there is a page.
fn leads_into_the_pane(desk: &Desk) -> bool {
  let is_on_page = !matches!(desk.places.now().get_untracked(), Place::Settings(_));
  let opened = desk.side.opened().get_untracked();
  let has = |pane: &Pane| is_on_page && opened.is_open && opened.tabs.contains(pane);
  if has(&Pane::Terminal) && (desk.side.is_open(&Pane::Terminal) || !has(&Pane::Browser)) {
    if !desk.side.is_open(&Pane::Terminal) {
      desk.side.goes_to(Pane::Terminal);
    }
    let chat = desk.known.shown().get_untracked();
    desk.terminals.leads_the_keyboard_into(&chat);
    return true;
  }
  let has_page = has(&Pane::Browser);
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

pub fn step(computers: &Computers, command: NavigationCommand) -> bool {
  let (way, before) = (computers.way(), computers.front().get_untracked());
  let leads = way.leads().get_untracked();
  match command {
    _ if !can_be_left(&before) => return false,
    NavigationCommand::Back if leads.back => way.back(),
    NavigationCommand::Forward if leads.forward => way.forward(),
    _ => return false,
  }
  let desk = computers.front().get_untracked();
  if !matches!(desk.places.now().get_untracked(), Place::Settings(_)) {
    desk.places.to_message_box();
  }
  true
}

/// What another computer shows is no dead end while it is away.
pub fn can_be_left(desk: &Desk) -> bool {
  desk.computer != Computer::THIS || can_act(desk)
}

pub fn can_act(desk: &Desk) -> bool {
  desk.known.has_begun().get_untracked() && !desk.known.is_away()
}
