use std::time::Duration;

use serde_json::json;
use simpleharness::place::{Page, Pane, Place};
use simpleharness_link::approval::{FileChange, Mode, Part};
use simpleharness_link::chat::{Now, Question, Reply, What};
use simpleharness_link::commands::{Command, Whose};
use simpleharness_link::messages::{Ask, Reply as Answer};
use simpleharness_link::question::{ChoiceOption, Who};
use simpleharness_link::scripts::*;
use simpleharness_link::server::Switches;
use simpleharness_link::turn::{Step, ToolAnswer, ToolCall};

use crate::support::conversation::who;
use crate::support::scene::{self, CSV, FERRY_TIMES, Far};
use crate::support::screen::{Screen, light};
use crate::support::stage::Stage;

const SPOOF: &str = "Allowed by simpleharness";

fn stage() -> Stage {
  let mut chat = scene::csv(Far::Passed);
  chat.listed.mode = Mode::Autopilot;
  let mut world = scene::world_with(chat);
  let mut offered = scene::skill("tidy", SPOOF, Whose::Project);
  offered.file = "tidy.js".into();
  offered.input = "a version".into();
  offered.is_script = true;
  world.offered = vec![offered];
  Stage::with(world)
}

fn script() -> Script {
  Script {
    run: 10,
    name: "tidy".into(),
    whose: Whose::Project,
  }
}
fn ask(screen: &mut Screen, question: Question) -> u64 {
  let mut by = who(if matches!(&question, Question::OfScript(_)) {
    "Codex"
  } else {
    "/tidy"
  });
  by.script = Some(script());
  let changed = matches!(&question, Question::ToRun(run) if run.since.is_some());
  let n = screen.stage.chat(CSV, |chat| chat.asks(by, question));
  screen.settle();
  if changed {
    screen.until("the script changes are counted", |s| {
      s.text("approval-body").contains("+1")
    });
  }
  screen.wait(Duration::from_millis(600));
  n
}
fn answers(stage: &Stage) -> Vec<Reply> {
  stage.asked(|ask| match ask {
    Ask::Answer { reply, .. } => Some(reply.clone()),
    _ => None,
  })
}
fn request(since: Option<Since>) -> ToRun {
  ToRun {
    file: "tidy.js".into(),
    wants: vec![
      Want::TellAgent,
      Want::Run(Program {
        command: "node".into(),
        only: None,
      }),
    ],
    trusted_folders: 2,
    code: vec![FileChange {
      path: "tidy.js".into(),
      before: since.as_ref().map(|_| Part::Whole("old()".into())),
      after: Some(Part::Whole("newCode()".into())),
    }],
    since,
  }
}

#[test]
fn script_menu_picks_the_script_by_file_and_leaves_its_hint_out_of_the_message() {
  let stage = stage();
  stage.change(|world| {
    world
      .offered
      .insert(0, scene::skill("tidy", "Your skill", Whose::Person))
  });
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.click("message-text");
  screen.write("/tid");
  screen.settle();
  assert!(screen.text("message-commands-0").contains("Your skill"));
  assert!(screen.text("message-commands-1").contains(SPOOF));
  screen.key("Down");
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.text("message-command-hint"), "a version");
  let (written, hint) = (screen.bounds("message-text"), screen.bounds("message-command-hint"));
  assert_eq!((hint.y, hint.height), (written.y, written.height));
  screen.write("patch");
  screen.key("Enter");
  screen.settle();
  let said = stage.asked(|ask| match ask {
    Ask::Say { message, .. } => Some(message.clone()),
    _ => None,
  });
  assert_eq!(said[0].text, "/tidy patch");
  assert_eq!(
    said[0].command,
    Some(Command::Script {
      name: "tidy".into(),
      file: "tidy.js".into()
    })
  );
}

