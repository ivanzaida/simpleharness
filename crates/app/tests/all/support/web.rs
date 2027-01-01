use std::slice;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, Weak};

use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Text};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::node::color::Color;
use lurq::node::dimension::Dimension;
use simpleharness::web::agent::hands::Hands;
use simpleharness::web::profiles::{Profiles, THIS_COMPUTER};
use simpleharness::web::rules::Whose;
use simpleharness::web::{
  Act, Aim, Asked, Missing, NotDone, OnWindow, Opened, Page, Read, Reading, Saved, Spot, Stands, Web, What, Working,
};
use simpleharness_link::pages::On;
use simpleharness_link::settings::Theme;
use simpleharness_link::turn::Image;
use simpleharness_ui::browser::{Chosen, Given, Opens, PlaceInPage, Question};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::signals::set;
use tokio::runtime::Handle;
use tokio::sync::watch;
use url::Url;

use super::stage::lock;

const ALL: Dimension = Dimension::Pct(100.0);
pub const STOPS: usize = 2;

fn next_number() -> u64 {
  static NEXT: AtomicU64 = AtomicU64::new(1);
  NEXT.fetch_add(1, Ordering::Relaxed)
}

pub struct Played {
  clock: Clock,
  runtime: Handle,
  profiles: Profiles,
  deleted: Mutex<Vec<String>>,
  projects_before: Mutex<Vec<String>>,
  pages: Mutex<Vec<Weak<PlayedPage>>>,
  cannot_start: AtomicBool,
  is_not_installed: AtomicBool,
  keeps_agents_out: AtomicBool,
  new_ones_pause: AtomicBool,
  new_ones_stir: AtomicBool,
  ends: AtomicUsize,
  begins_again: AtomicUsize,
  theme: Mutex<Option<Theme>>,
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
  asks: Signal<Option<Asked>>,
  opens: Signal<Option<Opened>>,
  saves: Signal<Option<Saved>>,
  has_the_keyboard: AtomicBool,
  stop: Arc<AtomicUsize>,
  asked: Arc<Mutex<Vec<String>>>,
  hands: Arc<Hands>,
  text: Mutex<String>,
  done: Arc<Mutex<Vec<Act>>>,
  reads: Arc<AtomicUsize>,
  pauses: watch::Sender<bool>,
  stirs: watch::Sender<bool>,
  finds: Mutex<Option<NotDone>>,
  is_used_by_keys: Arc<AtomicBool>,
  led: Mutex<Vec<&'static str>>,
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
      profiles: Profiles::new(|| None, THIS_COMPUTER),
      deleted: Mutex::default(),
      projects_before: Mutex::default(),
      pages: Mutex::default(),
      cannot_start: AtomicBool::new(false),
      is_not_installed: AtomicBool::new(false),
      keeps_agents_out: AtomicBool::new(false),
      new_ones_pause: AtomicBool::new(false),
      new_ones_stir: AtomicBool::new(false),
      ends: AtomicUsize::new(0),
      begins_again: AtomicUsize::new(0),
      theme: Mutex::default(),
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

  pub fn keeps_agents_out(&self) {
    self.keeps_agents_out.store(true, Ordering::Relaxed);
  }

  pub fn deleted(&self) -> Vec<String> {
    lock(&self.deleted).clone()
  }

  pub fn projects_before(&self) -> Vec<String> {
    lock(&self.projects_before).clone()
  }

  pub fn theme(&self) -> Option<Theme> {
    *lock(&self.theme)
  }

  pub fn ends(&self) -> usize {
    self.ends.load(Ordering::Relaxed)
  }

