mod card;
mod known;
mod menus;
mod page;
mod under_box;

use simpleharness_link::messages::With;

use crate::support::scene::{self, CLAUDE, CSV, Far};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::world::World;

const REVIEW: &str = "Run the tests and review the change.";

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  let chat = screen.desk.known.shown().get_untracked();
  chat.draft.text.set(REVIEW.to_owned());
  goes_on_with(&mut screen, CLAUDE, None);
  screen
}

/// As the chat stands in the drawings.
fn before_the_review(world: World) -> World {
  World {
    chats: scene::world_with(scene::csv(Far::Fixed)).chats,
    ..world
  }
}

fn goes_on_with(screen: &mut Screen<'_>, account: &str, model: Option<&str>) {
  let chat = screen.desk.known.shown().get_untracked();
  chat.chosen.set(Some(With {
    account: account.to_owned(),
    model: model.map(str::to_owned),
    effort: None,
  }));
  screen.settle();
}

/// Without the symbols, which are letters of a font of their own.
fn text_of(screen: &Screen<'_>, id: &str) -> String {
  let is_symbol = |char| ('\u{e000}'..='\u{f8ff}').contains(&char);
  let text = screen.text(id).replace(is_symbol, "");
  text.split_whitespace().collect::<Vec<_>>().join(" ")
}

fn rows(screen: &Screen<'_>, of: &str) -> Vec<String> {
  let rows = (0..).map(|at| format!("{of}-{at}"));
  let rows = rows.take_while(|id| screen.is_there(id));
  rows.map(|id| text_of(screen, &id)).collect()
}
