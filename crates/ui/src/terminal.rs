mod above;
mod area;
mod cells;
mod closing;
mod cursor;
mod hands;
mod ink;
#[cfg(feature = "driven")]
mod recorded;
mod rows;
mod screen;
mod strips;
mod typed;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::app::events::KeyboardEvent;
use lurq::components::Column;
use lurq::core::{ElementRef, Ref};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::terminal::{Input, Runs, Shell, Size, Types};

use self::above::Above;
use self::area::{Area, TerminalArea};
use self::closing::{Question, TerminalQuestion};
#[cfg(feature = "driven")]
pub use self::recorded::Recorded;
pub use self::screen::Screen;
pub use self::strips::AboveTask;
use self::strips::{Strip, TerminalStrip};
use crate::clock::Clock;

const ALL: Dimension = Dimension::Pct(100.0);

/// It needs what it fills to have a height, and keeps every key but F6 while the focus is in its screen.
#[derive(Clone)]
pub struct Terminal {
  pub folder: Arc<str>,
  pub shell: Shell,
  pub types: Types,
  pub screen: Screen,
  /// The screen gets the focus when this is another number than before, and never for 0.
  pub asks_for_focus: u64,
  pub closing: Option<Closing>,
  /// Which keys copy and paste: [`IS_A_MAC`](crate::keys::IS_A_MAC), but in a test.
  pub is_a_mac: bool,
  pub on_press: Arc<dyn Fn(Does) + Send + Sync>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Closing {
  pub runs: Runs,
  pub asks_for_focus: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Does {
  /// Once as it comes, and then whenever another size has room. Before the first one no terminal can be opened.
  Fits(Size),
  Types(Input),
  /// [`Screen::look`] has another answer than before.
  Looks,
  TakeOver,
  GiveBack,
  StartAgain,
  ToBackground,
  Closes(Closes),
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Closes {
  InBackground,
  Keep,
  AndEnds,
}

impl PartialEq for Terminal {
  fn eq(&self, other: &Self) -> bool {
    (&self.folder, &self.shell, &self.types, &self.closing)
      == (&other.folder, &other.shell, &other.types, &other.closing)
      && (self.asks_for_focus, self.is_a_mac) == (other.asks_for_focus, other.is_a_mac)
      && self.screen.is(&other.screen)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<Terminal> for Element {
  fn from(terminal: Terminal) -> Self {
    Element::component_keyed::<Whole>(format!("terminal {}", terminal.screen.lines().id()), terminal)
  }
}

struct Whole {
  screen: ElementRef,
  asked: Ref<u64>,
  runs_since: Ref<Option<u64>>,
  clock: Clock,
  answers: Arc<dyn Fn(Closes) + Send + Sync>,
}

impl Component for Whole {
  type Props = Terminal;

  fn create(ctx: &mut Ctx) -> Self {
    let (screen, focus) = (ElementRef::new(), ctx.focus_handle());
    let on_press = ctx.props::<Terminal>().on_press.clone();
    let answers = {
      let screen = screen.clone();
      move |answer| {
        if answer == Closes::Keep {
          focus.focus(&screen);
        }
        on_press(Does::Closes(answer));
      }
    };
    Self {
      screen,
      asked: ctx.create_ref(0),
      runs_since: ctx.create_ref(None),
      clock: Clock::of(ctx),
      answers: Arc::new(answers),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Terminal {
      folder,
      shell,
      types,
      screen,
      asks_for_focus,
      closing,
      is_a_mac,
      on_press,
    } = ctx.props::<Terminal>().clone();
    if self.asked.get() != asks_for_focus {
      self.asked.set(asks_for_focus);
      if asks_for_focus != 0 && closing.is_none() {
        ctx.focus(&self.screen);
      }
    }
    let runs_since = match &shell {
      Shell::Works(Runs::Programs(running)) => Some(running.since),
      // It can be the same program as before, of which the system did not say this time.
      Shell::Works(Runs::Unknown) => self.runs_since.get().or_else(|| Some(self.clock.now())),
      _ => None,
    };
    self.runs_since.set(runs_since);
    let area = Area {
      screen,
      element: self.screen.clone(),
      works: matches!(shell, Shell::Works(_)) && closing.is_none(),
      is_asked: closing.is_some(),
      is_a_mac,
      on_press: on_press.clone(),
    };
    let above = Above {
      folder: folder.clone(),
      runs_since,
      is_asked: closing.is_some(),
      screen: self.screen.clone(),
      on_press: on_press.clone(),
    };
    let strip = Strip {
      folder,
      shell,
      types,
      screen: self.screen.clone(),
      on_press,
    };
    let strip = strip
      .is_there()
      .then(|| Element::component_keyed::<TerminalStrip>("strip", strip));
    let question = closing.map(|closing| {
      let question = Question {
        closing,
        on_press: self.answers.clone(),
      };
      Element::component_keyed::<TerminalQuestion>("closing", question)
    });
    // lurq presses a button with Ctrl+Enter too, which elsewhere in the window sends what is written.
    let keeps = {
      let screen = self.screen.clone();
      move |event: KeyboardEvent| {
        let is_plain = !(event.ctrl || event.meta || event.alt || event.shift);
        let presses = matches!(&*event.key, "Enter" | " ") && !is_plain;
        if event.focus_within && !screen.focused() && presses {
          event.stop_propagation();
          event.prevent_default();
        }
      }
    };
    Column::new()
      .id("terminal")
      .size(ALL, ALL)
      .on_key_down(keeps)
      .child(above)
      .with_children(strip)
      .child(
        Column::new()
          .width(ALL)
          .flex(1.0)
          .min_height(0.0)
          .child(Element::component_keyed::<TerminalArea>("area", area))
          .with_children(question),
      )
  }
}