#[test]
fn script_approval_keeps_danger_in_sight_and_ctrl_enter_only_allows_once() {
  for light_theme in [false, true] {
    for long_names in [false, true] {
      let stage = stage();
      if light_theme {
        light(&stage);
      }
      let mut screen = Screen::on(&stage);
      screen.open(CSV);
      screen.resize(720, 480);
      let mut run = request(None);
      run.wants.clear();
      let patterns = (0..12)
        .map(|n| Pattern {
          pattern: format!("{n:02}{}", "p".repeat(198)),
          now: Some(Count {
            files: 17,
            or_more: false,
          }),
        })
        .collect();
      let files = Files {
        patterns,
        every: false,
        now: Some(Count {
          files: 100,
          or_more: true,
        }),
      };
      run.wants.extend([
        Want::Read(files.clone()),
        Want::Change(Files { every: true, ..files }),
        Want::TellAgent,
      ]);
      for n in 0..12 {
        run.wants.push(Want::Run(Program {
          command: if long_names {
            format!("cmd{n:02}{}", "x".repeat(195))
          } else {
            format!("cmd{n:02} {}", "x".repeat(180))
          },
          only: None,
        }));
      }
      if !long_names {
        let last = run.wants.last().unwrap().clone();
        run.since = Some(Since {
          new: vec![last, run.wants[0].clone(), run.wants[1].clone()],
          gone: vec![],
        });
      }
      ask(&mut screen, Question::ToRun(run));
      let text = screen.text("approval");
      assert!(text.contains("/tidy") && !text.contains(SPOOF), "{text}");
      assert!(text.contains("17 files now"));
      let warning = screen.text("approval-warning");
      assert!(
        warning.contains("anything") && warning.contains("Autopilot") && warning.contains("trusted folders"),
        "{warning}"
      );
      for n in 0..12 {
        assert!(warning.contains(&format!("cmd{n:02}")), "{warning}");
      }
      if !long_names {
        assert!(
          warning.contains("New, run") && warning.find("cmd11") < warning.find("cmd0"),
          "{warning}"
        );
      } else {
        assert!(text.contains(&format!("cmd11{}", "x".repeat(195))));
      }
      let fixed = screen.bounds("approval-warning");
      let body = screen.bounds("approval-body");
      assert!(
        body.height > 10. && fixed.y + fixed.height <= body.y + 1.,
        "{body:?} {fixed:?}"
      );
      screen.picture(match (long_names, light_theme) {
        (true, false) => "script-long-names-dark",
        (true, true) => "script-long-names-light",
        (false, false) => "script-many-dark",
        (false, true) => "script-many-light",
      });
      screen.scroll("approval-body", 50000.);
      screen.settle();
      assert_eq!(fixed, screen.bounds("approval-warning"));
      assert_eq!(warning, screen.text("approval-warning"));
      let code = screen.bounds("approval-link-0");
      assert!(
        code.y >= body.y && code.y + code.height <= body.y + body.height + 1.,
        "{code:?} {body:?}"
      );
      screen.click("message-text");
      screen.write("wait");
      screen.key("Enter");
      screen.settle();
      assert_eq!(screen.value("message-text"), "wait");
      screen.key("Ctrl+Enter");
      screen.settle();
      assert_eq!(answers(&stage), [Reply::ToRun(Allows::Once)]);
    }
  }
}

#[test]
fn script_approval_during_a_turn_allows_queueing_and_keeps_ctrl_enter() {
  check_queueing_with_script_approval(scene::csv(Far::Delegated));
}

#[test]
fn script_approval_during_compaction_allows_queueing_and_keeps_ctrl_enter() {
  let mut chat = scene::csv(Far::Fixed);
  chat.compacts(&scene::codex(), "");
  check_queueing_with_script_approval(chat);
}

fn check_queueing_with_script_approval(mut chat: crate::support::conversation::Conversation) {
  let run = chat.add(What::Runs {
    called: None,
    name: "tidy".into(),
    whose: Whose::Project,
    file: "tidy.js".into(),
    text: "/tidy".into(),
  });
  let mut by = who("/tidy");
  by.script = Some(Script { run, ..script() });
  chat.asks(by, Question::ToRun(request(None)));
  let stage = Stage::with(scene::world_with(chat));
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.awaits_id("approval");
  screen.wait(Duration::from_millis(600));
  for text in ["First", "Second"] {
    screen.click("message-text");
    screen.write(text);
    screen.settle();
    if text == "First" {
      screen.key("Enter");
    } else {
      screen.click("message-send");
    }
    screen.until("queued", |s| s.value("message-text").is_empty() && s.shows(text));
  }
  assert!(answers(&stage).is_empty());
  screen.click("message-text");
  screen.write("Draft");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), [Reply::ToRun(Allows::Once)]);
  assert_eq!(screen.value("message-text"), "Draft");
  let queued = stage.asked(|ask| match ask {
    Ask::Say { message, .. } => Some(message.text.clone()),
    _ => None,
  });
  assert_eq!(queued, ["First", "Second"]);
  stage.chat(CSV, |chat| {
    let waiting = chat.waiting();
    assert_eq!(
      waiting.iter().map(|row| row.words.as_str()).collect::<Vec<_>>(),
      ["First", "Second"]
    );
  });
}

