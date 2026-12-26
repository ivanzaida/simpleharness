use std::collections::HashSet;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};

use lurq::core::{ElementRef, Signal};

use crate::known::lock;

#[derive(Default)]
pub struct Keyboard {
  is_in: [AtomicBool; 4],
  pane: ElementRef,
  was_last_in_the_pane: AtomicBool,
  view: Mutex<ElementRef>,
  end_of_address: ElementRef,
  way_out: ElementRef,
  end_of_agent: ElementRef,
  is_led_out: AtomicBool,
  to_page: Asked,
  to_address: Asked,
  was_in_address: Mutex<HashSet<u64>>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Part {
  View,
  Opened,
  Asks,
  Address,
}

struct Asked {
  number: Signal<u64>,
  seen: AtomicU64,
}

impl Default for Asked {
  fn default() -> Self {
    Self {
      number: Signal::new(0),
      seen: AtomicU64::new(0),
    }
  }
}

impl Asked {
  fn once_more(&self) {
    self.number.update(|number| *number += 1);
  }

  /// A pane that is drawn anew must not take the focus for what was asked before it.
  fn is_new(&self) -> Option<u64> {
    let number = self.number.get();
    (self.seen.swap(number, Ordering::Relaxed) != number).then_some(number)
  }
}

fn holds(element: &ElementRef, (x, y): (f32, f32)) -> bool {
  let at = element.bounds();
  x >= at.x && y >= at.y && x < at.x + at.width && y < at.y + at.height
}

impl Keyboard {
  pub fn comes_into(&self, part: Part) {
    self.is_in[part as usize].store(true, Ordering::Relaxed);
  }

  pub fn leaves(&self, part: Part) {
    self.is_in[part as usize].store(false, Ordering::Relaxed);
  }

  pub fn is_in(&self, part: Part) -> bool {
    self.is_in[part as usize].load(Ordering::Relaxed)
  }

  /// What stands in the box is ours, and the page hears nothing of it.
  pub fn is_with_the_page(&self) -> bool {
    self.is_in(Part::View) || self.is_in(Part::Opened)
  }

  pub fn is_in_any_part(&self) -> bool {
    self.is_with_the_page() || self.is_in(Part::Asks)
  }

  /// Of a pane that was closed nobody is told that they have left it.
  pub fn is_in_the_pane(&self) -> bool {
    self.pane.is_attached() && (self.is_in_any_part() || self.is_in(Part::Address))
  }

  pub fn view(&self) -> ElementRef {
    lock(&self.view).clone()
  }

  /// With the reference of the page before, lurq takes the focus to be where it was, and tells neither of the two.
  pub fn has_another_view(&self) {
    *lock(&self.view) = ElementRef::new();
  }

  pub fn pane(&self) -> &ElementRef {
    &self.pane
  }

  pub fn comes_into_the_pane(&self) {
    self.was_last_in_the_pane.store(true, Ordering::Relaxed);
  }

  pub fn goes_on_in_the_chat(&self) {
    self.was_last_in_the_pane.store(false, Ordering::Relaxed);
  }

  /// A button that is gone or off now, such as the way back, leaves the focus nowhere.
  pub fn was_last_in_the_pane(&self) -> bool {
    self.was_last_in_the_pane.load(Ordering::Relaxed)
  }

  pub fn hears_a_press_at(&self, at: (f32, f32)) {
    // One that was closed still says where it was.
    let is_in_the_pane = self.pane.is_attached() && holds(&self.pane, at);
    self.was_last_in_the_pane.store(is_in_the_pane, Ordering::Relaxed);
  }

  pub fn goes_with_a_press_at(&self, at: (f32, f32)) -> bool {
    !holds(&self.view(), at) && self.is_in_any_part()
  }

  pub fn end_of_address(&self) -> &ElementRef {
    &self.end_of_address
  }

  pub fn end_of_agent(&self) -> &ElementRef {
    &self.end_of_agent
  }

  pub fn last_before_the_page(&self) -> &ElementRef {
    match self.end_of_agent.is_attached() {
      true => &self.end_of_agent,
      false => &self.end_of_address,
    }
  }

  /// Says whether it was there.
  pub fn leaves_the_page(&self) -> bool {
    let was_there = self.pane.is_attached() && self.is_in_any_part();
    for part in [Part::View, Part::Opened, Part::Asks] {
      self.leaves(part);
    }
    was_there
  }

  pub fn way_out(&self) -> &ElementRef {
    &self.way_out
  }

  /// Says whether it was before.
  pub fn is_led_out(&self, is_led_out: bool) -> bool {
    self.is_led_out.swap(is_led_out, Ordering::Relaxed)
  }

  pub fn leads_to_the_page(&self) {
    self.to_page.once_more();
  }

  pub fn leads_to_the_address(&self) {
    self.to_address.once_more();
  }

  /// Whoever reads this in `render` renders with each time that it is asked for.
  pub fn is_led_to_the_page(&self) -> bool {
    self.to_page.is_new().is_some()
  }

  pub fn is_led_to_the_address(&self) -> Option<u64> {
    self.to_address.is_new()
  }

  pub fn is_in_the_address_of(&self, tab: u64, is_in: bool) {
    let mut was_in = lock(&self.was_in_address);
    match is_in {
      true => was_in.insert(tab),
      false => was_in.remove(&tab),
    };
  }

  pub fn was_in_the_address_of(&self, tab: u64) -> bool {
    lock(&self.was_in_address).contains(&tab)
  }
}
