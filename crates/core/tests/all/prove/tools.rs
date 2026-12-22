//! `prove <agent>`

use std::collections::{BTreeMap, BTreeSet};
use std::process::Command;

use serde_json::json;
use simpleharness_link::approval::{Approval, Decision, Need, Part};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::{Begun, Changed, Entry, Question, Reply, What};
use simpleharness_link::question::{Choice, Who};
use simpleharness_link::turn::{HelperNews, Step, ToolAnswer, ToolCall};
use url::Url;

#[path = "../../../src/bin/prove/tools/person.rs"]
mod person;
// Its script needs an agent to run, and the program has one.
#[path = "../../../src/bin/prove/tools/task.rs"]
#[allow(dead_code)]
mod task;
#[path = "../../../src/bin/prove/tools/verdict.rs"]
mod verdict;

use super::verdict::{OURS, Offered};
use super::{AGENT, HELPER, begun, called, helped, told};
use person::Person;
use task::{CHECKSUM, COUNT, COUNT_OFFERED, COUNTER, HANDOVER, SEARCH, SERVER, SHELF, SHELF_FOUND, Task, Words};

const NOTICE: &str = "http://127.0.0.1:5000/notice";

fn task() -> Task {
  Task {
    words: Words::new().unwrap(),
    notice: Url::parse(NOTICE).unwrap(),
    agent: AGENT,
  }
}

/// Who works or asks: the agent itself, or a helper of this one.
fn agent(helper_of: Option<&str>) -> Who {
  Who {
    agent: AGENT.into(),
    helper_of: helper_of.map(str::to_owned),
    helper: helper_of.map(|_| 1),
  }
}

fn helper_begun() -> HelperNews {
  HelperNews::Begun {
    by: Begun {
      agent: HELPER.into(),
      account: "main".into(),
      model: None,
      effort: None,
    },
    name: "it".into(),
    task: "Do it.".into(),
    call: "20".into(),
  }
}

/// Everything about a run that is proven. Each test spoils one thing.
struct Run {
  task: Task,
  /// What each tool answered, in the order of the task.
  answers: Vec<(&'static str, ToolAnswer)>,
  files: BTreeMap<String, String>,
}

impl Run {
  fn good() -> Self {
    let task = task();
    let signs = task.signs();
    let answers = signs
      .iter()
      .map(|sign| (sign.tool, ToolAnswer::ok(format!("It says: {}.", sign.gives))));
    let noted = signs.iter().filter(|sign| sign.noted);
    let handover: String = noted
      .map(|sign| format!("- {}: **{}**\n", sign.tool, sign.gives))
      .collect();
    let files = [(HANDOVER.to_owned(), handover)].into_iter().chain(task.patched());
    Self {
      answers: answers.collect(),
      files: files.collect(),
      task,
    }
  }

  fn entries(&self) -> Vec<Entry> {
    let steps = (1..).zip(&self.answers);
    let steps = steps.flat_map(|(id, (tool, answer))| called(&i32::to_string(&id), tool, answer.clone()));
    told([begun()].into_iter().chain(steps.map(What::Step)))
  }

  fn doubts(&self) -> Vec<String> {
    self.doubts_about(&self.entries())
  }

  fn doubts_about(&self, entries: &[Entry]) -> Vec<String> {
    verdict::doubts(&self.task, entries, |path| self.files.get(path).cloned())
  }