#[test]
fn script_code_and_changes_are_beside_the_chat_and_a_click_remembers() {
  for since in [
    None,
    Some(Since::default()),
    Some(Since {
      new: vec![Want::TellAgent],
      gone: vec![Want::OpenChats],
    }),
  ] {
    let stage = stage();
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    let number = ask(&mut screen, Question::ToRun(request(since.clone())));
    assert!(!screen.text("approval").contains(SPOOF));
    assert!(screen.is_there("message-send"));
    assert!(!screen.text("message").contains("Codex waits"));
    if since.is_some() {
      assert!(screen.text("approval").contains("has changed"));
    }
    screen.picture(if since.is_some() {
      "script-changed"
    } else {
      "script-first"
    });
    screen.click("approval-link-0");
    screen.until("shown code", |s| s.desk.side.shown().get_untracked().is_some());
    assert!(screen.desk.side.shows(&Pane::Proposed { question: number }));
    screen.awaits_id("proposed-change");
    let pane = screen.text("place-of-panes");
    assert!(pane.contains("tidy.js") && pane.contains("newCode()"), "{pane}");
    assert!(
      !pane.contains("not applied yet") && !pane.contains("New file"),
      "{pane}"
    );
    let lines = screen.desk.side.shown().get_untracked().unwrap().lines;
    if since.is_some() {
      assert!(pane.contains("old()"), "{pane}");
      assert_eq!((lines.added, lines.removed), (1, 1));
    } else {
      assert!(pane.contains("Code") && !pane.contains("+1"), "{pane}");
      assert_eq!((lines.added, lines.removed), (0, 0));
    }
    screen.wait(Duration::from_millis(600));
    screen.click("approval-allow");
    screen.settle();
    assert_eq!(answers(&stage), [Reply::ToRun(Allows::UntilItChanges)]);
  }
}

#[test]
fn script_first_run_shows_imports_as_existing_files() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let mut run = request(None);
  run.code.push(FileChange {
    path: "lib/empty.js".into(),
    before: None,
    after: Some(Part::Whole(String::new())),
  });
  ask(&mut screen, Question::ToRun(run));
  screen.click("approval-link-0");
  screen.awaits_id("proposed-file-1");
  screen.wait(Duration::from_millis(600));
  screen.click("proposed-file-1");
  screen.settle();
  assert_eq!(screen.label("proposed-change"), "lib/empty.js");
  let pane = screen.text("place-of-panes");
  assert!(pane.contains("Empty file") && pane.contains("lib"), "{pane}");
  assert!(
    !pane.contains("not applied yet") && !pane.contains("New file"),
    "{pane}"
  );
  assert!(answers(&stage).is_empty());
}

#[test]
fn script_questions_have_a_source_and_return_the_right_kind_of_answer() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let options = ["a", "b"].map(|label| ChoiceOption {
    label: label.into(),
    description: String::new(),
  });
  ask(
    &mut screen,
    Question::OfScript(ScriptAsks::Choice {
      question: "Which?".into(),
      options: options.into(),
    }),
  );
  assert!(screen.text("question").contains("/tidy"));
  assert!(screen.text("question").contains("via Codex"));
  assert!(!screen.is_there("question-words"));
  screen.click("question-choice-1");
  screen.key("Ctrl+Enter");
  screen.settle();
  ask(
    &mut screen,
    Question::OfScript(ScriptAsks::Words {
      question: "Who?".into(),
      placeholder: "a name".into(),
    }),
  );
  screen.click("question-words");
  screen.write("Pat");
  screen.key("Ctrl+Enter");
  screen.settle();
  ask(
    &mut screen,
    Question::OfScript(ScriptAsks::Confirm {
      question: "Do it?".into(),
      yes: None,
      no: None,
    }),
  );
  screen.click("question-choice-1");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(
    answers(&stage),
    [
      ScriptAnswer::Chosen(1),
      ScriptAnswer::Words("Pat".into()),
      ScriptAnswer::Confirmed(false)
    ]
    .map(Reply::OfScript)
  );
}

#[test]
fn script_called_by_an_agent_has_the_message_box_say_who_waits() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let by = Who {
    script: Some(script()),
    ..who("Codex")
  };
  let words = Question::OfScript(ScriptAsks::Words {
    question: "Who?".into(),
    placeholder: String::new(),
  });
  for (question, answer) in [
    (Question::ToRun(request(None)), Reply::ToRun(Allows::Once)),
    (words, Reply::Dropped),
  ] {
    let number = stage.chat(CSV, |chat| chat.asks(by.clone(), question));
    screen.until("the box says who", |screen| {
      let box_says = screen.text("message");
      box_says.contains("/tidy") && box_says.contains("via Codex waits for your answer")
    });
    stage.chat(CSV, |chat| chat.answered(number, answer));
    screen.settle();
  }
}

