use std::fs;
use std::io::{Write, stdout};
use std::ops::{Deref, DerefMut};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use lurq::app::Tree;
use simpleharness::closing;
use simpleharness::desk::Desk;
use simpleharness::frame::Frame;
use simpleharness::start::TEXTS;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n;
use simpleharness_ui::screen::{self, Backstage, zone};

use super::computer::Computer;
use super::hands::Hands;
use crate::support::screen::SIZE;
use crate::support::stage::System;

/// Builds can run beside the tests, and other tests as well.
const PATIENCE: Duration = Duration::from_secs(300);
/// Whoever only waits leaves the computer to the runners.
const PAUSE: Duration = Duration::from_millis(15);
/// `scripts/dev.py test` stops a program that says nothing for two minutes.
const SAYS_SOMETHING: Duration = Duration::from_secs(45);

pub struct Window {
  pub desk: Desk,
  pub outside: Arc<System>,
  screen: screen::Screen,
  backstage: Arc<Backstage>,
  hands: Hands,
  shell: Shell,
  browsed: usize,
  moved: Instant,
  spoke: Instant,
}

/// What a window is asked reaches only the shell of lurq, so without one it can only be seen that something was.
struct Shell {
  tree: Tree,
  was_asked: Arc<AtomicBool>,
}

impl Shell {
  fn new() -> Self {
    let (tree, was_asked) = (Tree::new(), Arc::new(AtomicBool::new(false)));
    tree.set_canvas_waker({
      let was_asked = was_asked.clone();
      move || was_asked.store(true, Ordering::Relaxed)
    });
    Self { tree, was_asked }
  }
}

impl Window {
  pub fn open(computer: &Computer, hands: Hands) -> Self {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    // It goes on with the real one in `until`, and at once where a person would only wait.
    let clock = Clock::standing(now.as_millis().try_into().unwrap(), zone());
    let log = computer.data().join("runner.log");
    let says = move || {
      let log = fs::read_to_string(&log).unwrap_or_default();
      format!("\nThe runner has said:\n{log}")
    };
    let backstage = Arc::new(Backstage::with(clock.clone(), || 0, says));
    let mut screen = screen::Screen::new(&backstage, SIZE);
    i18n::add(screen.app(), &TEXTS);
    let outside = Arc::new(System::new(&backstage));
    let runtime = backstage.runtime();
    let shell = Shell::new();
    let desk = Desk::new(
      computer.runner(),
      clock,
      outside.clone(),
      shell.tree.window().handle(),
      runtime,
    );
    screen.show::<Frame>(desk.clone());
    let mut own = Self {
      desk,
      outside,
      screen,
      backstage,
      hands,
      shell,
      browsed: 0,
      moved: Instant::now(),
      spoke: Instant::now(),
    };
    let known = own.desk.known.clone();
    own.until("the runner has told what there is", |_| {
      known.has_begun().get_untracked() && known.remembered().is_read.get_untracked()
    });
    own
  }

  #[track_caller]
  pub fn closes(mut self, answers: impl FnOnce(&mut Self)) {
    match self.hands {
      Hands::Mouse => self.click("title-bar-close"),
      // As after Alt+F4, which Windows hears and not the page.
      Hands::Keys => closing::ask(&self.desk),
    }
    self.awaits_id("closing");
    self.shell.was_asked.store(false, Ordering::Relaxed);
    answers(&mut self);
    self.until("the window is closed", |own| {
      own.shell.was_asked.load(Ordering::Relaxed)
    });
    let leaves = self.desk.known.leave();
    self.backstage.block_on(leaves);
  }

  #[track_caller]
  pub fn until(&mut self, what: &str, mut holds: impl FnMut(&mut Self) -> bool) {
    self.repeats(what, |own| {
      let is_so = holds(own);
      if !is_so {
        thread::sleep(PAUSE);
      }
      is_so
    });
  }

  #[track_caller]
  fn repeats(&mut self, what: &str, mut holds: impl FnMut(&mut Self) -> bool) {
    screen::until_within(self, PATIENCE, what, |own| {
      own.time_goes_on(what);
      holds(own)
    });
  }

  /// With the keyboard it waits for what is dimmed, for Tab passes that over.
  #[track_caller]
  pub fn press(&mut self, id: &str) {
    self.awaits_id(id);
    match self.hands {
      Hands::Mouse => self.click(id),
      Hands::Keys => {
        self.goes_to(id);
        self.key("Enter");
      }
    }
  }

  #[track_caller]
  fn goes_to(&mut self, id: &str) {
    self.repeats(&format!("Tab comes to `{id}`"), |own| {
      if own.focus().as_deref() != Some(id) {
        own.key("Tab");
      }
      own.focus().as_deref() == Some(id)
    });
  }

  #[track_caller]
  pub fn picks(&mut self, menu: &str, line: &str) {
    self.press(menu);
    self.picks_in_it(line);
  }

  #[track_caller]
  pub fn picks_in_it(&mut self, line: &str) {
    self.awaits_id(line);
    if self.hands == Hands::Mouse {
      return self.click(line);
    }
    self.repeats(&format!("the arrows come to `{line}`"), |own| {
      if own.focus().as_deref() != Some(line) {
        own.key("Down");
      }
      own.focus().as_deref() == Some(line)
    });
    self.key("Enter");
  }

