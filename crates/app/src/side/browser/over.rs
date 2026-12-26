use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, FocusHandle, Interval};
use lurq::app::events::KeyboardEvent;
use lurq::components::{Column, Row};
use lurq::core::{Ref, Signal};
use lurq::node::{Element, HitTestBehavior};
use simpleharness_ui::browser::{self, Answer, Chosen, Download, Given, LeftBehind, PageAsks, Saves, Saving};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::keys::Keys;
use simpleharness_ui::words::split_path;

use super::{ALL, OnePage};
use crate::desk::Desk;
use crate::web::Page;
use crate::web::keyboard::Part;
use crate::web::pages::OfChat;

const LOOKS_AGAIN: Duration = Duration::from_millis(100);

pub(super) struct Over {
  desk: Desk,
  keys: Keys,
  focus: FocusHandle,
  led: Ref<Led>,
  rests: Signal<u32>,
  on_press: Arc<dyn Fn(u64, Given, bool) + Send + Sync>,
  on_left_behind: Arc<dyn Fn(Answer) + Send + Sync>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum OverThePage {
  Asks(u64),
  LeftBehind,
}

#[derive(Clone, Copy, Default)]
struct Led {
  shown: Option<OverThePage>,
  into: Option<OverThePage>,
  times: u64,
}

impl Component for Over {
  type Props = OnePage;

  fn create(ctx: &mut Ctx) -> Self {
    let OnePage {
      number, page, of_chat, ..
    } = ctx.props::<OnePage>().clone();
    let desk = Desk::of(ctx);
    let on_press = move |number, given, lasts| {
      if let Some(page) = &page {
        // What comes of it, such as another page, the person has set off.
        page.hands().is_touched();
        page.answers(number, given, lasts);
      }
    };
    let on_left_behind = {
      let desk = desk.clone();
      move |answer| {
        let is_closed = answer == Answer::Close;
        desk.pages.decides_what_becomes_of(&of_chat.chat, number, is_closed);
      }
    };
    Self {
      keys: Keys::of(ctx),
      desk,
      focus: ctx.focus_handle(),
      led: ctx.create_ref(Led::default()),
      rests: ctx.signal(0),
      on_press: Arc::new(on_press),
      on_left_behind: Arc::new(on_left_behind),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OnePage {
      page,
      of_chat,
      left_behind,
      ..
    } = ctx.props::<OnePage>().clone();
    let Some(page) = page else { return Column::new() };
    let of = of_chat.of;
    let keyboard = of.keyboard();
    let asked = page.asks().get();
    let shown = match &asked {
      Some(asked) => Some(OverThePage::Asks(asked.number)),
      None => left_behind.is_some().then_some(OverThePage::LeftBehind),
    };
    // The question about closing the page lies over all this, and one is led into that one then.
    let is_led = of.closing().with(Option::is_none) && keyboard.is_led_to_the_page();
    let mut led = self.led.get();
    let loses_its_box = keyboard.is_in(Part::Asks) && led.shown != shown;
    // It can be left behind once more.
    if shown.is_none() {
      led.into = None;
    }
    // What comes by itself takes the keyboard only from the page, and not in the middle of a word.
    let is_owed = shown.is_some() && led.into != shown && keyboard.is_in_any_part();
    led.shown = shown;
    if shown.is_some() && (is_led || is_owed && self.keys.are_at_rest()) {
      led.into = shown;
      led.times += 1;
    } else if is_led || loses_its_box {
      ctx.focus(&keyboard.view());
    }
    self.led.set(led);
    let waits = (is_owed && led.into != shown).then(|| ctx.mount_keyed::<Waits>("waits", Rests(self.rests.clone())));
    let asks_for_focus = if led.into == shown { led.times } else { 0 };
    let holds: Option<Element> = match (asked, left_behind) {
      (Some(asked), _) => {
        let asks = PageAsks {
          number: asked.number,
          site: asked.site,
          asks: asked.asks,
          can_be_hushed: asked.can_be_hushed,
          asks_for_focus,
          on_press: self.on_press.clone(),
        };
        Some(asks.into())
      }
      (None, Some(project)) => {
        let settings = self.desk.known.settings().get();
        let name = match settings.project(&project) {
          Some(own) => own.name(),
          None => split_path(&project).0,
        };
        let left = LeftBehind {
          project: name.into(),
          asks_for_focus,
          on_press: self.on_left_behind.clone(),
        };
        Some(left.into())
      }
      (None, None) => None,
    };
    let Some(holds) = holds else {
      return Column::new()
        .absolute_position(0.0, 0.0)
        .with_children(self.stops(&page, &of));
    };
    let (comes, leaves) = (of.clone(), of);
    let holds = Column::new()
      .size(ALL, ALL)
      .on_focus(move || comes.keyboard().comes_into(Part::Asks))
      .on_blur(move || leaves.keyboard().leaves(Part::Asks))
      .child(holds);
    Column::new()
      .absolute(0.0, 0.0, ALL, ALL)
      .child(holds)
      .with_children(waits)
  }
}

impl Over {
  /// The page itself is no stop of Tab, for lurq would go by all that stands in it.
  fn stops(&self, page: &Arc<dyn Page>, of: &Arc<OfChat>) -> [Row; 3] {
    let into_the_page = |is_back: bool| {
      let (page, of, focus) = (page.clone(), of.clone(), self.focus.clone());
      let beginning = self.desk.places.beginning().clone();
      let comes = move || {
        // Behind the last stop of the window lurq leads to the one before.
        if of.keyboard().is_led_out(false) {
          focus.focus(&beginning);
          return;
        }
        focus.focus(&of.keyboard().view());
        page.is_come_to_by_tab(is_back);
      };
      Row::new().size(0.0, 0.0).tab_index(0).on_focus(comes)
    };
    let next_key = of.clone();
    let before = into_the_page(false).on_key_down(move |_: KeyboardEvent| {
      next_key.keyboard().is_led_out(false);
    });
    let focus = self.focus.clone();
    let out = Row::new()
      .size(0.0, 0.0)
      .focusable(true)
      .ref_element(of.keyboard().way_out().clone())
      .on_focus(move || focus.focus_onward());
    [before, into_the_page(true), out]
  }
}

#[derive(Clone)]
struct Rests(Signal<u32>);

impl PartialEq for Rests {
  fn eq(&self, other: &Self) -> bool {
    self.0.id() == other.0.id()
  }
}

struct Waits {
  _interval: Interval,
}

impl Component for Waits {
  type Props = Rests;