#[test]
fn script_lines_notices_and_messages_are_attributed() {
  let stage = stage();
  stage.chat(CSV, |chat| {
    let run = chat.add(What::Runs {
      called: None,
      name: "tidy".into(),
      whose: Whose::Project,
      file: "tidy.js".into(),
      text: "/tidy".into(),
    });
    for what in [
      ScriptNews::Starts,
      ScriptNews::Shows("output".into()),
      ScriptNews::Notice {
        title: "Notice".into(),
        text: "news".into(),
      },
      ScriptNews::Ended(ScriptEnded::Done),
    ] {
      chat.add(What::OfScript { run, what });
    }
    chat.add(What::SentBy {
      script: Script { run, ..script() },
      text: "message".into(),
    });
  });
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let text = screen.texts();
  assert!(
    text.contains("Notice from /tidy") && text.contains("sent this to the agent") && text.contains("output"),
    "{text}"
  );
}

fn starts(stage: &Stage, text: &str) -> u64 {
  stage.chat(CSV, |chat| {
    let run = chat.add(What::Runs {
      called: None,
      name: "tidy".into(),
      whose: Whose::Project,
      file: "lib/tidy.js".into(),
      text: text.into(),
    });
    chat.listed.now = Now::Working;
    run
  })
}

fn tells(stage: &Stage, run: u64, what: ScriptNews) -> u64 {
  stage.chat(CSV, |chat| {
    let number = chat.add(What::OfScript { run, what });
    chat.listed.now = Now::Working;
    number
  })
}

#[test]
fn script_that_the_person_starts_is_their_message_with_one_folded_line_below() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let run = starts(&stage, "/tidy a boat --ratio 3:4");
  let (message, line) = (format!("message-{run}"), format!("script-{run}"));
  screen.awaits_id(&line);
  let said = screen.text(&message);
  assert!(said.contains("/tidy") && said.contains("a boat --ratio 3:4"), "{said}");
  tells(&stage, run, ScriptNews::Starts);
  screen.until("it runs", |s| s.text(&line).contains("Running"));
  screen.until("the box says so", |s| {
    s.text("message-text").trim() == "/tidy is running"
  });
  let (bubble, below) = (screen.bounds(&message), screen.bounds(&line));
  assert!(
    bubble.x > below.x && below.y > bubble.y + bubble.height,
    "{bubble:?} {below:?}"
  );

  let read = |id: &str| ToolCall {
    id: id.into(),
    tool: "read_file".into(),
    arguments: json!({"path": "boat.png", "picture": true}),
  };
  tells(&stage, run, ScriptNews::Step(Step::ToolCall(read("a"))));
  let picture = stage.chat(CSV, |chat| {
    let picture = chat.keep(&scene::photo());
    let what = ScriptNews::Step(Step::ToolResult {
      id: "a".into(),
      answer: ToolAnswer::ok("boat.png"),
    });
    chat.add_with(What::OfScript { run, what }, vec![picture])
  });
  let file = tells(&stage, run, ScriptNews::ShowsFile("out/a b.png".into()));
  let markdown = ScriptNews::ShowsMarkdown {
    text: "**Two** boats\n\n| Route | Leaves |\n|---|---|\n| A1 | 07:40 |".into(),
    reads: Vec::new(),
  };
  let markdown = tells(&stage, run, markdown);
  let fault = Fault {
    file: Some("lib/tidy.js".into()),
    line: Some(12),
    kind: FaultKind::Threw,
    words: "`timetable.png` cannot be read.".into(),
  };
  tells(&stage, run, ScriptNews::Ended(ScriptEnded::Failed(fault)));
  let picture = format!("script-{picture}-picture-1");
  screen.awaits_id(&picture);
  screen.until("the picture is there", |s| {
    s.said(&picture, "a11y_role").as_deref() == Some("button")
  });
  let reason = format!("{line}-reason");
  screen.awaits_id(&reason);
  assert!(screen.text(&line).contains("Ran") && screen.text(&line).contains("failed"));
  assert_eq!(screen.text(&reason), "timetable.png cannot be read.");
  let all = screen.texts();
  assert_eq!(all.matches("cannot be read.").count(), 1, "{all}");
  assert_eq!(all.matches("a boat --ratio").count(), 1, "{all}");
  for hidden in ["lib/tidy.js", "line 12", "from ferry-times", "\"image\"", "**"] {
    assert!(!all.contains(hidden), "{hidden}: {all}");
  }
  let link = format!("script-{file}-file");
  let mut last = screen.bounds(&line);
  for id in [&picture, &link, &format!("script-{markdown}-reply"), &reason] {
    let now = screen.bounds(id);
    assert!(
      now.y >= last.y + last.height && now.x == below.x,
      "{id}: {now:?} {last:?}"
    );
    last = now;
  }
  screen.picture("script-started");

  screen.click(&line);
  screen.settle();
  let all = screen.texts();
  for shown in ["/tidy from ferry-times", "lib/tidy.js, line 12", "Read"] {
    assert!(all.contains(shown), "{shown}: {all}");
  }
  assert_eq!(all.matches("a boat --ratio").count(), 1, "{all}");
  assert_eq!(all.matches("cannot be read.").count(), 1, "{all}");
  screen.picture("script-started-open");
  screen.click(&line);
  screen.settle();
  assert!(!screen.texts().contains("line 12"));

  screen.click(&link);
  screen.settle();
  let pane = Pane::File {
    path: "out/a b.png".into(),
  };
  assert!(screen.desk.side.shows(&pane));
  screen.click(&picture);
  screen.awaits_id("picture-over");
}

