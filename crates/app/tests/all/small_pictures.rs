use std::collections::HashSet;
use std::time::Duration;

use lurq::app::events::MouseButton;
use lurq::core::ElementRect;
use lurq::images::{ImageKey, ImageSizeCap, decoded_images};
use serde_json::{Value, json};
use simpleharness::place::Pane;
use simpleharness_link::messages::Ask;
use simpleharness_link::turn::{Ended, Image, Step, ToolAnswer, ToolCall};

use crate::support::conversation::{Conversation, who};
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, picture_of};
use crate::support::screen::Screen;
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
  screen.settle();
  let folded = screen.ids("step-").into_iter().rfind(is_step);
  if !screen.texts().contains(says) {
    screen.click(&folded.expect("there are steps"));
  }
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
  screen.settle();
  screen.wait(Duration::from_millis(500));
  screen.awaits("Using the browser");
  assert!(screen.ids("step-").iter().all(|id| !id.contains("-small-")));
  tabs_to(&mut screen, "at-work");
  let held = stage.holds(|ask| matches!(ask, Ask::Picture { .. }));
  stage.chat(CSV, |chat| {
    brings(chat, "p", vec![page(1)]);
    chat.text("I have looked.");
  });
  let line = step(&mut screen, "Used the browser");
  let tile = format!("{line}-small-1");
  screen.awaits_id(&tile);
  assert!(waits(&mut screen, &tile));
  let stood = screen.bounds(&tile);
  drop(held);
  are_there(&mut screen, &line, 1);
  assert_eq!(screen.bounds(&tile), stood);
  assert_eq!(screen.focus().as_deref(), Some("at-work"));
}

#[test]
fn small_pictures_that_come_move_nobody() {
  let mut chat = begun();
  let ups = ["at-the-end", "far-above", "just-above"];
  for id in ups {
    chat.calls(id, "read_file", json!({"path": format!("{id}.png")}));
    chat.text("And the next.");
  }
  for number in 1..=60 {
    chat.text(&format!("Line {number} of what is read meanwhile.\n\n"));
  }
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.awaits("Line 60 of");
  screen.settle();
  let text = screen.ids("reply-").pop().unwrap();
  let bottom = |screen: &mut Screen<'_>| {
    let text = screen.bounds(&text);
    text.y + text.height
  };
  for (number, id) in ups.into_iter().enumerate() {
    match id {
      "far-above" => screen.scroll("lines", -300.0),
      "just-above" => {
        let up = screen.bounds("lines").y - screen.bounds(&text).y - 20.0;
        screen.scroll("lines", -up);
      }
      _ => {}
    }
    screen.settle();
    let stood = bottom(&mut screen);
    stage.chat(CSV, |chat| brings(chat, id, vec![page(number)]));
    screen.settle();
    assert_eq!(bottom(&mut screen), stood, "{id}");
    if id == "just-above" {
      let line = step(&mut screen, "Read just-above.png");
      are_there(&mut screen, &line, 1);
      let [lines, line] = ["lines", &line].map(|id| screen.bounds(id));
      assert!(line.y + line.height < lines.y);
      assert_eq!(bottom(&mut screen), stood);
    }
  }
  screen.click("lines-end");
  screen.settle();
  stage.chat(CSV, |chat| {
    reads(chat, 4..=6);
    chat.text("Three more.");
  });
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
    screen.awaits(&format!("Picture, {file}. It can’t be shown. {why}"));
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
  let refuses = || stage.refuses(|ask| matches!(ask, Ask::Picture { .. }), "The disk does not answer.");
  refuses();
  let mut screen = opened(&stage);
  let line = step(&mut screen, "1.png");
  let tile = format!("{line}-small-1");
  screen.until("it has been refused once", |_| asked(&stage) == 1);
  screen.settle();
  assert!(waits(&mut screen, &tile));
  stage.obeys();
  screen.wait(REST);
  are_there(&mut screen, &line, 1);
  assert_eq!(asked(&stage), 2);
  let tip = |screen: &mut Screen<'_>, tile: &str| screen.said(tile, "a11y_description");
  assert_eq!(tip(&mut screen, &tile).as_deref(), Some("Picture, 1.png"));

  refuses();
  stage.forget_asked();
  stage.chat(CSV, |chat| {
    chat.text("And the other.");
    reads(chat, [2]);
  });
  let line = step(&mut screen, "2.png");
  let tile = format!("{line}-small-1");
  for times in 1..=3 {
    screen.until(&format!("it has been refused {times} times"), |_| {
      asked(&stage) == times
    });
    screen.settle();
    assert_eq!(waits(&mut screen, &tile), times < 3);
    screen.wait(REST);
  }
  assert_eq!(asked(&stage), 3);
  assert_eq!(
    tip(&mut screen, &tile).as_deref(),
    Some("Picture, 2.png. It can’t be shown. The disk does not answer.")
  );
}

