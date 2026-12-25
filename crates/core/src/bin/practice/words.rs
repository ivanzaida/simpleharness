//! `.claude/agents/tester.md` says the same to whoever tries the window.

use simpleharness_core::agent::AgentError;

use super::scene::Scene;
use super::told::in_short;

mod commands;
mod faults;
mod files;
mod later;
mod together;
mod web;

const FIRST_WEEK: u32 = 24;

pub const WORDS: [(&str, &str); 28] = [
  (
    "read",
    "looks through the project and reads some files, a picture too if there is one",
  ),
  ("edit", "changes a file and writes another one"),
  ("command", "runs a command whose tests pass"),
  ("long", "runs a command of thirty lines"),
  ("failing", "runs a command in which a test fails"),
  (
    "background",
    "starts a command that goes on for five minutes when the answer is over",
  ),
  (
    "tests",
    "runs tests in the background, ends the answer, and goes on when they are over",
  ),
  (
    "serve",
    "starts a server in the background, and goes on as soon as that prints that it listens",
  ),
  (
    "weeks",
    "starts one command after the other in the background, a new one whenever the last is over",
  ),
  ("outside", "reads a file outside of the project"),
  ("question", "asks you one question"),
  ("questions", "asks you three, one of them with several answers"),
  ("plan", "works along a plan of ten steps"),
  (
    "propose",
    "shows you a plan, changes it as you say, and carries it out after your yes",
  ),
  ("delegate", "gives a task to another agent, which runs a command"),
  (
    "later",
    "plans a message to itself in two minutes, and one that comes again every five minutes",
  ),
  ("page", "reads a page of the web"),
  (
    "browser",
    "uses a page in the browser: looks, writes, presses, and takes pictures",
  ),
  (
    "link",
    "follows a link in the browser to another site, looks there twice, and comes back",
  ),
  (
    "pane",
    "looks at a page out of sight, shows it beside the chat, presses there, and asks you to do something in it",
  ),
  ("search", "searches the web and reads what it found"),
  ("server", "uses the tools of the MCP servers"),
  ("broken", "fails in the middle of the work"),
  ("limit", "meets the limit of its account"),
  (
    "silent",
    "gets no answer from its model, and tries again for two minutes",
  ),
  ("slow", "answers word by word, for half a minute"),
  (
    "full",
    "has no more room, so it sums up the older part of the chat for itself, and goes on",
  ),
  ("much", "makes a chat of thousands of entries"),
];

/// `goes_on` if some of it was done before, and cut off.
pub async fn act(word: &str, scene: &mut Scene<'_>, goes_on: bool) -> Result<(), AgentError> {
  match word {
    "read" => files::read(scene).await,
    "edit" => files::edit(scene).await,
    "command" => commands::passing(scene).await,
    "long" => commands::long(scene).await,
    "failing" => commands::failing(scene).await,
    "background" => commands::background(scene).await,
    "tests" => commands::tests(scene).await,
    "serve" => commands::serve(scene).await,
    "weeks" => commands::week(scene, FIRST_WEEK).await,
    "outside" => files::outside(scene).await,
    "question" => together::question(scene).await,
    "questions" => together::questions(scene).await,
    "plan" => together::plan(scene).await,
    "propose" => together::propose(scene).await,
    "delegate" => together::delegate(scene).await,
    "later" => later::later(scene).await,
    "page" => web::page(scene).await,
    "browser" => web::browser(scene).await,
    "link" => web::link(scene).await,
    "pane" => web::pane(scene).await,
    "search" => web::search(scene).await,
    "server" => web::server(scene).await,
    "slow" => faults::slow(scene).await,
    "full" => faults::full(scene).await,
    "much" => faults::much(scene).await,
    // Of these one sees the second half as well: who tries again gets an answer.
    "broken" | "limit" | "silent" if goes_on => scene.say("This time it went well, and I am done.").await,
    "broken" => return faults::broken(scene).await,
    "limit" => return faults::limit(scene).await,
    "silent" => return faults::silent(scene).await,
    _ => scene.say(&list()).await,
  }
  Ok(())
}

pub async fn go_on(word: &str, scene: &mut Scene<'_>, by_app: &str) {
  let short = in_short(by_app);
  scene.say(&format!("The app has told me this:\n\n{short}")).await;
  match word {
    "tests" => commands::tests_are_over(scene, by_app).await,
    "weeks" => commands::next_week(scene, by_app).await,
    _ => scene.say("I have nothing to do for it.").await,
  }
}

fn list() -> String {
  let words = WORDS.map(|(word, does)| format!("- `{word}` {does}\n")).concat();
  format!(
    "I only practise: nobody is asked, and nothing leaves this computer. The first word of your message says what I \
     do.\n\n{words}\nAnything else brings this list."
  )
}
