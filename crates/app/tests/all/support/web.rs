use std::slice;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Text};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use lurq::ui::Dialog;
use simpleharness::web::agent::hands::Hands;
use simpleharness::web::rules::Whose;
use simpleharness::web::{Act, Aim, Missing, NotDone, OnWindow, Page, Read, Reading, Spot, Stands, Web, What, Working};
use simpleharness_link::pages::On;
use simpleharness_link::turn::Image;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::input;
use simpleharness_ui::signals::set;
use tokio::runtime::Handle;
use tokio::sync::watch;
use url::Url;

use super::stage::lock;

const ALL: Dimension = Dimension::Pct(100.0);

pub struct Played {
  clock: Clock,
  runtime: Handle,
  pages: Mutex<Vec<Weak<PlayedPage>>>,
  cannot_start: AtomicBool,
  is_not_installed: AtomicBool,
  new_ones_pause: AtomicBool,
  new_ones_stir: AtomicBool,
  ends: AtomicUsize,
}

pub struct PlayedPage {
  pub whose: Whose,
  on_window: OnWindow,
  address: Signal<String>,
  title: Signal<String>,
  loads: Signal<bool>,
  back: Signal<bool>,
  forward: Signal<bool>,
  stands: Signal<Stands>,
  wants_to_close: Signal<bool>,
  is_full: AtomicBool,
  is_covered: Signal<bool>,
  is_stuck: AtomicBool,
  asked: Arc<Mutex<Vec<String>>>,
  hands: Arc<Hands>,
  text: Mutex<String>,
  done: Arc<Mutex<Vec<Act>>>,
  reads: Arc<AtomicUsize>,
  /// What an agent is about to do or to read waits until it is let go.
  pauses: watch::Sender<bool>,
  stirs: watch::Sender<bool>,
  finds: Mutex<Option<NotDone>>,
}

/// `None` for one with the number 0, which no page has.
fn number(on: &On) -> Option<u64> {
  match on {
    On::Number(0) => None,
    On::Number(number) => Some(*number),
    On::Text(_) => Some(50),
  }
}

impl Played {
  pub fn new(clock: Clock, runtime: Handle) -> Self {
    Self {
      clock,
      runtime,
      pages: Mutex::default(),
      cannot_start: AtomicBool::new(false),
      is_not_installed: AtomicBool::new(false),
      new_ones_pause: AtomicBool::new(false),
      new_ones_stir: AtomicBool::new(false),
      ends: AtomicUsize::new(0),
    }
  }

  pub fn new_pages_pause(&self, pause: bool) {
    self.new_ones_pause.store(pause, Ordering::Relaxed);
  }

  pub fn new_pages_stir(&self, stir: bool) {
    self.new_ones_stir.store(stir, Ordering::Relaxed);
  }

  pub fn pages(&self) -> Vec<Arc<PlayedPage>> {
    let mut pages = lock(&self.pages);
    pages.retain(|page| page.strong_count() > 0);
    pages.iter().filter_map(Weak::upgrade).collect()
  }

  #[track_caller]
  pub fn last(&self) -> Arc<PlayedPage> {
    self.pages().pop().expect("a page is open")
  }

  pub fn cannot_start(&self, cannot: bool) {
    self.cannot_start.store(cannot, Ordering::Relaxed);
  }

  pub fn is_removed(&self, is_removed: bool) {
    self.is_not_installed.store(is_removed, Ordering::Relaxed);
  }

  pub fn ends(&self) -> usize {
    self.ends.load(Ordering::Relaxed)
  }

  /// Says whether somebody took it.
  pub fn opens_a_window(&self, from: &PlayedPage, address: &str) -> bool {
    let page = self.page(address, &from.whose, &from.on_window);
    (from.on_window)(page)
  }

  fn page(&self, address: &str, whose: &Whose, on_window: &OnWindow) -> Arc<PlayedPage> {
    let page = Arc::new(PlayedPage {
      whose: whose.clone(),
      on_window: on_window.clone(),
      address: Signal::new(address.to_owned()),
      title: Signal::new(String::new()),
      loads: Signal::new(false),
      back: Signal::new(false),
      forward: Signal::new(false),
      stands: Signal::new(Stands::Shown),
      wants_to_close: Signal::new(false),
      is_full: AtomicBool::new(false),
      is_covered: Signal::new(false),
      is_stuck: AtomicBool::new(false),
      asked: Arc::default(),
      hands: Hands::new(self.clock.clone(), self.runtime.clone(), whose.begins()),
      text: Mutex::default(),
      done: Arc::default(),
      reads: Arc::default(),
      pauses: watch::Sender::new(self.new_ones_pause.load(Ordering::Relaxed)),
      stirs: watch::Sender::new(self.new_ones_stir.load(Ordering::Relaxed)),
      finds: Mutex::default(),
    });
    page.hands.is_at(address);
    lock(&self.pages).push(Arc::downgrade(&page));
    page
  }
}

