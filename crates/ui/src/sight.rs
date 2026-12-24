use std::time::Duration;

use lurq::app::events::MouseEvent;

use crate::clock::Clock;

const TO_SEE_IT: Duration = Duration::from_millis(500);

/// A press can have been meant for what was there before.
pub(crate) struct Sight {
  clock: Clock,
  look: u64,
  since: u64,
  is_laid_out: bool,
  pressed_at: Option<u64>,
}

impl Sight {
  pub fn new(clock: Clock) -> Self {
    Self {
      since: clock.now(),
      clock,
      look: 0,
      is_laid_out: false,
      pressed_at: None,
    }
  }

  pub fn is_another(&mut self) {
    self.look += 1;
    self.since = self.clock.now();
    self.is_laid_out = false;
  }

  /// The time counts from here, for a very long text takes some to be laid out.
  pub fn is_laid_out(&mut self) {
    if !self.is_laid_out {
      self.is_laid_out = true;
      self.since = self.clock.now();
    }
  }

  pub fn is_seen(&self) -> bool {
    let passed = self.clock.now().checked_sub(self.since);
    // The clock of a computer can be set back.
    passed.is_none_or(|passed| Duration::from_millis(passed) >= TO_SEE_IT)
  }

  pub fn goes_down(&mut self) {
    self.pressed_at = self.is_seen().then_some(self.look);
  }

  pub fn is_meant(&mut self, click: &MouseEvent) -> bool {
    let pressed_at = self.pressed_at.take();
    click.from_keyboard || pressed_at == Some(self.look)
  }
}
