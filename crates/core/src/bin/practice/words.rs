//! `docs/practice.md` says the same to whoever tries the window.

use std::time::Duration;

use serde_json::json;
use simpleharness_core::agent::AgentError;

use super::scene::Scene;
use super::told::{Mail, first_word, in_short, mail};

mod chats;
mod commands;
mod faults;
mod files;
mod goal;
mod helpers;
mod later;
mod looking_back;
pub mod programs;
mod steps;
mod together;
mod web;

const FIRST_WEEK: u32 = 24;

const LONG_SUGGESTION: &str = "think about the ferry at 19:05 that is missing on the page, and say in which of the files it gets \
                               lost before you change anything";

pub const WORDS: [(&str, &str); 65] = [
  (
    "read",
    "looks through the project and reads some files, a picture too if there is one",
  ),
  ("edit", "changes a file and writes another one"),
  ("cleanup", "writes a temporary file and deletes it with a command"),
  ("commit", "writes into a file and commits all that is changed, with git"),
  (
    "project",
    "writes into a file of the project's own folder, which asks you if the chat works in a worktree",
  ),
  (
    "worktree",
    "makes a worktree beside the chat, changes a file in it, and deletes it, which asks you first",
  ),
  (
    "worktrees",
    "makes two worktrees beside the chat, and deletes one of them; the next time it deletes both",
  ),
  ("tally", "finds and uses the /tally command to count lines of code"),
  ("command", "runs a command whose tests pass"),
  ("long", "runs a command of thirty lines"),
  (
    "secret",
    "runs a command with the secret FERRY_API_KEY, which prints it",
  ),
  ("failing", "runs a command in which a test fails"),
  (
    "background",
    "starts a command that goes on for five minutes when the answer is over",
  ),
  (
    "wait",
    "waits for a command of ten minutes: steer meanwhile, and it goes on in the background",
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
  (
    "terminal",
    "reads your terminal and types a command there, which asks you first; open it before that",
  ),
  ("outside", "reads a file outside of the project"),
  ("question", "asks you one question"),
  ("questions", "asks you three, one of them with several answers"),
  ("plan", "works along a plan of ten steps"),
  (
    "steps",
    "takes thirty-one steps, short and long ones and three commands given together, and thinks aloud between them",
  ),
  (
    "propose",
    "shows you a plan, changes it as you say, and carries it out after your yes",
  ),
  ("delegate", "gives a task to another agent, which runs a command"),
  (
    "pair",
    "gives two tasks away at once, waits for both, and has each answer as soon as it is there",
  ),
  (
    "helpers",
    "gives three tasks away in the background, each in a worktree of its own, and goes on when one is done",
  ),
  (
    "crowd",
    "gives ten tasks away in the background: four wait for a place, one asks you, one fails, and one meets its limit",
  ),
  (
    "tell",
    "gives a task away in the background, and writes to that helper while it works",
  ),
  (
    "ask",
    "gives a task to a helper that has a question, waits for it, and answers",
  ),
  (
    "ask-later",
    "gives the same task away in the background, ends its turn, and gets another one for the question",
  ),
  ("doubt", "as a helper, asks the agent that it works for, and waits"),
  ("chats", "lists the chats of the project"),
  ("write", "writes to the other chat in which somebody has worked last"),
  (
    "talk",
    "writes to that chat, and both answer each other until they need you",
  ),
  ("hold", "keeps a file for this chat, so that no other one can change it"),
  ("release", "releases that file"),
  ("suggest", "suggests a new chat with a task of its own"),
  ("work-review", "asks the Work account of Claude Code for a review"),
  ("astra", "asks Codex for a review with GPT-6.3-Astra and high effort"),
  ("review", "has another agent review the project, which can only read"),
  (
    "later",
    "plans a message to itself in two minutes, and one that comes again every five minutes",
  ),
  ("lookup", "searches all that was said in this chat for a word"),
  ("reread", "reads the first messages of this chat, word for word"),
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
  (
    "computer",
    "uses a program of this PC: looks at it, asks for your mouse, and marks a parcel as paid",
  ),
  (
    "programs",
    "wants to use one program after the other: one that reaches far, one of an unknown maker, and one that nobody may use",
  ),
  ("search", "searches the web and reads what it found"),
  ("server", "uses the tools of the MCP servers"),
  ("broken", "fails in the middle of the work"),
  ("limit", "meets the limit of its account"),
  (
    "silent",
    "gets no answer from its model, and tries again for two minutes",
  ),
  ("think", "thinks aloud, then answers"),
  ("ponder", "thinks in silence, then answers"),
  ("slow", "answers word by word, for half a minute"),
  (
    "next",
    "answers at once, and what it suggests as your next message is long",
  ),
  (
    "full",
    "sums up the older part of the chat for itself, quicker than the app, which then writes the memory",
  ),
  (
    "fill",
    "has nearly no room left, so the app writes the memory in the middle of the turn, which goes on",
  ),
  ("much", "makes a chat of thousands of entries"),
  ("reach", "takes a step towards a goal, which is reached after the third"),
  ("onward", "takes a step towards a goal that is far away"),
  ("stuck", "gets no nearer to a goal, for the same test fails each time"),
];

/// `goes_on` if some of it was done before, and cut off.
pub async fn act(word: &str, scene: &mut Scene<'_>, goes_on: bool) -> Result<(), AgentError> {
  match word {
    "read" => files::read(scene).await,
    "cleanup" => files::cleanup(scene).await,
    "edit" => files::edit(scene).await,
    "commit" => commands::commit(scene).await,
    "project" => files::of_project(scene).await,
    "worktree" => files::in_a_worktree(scene).await,
    "worktrees" => files::in_two_worktrees(scene).await,
    "command" => commands::passing(scene).await,
    "long" => commands::long(scene).await,
    "secret" => commands::secret(scene).await,
    "failing" => commands::failing(scene).await,
    "background" => commands::background(scene).await,
    "wait" => commands::wait(scene).await,
    "tests" => commands::tests(scene).await,
    "serve" => commands::serve(scene).await,
    "weeks" => commands::week(scene, FIRST_WEEK).await,
    "terminal" => commands::in_terminal(scene).await,
    "outside" => files::outside(scene).await,
    "question" => together::question(scene).await,
    "questions" => together::questions(scene).await,
    "plan" => together::plan(scene).await,
    "steps" => steps::take(scene).await,
    "propose" => together::propose(scene).await,
    "delegate" => helpers::delegate(scene).await,
    "pair" => helpers::pair(scene).await,
    "helpers" => helpers::in_worktrees(scene).await,
    "crowd" => helpers::crowd(scene).await,
    "tell" => helpers::tell(scene).await,
    "ask" => helpers::ask(scene).await,
    "ask-later" => helpers::ask_later(scene).await,
    "doubt" => helpers::doubt(scene).await,
    "chats" => chats::list(scene).await,
    "write" | "talk" => chats::write(scene, word).await,
    "hold" => chats::hold(scene).await,
    "release" => chats::release(scene).await,
    "suggest" => chats::suggest(scene).await,
    "review" | "astra" | "work-review" => helpers::review(scene, word).await,
    "tally" => {
      let query = json!({"query":"use_command"});
      if scene.try_to("find_tools", query).await.is_some() {
        let call = json!({"name":"use_command","arguments":{"name":"tally"}});
        if let Some(lines) = scene.try_to("call_tool", call).await {
          scene.say(&lines).await;
        }
      }
    }
    "later" => later::later(scene).await,
    "lookup" => looking_back::search(scene).await,
    "reread" => looking_back::read(scene).await,
    "page" => web::page(scene).await,
    "browser" => web::browser(scene).await,
    "link" => web::link(scene).await,
    "pane" => web::pane(scene).await,
    "computer" => programs::parcel(scene).await,
    "programs" => programs::others(scene).await,
    "search" => web::search(scene).await,
    "server" => web::server(scene).await,
    "next" => {
      scene
        .say("Five seconds after this the empty message box has a suggestion of two lines.")
        .await;
    }
    "think" | "ponder" => {
      if word == "think" {
        scene.aloud().await;
      } else {
        scene.think(Duration::from_secs(8)).await;
      }
      scene.say("I would skip blank lines before parsing each row.").await;
    }
    "slow" => faults::slow(scene).await,
    "full" => faults::full(scene).await,
    "fill" => faults::fill(scene, goes_on).await,
    "much" => faults::much(scene).await,
    "reach" | "onward" | "stuck" => goal::work(scene, word, !goes_on).await,
    // Of these one sees the second half as well: who tries again gets an answer.
    "broken" | "limit" | "silent" if goes_on => scene.say("This time it went well, and I am done.").await,
    "broken" => return faults::broken(scene).await,
    "limit" => return faults::limit(scene).await,
    "silent" => return faults::silent(scene).await,
    _ => scene.say(&list()).await,
  }
  Ok(())
}

pub async fn judge(scene: &mut Scene<'_>, chat: &str) {
  goal::judge(scene, chat).await;
}

pub async fn go_on(word: &str, scene: &mut Scene<'_>, by_app: &str) -> Result<(), AgentError> {
  let short = in_short(by_app);
  scene.say(&format!("The app has told me this:\n\n{short}")).await;
  let all = mail(by_app);
  if !all.is_empty() {
    for mail in all {
      match mail {
        Mail::Question { helper, .. } => _ = helpers::answer(scene, helper).await,
        Mail::Chat { chat, text } => chats::has_written(scene, chat, text).await,
        Mail::Task(text) => act(&first_word(text), scene, false).await?,
        Mail::Agent(_) => {}
      }
    }
    return Ok(());
  }
  match word {
    "tests" => commands::tests_are_over(scene, by_app).await,
    "weeks" => commands::next_week(scene, by_app).await,
    "helpers" | "crowd" | "tell" | "ask-later" => helpers::look(scene).await,
    "reach" | "onward" | "stuck" => goal::work(scene, word, false).await,
    _ => scene.say("I have nothing to do for it.").await,
  }
  Ok(())
}

pub async fn plan_first(word: &str, scene: &mut Scene<'_>, goes_on: bool) -> Result<(), AgentError> {
  if WORDS.iter().any(|(known, _)| *known == word) {
    return act(word, scene, goes_on).await;
  }
  together::propose(scene).await;
  Ok(())
}

pub async fn write_memory(scene: &mut Scene<'_>, keep: &str, last_word: &str) -> Result<(), AgentError> {
  match first_word(keep).as_str() {
    "limit" => return faults::is_at_limit(scene),
    "broken" => return faults::gives_up(scene),
    "nothing" => return Ok(()),
    "tools" => {
      for _ in 0..20 {
        scene.call("list_files", json!({})).await;
      }
      return Ok(());
    }
    "slow" => scene.think(Duration::from_secs(30)).await,
    _ => scene.think(Duration::from_secs(4)).await,
  }
  let kept = match keep {
    "" => "Nothing was said about what to keep.".to_owned(),
    keep => format!("To be kept: {keep}"),
  };
  let memory = format!(
    "## Decided\nThe user practises with me. {kept}\n\n## Did not work\nNothing yet.\n\n## Found out\nNothing leaves this \
     computer.\n\n## Where the work stands\nThe last word that I acted on was `{last_word}`."
  );
  scene.say(&memory).await;
  Ok(())
}

pub async fn suggest(scene: &mut Scene<'_>, last_word: &str) {
  scene.think(Duration::from_secs(1)).await;
  let words = match last_word {
    "next" => LONG_SUGGESTION,
    // The one behind it in the list, so that Tab and Enter lead through all of them.
    last => {
      let behind = WORDS.iter().skip_while(|(word, _)| *word != last).nth(1);
      behind.map_or(WORDS[0].0, |(word, _)| word)
    }
  };
  scene.say(words).await;
}

fn list() -> String {
  let words = WORDS.map(|(word, does)| format!("- `{word}` {does}\n")).concat();
  format!(
    "I only practise: nobody is asked, and nothing leaves this computer. The first word of your message says what I \
     do.\n\n{words}\nWhat you pick with `/` I repeat, and with `/plan` the word behind it says what I do. Anything else brings \
     this list."
  )
}
