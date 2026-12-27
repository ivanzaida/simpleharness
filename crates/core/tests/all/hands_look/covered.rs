use super::{CORNER, LARGEST, Stage, made};

#[test]
fn look_covered_window_picture_is_not_old() {
  if !super::apart::on_a_desktop_of_its_own("hands_look::covered::look_covered_window_picture_is_not_old") {
    return;
  }
  let mut stage = Stage::new();
  let handle = made::made(|| made::window("below", CORNER, (300, 200), None));
  made::colour(handle, made::RED);
  let window = stage.own(handle);
  stage.settle(&window);
  let over = made::made(|| made::window("over", CORNER, (300, 200), None));
  made::colour(over, made::BLUE);
  let (_, before) = stage.picture(&window, LARGEST);
  let (width, height) = before.dimensions();
  assert_eq!(before.get_pixel(width / 4, height * 3 / 4).0, [255, 0, 0]);

  made::colour(handle, made::GREEN);
  stage.settle(&window);
  let (_, after) = stage.picture(&window, LARGEST);
  assert_eq!(after.get_pixel(width / 4, height * 3 / 4).0, [0, 255, 0]);
}

#[test]
fn look_a_window_coloured_and_covered_at_once_is_drawn() {
  if !super::apart::on_a_desktop_of_its_own("hands_look::covered::look_a_window_coloured_and_covered_at_once_is_drawn")
  {
    return;
  }
  let mut stage = Stage::new();
  let handle = made::made(|| made::window("below", CORNER, (300, 200), None));
  made::colour(handle, made::RED);
  let over = made::made(|| made::window("over", CORNER, (300, 200), None));
  made::colour(over, made::BLUE);
  let window = stage.own(handle);
  let (_, picture) = stage.picture(&window, LARGEST);
  let (width, height) = picture.dimensions();
  let pixel = picture.get_pixel(width / 4, height * 3 / 4).0;
  assert_eq!(pixel, [255, 0, 0], "it was {pixel:?}");
}

#[test]
fn look_marks_the_picture_it_checked_before_the_canvas_changes() {
  if !super::apart::on_a_desktop_of_its_own(
    "hands_look::covered::look_marks_the_picture_it_checked_before_the_canvas_changes",
  ) {
    return;
  }
  let mut stage = Stage::new();
  let handle = made::made(|| made::window("canvas", CORNER, (300, 200), None));
  made::colour(handle, made::RED);
  let window = stage.own(handle);
  let (seen, picture) = stage.picture(&window, LARGEST);
  let target = super::Target::Point {
    at: super::Point {
      x: picture.width() as i32 / 4,
      y: picture.height() as i32 * 3 / 4,
    },
    seen: seen.mark,
  };
  let prints = made::prints();
  stage.aim(&window, target).unwrap();
  assert_eq!(made::prints() - prints, 1);
  let mark = stage.look.aim_mark(&window).unwrap();
  made::colour(handle, made::GREEN);
  assert!(stage.look.has_changed(&window, mark).unwrap());
  assert!(stage.aim(&window, target).is_err());
}

#[test]
fn look_follows_a_popup_that_opens_and_changes_while_settling() {
  if !super::apart::on_a_desktop_of_its_own(
    "hands_look::covered::look_follows_a_popup_that_opens_and_changes_while_settling",
  ) {
    return;
  }
  let mut stage = Stage::new();
  let handle = made::made(|| made::window("main", CORNER, (300, 200), None));
  made::colour(handle, made::RED);
  let window = stage.own(handle);
  let mut menu = None;
  let mut moves = Vec::new();
  stage
    .look
    .watch_until(&window, None, &mut |moved, _| {
      moves.push(moved);
      match moves.len() {
        1 => {
          let popup = made::made(move || made::popup(handle, CORNER));
          made::colour(popup, made::BLUE);
          menu = Some(popup);
        }
        2 => made::colour(menu.unwrap(), made::GREEN),
        _ => {}
      }
      Ok(moves.len() == 4)
    })
    .unwrap();
  assert_eq!(moves, [false, true, true, false]);
}

#[test]
fn look_does_not_report_quiet_when_capture_is_protected() {
  if !super::apart::on_a_desktop_of_its_own("hands_look::covered::look_does_not_report_quiet_when_capture_is_protected")
  {
    return;
  }
  let mut stage = Stage::new();
  let handle = made::made(|| made::window("private", CORNER, (300, 200), None));
  let window = stage.own(handle);
  made::keep_from_pictures(handle);
  let result = stage.look.watch_until(&window, None, &mut |_, _| panic!("no pixels"));
  assert!(matches!(result, Err(simpleharness_core::hands::Trouble::Refused(_))));
}