  pub fn begins_again(&self) -> usize {
    self.begins_again.load(Ordering::Relaxed)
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
      asks: Signal::new(None),
      opens: Signal::new(None),
      saves: Signal::new(None),
      has_the_keyboard: AtomicBool::new(false),
      stop: Arc::default(),
      asked: Arc::default(),
      hands: Hands::new(self.clock.clone(), self.runtime.clone(), whose.begins()),
      text: Mutex::default(),
      done: Arc::default(),
      reads: Arc::default(),
      pauses: watch::Sender::new(self.new_ones_pause.load(Ordering::Relaxed)),
      stirs: watch::Sender::new(self.new_ones_stir.load(Ordering::Relaxed)),
      finds: Mutex::default(),
      is_used_by_keys: Arc::default(),
      led: Mutex::default(),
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
    if self.hands.may_go_to(address, false) {
      set(&self.address, address.to_owned());
    }
  }

  pub fn is_led_by_the_person_to(&self, address: &str) {
    if self.hands.may_go_to(address, true) {
      set(&self.address, address.to_owned());
    }
  }

  /// The page is still there where it was.
  pub fn is_on_its_way_to(&self, address: &str) {
    set(&self.address, address.to_owned());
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

  pub fn is_pressed_by_the_person(&self) {
    self.hands.is_pressed_or_written_in();
  }

  pub fn take_what_became_of_the_focus(&self) -> Vec<&'static str> {
    std::mem::take(&mut lock(&self.led))
  }

  pub fn is_used_by_keys(&self, is_used: bool) {
    self.is_used_by_keys.store(is_used, Ordering::Relaxed);
  }

  pub fn fills_all(&self) {
    self.is_full.store(true, Ordering::Relaxed);
  }

  pub fn has_asked(&self, asks: Question) {
    let asked = Asked {
      number: next_number(),
      site: "localhost:8080".into(),
      asks,
      can_be_hushed: false,
    };
    set(&self.asks, Some(asked));
  }

  pub fn asks_no_more(&self) {
    set(&self.asks, None);
  }

  pub fn is_asking(&self) -> bool {
    self.asks.with_untracked(Option::is_some)
  }

  pub fn has_opened(&self, opens: Opens) {
    let opened = Opened {
      number: next_number(),
      at: PlaceInPage {
        x: 40.0,
        y: 60.0,
        width: 160.0,
        height: 32.0,
      },
      opens,
    };
    set(&self.opens, Some(opened));
  }

  pub fn has_something_open(&self) -> bool {
    self.opens.with_untracked(Option::is_some)
  }

  pub fn has_a_file(&self, file: &str) {
    let saved = Saved {
      number: next_number(),
      site: "localhost:8080".into(),
      file: file.into(),
      bytes: Some(2_100_000),
    };
    set(&self.saves, Some(saved));
  }

  pub fn is_stuck(&self, is_stuck: bool) {
    set(&self.stands, if is_stuck { Stands::Stuck } else { Stands::Shown });
  }

  pub fn is_with_the_keyboard(&self) -> bool {
    self.has_the_keyboard.load(Ordering::Relaxed)
  }

  pub fn stop_of_tab(&self) -> usize {
    self.stop.load(Ordering::Relaxed)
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

  fn is_sent(&self, way: impl Into<String>) {
    set(&self.wants_to_close, false);
    self.is_asked(way);
  }
}

impl Web for Played {
  fn is_installed(&self) -> bool {
    !self.is_not_installed.load(Ordering::Relaxed)
  }

  fn lets_agents_in(&self) -> bool {
    !self.keeps_agents_out.load(Ordering::Relaxed)
  }

  fn open(&self, address: &Url, whose: &Whose, on_window: &OnWindow) -> Option<Arc<dyn Page>> {
    if self.cannot_start.load(Ordering::Relaxed) {
      return None;
    }
    Some(self.page(address.as_str(), whose, on_window))
  }

  fn profiles(&self) -> &Profiles {
    &self.profiles
  }

  fn deletes(&self, profile: &str) {
    lock(&self.deleted).push(profile.to_owned());
    self.profiles.is_deleted(profile);
  }