#[test]
fn small_pictures_leave_the_words_what_room_there_is() {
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
  let mut screen = opened(&stage);
  screen.resize(720, 480);
  let line = step(&mut screen, "Ran 3 commands");
  let tiles = are_there(&mut screen, &line, 4);
  let words = screen.bounds(&line);
  assert!(words.x + words.width <= screen.bounds(&tiles[0]).x);
  assert_eq!(screen.sticks_out_of("lines"), [""; 0]);
  screen.picture("small-pictures-narrow");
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
  screen.click("at-work-1");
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
fn with_many(all: usize, page: &Image) -> Conversation {
  let mut chat = begun();
  for number in 1..=all {
    let path = json!({"path": format!("{number}.png")});
    looks(
      &mut chat,
      &format!("p{number}"),
      "read_file",
      path,
      vec![padded(page, number)],
    );
    chat.text(&format!("Page {number} is right."));
  }
  ended(chat)
}

fn near(screen: &Screen<'_>) -> Vec<String> {
  let ids = screen.ids("step-").into_iter();
  ids.filter(|id| id.ends_with("-small-1")).collect()
}

#[track_caller]
fn all_near_are_there(screen: &mut Screen<'_>) {
  screen.until("all that are near have come", |screen| {
    near(screen).iter().all(|tile| !waits(screen, tile))
  });
}

#[test]
fn small_pictures_left_behind_in_a_hurry_do_not_pile_up_before_those_in_view() {
  let chat = with_many(120, &picture_of(5000, 4000, [230, 236, 248]));
  let keys: Vec<_> = chat
    .pictures
    .values()
    .map(|image| ImageKey::of_bytes(&image.bytes))
    .collect();
  let cap = Some(ImageSizeCap::new(224, 224));
  let is_loading = |key: &&ImageKey| {
    let state = decoded_images().state(**key, cap);
    state.is_some_and(|state| state.is_loading())
  };
  // Only what loads in both rounds was loading at one moment, the one between them.
  let decoding = || {
    let first: Vec<_> = keys.iter().filter(is_loading).collect();
    first.into_iter().filter(is_loading).count()
  };
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.awaits("Page 120 is right.");
  let (mut before, mut most) = (0, 0);
  for jump in 0..6 {
    screen.until(&format!("one is decoded after {jump} jumps"), |_| {
      most = most.max(decoding());
      asked(&stage) > before && decoding() > 0
    });
    before = asked(&stage);
    screen.scroll("lines", -1000.0);
    most = most.max(decoding());
  }
  assert!((1..=3).contains(&most), "{most} at once");
  let seen = near(&screen)
    .into_iter()
    .find(|id| screen.in_view(id))
    .expect("one is in view");
  screen.until("the one in view is there", |screen| !waits(screen, &seen));
}

#[test]
fn small_pictures_by_the_hundred_are_looked_up_a_few_at_a_time_and_only_near_the_view() {
  let stage = with(with_many(300, &picture_of(1600, 1000, [230, 236, 248])));
  let held = stage.holds(|ask| matches!(ask, Ask::Picture { .. }));
  let mut screen = opened(&stage);
  screen.awaits("Page 300 is right.");
  screen.until("the first are asked for", |_| asked(&stage) >= 3);
  screen.settle();
  assert_eq!(asked(&stage), 3);
  drop(held);
  let line = step(&mut screen, "Read 300.png");
  are_there(&mut screen, &line, 1);
  all_near_are_there(&mut screen);
  let near = near(&screen).len();
  assert!(near < 60, "{near} are built");
  assert!(asked(&stage) <= near);

  let before = asked(&stage);
  screen.click_text("Page 300 is right.");
  screen.key("Home");
  let first = step(&mut screen, "Read 1.png");
  are_there(&mut screen, &first, 1);
  all_near_are_there(&mut screen);
  assert!(asked(&stage) < before + 60, "those on the way are not looked at");
  screen.key("End");
  screen.awaits("Page 300 is right.");
  are_there(&mut screen, &line, 1);
  all_near_are_there(&mut screen);
  let names = stage.asked(|ask| match ask {
    Ask::Picture { name, .. } => Some(name.clone()),
    _ => None,
  });
  let once: HashSet<_> = names.iter().collect();
  assert_eq!(names.len(), once.len(), "small as they are, they are still there");
}

#[test]
fn small_pictures_right_below_each_other_do_not_overlap() {
  let mut chat = begun();
  chat.uses("t", "read_file", json!({"path": "a.rs"}), "text");
  reads(&mut chat, [1]);
  for (id, number) in [("one", 2), ("two", 3)] {
    // Each of these has a line of its own.
    let arguments = json!({"chat": 7, "picture": format!("{number}.png")});
    looks(&mut chat, id, "chat_history", arguments, vec![page(number)]);
  }
  let stage = with(ended(chat));
  let mut screen = opened(&stage);
  screen.settle();
  let whole = |id: &String| id["step-".len()..].parse::<u64>().is_ok() || id.ends_with("-more");
  let lines: Vec<_> = screen.ids("step-").into_iter().filter(whole).collect();
  assert_eq!(lines.len(), 3, "{lines:?}");
  let mut tiles = Vec::new();
  for line in &lines {
    let tile = are_there(&mut screen, line, 1).remove(0);
    tiles.push(screen.bounds(&tile));
  }
  for pair in tiles.windows(2) {
    assert_eq!(pair[0].height, HIGH);
    assert!(pair[0].y + pair[0].height <= pair[1].y, "{tiles:?}");
  }
}

#[test]
fn small_pictures_that_join_a_line_leave_it_as_high_as_it_was() {
  let mut chat = begun();
  chat.uses("t", "read_file", json!({"path": "a.rs"}), "text");
  chat.calls("slow", "read_file", json!({"path": "slow.png"}));
  chat.text("Meanwhile this.");
  chat.ends_at(scene::now());
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.settle();
  let line = step(&mut screen, "a.rs");
  let (stood, work) = (screen.bounds(&line), screen.bounds("at-work"));
  stage.chat(CSV, |chat| brings(chat, "slow", vec![page(1)]));
  let line = step(&mut screen, "Explored 2 files");
  let tiles = are_there(&mut screen, &line, 1);
  let joined = screen.bounds(&line);
  assert_eq!((joined.y, joined.height), (stood.y, stood.height));
  assert_eq!(screen.bounds("at-work"), work);
  let tile = screen.bounds(&tiles[0]);
  assert_eq!(tile.height, HIGH);
  assert_eq!(tile.y + HIGH / 2.0, joined.y + joined.height / 2.0);
  screen.picture("small-pictures-in-a-joined-line");
  for y in [tile.y + 1.0, tile.y + HIGH - 2.0] {
    screen.click_at(tile.x + 8.0, y, MouseButton::Left, 1);
    screen.awaits_id("picture-over");
    screen.key("Escape");
    screen.settle();
    assert!(!screen.is_there("picture-over"));
  }
}

#[test]
fn small_pictures_that_join_a_line_do_not_move_the_words_one_reads_below_it() {
  let mut chat = begun();
  chat.text(&"A line that fills the chat.\n\n".repeat(40));
  chat.said("And these?");
  chat.begins(&scene::codex());
  reads(&mut chat, [1, 2]);
  let thought: String = (0..60).map(|number| format!("Clue {number} is a line.\n\n")).collect();
  chat.step(Step::Thought(thought));
  chat.ends_at(scene::now());
  let stage = with(chat);
  let mut screen = opened(&stage);
  screen.awaits("Clue 59 ");
  screen.settle();
  let words = screen.ids("step-").into_iter().find(|id| id.ends_with("-words-0"));
  let words = words.expect("the first part of the thought is built");
  let into = screen.bounds(&words).y - screen.bounds("lines").y + 60.0;
  screen.scroll("lines", into);
  screen.settle();
  let (view, stood) = (screen.bounds("lines"), screen.bounds(&words));
  assert!(stood.y < view.y && stood.y + stood.height > view.y);
  screen.hold_still();
  // The bounds are those after the frame, and it can have been drawn elsewhere.
  let letters = |screen: &Screen<'_>| {
    let list = screen.drawn();
    let all = list.glyphs.iter().map(|glyph| (glyph.x, glyph.y));
    let is_read = |(x, y): &(f32, f32)| {
      (stood.x..stood.x + stood.width).contains(x) && (view.y..view.y + view.height / 2.0).contains(y)
    };
    all.filter(is_read).collect::<Vec<_>>()
  };
  let read = letters(&screen);
  assert!(!read.is_empty());
  stage.chat(CSV, |chat| chat.text("Found it."));
  for _ in 0..3 {
    stage.backstage.settle();
    screen.turn();
    assert_eq!(screen.bounds(&words).y, stood.y);
    assert_eq!(letters(&screen), read);
  }
  screen.settle();
  assert_eq!(screen.bounds(&words).y, stood.y);
  let line = step(&mut screen, "Explored 2 files");
  are_there(&mut screen, &line, 2);
  let [line, held] = [&line, &words].map(|id| screen.bounds(id));
  assert_eq!(held.y - line.y - line.height, 12.0);
}