impl PlayedPage {
  pub fn is_called(&self, title: &str) {
    set(&self.title, title.to_owned());
  }

  pub fn is_loading(&self, loads: bool) {
    set(&self.loads, loads);
  }

  pub fn is_missing(&self, missing: Missing) {
    set(&self.stands, Stands::Missing(missing));
  }

  pub fn has_come(&self) {
    set(&self.stands, Stands::Shown);
  }

  pub fn can_go(&self, back: bool, forward: bool) {
    set(&self.back, back);
    set(&self.forward, forward);
  }

  pub fn goes_by_itself_to(&self, address: &str) {
    if self.hands.may_go_to(address) {
      set(&self.address, address.to_owned());
    }
  }

  pub fn says(&self, text: &str) {
    text.clone_into(&mut lock(&self.text));
  }

  pub fn take_done(&self) -> Vec<Act> {
    std::mem::take(&mut lock(&self.done))
  }

  pub fn reads_so_far(&self) -> usize {
    self.reads.load(Ordering::Relaxed)
  }

  pub fn pauses(&self, pauses: bool) {
    self.pauses.send_replace(pauses);
  }

  pub fn stirs(&self, stirs: bool) {
    self.stirs.send_replace(stirs);
  }

  pub fn finds_nothing(&self, why: Option<NotDone>) {
    *lock(&self.finds) = why;
  }

  /// As a press in the page of a real browser does, whoever has heard of it.
  pub fn is_pressed_by_the_person(&self) {
    self.hands.is_touched();
  }

  pub fn fills_all(&self) {
    self.is_full.store(true, Ordering::Relaxed);
  }

  pub fn has_asked(&self) {
    set(&self.is_covered, true);
  }

  pub fn has_got_stuck(&self) {
    self.is_stuck.store(true, Ordering::Relaxed);
    set(&self.is_covered, true);
  }

  pub fn closes_by_itself(&self) {
    set(&self.wants_to_close, true);
  }

  pub fn asked(&self) -> Vec<String> {
    std::mem::take(&mut lock(&self.asked))
  }

  fn is_asked(&self, what: impl Into<String>) {
    lock(&self.asked).push(what.into());
  }
}

impl Web for Played {
  fn is_installed(&self) -> bool {
    !self.is_not_installed.load(Ordering::Relaxed)
  }

  fn open(&self, address: &Url, whose: &Whose, on_window: &OnWindow) -> Option<Arc<dyn Page>> {
    if self.cannot_start.load(Ordering::Relaxed) {
      return None;
    }
    Some(self.page(address.as_str(), whose, on_window))
  }

  fn ends(&self) {
    self.ends.fetch_add(1, Ordering::Relaxed);
  }
}

impl Page for PlayedPage {
  fn address(&self) -> &Signal<String> {
    &self.address
  }

  fn title(&self) -> &Signal<String> {
    &self.title
  }

  fn loads(&self) -> &Signal<bool> {
    &self.loads
  }

  fn can_go_back(&self) -> &Signal<bool> {
    &self.back
  }

  fn can_go_forward(&self) -> &Signal<bool> {
    &self.forward
  }

  fn stands(&self) -> &Signal<Stands> {
    &self.stands
  }

  fn wants_to_close(&self) -> &Signal<bool> {
    &self.wants_to_close
  }

  fn asks(&self) -> bool {
    self.is_covered.get_untracked() && !self.is_stuck()
  }

  fn is_stuck(&self) -> bool {
    self.is_stuck.load(Ordering::Relaxed)
  }

  fn go(&self, address: &Url) {
    self.is_asked(format!("go {address}"));
    self.goes_by_itself_to(address.as_str());
  }

  fn back(&self) {
    self.is_asked("back");
  }

  fn forward(&self) {
    self.is_asked("forward");
  }