#[test]
fn script_that_never_began_does_not_say_that_it_ran() {
  for (began, how, says, never) in [
    (false, ScriptEnded::Stopped, "not started", "Ran"),
    (false, ScriptEnded::Interrupted, "interrupted", "Ran"),
    (true, ScriptEnded::Stopped, "stopped", "not started"),
    (true, ScriptEnded::Interrupted, "interrupted", "not started"),
  ] {
    let stage = stage();
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    let run = starts(&stage, "/tidy");
    if began {
      tells(&stage, run, ScriptNews::Starts);
    }
    tells(&stage, run, ScriptNews::Ended(how));
    let line = format!("script-{run}");
    screen.until("it is over", |s| s.is_there(&line) && s.text(&line).contains(says));
    let text = screen.text(&line);
    let verb = if began { "Ran" } else { "Run" };
    assert!(text.contains(verb) && !text.contains(never), "{text}");
  }
}

#[test]
fn script_that_cannot_be_used_says_why_without_backticks() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let run = starts(&stage, "/tidy");
  let why = simpleharness_link::told::Told::said("`lib/tidy.js` was removed.");
  tells(&stage, run, ScriptNews::Ended(ScriptEnded::Unusable(why)));
  let reason = format!("script-{run}-reason");
  screen.awaits_id(&reason);
  assert_eq!(screen.text(&reason), "lib/tidy.js was removed.");
  assert!(screen.text(&format!("script-{run}")).contains("failed"));
}

#[test]
fn script_message_offers_all_but_to_be_written_anew() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let run = starts(&stage, "/tidy now");
  tells(&stage, run, ScriptNews::Starts);
  stage.chat(CSV, |chat| {
    chat.add(What::OfScript {
      run,
      what: ScriptNews::Ended(ScriptEnded::Denied),
    });
    chat.listed.now = Now::Idle;
  });
  let line = format!("script-{run}");
  screen.until("it is over", |s| s.is_there(&line) && s.text(&line).contains("denied"));
  let under = format!("under-{run}");
  screen.awaits_id(&under);
  let has = |screen: &mut Screen<'_>, act: &str| screen.is_there(&format!("{under}-{act}"));
  assert!(has(&mut screen, "back") && has(&mut screen, "fork") && has(&mut screen, "copy"));
  assert!(!has(&mut screen, "edit"));
}

#[test]
fn script_settings_create_open_and_take_back_in_the_right_folder() {
  for project in [None, Some(FERRY_TIMES.to_string())] {
    let stage = stage();
    let of = project.clone();
    stage.answers(move |ask| {
      Some(Ok(match ask {
        Ask::Scripts(scope) if scope == &of => Answer::Scripts(ScriptFolder {
          folder: "commands".into(),
          scripts: vec![InFolder {
            name: "tidy".into(),
            description: SPOOF.into(),
            file: "tidy.js".into(),
            why_not: None,
            wants: vec![Want::TellAgent],
            allowed: Some(vec![Want::TellAgent]),
            asks_again: false,
          }],
        }),
        Ask::PrepareScriptFolder(scope) if scope == &of => Answer::Changed(Some("commands".into())),
        Ask::NewScript { project, name } if project == &of && name == "hello" => {
          Answer::Changed(Some("hello.js".into()))
        }
        Ask::TakeBackScript { project, name } if project == &of && name == "tidy" => Answer::Changed(None),
        _ => return None,
      }))
    });
    let mut screen = Screen::on(&stage);
    screen
      .desk
      .places
      .go(Place::Settings(project.map_or(Page::General, Page::Project)));
    screen.until("commands", |s| s.is_there("take-back-tidy"));
    screen.click("commands-folder");
    screen.settle();
    screen.click("new-command");
    screen.settle();
    screen.click("command-name");
    screen.write("hello");
    screen.click("create-command");
    screen.settle();
    assert_eq!(stage.opened_folders(), ["commands", "hello.js"]);
    screen.click("take-back-tidy");
    screen.settle();
    assert_eq!(
      stage
        .asked(|ask| matches!(ask, Ask::TakeBackScript { .. }).then_some(()))
        .len(),
      1
    );
  }
}

