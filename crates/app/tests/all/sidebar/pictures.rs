use simpleharness::sidebar::Sidebar;
use simpleharness_link::chat::{Now, Outcome};

use super::new_chat;
use crate::support::scene::{
  self, CSV, DUPLICATES, FERRY_TIMES, Far, LINKS, PARSER, ROUTES, claude, deepseek_flash, now, stands,
};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};

#[test]
fn sidebar_looks_as_drawn_beside_chats_and_without_them() {
  let stage = Stage::drawn();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(new_chat(FERRY_TIMES));
  screen.settle();
  screen.picture("sidebar-new-chat");
  screen.open(CSV);
  stage.chat(CSV, |chat| stands(chat, Now::Waiting, None));
  screen.settle();
  screen.picture("sidebar-question");
  drop(screen);

  let mut world = scene::world();
  world.seen.as_mut().unwrap().chats.remove(&PARSER);
  let stage = Stage::with(world);
  stage.chat(PARSER, |chat| stands(chat, Now::Idle, Some(Outcome::Interrupted)));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  screen.picture("sidebar-turn-interrupted");
  drop(screen);

  let stage = Stage::with(scene::world_with(scene::csv(Far::Delegated)));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  screen.picture("sidebar-agent-working");
  drop(screen);

  let mut world = scene::world();
  for chat in &mut world.chats {
    match chat.listed.id {
      CSV => {
        chat.said("Go on.");
        chat.begins(&claude());
      }
      ROUTES => {
        chat.said("Go on.");
        chat.begins(&deepseek_flash());
      }
      DUPLICATES => stands(chat, Now::Waiting, None),
      PARSER | LINKS => chat.listed.next_planned = Some(now() + 60 * 60 * 1000),
      _ => {}
    }
  }
  let stage = Stage::with(world);
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.settle();
  screen.picture("sidebar-agents-at-work");
  drop(screen);

  let stage = Stage::new();
  let mut screen = Screen::on(&stage);
  screen.settle();
  screen.picture("sidebar-first-start");
  drop(screen);

  let stage = Stage::drawn();
  stage.reach(Reach::Fails("There is no such file.".to_owned()));
  let mut screen = Screen::of(&stage, (268, 900), |ctx| ctx.mount::<Sidebar>(()));
  screen.settle();
  screen.picture("sidebar-runner-not-started");
}