  fn create(ctx: &mut Ctx) -> Self {
    let (keys, Rests(rests)) = (Keys::of(ctx), ctx.props::<Rests>().clone());
    let interval = ctx.create_interval(LOOKS_AGAIN, move || {
      if keys.are_at_rest() {
        rests.update(|times| *times += 1);
      }
    });
    interval.start();
    Self { _interval: interval }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    Column::new().absolute_position(0.0, 0.0)
  }
}

pub(super) struct Beside {
  desk: Desk,
  drawn: Ref<Option<u64>>,
  on_choose: Arc<dyn Fn(u64, Option<Chosen>) + Send + Sync>,
}

impl Component for Beside {
  type Props = OnePage;

  fn create(ctx: &mut Ctx) -> Self {
    let page = ctx.props::<OnePage>().page.clone();
    let on_choose = move |number, chosen: Option<Chosen>| {
      if let Some(page) = &page {
        page.hands().is_touched();
        page.chooses(number, chosen);
      }
    };
    Self {
      desk: Desk::of(ctx),
      drawn: ctx.create_ref(None),
      on_choose: Arc::new(on_choose),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OnePage { page, of_chat, .. } = ctx.props::<OnePage>().clone();
    let holds = Column::new()
      .absolute(0.0, 0.0, ALL, ALL)
      .hit_test(HitTestBehavior::ContentOnly);
    let Some(page) = page else { return holds };
    let keyboard = of_chat.of.keyboard();
    let Some(opened) = page.opens().get() else {
      if keyboard.is_in(Part::Opened) {
        keyboard.leaves(Part::Opened);
        page.has_the_keyboard(keyboard.is_with_the_page());
      }
      return holds;
    };
    if self.drawn.get() != Some(opened.number) {
      // The keyboard can have gone while it was on its way here.
      if !keyboard.is_with_the_page() {
        let closes = async move { page.chooses(opened.number, None) };
        drop(self.desk.runtime().spawn(closes));
        return holds;
      }
      self.drawn.set(Some(opened.number));
      keyboard.comes_into(Part::Opened);
    }
    holds.child(browser::Opened {
      number: opened.number,
      at: opened.at,
      opens: opened.opens,
      on_choose: self.on_choose.clone(),
    })
  }
}

pub(super) struct Downloads {
  on_press: Arc<dyn Fn(u64, Saves) + Send + Sync>,
}

impl Component for Downloads {
  type Props = OnePage;

  fn create(ctx: &mut Ctx) -> Self {
    let page = ctx.props::<OnePage>().page.clone();
    let on_press = move |number, saves| {
      if let Some(page) = &page {
        page.hands().is_touched();
        page.allows_to_save(number, saves == Saves::Save);
      }
    };
    Self {
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let page = ctx.props::<OnePage>().page.clone();
    let words = Words::of(ctx);
    let saving = page.and_then(|page| page.saves().get()).map(|saved| Saving {
      number: saved.number,
      download: Download::Asks {
        file: saved.file,
        size: saved.bytes.map(|bytes| words.size(bytes)),
        site: saved.site,
      },
      on_press: self.on_press.clone(),
    });
    Column::new().width(ALL).flex_shrink(0.0).with_children(saving)
  }
}