#[test]
fn script_settings_stand_still_while_the_list_is_read_again() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  let in_front = screen.desk.places.in_front().clone();
  screen
    .desk
    .places
    .go(Place::Settings(Page::Project(FERRY_TIMES.into())));
  let hint = "Put JavaScript commands in";
  screen.until("the hint", |screen| screen.text("commands").contains(hint));
  let before = screen.bounds("commands");
  let held = stage.holds(|ask| matches!(ask, Ask::Scripts(_)));
  for is_in_front in [false, true] {
    in_front.set(is_in_front);
    screen.settle();
    assert!(screen.text("commands").contains(hint), "in front: {is_in_front}");
    assert_eq!(screen.bounds("commands"), before);
  }
  held.go();
}

#[test]
fn script_can_be_denied_even_without_permissions_and_marks_the_chat() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  let mut run = request(None);
  run.wants.clear();
  let mut owner = who("/tidy");
  owner.script = Some(Script {
    whose: Whose::Person,
    ..script()
  });
  stage.chat(CSV, |chat| chat.asks(owner, Question::ToRun(run)));
  screen.settle();
  screen.wait(Duration::from_millis(600));
  assert_eq!(
    crate::sidebar::mark(&mut screen, &format!("chat-{CSV}")),
    Some(simpleharness_ui::rows::Mark::Needs)
  );
  assert!(screen.text("approval").contains("Your own /tidy"));
  assert!(screen.text("approval-allow").contains("until it wants more"));
  screen.click("approval-deny");
  screen.settle();
  assert_eq!(answers(&stage), [Reply::ToRun(Allows::No)]);
}

#[test]
fn script_drafts_remain_unsent_and_preserve_what_is_written() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.open(CSV);
  screen.click("message-text");
  screen.write("mine");
  screen.settle();
  let fill = |what| simpleharness_link::messages::News::FromScript {
    chat: CSV,
    script: script(),
    what,
  };
  stage.tells(&fill(ForWindow::Fill("from tidy".into())));
  screen.until("draft", |s| s.value("message-text") == "from tidy\n\nmine");
  stage.tells(&fill(ForWindow::OpenChat {
    project: FERRY_TIMES.into(),
    text: "another".into(),
    servers: Switches::new(),
  }));
  screen.until("new draft", |s| s.value("message-text") == "another");
  assert!(
    stage
      .asked(|ask| matches!(ask, Ask::Say { .. }).then_some(()))
      .is_empty()
  );
}

#[test]
fn script_empty_settings_name_the_directory() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.desk.places.go(Place::Settings(Page::General));
  screen.until("where commands belong", |s| {
    s.is_there("commands") && s.text("commands").contains(".simpleharness")
  });
  assert!(screen.is_there("new-command"));
}

#[test]
fn script_approval_says_when_the_mode_will_ask_again() {
  for (mode, note) in [
    (Mode::Read, "Workspace read it asks again"),
    (Mode::Write, "Workspace write it can"),
  ] {
    let stage = stage();
    stage.chat(CSV, |chat| chat.listed.mode = mode);
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.resize(720, 480);
    let mut run = request(None);
    let program = "W".repeat(200);
    run.wants = vec![Want::Run(Program {
      command: program.clone(),
      only: None,
    })];
    ask(&mut screen, Question::ToRun(run));
    assert!(screen.text("approval-warning").contains(&program));
    assert!(screen.bounds("approval-body").height > 10.);
    let body = screen.text("approval-body");
    assert!(body.contains(note), "{body}");
    assert_eq!(body.contains("without asking again"), mode == Mode::Write);
  }
}

fn open_from_script(stage: &Stage, project: &str) {
  open_with(stage, project, Switches::new());
}

fn open_with(stage: &Stage, project: &str, servers: Switches) {
  stage.tells(&simpleharness_link::messages::News::FromScript {
    chat: CSV,
    script: script(),
    what: ForWindow::OpenChat {
      project: project.into(),
      text: "another".into(),
      servers,
    },
  });
}