fn joined(chat: &mut Conversation) {
  chat.uses("t", "read_file", json!({"path": "a.rs"}), "text");
  reads(chat, [1, 2]);
}

/// Bounds know of no clip.
#[track_caller]
fn is_painted_whole(screen: &Screen<'_>, tile: ElementRect, scale: f32) {
  let [x, y, wide, high] = [tile.x, tile.y, tile.width, tile.height].map(|side| side * scale);
  let is_it = |own: [f32; 4]| {
    let sides = own.iter().zip([x, y, wide, high]);
    sides.into_iter().all(|(own, side)| (own - side).abs() < 1.0)
  };
  let list = screen.drawn();
  let rects = list
    .rects
    .iter()
    .map(|rect| ([rect.x, rect.y, rect.width, rect.height], &rect.clip));
  let images = list
    .images
    .iter()
    .map(|image| ([image.x, image.y, image.width, image.height], &image.clip));
  let clips: Vec<_> = rects.chain(images).filter(|(own, _)| is_it(*own)).collect();
  assert!(!clips.is_empty(), "nothing is painted at {tile:?}");
  for ([_, top, _, high], clip) in clips {
    let is_whole = !clip.active || clip.y <= top && clip.y + clip.height >= top + high;
    assert!(is_whole, "{tile:?} is cut by {clip:?}");
  }
}

