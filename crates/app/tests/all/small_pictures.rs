use std::time::Duration;

use serde_json::{Value, json};
use simpleharness::place::Pane;
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::turn::{Ended, Image, Step, ToolAnswer};

use crate::support::conversation::Conversation;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, picture_of};
use crate::support::screen::{Screen, light};
use crate::support::stage::Stage;

const WIDE: f32 = 56.0;
const HIGH: f32 = 32.0;
const APART: f32 = 4.0;
const REST: Duration = Duration::from_secs(1);

fn begun() -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.said("Look at the pages.");
  chat.begins(&scene::codex());
  chat
}

fn ended(mut chat: Conversation) -> Conversation {
  chat.ends(Ended::Done);
  chat.ends_at(scene::now());
  chat
}

fn with(chat: Conversation) -> Stage {
  Stage::with(scene::world_with(chat))
}

fn page(number: usize) -> Image {
  picture_of(320 + number as u32, 200, [230, (number % 250) as u8, 248])
}

fn brings(chat: &mut Conversation, id: &str, images: Vec<Image>) {
  chat.step(Step::ToolResult {
    id: id.to_owned(),
    answer: ToolAnswer {
      images,
      ..ToolAnswer::ok("")
    },
  });
}

fn looks(chat: &mut Conversation, id: &str, tool: &str, arguments: Value, images: Vec<Image>) {
  chat.calls(id, tool, arguments);
  brings(chat, id, images);
}

fn reads(chat: &mut Conversation, numbers: impl IntoIterator<Item = usize>) {
  for number in numbers {
    let path = format!("shots/{number}.png");
    looks(
      chat,
      &format!("p{number}"),
      "read_file",
      json!({ "path": path }),
      vec![page(number)],
    );
  }
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen
}

#[track_caller]
fn step(screen: &mut Screen<'_>, says: &str) -> String {
  let is_step = |id: &String| {
    let number = id["step-".len()..].trim_end_matches("-more").trim_end_matches("-times");
    number.parse::<u64>().is_ok()
  };
  let mut found = None;
  screen.until(&format!("a step says “{says}”"), |screen| {
    let mut steps = screen.ids("step-").into_iter().filter(is_step);
    found = steps.find(|id| screen.text(id).contains(says));
    found.is_some()
  });
  found.unwrap()
}

fn tiles(screen: &Screen<'_>, step: &str) -> Vec<String> {
  let mut tiles = screen.ids(&format!("{step}-small-"));
  tiles.sort_unstable();
  tiles
}

fn waits(screen: &mut Screen<'_>, tile: &str) -> bool {
  screen.said(tile, "a11y_description").as_deref() == Some("The picture is on its way")
}

#[track_caller]
fn are_there(screen: &mut Screen<'_>, step: &str, many: usize) -> Vec<String> {
  screen.until(&format!("{step} has its pictures"), |screen| {
    let tiles = tiles(screen, step);
    tiles.len() == many && !tiles.iter().any(|tile| waits(screen, tile))
  });
  screen.settle();
  tiles(screen, step)
}

#[track_caller]
fn tabs_to(screen: &mut Screen<'_>, id: &str) {
  for _ in 0..200 {
    if screen.focus().as_deref() == Some(id) {
      return;
    }
    screen.key("Tab");
  }
  panic!("Tab does not come to `{id}`");
}

/// A pointer in its middle could be on the name of the file, which leads elsewhere.
#[track_caller]
fn press(screen: &mut Screen<'_>, line: &str) {
  tabs_to(screen, line);
  screen.key("Enter");
}

fn asked(stage: &Stage) -> usize {
  let asked = stage.asked(|ask| matches!(ask, Ask::Picture { .. }).then_some(()));
  asked.len()
}

