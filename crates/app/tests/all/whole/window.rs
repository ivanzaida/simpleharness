use std::fs;
use std::io::{Write, stdout};
use std::ops::{Deref, DerefMut};
use std::path::Path;
use std::sync::Arc;
use std::thread;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use futures_util::future::BoxFuture;
use simpleharness::closing;
use simpleharness::computers::{Computers, Reaches};
use simpleharness::desk::Desk;
use simpleharness::devices::{Another, Devices};
use simpleharness::frame::Frame;
use simpleharness::start::TEXTS;
use simpleharness::web::Web;
use simpleharness::web::profiles::THIS_COMPUTER;
use simpleharness::web::system::Browser;
use simpleharness_link::runner::{Runner, RunnerError, Way};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::i18n;
use simpleharness_ui::presses::DOUBLE;
use simpleharness_ui::screen::{self, Backstage, zone};
use tokio::runtime::Handle;

use super::computer::Computer;
use super::hands::Hands;
use crate::support::keeper::{Keeper, MINI, connected};
use crate::support::screen::SIZE;
use crate::support::stage::System;
use crate::support::web::Played;
use crate::support::{window, words};

/// Builds can run beside the tests, and other tests as well.
const PATIENCE: Duration = Duration::from_secs(300);
/// Whoever only waits leaves the computer to the runners.
const PAUSE: Duration = Duration::from_millis(15);
/// `scripts/dev.py test` stops a program that says nothing for two minutes.
const SAYS_SOMETHING: Duration = Duration::from_secs(45);

pub struct Window {
  /// Of this computer.
  pub desk: Desk,
  computers: Computers,
  pub outside: Arc<System>,
  screen: screen::Screen,
  pub(super) backstage: Arc<Backstage>,
  hands: Hands,
  counted: window::Window,
  #[cfg(windows)]
  web: Arc<dyn Web>,
  browsed: usize,
  moved: Instant,
  spoke: Instant,
}

impl Window {
  pub fn open(computer: &Computer, hands: Hands) -> Self {
    Self::with_pages(computer, hands).0
  }

  /// With the chats of `mini` as well, as if the relay had brought the two together.
  pub fn beside(computer: &Computer, mini: &Computer, hands: Hands) -> Self {
    let clock = Self::clock();
    let mut own = Self::with(computer, Some(mini), hands, clock.clone(), |runtime| {
      Arc::new(Played::new(clock, runtime))
    });
    let computers = own.computers.clone();
    own.until("the other computer is there", |_| {
      let others = computers.others().get_untracked();
      others.iter().any(|desk| desk.known.has_begun().get_untracked())
    });
    own
  }

  pub fn with_pages(computer: &Computer, hands: Hands) -> (Self, Arc<Played>) {
    let (clock, mut played) = (Self::clock(), None);
    let own = Self::with(computer, None, hands, clock.clone(), |runtime| {
      let web = Arc::new(Played::new(clock, runtime));
      played = Some(web.clone());
      web
    });
    (own, played.expect("it was just made"))
  }

  pub fn browsing(computer: &Computer, folder: &Path) -> Self {
    let clock = Self::clock();
    let mut own = Self::with(computer, None, Hands::Mouse, clock.clone(), |runtime| {
      let folder = folder.to_owned();
      Arc::new(Browser::new(
        move || Some(folder.clone()),
        THIS_COMPUTER,
        clock,
        words().clone(),
        runtime,
      ))
    });
    // A real browser draws nowhere else.
    own.screen.has_a_window();
    own
  }

  /// Nobody draws its pages any more when the browser ends.
  pub fn ends_with_its_browser(self) {
    self.desk.pages.end();
    let Self {
      desk,
      screen,
      backstage,
      ..
    } = self;
    backstage.block_on(desk.known.leave());
    drop(screen);
    desk.pages.end_the_browser();
  }