  fn deletes_those_of_projects(&self, folders: Vec<String>) {
    lock(&self.projects_before).extend(folders);
  }

  fn tells_the_theme(&self, theme: Theme) {
    *lock(&self.theme) = Some(theme);
  }

  fn ends(&self) {
    self.ends.fetch_add(1, Ordering::Relaxed);
  }

  fn begins_again(&self) {
    self.begins_again.fetch_add(1, Ordering::Relaxed);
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

  fn asks(&self) -> &Signal<Option<Asked>> {
    &self.asks
  }

  fn answers(&self, number: u64, given: Given, lasts: bool) {
    let is_it = |asked: &Option<Asked>| asked.as_ref().is_some_and(|asked| asked.number == number);
    if self.asks.with_untracked(is_it) {
      let given = match given {
        Given::Text(text) => format!("text {text}"),
        Given::SignIn { name, password } => format!("sign in {name} {password}"),
        given => format!("{given:?}").to_lowercase(),
      };
      self.is_asked(format!("answer {given}{}", if lasts { ", for good" } else { "" }));
      set(&self.asks, None);
    }
  }

  fn opens(&self) -> &Signal<Option<Opened>> {
    &self.opens
  }

  fn chooses(&self, number: u64, chosen: Option<Chosen>) {
    let is_it = |opened: &Option<Opened>| opened.as_ref().is_some_and(|opened| opened.number == number);
    if self.opens.with_untracked(is_it) {
      let chosen = chosen.map_or("nothing".to_owned(), |chosen| format!("{chosen:?}"));
      self.is_asked(format!("choose {chosen}"));
      set(&self.opens, None);
    }
  }

  fn saves(&self) -> &Signal<Option<Saved>> {
    &self.saves
  }

  fn allows_to_save(&self, _: u64, may: bool) {
    self.is_asked(if may { "save" } else { "do not save" });
    set(&self.saves, None);
  }

  fn has_the_keyboard(&self, has: bool) {
    self.has_the_keyboard.store(has, Ordering::Relaxed);
  }

  fn go(&self, address: &Url) {
    self.is_sent(format!("go {address}"));
    self.is_led_by_the_person_to(address.as_str());
  }

  fn back(&self) {
    self.is_sent("back");
  }

  fn forward(&self) {
    self.is_sent("forward");
  }

  fn load_again(&self) {
    self.is_sent("load again");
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
    let turns = self.hands.clone();
    Column::new()
      .id("played-page")
      .on_wheel(move |_| turns.is_touched())
      .size(ALL, ALL)
      .padding(16.0)
      .background(Color::new(252, 252, 250, 255))
      .tab_index(0)
      .on_focus({
        let stop = self.stop.clone();
        move || stop.store(1, Ordering::Relaxed)
      })
      .on_key_down(move |event: KeyboardEvent| {
        if event.focus_within && event.key != "Tab" {
          event.prevent_default();
          lock(&asked).push(format!("key {}", event.key));
        }
      })
      .child(Text::new(&says).color(Color::new(28, 28, 26, 255)))
      .with_children((2..=STOPS).map(|number| {
        let stop = self.stop.clone();
        Column::new()
          .size(1.0, 1.0)
          .tab_index(0)
          .on_focus(move || stop.store(number, Ordering::Relaxed))
      }))
      .into()
  }

  fn hands(&self) -> &Arc<Hands> {
    &self.hands
  }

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
      if matches!(act, Act::Leave(_)) {
        hands.leads_the_page();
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

  fn is_used_by_keys(&self) -> Working<bool> {
    let is_used = self.is_used_by_keys.clone();
    Box::pin(async move { Ok(is_used.load(Ordering::Relaxed)) })
  }

  fn remembers_the_focus(&self) -> Working<()> {
    lock(&self.led).push("remembered");
    Box::pin(async { Ok(()) })
  }

  fn leads_the_focus_back(&self) {
    lock(&self.led).push("led back");
  }
}
