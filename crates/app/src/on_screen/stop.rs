use std::time::{Duration, Instant};

use simpleharness_link::on_screen::Point;

use super::place::Area;
use super::scene::{Draws, Key, Mark, SizesWithoutScale};

/// Nobody sees sooner that it has gone elsewhere and goes after it.
const STILL_MEANT: Duration = Duration::from_secs(1);

/// The sign gets whole under the pointer of somebody who reaches for Stop, and has its words there then.
#[derive(Default)]
pub struct StopsThatWere(Vec<StopThatWas>);

struct StopThatWas {
  sign: Key,
  place: Area,
  until: Instant,
}

impl StopsThatWere {
  pub fn sees_a_change(&mut self, before: &Mark, after: &Mark, now: Instant, sizes: &dyn SizesWithoutScale) {
    self.0.retain(|stop| now < stop.until);
    let Draws::Sign(sign) = &before.draws else { return };
    // One that is only dragged takes its Stop along with the pointer.
    if before.draws == after.draws {
      return;
    }
    let Some(from_stop) = sizes.width_from_stop(sign) else {
      return;
    };
    let scale = before.place.height() as f32 / sizes.sign(sign).1;
    self.0.push(StopThatWas {
      sign: before.key,
      place: Area {
        left: before.place.right - (from_stop * scale).round() as i32,
        ..before.place
      },
      until: now + STILL_MEANT,
    });
  }

  pub fn was_there(&self, sign: Key, at: Point, now: Instant) -> bool {
    let mut of_the_sign = self.0.iter().filter(|stop| stop.sign == sign && now < stop.until);
    of_the_sign.any(|stop| stop.place.has(at))
  }
}