#[test]
fn small_pictures_stand_at_the_right_end_of_the_line_and_the_rest_is_counted() {
  let mut chat = begun();
  reads(&mut chat, 1..=5);
  chat.text("All five are right.");
  let stage = with(ended(chat));
  let mut screen = opened(&stage);
  let line = step(&mut screen, "Explored 5 files");
  let tiles = are_there(&mut screen, &line, 4);
  let [first, second, third, more] = &tiles[..] else {
    panic!("{tiles:?}");
  };
  let column = screen.ids("reply-").remove(0);
  let column = screen.bounds(&column);
  let [one, two, three, rest] = [first, second, third, more].map(|tile| screen.bounds(tile));
  for tile in [one, two, three] {
    assert_eq!((tile.width, tile.height), (WIDE, HIGH));
  }
  assert_eq!((rest.width, rest.height), (HIGH, HIGH));
  assert_eq!(rest.x + rest.width, column.x + column.width);
  assert_eq!([two.x - one.x, three.x - two.x], [WIDE + APART; 2]);
  assert_eq!(rest.x - three.x, WIDE + APART);
  assert_eq!(screen.text(more).trim(), "+2");
  assert_eq!(screen.label(more), "2 more pictures");
  assert_eq!(screen.label(second), "Picture 2 of 5, 2.png");
  assert_eq!(asked(&stage), 3, "nobody sees the others");
  screen.hover(second);
  screen.wait(REST);
  screen.awaits("Picture 2 of 5, 2.png");
  screen.leave();
  screen.settle();
  screen.picture("small-pictures");

  screen.click(more);
  screen.awaits("4 of 5");
  screen.key("Right");
  screen.awaits("5 of 5");
  screen.key("Escape");
  screen.settle();
  assert_eq!(screen.focus().as_ref(), Some(more));
  assert!(!screen.is_there("picture-over"));
  screen.click(second);
  screen.awaits("2 of 5");
  screen.key("Left");
  screen.awaits("1 of 5");
  screen.key("Escape");
  screen.settle();
  assert_eq!(screen.said(&line, "a11y_expanded").as_deref(), Some("false"));

  screen.click(&line);
  let single = step(&mut screen, "Read 4.png");
  let own = are_there(&mut screen, &single, 1);
  assert!(tiles_of_none(&screen, &line), "they stand at the lines of its steps");
  press(&mut screen, &single);
  let large = format!("{single}-picture-1");
  screen.until("it is large", |screen| {
    screen.said(&large, "a11y_role").as_deref() == Some("button")
  });
  screen.settle();
  assert_eq!(screen.bounds(&large).height, 200.0);
  assert!(!screen.is_there(&own[0]));
  press(&mut screen, &single);
  are_there(&mut screen, &single, 1);
  assert!(!screen.is_there(&large));
}

fn tiles_of_none(screen: &Screen<'_>, step: &str) -> bool {
  tiles(screen, step).is_empty()
}

#[test]
fn small_pictures_are_reached_with_the_keyboard() {
  let mut chat = begun();
  reads(&mut chat, 1..=5);
  let stage = with(ended(chat));
  let mut screen = opened(&stage);
  let line = step(&mut screen, "Explored 5 files");
  let tiles = are_there(&mut screen, &line, 4);
  tabs_to(&mut screen, &line);
  for tile in &tiles {
    screen.key("Tab");
    assert_eq!(screen.focus().as_ref(), Some(tile));
  }
  screen.key("Enter");
  screen.awaits("4 of 5");
}

#[test]
fn small_pictures_come_with_the_result_and_the_line_keeps_the_focus() {
  let mut chat = begun();
  chat.calls("p", "browser", json!({"code": "await page.screenshot();"}));
  let stage = with(chat);
  let mut screen = opened(&stage);
  let line = step(&mut screen, "Using the browser");
  screen.settle();
  assert!(tiles_of_none(&screen, &line));
  tabs_to(&mut screen, &line);
  let held = stage.holds(|ask| matches!(ask, Ask::Picture { .. }));
  stage.chat(CSV, |chat| brings(chat, "p", vec![page(1)]));
  let tile = format!("{line}-small-1");
  screen.awaits_id(&tile);
  assert!(waits(&mut screen, &tile));
  let stood = screen.bounds(&tile);
  drop(held);
  are_there(&mut screen, &line, 1);
  assert_eq!(screen.bounds(&tile), stood);
  assert_eq!(screen.focus(), Some(line));
}

#[test]
fn small_pictures_that_come_move_nobody() {
  let mut chat = begun();
  chat.calls("p", "read_file", json!({"path": "page.png"}));
  for number in 1..=60 {
    chat.text(&format!("Line {number} of what is read meanwhile.\n\n"));
  }
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.awaits("Line 60 of");
  screen.settle();
  let text = screen.ids("reply-").remove(0);
  let bottom = |screen: &mut Screen<'_>| {
    let text = screen.bounds(&text);
    text.y + text.height
  };
  for up in [0.0, 300.0] {
    screen.scroll("lines", -up);
    screen.settle();
    let stood = bottom(&mut screen);
    let id = format!("p{up}");
    let path = json!({"path": format!("{up}.png")});
    stage.chat(CSV, |chat| match up {
      0.0 => brings(chat, "p", vec![page(1)]),
      _ => looks(chat, &id, "read_file", path, vec![page(2)]),
    });
    screen.settle();
    assert_eq!(bottom(&mut screen), stood, "{up} above the end");
  }
  screen.click("lines-end");
  let line = step(&mut screen, "300.png");
  are_there(&mut screen, &line, 1);
  screen.settle();
  stage.chat(CSV, |chat| reads(chat, 5..=6));
  let line = step(&mut screen, "Explored 3 files");
  are_there(&mut screen, &line, 3);
  assert!(screen.in_view(&line) && !screen.is_there("lines-end"));
}