#[track_caller]
fn stands_whole(chat: &Conversation, name: &str, next: &str, apart: f32) {
  for scale in [1.0, 1.5] {
    let stage = with(chat.clone());
    let mut screen = opened(&stage);
    if chat.is_helping(1) {
      screen.desk.side.open(Pane::Helpers { helper: Some(1) });
    }
    screen.scale(scale);
    let line = step(&mut screen, "Explored 3 files");
    let tiles = are_there(&mut screen, &line, 2);
    let place = screen.bounds(&line);
    let others = screen.ids(next).into_iter().map(|id| screen.bounds(&id));
    let below = others.filter(|other| other.y > place.y && other.x + other.width > place.x);
    let next = below.map(|other| other.y).reduce(f32::min);
    let next = next.expect("something stands below");
    let stands = next - place.y - place.height;
    // At 150 % lurq puts it on a whole pixel.
    assert!((stands - apart).abs() < 0.5, "{name} at {scale}: {stands}");
    screen.picture(&format!("{name}-{scale}"));
    let tiles = tiles.iter().map(|tile| screen.bounds(tile)).collect::<Vec<_>>();
    screen.hold_still();
    for tile in tiles {
      assert_eq!((place.height, tile.height), (20.0, HIGH));
      is_painted_whole(&screen, tile, scale);
    }
  }
}

#[test]
fn small_pictures_in_a_joined_line_are_whole_at_the_end_of_a_chat() {
  let mut chat = begun();
  joined(&mut chat);
  stands_whole(&ended(chat), "small-pictures-at-the-end", "under-", 12.0);
}

#[test]
fn small_pictures_in_a_joined_line_are_whole_above_a_text() {
  let mut chat = begun();
  joined(&mut chat);
  chat.text("All are right.");
  stands_whole(&chat, "small-pictures-above-a-text", "reply-", 12.0);
}

#[test]
fn small_pictures_in_a_joined_line_are_whole_above_the_reason_of_an_end() {
  let mut chat = begun();
  joined(&mut chat);
  chat.ends(Ended::Stopped);
  chat.ends_at(scene::now());
  stands_whole(&chat, "small-pictures-above-a-reason", "under-", 10.0);
}

#[test]
fn small_pictures_in_a_joined_line_are_whole_above_an_approval() {
  let mut chat = begun();
  chat.text(&"A line that fills the chat.\n\n".repeat(40));
  joined(&mut chat);
  let call = ToolCall {
    id: "run".to_owned(),
    tool: "run_command".to_owned(),
    arguments: json!({"command": "cargo test"}),
  };
  chat.step(Step::ToolCall(call.clone()));
  chat.asks(who("Codex"), scene::runs(call, "cargo test", false));
  chat.ends_at(scene::now());
  stands_whole(&chat, "small-pictures-above-an-approval", "approval", 40.0);
}

#[test]
fn small_pictures_in_a_joined_line_are_whole_in_the_pane_of_a_helper() {
  let mut chat = scene::csv(Far::Delegated);
  chat.as_helper(1, |chat| {
    joined(chat);
    chat.text("All are right.");
  });
  stands_whole(&chat, "small-pictures-joined-in-a-pane", "reply-", 12.0);
}