  fn load_again(&self) {
    self.is_asked("load again");
  }

  fn tries_again(&self) {
    self.is_asked("try again");
  }

  fn stop(&self) {
    self.is_asked("stop");
  }

  fn leaves_full_screen(&self) -> bool {
    self.is_full.swap(false, Ordering::Relaxed)
  }

  fn sign_out(&self) {
    self.is_asked("sign out");
  }

  /// It takes each key that comes to it, as one of a real browser does.
  fn view(&self) -> Element {
    let says = format!("The page {}", self.address.get_untracked());
    let asked = self.asked.clone();
    Column::new()
      .id("played-page")
      .size(ALL, ALL)
      .padding(16.0)
      .background(Color::new(252, 252, 250, 255))
      .tab_index(0)
      .on_key_down(move |event: KeyboardEvent| {
        if event.focus_within {
          event.prevent_default();
          lock(&asked).push(format!("key {}", event.key));
        }
      })
      .child(Text::new(&says).color(Color::new(28, 28, 26, 255)))
      .child(Element::component_keyed::<Asks>("asks", Open(self.is_covered.clone())))
      .into()
  }

  fn hands(&self) -> &Arc<Hands> {
    &self.hands
  }

  /// Each number is a place of its own, 10 to the right and 5 below the one before.
  fn finds(&self, aim: Aim) -> Working<Spot> {
    let why_not = lock(&self.finds).clone();
    let number = match &aim {
      Aim::Press(on) | Aim::Field(on) | Aim::Focus(on) | Aim::List(on) => number(on),
      Aim::Middle => Some(20),
    };
    Box::pin(async move {
      if let Some(why) = why_not {
        return Err(why);
      }
      let number = number.ok_or_else(|| NotDone::Never("No control had the number 0.".into()))?;
      let far = number as f32;
      Ok(Spot {
        number,
        at: (10.0 * far, 5.0 * far),
        is_pressed_before: matches!(aim, Aim::Field(_)),
      })
    })
  }

  fn does(&self, act: Act) -> Working<()> {
    let (done, hands, mut pauses) = (self.done.clone(), self.hands.clone(), self.pauses.subscribe());
    let own = tokio::spawn(async move {
      let _ = pauses.wait_for(|pauses| !*pauses).await;
      if !hands.is_acting() {
        return Err(NotDone::ByPerson);
      }
      lock(&done).push(act);
      Ok(())
    });
    Box::pin(async move { own.await.expect("it does not break") })
  }

  fn reads(&self, what: Reading) -> Working<Read> {
    let (address, title) = (self.address.clone(), self.title.clone());
    let text = lock(&self.text).clone();
    let (reads, mut pauses) = (self.reads.clone(), self.pauses.subscribe());
    Box::pin(async move {
      if what != Reading::WhereItIs {
        let _ = pauses.wait_for(|pauses| !*pauses).await;
        reads.fetch_add(1, Ordering::Relaxed);
      }
      Ok(Read {
        address: address.get_untracked(),
        title: title.get_untracked(),
        what: match what {
          Reading::WhereItIs => What::Nothing,
          Reading::Look(_) => What::Text(text),
          Reading::Is { text: wanted, there } => What::Is(text.contains(&wanted) == there),
          Reading::Picture(_) => What::Picture {
            picture: Image {
              media_type: "image/png".into(),
              bytes: slice::from_ref(&1).into(),
            },
            is_cut: false,
          },
        },
      })
    })
  }

  fn comes_to_rest(&self) -> Working<()> {
    let mut stirs = self.stirs.subscribe();
    Box::pin(async move {
      let _ = stirs.wait_for(|stirs| !*stirs).await;
      Ok(())
    })
  }
}

#[derive(Clone)]
struct Open(Signal<bool>);

impl PartialEq for Open {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

/// As lurq_browser does it: in a dialog of lurq's, which hangs over the window.
struct Asks {
  typed: Signal<String>,
}

impl Component for Asks {
  type Props = Open;

  fn create(_: &mut Ctx) -> Self {
    Self {
      typed: Signal::new(String::new()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let open = ctx.props::<Open>().0.clone();
    open.get().then_some(()).map_or_else(Column::new, |()| {
      let asks = Dialog::new(open.clone()).title("Press Ctrl+Enter to go on");
      Column::new().child(asks.child(input("Name", &self.typed).id("page-asks")))
    })
  }
}
