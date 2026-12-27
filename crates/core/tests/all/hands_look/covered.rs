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
  if !super::apart::on_a_desktop_of_its_own("hands_look::covered::look_marks_the_picture_it_checked_before_the_canvas_changes") {
    return;
  }
  let mut stage = Stage::new();
  let handle = made::made(|| made::window("canvas", CORNER, (300, 200), None));
  made::colour(handle, made::RED);
  let window = stage.own(handle);
  let (seen, picture) = stage.picture(&window, LARGEST);
  let target = super::Target::Point {
    at: super::Point { x: picture.width() as i32 / 4, y: picture.height() as i32 * 3 / 4 },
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