  fn clock() -> Clock {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).unwrap();
    // It goes on with the real one in `until`, and at once where a person would only wait.
    Clock::standing(now.as_millis().try_into().unwrap(), zone())
  }

  fn with(
    computer: &Computer,
    mini: Option<&Computer>,
    hands: Hands,
    clock: Clock,
    web: impl FnOnce(Handle) -> Arc<dyn Web>,
  ) -> Self {
    let log = computer.data().join("runner.log");
    let says = move || {
      let log = fs::read_to_string(&log).unwrap_or_default();
      format!("\nThe runner has said:\n{log}")
    };
    let backstage = Arc::new(Backstage::with(clock.clone(), says));
    let mut screen = screen::Screen::new(&backstage, SIZE);
    i18n::add(screen.app(), &TEXTS);
    let outside = Arc::new(System::new(&backstage));
    let runtime = backstage.runtime();
    let counted = window::Window::new();
    let web = web(runtime.clone());
    let keeper = mini.map(|_| {
      let keeper = Keeper::new();
      keeper.change(|stands| {
        *stands = connected();
        stands.devices.retain(|device| device.id == MINI);
      });
      Devices::new(Arc::new(keeper), clock.clone())
    });
    let desk = Desk::new(
      computer.runner(),
      keeper,
      clock,
      outside.clone(),
      web.clone(),
      counted.handle(),
      runtime,
    );
    let computers = match mini {
      Some(mini) => {
        let mini = ThroughTheRelay(mini.runner(), web.clone());
        Computers::with_others(desk.clone(), true, mini)
      }
      None => desk.clone().into(),
    };
    screen.show::<Frame>(computers.clone());
    let mut own = Self {
      desk,
      computers,
      outside,
      screen,
      backstage,
      hands,
      counted,
      #[cfg(windows)]
      web,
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
    self.counted.asked();
    answers(&mut self);
    self.until("the window is closed", |own| own.counted.asked() > 0);
    self.leaves();
  }

  #[track_caller]
  #[cfg(windows)]
  pub fn closes_for_the_move(self) {
    self.closes_before_its_browser().ends();
  }

  /// As a program whose window is gone, while the browser that it has started still runs.
  #[track_caller]
  #[cfg(windows)]
  pub fn closes_before_its_browser(mut self) -> StillRuns {
    self.until("the window is closed", |own| own.counted.asked() > 0);
    let web = self.web.clone();
    self.leaves();
    StillRuns(web)
  }

  #[track_caller]
  pub fn closes_without_a_question(self) {
    closing::ask(&self.desk);
    assert!(self.desk.dialogs.all().with_untracked(|open| open.is_empty()));
    assert!(self.counted.asked() > 0);
    self.leaves();
  }

  fn leaves(self) {
    let leaves = self.computers.leave();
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
  pub fn repeats(&mut self, what: &str, mut holds: impl FnMut(&mut Self) -> bool) {
    screen::until_within(self, PATIENCE, what, |own| {
      own.time_goes_on(what);
      holds(own)
    });
  }

  /// It waits for what is dimmed, as a person does: a press on that is never heard, and Tab passes it over.
  #[track_caller]
  pub fn press(&mut self, id: &str) {
    self.awaits_id(id);
    match self.hands {
      Hands::Mouse => {
        self.until(&format!("`{id}` can be pressed"), |own| own.takes_a_press(id));
        self.click(id);
      }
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
  pub fn closes_the_file(&mut self) {
    let crosses = self.ids("close-file-");
    // What is drawn in it is named after it.
    let cross = crosses.into_iter().min_by_key(String::len).expect("a file has a tab");
    self.press(&cross);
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
  pub fn takes_a_name(&mut self, line: &str) {
    match self.hands {
      Hands::Mouse => self.click(line),
      Hands::Keys => self.key("Enter"),
    }
    self.awaits_that_it_is_gone(line);
  }

  #[track_caller]
  pub fn picks_model(&mut self, agent: &str, model: &str) {
    self.press("agent");
    match self.hands {
      Hands::Mouse => {
        self.picks_in_it(&format!("agent-{agent}"));
        let line = self.last_with_text("model-", model);
        // It can lie where the agent did.
        self.wait(DOUBLE);
        self.click(&line);
      }
      // The focus stays in the field, and Enter takes the first line that is found.
      Hands::Keys => {
        self.until("the field takes what is typed", |own| {
          own.focus().as_deref() == Some("search-models")
        });
        self.write(model);
        self.last_with_text("found-", model);
        self.key("Enter");
      }
    }
    self.awaits_in("agent", agent);
  }

  #[track_caller]
  pub fn chooses_in_a_group(&mut self, group: &str, arrow: &str, choice: &str) {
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
      own.front().known.is_there() && own.is_there("message-send") && !own.is_there("message-stop")
    });
    self.key("Enter");
    self.until("the message is taken", |own| own.value("message-text").is_empty());
  }

  #[track_caller]
  pub fn says_meanwhile(&mut self, message: &str) {
    self.types("message-text", message);
    self.awaits_id("message-send");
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
    self.answers(|own| match own.hands {
      Hands::Mouse => own.click("approval-allow"),
      Hands::Keys => own.key("Ctrl+Enter"),
    });
  }

  #[track_caller]
  pub fn denies(&mut self) {
    self.answers(|own| own.press("approval-deny"));
  }

  /// The question stays until the runner has said that it is answered, and whoever answers the next one would find it once more.
  #[track_caller]
  fn answers(&mut self, answers: impl FnOnce(&mut Self)) {
    self.reads("approval");
    let asked = self.asked();
    answers(self);
    self.until("the question is answered", |own| {
      let next = own.asked();
      next != asked && (next.is_some() || !own.is_there("approval"))
    });
  }

  fn front(&self) -> Desk {
    self.computers.front().get_untracked()
  }

  fn asked(&self) -> Option<u64> {
    let shown = self.front().known.shown().get_untracked();
    shown.asked.with_untracked(|asked| Some(asked.first()?.number))
  }

  #[track_caller]
  pub fn reads(&mut self, id: &str) {
    self.awaits_id(id);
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

  #[track_caller]
  pub fn last_with_text(&mut self, begin: &str, text: &str) -> String {
    let mut found = None;
    self.until(&format!("something of `{begin}` says “{text}”"), |own| {
      let mut ids = own.ids(begin);
      ids.retain(|id| !id.ends_with("-label") && own.text(id).contains(text));
      // A word of a step has an id as well, and a command can hold what is looked for.
      let all = ids.clone();
      ids.retain(|id| !all.iter().any(|outer| id.starts_with(&format!("{outer}-"))));
      found = ids.pop();
      found.is_some()
    });
    found.expect("it has just been found")
  }

  #[track_caller]
  pub fn last_under(&mut self, button: &str) -> String {
    let own = self.ids("under-").into_iter().rfind(|id| id.ends_with(button));
    own.unwrap_or_else(|| panic!("there is no `{button}`:\n{}", self.outline()))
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

  /// It leads away from this computer, so nobody opens it.
  #[track_caller]
  pub fn awaits_the_page(&mut self, page: &str) {
    self.until(&format!("the page {page} is shown"), |own| {
      own.backstage.shown().iter().any(|shown| shown == page)
    });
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

#[derive(Clone)]
struct ThroughTheRelay(Arc<dyn Runner>, Arc<dyn Web>);

impl Reaches for ThroughTheRelay {
  fn reach(&self, _: &Another) -> (Arc<dyn Runner>, Arc<dyn Web>) {
    (Arc::new(self.clone()), self.1.clone())
  }
}

impl Runner for ThroughTheRelay {
  fn name(&self) -> &str {
    "Mini PC"
  }

  fn reach(&self) -> BoxFuture<'_, Result<Way, RunnerError>> {
    self.0.reach()
  }

  fn is_on_this_computer(&self) -> bool {
    false
  }
}

#[cfg(windows)]
pub struct StillRuns(Arc<dyn Web>);

#[cfg(windows)]
impl StillRuns {
  pub fn ends(self) {
    self.0.ends();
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