#[test]
fn small_pictures_that_cannot_be_shown_say_why() {
  let mut chat = begun();
  let broken = Image {
    media_type: "image/png".to_owned(),
    bytes: b"this is no picture".to_vec().into(),
  };
  looks(&mut chat, "a", "read_file", json!({"path": "broken.png"}), vec![broken]);
  looks(&mut chat, "b", "read_file", json!({"path": "gone.png"}), vec![page(1)]);
  let gone = chat.keep(&page(1)).name;
  let stage = with(ended(chat));
  stage.chat(CSV, |chat| _ = chat.pictures.remove(&gone));
  let mut screen = opened(&stage);
  for (file, why) in [("broken.png", "It is broken."), ("gone.png", "It is no longer kept.")] {
    let line = step(&mut screen, file);
    let tile = are_there(&mut screen, &line, 1).remove(0);
    let bounds = screen.bounds(&tile);
    assert_eq!((bounds.width, bounds.height), (WIDE, HIGH));
    screen.hover(&tile);
    screen.wait(REST);
    screen.awaits(&format!("Picture, {file} can’t be shown. {why}"));
    screen.leave();
    screen.settle();
  }
  screen.picture("small-pictures-never");
}

#[test]
fn small_pictures_are_tried_again_when_the_runner_refuses() {
  let mut chat = begun();
  reads(&mut chat, [1]);
  let stage = with(ended(chat));
  stage.answers(|ask| matches!(ask, Ask::Picture { .. }).then(|| Ok(Reply::Picture(None))));
  let mut screen = opened(&stage);
  let line = step(&mut screen, "1.png");
  let tile = are_there(&mut screen, &line, 1).remove(0);
  let said = screen.said(&tile, "a11y_description");
  assert_eq!(said.as_deref(), Some("Picture, 1.png can’t be shown. It is no longer kept."));
  drop(screen);
  stage.obeys();
  let mut screen = opened(&stage);
  let line = step(&mut screen, "1.png");
  let tile = are_there(&mut screen, &line, 1).remove(0);
  assert_eq!(screen.said(&tile, "a11y_description").as_deref(), Some("Picture, 1.png"));
}

#[test]
fn small_pictures_leave_the_words_what_room_there_is() {
  for is_light in [false, true] {
    let mut chat = begun();
    reads(&mut chat, 1..=5);
    for number in 1..=3 {
      chat.uses(
        &format!("c{number}"),
        "run_command",
        json!({"command": format!("cargo test {number}")}),
        "Exit code 0 after 1.0 s.",
      );
      chat.uses(
        &format!("s{number}"),
        "search",
        json!({"pattern": number.to_string()}),
        "",
      );
    }
    chat.uses(
      "m",
      "a_server_with_a_name_that_is_very_long_indeed__does",
      json!({}),
      "ok",
    );
    let stage = with(ended(chat));
    if is_light {
      light(&stage);
    }
    let mut screen = opened(&stage);
    screen.resize(720, 480);
    let line = step(&mut screen, "Ran 3 commands");
    let tiles = are_there(&mut screen, &line, 4);
    let words = screen.bounds(&line);
    assert!(words.x + words.width <= screen.bounds(&tiles[0]).x);
    assert_eq!(screen.sticks_out_of("lines"), [""; 0]);
    screen.picture(if is_light {
      "small-pictures-light"
    } else {
      "small-pictures-dark"
    });
  }
}

#[test]
fn small_pictures_of_a_helper_stand_in_its_pane() {
  let mut chat = scene::csv(Far::Delegated);
  chat.as_helper(1, |chat| {
    looks(
      chat,
      "shot",
      "read_file",
      json!({"path": "shot.png"}),
      vec![page(1), page(2)],
    );
  });
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.desk.side.open(Pane::Helpers { helper: Some(1) });
  let line = step(&mut screen, "Read shot.png");
  let tiles = are_there(&mut screen, &line, 2);
  let words = screen.bounds(&line);
  assert!(words.x + words.width <= screen.bounds(&tiles[0]).x);
  screen.picture("small-pictures-of-a-helper");
  screen.click(&tiles[1]);
  screen.awaits("2 of 2");
}