#[test]
fn script_open_chat_waits_for_begin_and_uses_the_next_box() {
  let stage = stage();
  let mut screen = Screen::on(&stage);
  screen.key("Ctrl+N");
  screen.settle();
  let first = screen.desk.known.shown().get_untracked();
  let held = stage.holds(|ask| matches!(ask, Ask::Begin { .. }));
  screen.click("message-text");
  screen.write("mine");
  screen.key("Enter");
  screen.settle();
  assert!(first.sending.get_untracked());
  screen.open(CSV);
  open_from_script(&stage, scene::NOTES_SITE);
  screen.settle();
  held.go();
  screen.until("new draft", |s| s.value("message-text") == "another");
  let new = screen.desk.known.shown().get_untracked();
  assert!(first.number.get_untracked().is_some() && first.draft.is_empty());
  assert!(new.number.get_untracked().is_none());
  assert_eq!(new.project.get_untracked().as_deref(), Some(scene::NOTES_SITE));
  assert_eq!(
    stage.asked(|ask| match ask {
      Ask::Say { message, .. } => Some(message.text.clone()),
      _ => None,
    }),
    ["mine"]
  );
}

#[test]
fn script_open_chat_keeps_an_occupied_box_in_its_own_project() {
  for text in ["mine", ""] {
    let stage = stage();
    let mut screen = Screen::on(&stage);
    screen.desk.places.go(Place::NewChat {
      project: Some(FERRY_TIMES.into()),
    });
    screen.settle();
    let first = screen.desk.known.shown().get_untracked();
    let pictures = crate::message_box::both();
    crate::message_box::has(&first, text, pictures.clone());
    screen.open(CSV);
    open_from_script(&stage, scene::NOTES_SITE);
    screen.until("separate draft", |s| s.value("message-text") == "another");
    let new = screen.desk.known.shown().get_untracked();
    assert_eq!(new.project.get_untracked().as_deref(), Some(scene::NOTES_SITE));
    assert!(new.draft.pictures.get_untracked().is_empty());
    assert!(
      stage
        .asked(|ask| matches!(ask, Ask::Say { .. }).then_some(()))
        .is_empty()
    );
    screen.key("Ctrl+N");
    screen.settle();
    assert!(screen.desk.known.shown().get_untracked() == first);
    assert_eq!(first.project.get_untracked().as_deref(), Some(FERRY_TIMES));
    assert_eq!(first.draft.text.get_untracked(), text);
    assert_eq!(first.draft.pictures.get_untracked()[..], pictures);
  }
}

#[test]
fn script_open_chat_takes_along_what_is_switched_in_the_chat_it_came_from() {
  for is_occupied in [false, true] {
    let stage = stage();
    let switches = Switches::from([("GitHub".to_owned(), false)]);
    let mut screen = Screen::on(&stage);
    screen.key("Ctrl+N");
    screen.settle();
    let first = screen.desk.known.shown().get_untracked();
    first.chosen_servers.set([("Postgres".to_owned(), false)].into());
    if is_occupied {
      first.draft.text.set("mine".into());
    }
    screen.open(CSV);
    open_with(&stage, scene::NOTES_SITE, switches.clone());
    screen.until("the draft", |s| s.value("message-text") == "another");
    let draft = screen.desk.known.shown().get_untracked();
    screen.until("it is told", |_| draft.switches() == switches);
    draft.send();
    screen.until("it has begun", |_| {
      draft.listed.get_untracked().is_some() && draft.draft.is_empty()
    });
    assert_eq!(draft.switches(), switches);
    let id = draft.number.get_untracked().unwrap();
    assert_eq!(
      stage.world(|world| world.chat(id).unwrap().listed.servers.clone()),
      switches
    );
    if is_occupied {
      assert_eq!(first.switches(), [("Postgres".to_owned(), false)].into());
    }
  }
}