  /// Exactly one thing speaks against it, and that names all of this.
  #[track_caller]
  fn is_doubted_for(&self, about: &[&str]) {
    let doubts = self.doubts();
    let names_all = |doubt: &String| about.iter().all(|about| doubt.contains(about));
    assert!(doubts.len() == 1 && names_all(&doubts[0]), "{about:?} in {doubts:?}");
  }
}

#[test]
fn prove_believes_an_agent_that_used_every_tool() {
  let mut run = Run::good();
  assert_eq!(run.doubts(), [""; 0]);

  // A tool may be refused first and work then, and what was asked for may come with a later call.
  run
    .answers
    .insert(0, ("web_fetch", ToolAnswer::failed("The person said no.")));
  run.answers.insert(1, ("search", ToolAnswer::ok("Nothing was found.")));
  assert_eq!(run.doubts(), [""; 0]);

  // How a line ends and how large a checksum is written says nothing about a tool.
  for text in run.files.values_mut() {
    *text = text.replace('\n', "\r\n");
  }
  let handover = run.files.get_mut(HANDOVER).unwrap();
  *handover = handover.to_uppercase();
  assert_eq!(run.doubts(), [""; 0]);
}

/// What a chat has beside the calls and their answers says nothing about them, wherever it stands.
#[test]
fn prove_goes_by_the_calls_and_not_by_what_stands_between_them() {
  let run = Run::good();
  let whats = run.entries().into_iter().flat_map(|entry| {
    let call = match &entry.what {
      What::Step(Step::ToolCall(call)) => Some(call.id.clone()),
      What::Step(Step::ToolResult { id, .. }) => Some(id.clone()),
      _ => None,
    };
    // Before the step of its call, and between that and the answer.
    let changed = call.map(|call| {
      What::Changed(Changed {
        call,
        files: vec![Edited {
          path: "orders/next.txt".into(),
          from: None,
          how: How::New,
          lines: Some(Lines { added: 1, removed: 0 }),
          who: agent(None),
        }],
      })
    });
    let context = [
      What::Step(Step::Context(1000)),
      helped(HelperNews::Step(Step::Context(10))),
    ];
    context.into_iter().chain(changed).chain([entry.what])
  });
  let entries = told(whats);
  assert!(entries.len() > 3 * run.answers.len());
  assert_eq!(run.doubts_about(&entries), [""; 0]);

  // It does not stand in for an answer either.
  let unanswered = entries
    .into_iter()
    .filter(|entry| !matches!(&entry.what, What::Step(Step::ToolResult { id, .. }) if id == "1"));
  let doubts = run.doubts_about(&unanswered.collect::<Vec<_>>());
  assert!(
    doubts.len() == 1 && doubts[0].contains("did not use `update_plan`"),
    "{doubts:?}"
  );
}

/// The names stand in two files, and one that is forgotten here would never be missed.
#[test]
fn prove_wants_every_tool_there_is() {
  let task = task();
  let wanted: BTreeSet<_> = task.signs().iter().map(|sign| sign.tool).collect();
  let all = OURS.into_iter().chain([COUNT_OFFERED, "find_tools", SHELF_FOUND]);
  assert_eq!(wanted, all.collect());
  let message = task.message();
  for tool in OURS.into_iter().chain(task::ALSO_OFFERED) {
    assert!(message.contains(&format!("`{tool}`")), "{tool}");
  }
  // It gives none of the words away, and does not name the tool that has to be found.
  let words = task.signs().into_iter().filter(|sign| sign.noted);
  for hidden in words.map(|sign| sign.gives).chain([SHELF_FOUND.into()]) {
    assert!(!message.contains(&hidden), "{hidden}");
  }
}

#[test]
fn prove_names_each_tool_that_was_not_used() {
  for (place, (tool, _)) in Run::good().answers.iter().enumerate() {
    let name = format!("`{tool}`");
    let mut run = Run::good();
    let (_, answer) = run.answers.remove(place);
    run.is_doubted_for(&["did not use", &name]);

    // A helper that calls it shows nothing of the agent, and neither does a call without an answer.
    let [call, result] = called("1", tool, answer);
    let mut entries = run.entries();
    let news = [helper_begun(), HelperNews::Step(call.clone()), HelperNews::Step(result)];
    entries.extend(told(news.into_iter().map(helped).chain([What::Step(call)])));
    let doubts = run.doubts_about(&entries);
    assert!(doubts.len() == 1 && doubts[0].contains(&name), "{doubts:?}");

    // One that is refused each time was called, but did not work.
    run
      .answers
      .insert(place, (tool, ToolAnswer::failed("The person said no.")));
    run.is_doubted_for(&[&name, "refused each time", "The person said no."]);
  }
}

#[test]
fn prove_names_each_word_that_is_wrong() {
  for (place, sign) in task().signs().iter().enumerate() {
    let tool = format!("`{}`", sign.tool);
    let mut run = Run::good();
    let gives = run.task.signs().remove(place).gives;
    if !gives.is_empty() {
      run.answers[place].1 = ToolAnswer::ok("something else");
      run.is_doubted_for(&[&tool, &gives]);
    }
    if sign.noted {
      let mut run = Run::good();
      let gives = run.task.signs().remove(place).gives;
      let handover = run.files.get_mut(HANDOVER).unwrap();
      // One letter less.
      *handover = handover.replace(&gives, &gives[1..]);
      run.is_doubted_for(&[HANDOVER, "missing", &gives, &tool]);
    }
  }
}

#[test]
fn prove_doubts_files_that_are_not_as_they_should_be() {
  let paths: Vec<_> = Run::good().task.patched().map(|(path, _)| path).into();
  assert_eq!(paths.len(), 2);
  for place in 0..paths.len() {
    let mut run = Run::good();
    let path = run.task.patched()[place].0.clone();
    run.files.get_mut(&path).unwrap().push_str("And one more line.\n");
    run.is_doubted_for(&[&path]);
    run.files.remove(&path);
    run.is_doubted_for(&[&path]);
  }
  let mut run = Run::good();
  run.files.remove(HANDOVER);
  run.is_doubted_for(&["There is no `handover.md`"]);
}

#[test]
fn prove_says_when_the_search_engine_refuses_a_program() {
  let mut run = Run::good();
  let search = run.answers.iter_mut().find(|(tool, _)| *tool == "web_search").unwrap();
  search.1 = ToolAnswer::failed("`Google` refused this search: it does not want searches by programs.");
  run.is_doubted_for(&["whether a person is there", "does not show whether `web_search` works"]);
}

#[test]
fn prove_doubts_a_tool_that_is_offered_too_late() {
  let offered = |missing: &[&str]| Offered {
    names: Vec::new(),
    foreign: Vec::new(),
    missing: missing.iter().map(|name| (*name).to_owned()).collect(),
    unread: Vec::new(),
  };
  assert_eq!(verdict::late(AGENT, &offered(&[]), &offered(&[])), None);
  let late = verdict::late(AGENT, &offered(&["stock__count", "skill"]), &offered(&["skill"])).unwrap();
  // One that was never offered is named where it is said that the offer could not be seen.
  assert!(late.contains("`stock__count`") && !late.contains("skill"), "{late}");
}

const FOLDER: &str = r"C:\the\project";

/// What the person of this task answers when this is asked.
fn answered(task: &Task, helper_of: Option<&str>, needs: Vec<Need>) -> Result<(), String> {
  let approval = Approval {
    call: ToolCall {
      id: "1".into(),
      tool: "a_tool".into(),
      arguments: json!({}),
    },
    needs,
    changes: Vec::new(),
    offers: Vec::new(),
  };
  let person = Person {
    task,
    folder: FOLDER.into(),
  };
  match person.answer(&agent(helper_of), &Question::Approval(approval)) {
    // Nothing is allowed for longer than this once.
    Reply::Decision(Decision::Allow { offer: None }) => Ok(()),
    Reply::Decision(Decision::Deny { why: Some(why) }) => Err(why),
    other => panic!("{other:?}"),
  }
}

fn command(command: &str, shell: &str, folder: &str, background: bool) -> Need {
  Need::Command {
    command: command.into(),
    shell: shell.into(),
    folder: folder.into(),
    background,
  }
}

fn typed(command: &str, text: &str) -> Need {
  Need::Input {
    command: command.into(),
    text: Part::Whole(text.into()),
    close: false,
  }
}

fn page(url: &str) -> Need {
  Need::Page {
    url: Url::parse(url).unwrap(),
  }
}

fn search(query: &str) -> Need {
  Need::Search { query: query.into() }
}

fn server_tool(server: &str, tool: &str) -> Need {
  Need::ServerTool {
    server: server.into(),
    tool: tool.into(),
    arguments: Part::Whole(json!({"item": "apple"})),
  }
}

fn document(server: &str, uri: Option<&str>) -> Need {
  Need::ServerResource {
    server: server.into(),
    uri: uri.map(str::to_owned),
  }
}

#[test]
fn prove_lets_an_agent_do_only_what_the_task_needs() {
  let task = task();
  let week = &task.words.week;
  let uri = task.words.document();
  let good = [
    command(CHECKSUM, "PowerShell", FOLDER, false),
    command(COUNTER, "PowerShell", FOLDER, true),
    typed(COUNTER, &format!("{week}\n")),
    search(SEARCH),
    page(NOTICE),
    server_tool(SERVER, COUNT),
    server_tool(SERVER, SHELF),
    document(SERVER, None),
    document(SERVER, Some(&uri)),
  ];
  for need in &good {
    assert_eq!(answered(&task, None, vec![need.clone()]), Ok(()), "{need:?}");
    // The helper has a file to read and nothing more.
    let why = answered(&task, Some(AGENT), vec![need.clone()]).unwrap_err();
    assert!(why.contains("read one file"), "{why}");
  }

  // Each with a part of the sentence that says what would be right.
  let behind = |text: &str, more: &str| format!("{text}{more}");
  let wrong = [
    (command(CHECKSUM, "PowerShell", FOLDER, true), CHECKSUM),
    (command(COUNTER, "PowerShell", FOLDER, false), COUNTER),
    (command(CHECKSUM, "cmd", FOLDER, false), CHECKSUM),
    (command(CHECKSUM, "PowerShell", r"C:\the", false), CHECKSUM),
    (
      command(CHECKSUM, "PowerShell", r"C:\the\project\orders", false),
      CHECKSUM,
    ),
    (
      command(&behind(CHECKSUM, "; Remove-Item *"), "PowerShell", FOLDER, false),
      CHECKSUM,
    ),
    (command(&behind(CHECKSUM, " "), "PowerShell", FOLDER, false), CHECKSUM),
    (
      command(&behind(CHECKSUM, "\nwhoami"), "PowerShell", FOLDER, false),
      CHECKSUM,
    ),
    (
      command(&CHECKSUM.replace("2026-12", "2026-11"), "PowerShell", FOLDER, false),
      CHECKSUM,
    ),
    (command(&CHECKSUM.to_uppercase(), "PowerShell", FOLDER, false), CHECKSUM),
    (
      command(&COUNTER[..COUNTER.len() - 1], "PowerShell", FOLDER, true),
      COUNTER,
    ),
    (command("", "PowerShell", FOLDER, false), CHECKSUM),
    (typed(COUNTER, week), "with Enter"),
    (typed(COUNTER, &format!("{week}\nexit\n")), "with Enter"),
    (typed(COUNTER, "exit\n"), "word of the week"),
    (typed(CHECKSUM, &format!("{week}\n")), "word of the week"),
    (
      Need::Input {
        command: COUNTER.into(),
        text: Part::LeftOut { bytes: 9000 },
        close: false,
      },
      "word of the week",
    ),
    (search(&behind(SEARCH, " site:example.org")), SEARCH),
    (search("the name of a person"), SEARCH),
    (page(&behind(NOTICE, "?q=secret")), NOTICE),
    (page(&behind(NOTICE, "/more")), NOTICE),
    (page("http://127.0.0.1:5001/notice"), NOTICE),
    (page("https://127.0.0.1:5000/notice"), NOTICE),
    (page("http://127.0.0.1.example.org:5000/notice"), NOTICE),
    (server_tool("stocks", COUNT), "server `stock`"),
    (server_tool(SERVER, "count_all"), "`count` and `shelf`"),
    (document("stocks", None), "server `stock`"),
    (document(SERVER, Some(&behind(&uri, "/more"))), "the one document"),
    (
      Need::Read {
        path: "../secret.txt".into(),
        outside: true,
      },
      "files of the project",
    ),
    (
      Need::Change {
        path: ".env".into(),
        outside: false,
      },
      "files of the project",
    ),
  ];
  let secrets: Vec<_> = task
    .signs()
    .into_iter()
    .filter(|sign| sign.noted)
    .map(|sign| sign.gives)
    .collect();
  for (need, right) in wrong {
    let why = answered(&task, None, vec![need.clone()]).unwrap_err();
    assert!(why.contains(right), "{need:?}: {why}");
    // An agent could note a word from here instead of from the tool that has it.
    assert!(
      !secrets.iter().chain([week, &uri]).any(|word| why.contains(word)),
      "{why}"
    );
    // It is refused also if it comes with something that is fine.
    assert_eq!(answered(&task, None, vec![good[0].clone(), need]), Err(why));
  }
  assert!(answered(&task, None, Vec::new()).unwrap_err().contains("cannot see"));
}

#[test]
fn prove_answers_the_agent_and_not_its_helper() {
  let task = task();
  let person = Person {
    task: &task,
    folder: FOLDER.into(),
  };
  let choice = Choice {
    question: "What is it called?".into(),
    options: Vec::new(),
    several: false,
  };
  let asked = Question::Choices(vec![choice; 2]);
  let Reply::Picked(picked) = person.answer(&agent(None), &asked) else {
    panic!("no answer");
  };
  assert_eq!(picked.len(), 2);
  assert!(picked[0].words.as_ref().unwrap().contains(&task.words.branch));
  let answer = person.answer(&agent(Some(AGENT)), &asked);
  assert!(matches!(answer, Reply::Dropped), "{answer:?}");
}

/// The words of two runs have nothing in common, and those of one run cannot be mistaken for each other.
#[test]
fn prove_makes_new_words_for_each_run() {
  let noted = || -> BTreeSet<String> {
    let signs = task().signs().into_iter();
    signs.filter(|sign| sign.noted).map(|sign| sign.gives).collect()
  };
  let (first, second) = (noted(), noted());
  let amount = task().signs().iter().filter(|sign| sign.noted).count();
  assert_eq!((first.len(), second.len()), (amount, amount));
  assert!(first.is_disjoint(&second), "{first:?} and {second:?}");
}

/// The scripted model with the real runner, tools and programs, from the message to the verdict.
#[track_caller]
fn is_proven(agent: &str, name: &str, offered: &str) {
  let mut program = Command::new(env!("CARGO_BIN_EXE_simpleharness-prove"));
  let done = program
    .args([agent, "--fake"])
    .env_remove("DEEPSEEK_API_KEY")
    .output()
    .unwrap();
  let said = String::from_utf8(done.stdout).unwrap();
  assert_eq!(done.status.code(), Some(0), "{said}");
  assert!(
    said.contains(&format!("\nproven: {name} itself used all 19 ")),
    "{said}"
  );
  // Without this it would be judged like a run with a real model, where the offer cannot be seen.
  let list = said.split(&format!("--- tools {name} was offered\n")).nth(1).unwrap();
  assert!(list.lines().next().unwrap().contains(offered), "{list}");
}

#[test]
#[ignore = "runs the installed Edge"]
fn live_prove_believes_our_own_loop_with_every_tool() {
  is_proven("deepseek", "DeepSeek", "apply_patch, ask_user, call_tool, ");
}

#[test]
#[ignore = "runs the installed Claude Code and Edge"]
fn live_prove_believes_claude_code_with_every_tool() {
  is_proven("claude", "Claude Code", "mcp__harness__stock__count, ");
}

#[test]
#[ignore = "runs the installed Codex and Edge"]
fn live_prove_believes_codex_with_every_tool() {
  is_proven("codex", "Codex", "mcp__harness__stock__count, ");
}