fn padded(page: &Image, number: usize) -> Image {
  let padding = vec![7; (1 << 20) + number];
  Image {
    media_type: page.media_type.clone(),
    bytes: [&*page.bytes, &padding].concat().into(),
  }
}

/// Behind each stands a text, so that no two steps are put together.
fn with_hundreds(all: usize) -> Conversation {
  let mut chat = begun();
  let page = picture_of(1600, 1000, [230, 236, 248]);
  for number in 1..=all {
    let path = json!({"path": format!("{number}.png")});
    looks(
      &mut chat,
      &format!("p{number}"),
      "read_file",
      path,
      vec![padded(&page, number)],
    );
    chat.text(&format!("Page {number} is right."));
  }
  ended(chat)
}

#[test]
fn small_pictures_by_the_hundred_are_looked_up_a_few_at_a_time_and_only_near_the_view() {
  let stage = with(with_hundreds(300));
  let held = stage.holds(|ask| matches!(ask, Ask::Picture { .. }));
  let mut screen = opened(&stage);
  screen.awaits("Page 300 is right.");
  screen.until("the first are asked for", |_| asked(&stage) >= 3);
  screen.settle();
  assert_eq!(asked(&stage), 3);
  drop(held);
  let line = step(&mut screen, "Read 300.png");
  are_there(&mut screen, &line, 1);
  let near = screen.ids("step-").iter().filter(|id| id.ends_with("-small-1")).count();
  assert!(near < 60, "{near} are built");
  assert!(asked(&stage) <= near);

  let before = asked(&stage);
  screen.click("lines");
  screen.key("Home");
  let first = step(&mut screen, "Read 1.png");
  are_there(&mut screen, &first, 1);
  assert!(asked(&stage) < before + 60, "those on the way are not looked at");
  let before = asked(&stage);
  screen.key("End");
  screen.awaits("Page 300 is right.");
  are_there(&mut screen, &line, 1);
  assert_eq!(asked(&stage), before, "small as they are, they are still there");
}

#[test]
fn measure_hundreds() {
  use std::time::Instant;
  let mut chat = begun();
  let noise = |seed: u32| {
    let mut x = seed.wrapping_mul(2_654_435_761) | 1;
    let bytes = (0..1600 * 1000 * 4).map(|at| {
      x ^= x << 13;
      x ^= x >> 17;
      x ^= x << 5;
      if at % 4 == 3 { 255 } else if (at / 6400) % 8 == 0 { x as u8 } else { 240 }
    });
    bytes.collect::<Vec<u8>>()
  };
  let page = Image {
    media_type: "image/png".to_owned(),
    bytes: simpleharness_ui::screen::png(1600, 1000, noise(1)).into(),
  };
  let mb = page.bytes.len() as f64 / 1e6;
  let page = |number: usize| Image {
    media_type: page.media_type.clone(),
    bytes: [&*page.bytes, &vec![7; number]].concat().into(),
  };
  for number in 1..=300 {
    looks(&mut chat, &format!("p{number}"), "read_file", json!({"path": format!("{number}.png")}), vec![page(number)]);
    chat.text(&format!("Page {number} is right."));
  }
  let stage = with(ended(chat));
  lurq::images::decoded_images().clear();
  let began = Instant::now();
  let mut screen = opened(&stage);
  screen.awaits("Page 300 is right.");
  let words = began.elapsed();
  screen.settle();
  println!("MEASURE one is {mb:.1} MB; words after {words:?}, all in view after {:?}, asked {}, decoded {:.1} MB",
    began.elapsed(), asked(&stage), lurq::images::decoded_images().used_bytes() as f64 / 1e6);
  let (mut worst, mut all, mut turns) = (Duration::ZERO, Duration::ZERO, 0u32);
  let scrolling = Instant::now();
  while !screen.shows("Page 1 is right.") && turns < 400 {
    let turn = Instant::now();
    screen.scroll("lines", -300.0);
    screen.turn();
    let took = turn.elapsed();
    (worst, all, turns) = (worst.max(took), all + took, turns + 1);
  }
  println!("MEASURE scrolled {turns} times in {:?}, mean {:?}, worst {worst:?}", scrolling.elapsed(), all / turns);
  screen.settle();
  println!("MEASURE after it asked {}, decoded {:.1} MB", asked(&stage), lurq::images::decoded_images().used_bytes() as f64 / 1e6);
}