  #[track_caller]
  pub fn picks_model(&mut self, agent: &str, model: &str) {
    self.press("agent");
    match self.hands {
      Hands::Mouse => {
        self.picks_in_it(&format!("agent-{agent}"));
        let line = self.with_text("model-", model);
        self.click(&line);
      }
      // The focus stays in the field, and Enter takes the first line that is found.
      Hands::Keys => {
        self.until("the field takes what is typed", |own| {
          own.focus().as_deref() == Some("search-models")
        });
        self.write(model);
        self.with_text("found-", model);
        self.key("Enter");
      }
    }
    self.awaits_in("agent", agent);
  }

  /// Of a group that is one stop for Tab, in which `arrow` goes from one to the next.
  #[track_caller]
  pub fn chooses(&mut self, group: &str, arrow: &str, choice: &str) {
    self.awaits_id(choice);
    if self.hands == Hands::Mouse {
      return self.click(choice);
    }
    self.repeats(&format!("the keys come to `{choice}`"), |own| {
      let focus = own.focus().unwrap_or_default();
      if focus != choice {
        own.key(if focus.starts_with(group) { arrow } else { "Tab" });
      }
      own.focus().as_deref() == Some(choice)
    });
    self.key("Space");
  }

  #[track_caller]
  pub fn types(&mut self, id: &str, text: &str) {
    self.awaits_id(id);
    match self.hands {
      Hands::Mouse => self.click(id),
      Hands::Keys => self.goes_to(id),
    }
    self.key("Ctrl+A");
    self.write(text);
  }

  #[track_caller]
  pub fn says(&mut self, message: &str) {
    self.types("message-text", message);
    self.until("the message can be sent", |own| {
      own.desk.known.is_there() && own.is_there("message-send") && !own.is_there("message-stop")
    });
    self.key("Enter");
    self.until("the message is taken", |own| own.value("message-text").is_empty());
  }

  #[track_caller]
  pub fn awaits_the_end(&mut self) {
    self.until("nobody works any more", |own| {
      own.is_there("message-send") && !own.is_there("message-stop")
    });
  }

  #[track_caller]
  pub fn allows(&mut self) {
    self.is_asked();
    match self.hands {
      Hands::Mouse => self.click("approval-allow"),
      Hands::Keys => self.key("Ctrl+Enter"),
    }
  }

  #[track_caller]
  pub fn denies(&mut self) {
    self.is_asked();
    self.press("approval-deny");
  }

  #[track_caller]
  fn is_asked(&mut self) {
    self.awaits_id("approval");
    // Nothing is taken that is pressed before anybody could have read what is asked.
    self.backstage.wait(Duration::from_secs(1));
    self.turn();
  }

  #[track_caller]
  pub fn awaits(&mut self, text: &str) {
    self.until(&format!("“{text}” is on the screen"), |own| own.shows(text));
  }

  #[track_caller]
  pub fn awaits_in(&mut self, id: &str, text: &str) {
    self.until(&format!("`{id}` says “{text}”"), |own| {
      own.is_there(id) && own.text(id).contains(text)
    });
  }

  #[track_caller]
  pub fn awaits_that_it_is_gone(&mut self, id: &str) {
    self.until(&format!("`{id}` is gone"), |own| !own.is_there(id));
  }

  #[track_caller]
  pub fn awaits_id(&mut self, id: &str) {
    self.until(&format!("`{id}` is there"), |own| own.is_there(id));
  }

  /// Of several it is the last one.
  #[track_caller]
  pub fn with_text(&mut self, begin: &str, text: &str) -> String {
    let mut found = None;
    self.until(&format!("something of `{begin}` says “{text}”"), |own| {
      let mut ids = own.ids(begin);
      ids.retain(|id| !id.ends_with("-label") && own.text(id).contains(text));
      found = ids.pop();
      found.is_some()
    });
    found.expect("it has just been found")
  }

  #[track_caller]
  pub fn opens_the_page_that_is_shown(&mut self, also: &str) {
    let mut shown = Vec::new();
    let browsed = self.browsed;
    self.until("a page is shown", |own| {
      shown = own.backstage.shown();
      shown.len() > browsed
    });
    self.browsed = shown.len();
    let page = shown.pop().expect("it was just shown");
    super::browser::opens(&format!("{page}{also}"));
  }

  fn time_goes_on(&mut self, what: &str) {
    let now = Instant::now();
    self.backstage.wait(now - self.moved);
    self.moved = now;
    if now - self.spoke > SAYS_SOMETHING {
      self.spoke = now;
      // Not with `println`, which is kept back until the test is over.
      let _ = writeln!(stdout().lock(), "A test of the whole still waits: {what}");
    }
  }
}

impl Deref for Window {
  type Target = screen::Screen;

  fn deref(&self) -> &screen::Screen {
    &self.screen
  }
}

impl DerefMut for Window {
  fn deref_mut(&mut self) -> &mut screen::Screen {
    &mut self.screen
  }
}