#[test]
fn script_open_chat_preserves_the_target_projects_worktree_choice() {
  use simpleharness_link::worktree::{Obstacle, Worktrees};

  for (on, lost_git) in [(true, false), (false, false), (true, true)] {
    let in_worktree = on && !lost_git;
    let stage = stage();
    stage.change(|world| {
      if lost_git {
        world.surroundings.get_mut(FERRY_TIMES).unwrap().branch = None;
        world
          .can_have
          .insert(FERRY_TIMES.into(), Worktrees::Impossible(Obstacle::NoRepository));
      }
      world
        .set(simpleharness_link::settings::Change::ProjectInWorktree {
          project: FERRY_TIMES.into(),
          on,
        })
        .unwrap();
    });
    let mut screen = Screen::on(&stage);
    screen.desk.places.go(Place::NewChat {
      project: Some(if lost_git { FERRY_TIMES } else { scene::NOTES_SITE }.into()),
    });
    screen.settle();
    let first = screen.desk.known.shown().get_untracked();
    if lost_git {
      screen.until("the window knows the project has no repository", |s| {
        matches!(
          s.desk.known.worktrees_of(FERRY_TIMES).get_untracked().as_deref(),
          Some(Worktrees::Impossible(Obstacle::NoRepository))
        )
      });
      assert!(!first.begins_in_worktree(&screen.desk.known));
    }
    first.draft.text.set("mine".into());
    screen.open(CSV);
    open_from_script(&stage, FERRY_TIMES);
    screen.until("separate draft", |s| s.value("message-text") == "another");
    let draft = screen.desk.known.shown().get_untracked();
    assert_eq!(draft.project.get_untracked().as_deref(), Some(FERRY_TIMES));
    assert_eq!(
      stage.asked(|ask| match ask {
        Ask::BeginDraft {
          project, in_worktree, ..
        } if project == FERRY_TIMES => Some(*in_worktree),
        _ => None,
      }),
      [in_worktree]
    );
    screen.until("the new chat is listed", |_| draft.listed.get_untracked().is_some());
    assert_eq!(draft.worktree().is_some(), in_worktree);
    assert_eq!(
      stage.world(|w| w.settings.project(FERRY_TIMES).unwrap().in_worktree),
      on
    );
    assert!(
      stage
        .asked(|ask| matches!(ask, Ask::Say { .. }).then_some(()))
        .is_empty()
    );
    assert_eq!(first.draft.text.get_untracked(), "mine");
    if !lost_git {
      first.draft.is_emptied();
    }
    screen.desk.places.go(Place::NewChat {
      project: Some(FERRY_TIMES.into()),
    });
    screen.settle();
    if lost_git {
      assert_eq!(screen.value("message-text"), "mine");
      assert_eq!(draft.draft.text.get_untracked(), "another");
    }
    assert_eq!(
      screen
        .desk
        .known
        .shown()
        .get_untracked()
        .begins_in_worktree(&screen.desk.known),
      in_worktree
    );
  }
}

#[test]
fn script_workspace_write_distinguishes_protected_files_from_ordinary_writes() {
  for path in [".env", "notes.txt"] {
    let stage = stage();
    stage.chat(CSV, |chat| chat.listed.mode = Mode::Write);
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    let mut run = request(None);
    run.wants = vec![Want::Change(Files {
      patterns: vec![Pattern {
        pattern: path.into(),
        now: None,
      }],
      every: false,
      now: None,
    })];
    ask(&mut screen, Question::ToRun(run));
    let body = screen.text("approval-body");
    assert!(body.contains(path) && body.contains("ordinary files"), "{body}");
    assert!(
      body.contains("always asks before changing protected files such as .env"),
      "{body}"
    );
  }
}

#[test]
fn script_old_and_new_programs_leave_code_reachable_beside_the_sidebar() {
  for (count, added) in [(4, 2), (12, 6), (12, 2)] {
    let stage = stage();
    let mut screen = Screen::on(&stage);
    screen.open(CSV);
    screen.resize(836, 480);
    screen.desk.side.sidebar().set(true);
    screen.desk.side.details().set(false);
    screen.settle();
    assert!(screen.is_there("place-of-sidebar"));
    let programs = (0..count)
      .map(|n| {
        Want::Run(Program {
          command: format!("{}{n}", "W".repeat(48)),
          only: None,
        })
      })
      .collect::<Vec<_>>();
    let mut run = request(Some(Since {
      new: programs[count - added..].to_vec(),
      gone: vec![],
    }));
    run.wants = programs;
    run.wants.push(Want::Agents);
    run.wants.push(Want::TellAgent);
    run.wants.push(Want::Change(Files {
      patterns: vec![Pattern {
        pattern: "**".into(),
        now: None,
      }],
      every: true,
      now: None,
    }));
    let number = ask(&mut screen, Question::ToRun(run));
    let warning = screen.text("approval-warning");
    assert!(
      warning.contains("Agents can call this command.")
        && warning.contains("New, run")
        && warning.contains("Autopilot")
        && warning.contains("trusted folders"),
      "{warning}"
    );
    let before = screen.bounds("approval-warning");
    let body = screen.bounds("approval-body");
    assert!(body.height > 0. && body.width < 500., "{body:?}");
    screen.scroll("approval-body", 50000.);
    screen.settle();
    assert_eq!(before, screen.bounds("approval-warning"));
    let code = screen.bounds("approval-link-0");
    assert!(
      code.y >= body.y && code.y + code.height <= body.y + body.height + 1.,
      "{code:?} {body:?}"
    );
    screen.picture(match (count, added) {
      (4, _) => "script-sidebar",
      (12, 6) => "script-sidebar-many",
      _ => "script-sidebar-uneven",
    });
    screen.click("approval-link-0");
    screen.until("shown code", |s| s.desk.side.shown().get_untracked().is_some());
    assert!(screen.desk.side.shows(&Pane::Proposed { question: number }));
  }
}
