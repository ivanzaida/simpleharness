use simpleharness::place::Pane;
use simpleharness_link::settings::Theme;

use super::{chooses, in_a_new_chat, opened, says, uncommitted};
use crate::support::helping::{WINTER, in_a_worktree, side_by_side};
use crate::support::scene::FERRY_TIMES;
use crate::support::screen::{SIZE, Screen};
use crate::support::stage::Stage;

const PARTS: [&str; 5] = [
  "page",
  "place-of-sidebar",
  "place-of-details",
  "place-of-panes",
  "places-menu",
];
const NARROW: (u32, u32) = (900, 600);

fn looks(screen: &mut Screen<'_>, name: &str) {
  for (theme, light) in [(Theme::Dark, ""), (Theme::Light, "-light")] {
    screen.stage.change(|world| world.settings.general.theme = theme);
    screen.settle();
    for ((width, height), narrow) in [(SIZE, ""), (NARROW, "-narrow")] {
      for (factor, large) in [(1.0, ""), (1.5, "-150")] {
        screen.scale(factor);
        screen.resize((width as f32 * factor) as u32, (height as f32 * factor) as u32);
        screen.settle();
        screen.picture(&format!("{name}{narrow}{large}{light}"));
        for part in PARTS {
          if screen.is_there(part) {
            assert_eq!(screen.sticks_out_of(part), [""; 0], "{part} of {name}{narrow}{large}");
          }
        }
      }
    }
  }
}

#[test]
fn worktrees_drawn_a_new_chat() {
  let stage = Stage::with(uncommitted(3));
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  screen.click("message-text");
  screen.write("The timetable import loses the last row of some CSV files. Find out why, fix it and add tests.");
  screen.click("under-box-works");
  screen.awaits_id("places-menu");
  screen.hover("in-worktree");
  looks(&mut screen, "worktree-new-chat");
}

#[test]
fn worktrees_drawn_a_chat_in_one() {
  let stage = Stage::with(in_a_worktree());
  let mut screen = opened(&stage);
  screen.until("somebody has looked", |screen| {
    says(screen, "branch").ends_with("2 commits")
  });
  screen.scroll("lines", 9000.0);
  looks(&mut screen, "worktree-chat");
  screen.click("title-bar-details");
  looks(&mut screen, "worktree-chat-details-closed");
}

#[test]
fn worktrees_drawn_helpers_side_by_side() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  screen.desk.side.open(Pane::Helpers { helper: Some(WINTER) });
  screen.until("somebody has looked", |screen| {
    says(screen, "branch-of-2").contains("2 commits")
  });
  looks(&mut screen, "helpers-side-by-side");
  screen.desk.side.pin(&Pane::Helpers { helper: Some(WINTER) }, true);
  screen.desk.side.open(Pane::Changes { file: None });
  looks(&mut screen, "helpers-side-by-side-pinned");
}

#[test]
fn worktrees_drawn_while_one_is_made() {
  let stage = Stage::drawn();
  let mut screen = in_a_new_chat(&stage, FERRY_TIMES);
  chooses(&mut screen, "in-worktree");
  super::sends(&mut screen, "Fix the lost row.");
  super::is_being_made(&mut screen);
  looks(&mut screen, "worktree-being-made");
}
