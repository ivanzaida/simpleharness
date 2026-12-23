use lurq::app::theme::MotionDuration;
use lurq::components::Row;
use simpleharness_link::settings::Theme;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::theme::Shade;

use crate::support::screen::{Screen, light};
use crate::support::stage::Stage;

#[test]
fn look_is_changed_by_the_window_itself() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  assert!(!screen.is_light());
  stage.change(|world| world.settings.general.theme = Theme::Light);
  let settings = screen.desk.known.settings().clone();
  stage.until("the window knows of it", || {
    settings.get_untracked().general.theme == Theme::Light
  });
  stage.settle();
  assert!(
    !screen.is_light(),
    "nobody else changes what the window may be drawing with"
  );
  screen.turn();
  assert!(screen.is_light());
}

#[test]
fn look_begins_light_and_moves_only_as_time_passes() {
  let stage = Stage::drawn();
  assert!(Screen::on(light(&stage)).is_light());
  let mut screen = Screen::of(light(&stage), (300, 200), |_| {
    Row::new().child(quiet("Reconnect").id("button")).into()
  });
  assert!(screen.is_light());
  screen.hold_still();
  let fill = |screen: &mut Screen<'_>| {
    let (button, list) = (screen.bounds("button"), screen.drawn());
    let fills = list.rects.iter().filter(|rect| {
      (rect.width, rect.height) == (button.width, button.height) && rect.shadow.is_none() && rect.color.a() > 0
    });
    let fills: Vec<_> = fills.map(|rect| rect.color).collect();
    assert_eq!(fills.len(), 1, "{fills:?}");
    fills[0]
  };
  let (rests, hovered) = (
    Shade::Raised2.value(Theme::Light),
    Shade::QuietHover.value(Theme::Light),
  );
  let half = screen.lasts(MotionDuration::Fast) / 2;
  assert_eq!(fill(&mut screen), rests);
  screen.hover("button");
  screen.settle();
  assert_eq!(fill(&mut screen), rests);
  screen.after(half);
  let between = fill(&mut screen);
  assert!(between != rests && between != hovered, "{between:?}");
  screen.after(half);
  assert_eq!(fill(&mut screen), hovered);
}
