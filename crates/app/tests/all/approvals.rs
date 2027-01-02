use std::time::Duration;

use lurq::app::events::MouseButton;
use serde_json::{Value, json};
use simpleharness::place::{Dialog, Pane, Place, Proposal};
use simpleharness_link::approval::{Approval, Decision, FarReaching, FileChange, Need, Offer, Part, Special, Typed};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::{Question, Reply, What};
use simpleharness_link::later::{End, Every, Times};
use simpleharness_link::messages::Ask;
use simpleharness_link::question::{Choice, Who};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::turn::{Ended, HelperNews, ToolCall};
use simpleharness_link::worktree::{Beginning, Look, Stage as Stands, Stand, Worktree};
use simpleharness_ui::i18n::{self, Texts};
use simpleharness_ui::keys::BACK;
use simpleharness_ui::screen::time;

use crate::support::conversation::{Conversation, helper, who};
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, PARSER};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::worktrees::{contents, names};
use crate::support::world::World;

const CHANGES: Pane = Pane::Changes { file: None };
const HALF_A_SECOND: Duration = Duration::from_millis(500);

fn stage() -> Stage {
  Stage::with(scene::world_with(scene::csv(Far::Passed)))
}

fn opened(stage: &Stage) -> Screen<'_> {
  let mut screen = Screen::on(stage);
  screen.open(CSV);
  screen
}

fn asks(tool: &str, needs: impl Into<Vec<Need>>) -> Approval {
  Approval {
    call: ToolCall {
      id: "a1".to_owned(),
      tool: tool.to_owned(),
      arguments: Value::Null,
    },
    needs: needs.into(),
    changes: Vec::new(),
    offers: Vec::new(),
  }
}

fn runs(command: &str) -> Need {
  Need::Command {
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    is_own_folder: true,
    background: false,
    secrets: Vec::new(),
  }
}

fn command(command: &str) -> Approval {
  Approval {
    offers: vec![Offer::Command(command.to_owned())],
    ..asks("run_command", [runs(command)])
  }
}

fn whole(text: &str) -> Option<Part<String>> {
  Some(Part::Whole(text.to_owned()))
}

fn left_out(bytes: u64) -> Option<Part<String>> {
  Some(Part::LeftOut { bytes })
}

fn app(
  name: &str,
  maker: Option<&str>,
  file: &str,
  far_reaching: Option<FarReaching>,
  script: Part<String>,
) -> Approval {
  asks(
    "computer",
    [Need::App {
      name: name.to_owned(),
      maker: maker.map(str::to_owned),
      file: file.to_owned(),
      far_reaching,
      script,
    }],
  )
}

struct File {
  path: String,
  outside: bool,
  special: Option<Special>,
  before: Option<Part<String>>,
  after: Option<Part<String>>,
}

fn file(path: &str) -> File {
  File {
    path: path.to_owned(),
    outside: false,
    special: None,
    before: whole("a\n"),
    after: whole("b\n"),
  }
}

fn edit(files: impl IntoIterator<Item = File>) -> Approval {
  let mut approval = asks("apply_patch", []);
  for file in files {
    approval.needs.push(Need::Change {
      path: file.path.clone(),
      outside: file.outside,
      special: file.special,
    });
    approval.changes.push(FileChange {
      path: file.path,
      before: file.before,
      after: file.after,
    });
  }
  approval
}

fn asked_by(screen: &mut Screen<'_>, who: Who, approval: Approval) -> u64 {
  let number = screen
    .stage
    .chat(CSV, |chat| chat.asks(who, Question::Approval(approval)));
  screen.settle();
  number
}

fn asked(screen: &mut Screen<'_>, approval: Approval) -> u64 {
  asked_by(screen, who("Codex"), approval)
}

fn withdrawn(screen: &mut Screen<'_>, question: u64) {
  screen.stage.chat(CSV, |chat| chat.add(What::Withdrawn { question }));
  screen.settle();
}

fn says(screen: &mut Screen<'_>, approval: Approval) -> String {
  let says = marked(screen, approval).replace(" Show the change", "");
  says.replace("[]", "").replace("  Enter", " Enter")
}

/// With `[]` where something stands in the text, such as the Enter. What it says follows after the text.
fn marked(screen: &mut Screen<'_>, approval: Approval) -> String {
  let number = asked(screen, approval);
  // Beside the change the text would say its lines as well.
  screen.desk.side.close(&Pane::Proposed { question: number });
  screen.settle();
  let says = screen.text("approval-body").replace('\u{fffc}', "[]");
  withdrawn(screen, number);
  assert!(!screen.is_there("approval"));
  says
}

fn sends(arguments: Value) -> Approval {
  let need = Need::ServerTool {
    server: "GitHub".to_owned(),
    tool: "create_issue".to_owned(),
    arguments: Part::Whole(arguments),
  };
  asks("GitHub__create_issue", [need])
}

fn is_seen(screen: &mut Screen<'_>) {
  screen.wait(HALF_A_SECOND);
}

fn tabs_to(screen: &mut Screen<'_>, id: &str) {
  for _ in 0..100 {
    if screen.focus().as_deref() == Some(id) {
      return;
    }
    screen.key("Tab");
  }
  panic!("Tab never comes to `{id}`");
}

fn answers(stage: &Stage) -> Vec<(u64, Decision)> {
  let answers = stage.asked(|ask| match ask {
    Ask::Answer {
      question,
      reply: Reply::Decision(decision),
      ..
    } => Some((*question, decision.clone())),
    _ => None,
  });
  stage.forget_asked();
  answers
}

const ONCE: Decision = Decision::Allow { offer: None };
const DENIED: Decision = Decision::Deny { why: None };

fn is_answer(ask: &Ask) -> bool {
  matches!(ask, Ask::Answer { .. })
}

fn is_on_the_screen(screen: &mut Screen<'_>, question: u64, cut: bool) {
  screen.desk.side.shown().set(Some(Proposal {
    question,
    lines: Lines {
      added: 412,
      removed: 96,
    },
    cut,
  }));
  screen.settle();
}

fn shows_change(screen: &Screen<'_>, question: u64) -> bool {
  screen.desk.side.shows(&Pane::Proposed { question })
}

#[test]
fn approvals_show_the_oldest_question_and_then_the_next() {
  let stage = stage();
  let mut screen = opened(&stage);
  assert!(!screen.is_there("approval"));
  let first = asked(&mut screen, command("cargo fmt"));
  let choice = Choice {
    question: "Which file?".to_owned(),
    options: Vec::new(),
    several: false,
  };
  let choice = stage.chat(CSV, |chat| chat.asks(who("Codex"), Question::Choices(vec![choice])));
  let last = asked(&mut screen, command("cargo test"));
  assert_eq!(screen.text("approval-body"), "Run cargo fmt");
  is_seen(&mut screen);
  screen.click("approval-deny");
  screen.settle();
  assert_eq!(answers(&stage), [(first, DENIED)]);
  assert!(!screen.is_there("approval"), "a card has its place");
  withdrawn(&mut screen, choice);
  assert_eq!(screen.text("approval-body"), "Run cargo test");
  is_seen(&mut screen);
  screen.click("approval-allow");
  screen.settle();
  assert_eq!(answers(&stage), [(last, ONCE)]);
  screen.until_gone("approval");
}

#[test]
fn approvals_have_words_for_everything_that_is_needed() {
  let stage = stage();
  let mut screen = opened(&stage);
  let read = |path: &str| Need::Read {
    path: path.to_owned(),
    outside: true,
    special: None,
  };
  let types = |text: &str, close| Need::Input {
    command: "npm init".to_owned(),
    text: Part::Whole(text.to_owned()),
    close,
  };
  let in_terminal = |typed| Need::Terminal { typed };
  let runs_in = |shell: &str, folder: &str, background| Need::Command {
    secrets: Vec::new(),
    command: "ls".to_owned(),
    shell: shell.to_owned(),
    folder: folder.to_owned(),
    is_own_folder: folder == FERRY_TIMES,
    background,
  };
  let resource = |uri: Option<&str>| Need::ServerResource {
    server: "GitHub".to_owned(),
    uri: uri.map(str::to_owned),
  };
  let search = Need::Search {
    query: "csv blank line".to_owned(),
    with: Some("Claude Code, Work".to_owned()),
  };
  let page = Need::Page {
    url: "https://www.rfc-editor.org/rfc/rfc4180.html".parse().unwrap(),
  };
  let opens = Need::Open {
    url: "http://localhost:8080/".parse().unwrap(),
    script: Part::Whole("show(1);".to_owned()),
  };
  let usual = "PowerShell";
  for (tool, need, expected) in [
    ("run_command", runs("cargo test"), "Run cargo test"),
    ("run_command", runs_in(usual, FERRY_TIMES, false), "Run ls"),
    ("run_command", runs_in("zsh", FERRY_TIMES, false), "Run ls"),
    (
      "run_command",
      runs_in(usual, FERRY_TIMES, true),
      "Start ls in the background",
    ),
    (
      "run_command",
      runs_in("Git Bash", r"E:\code\ferry-times\src", false),
      r"Run ls with Git Bash in E:\code\ferry-times\src",
    ),
    (
      "run_command",
      runs_in("Git Bash", r"E:\code\ferry-archive", true),
      r"Start ls in the background with Git Bash in E:\code\ferry-archive",
    ),
    ("send_to_task", types("yes\n", false), "Type yes Enter into npm init"),
    (
      "send_to_task",
      types("yes", true),
      "Type yes into npm init and then close its input",
    ),
    ("send_to_task", types("", true), "Close the input of npm init"),
    ("send_to_task", types("\n", false), "Type Enter into npm init"),
    (
      "send_to_terminal",
      in_terminal(Part::Whole(vec![
        Typed::Text("cargo run -- import harbour.csv".to_owned()),
        Typed::Key("Enter".to_owned()),
      ])),
      "Type in the terminal cargo run -- import harbour.csv Enter",
    ),
    ("read_file", read(r"E:\old\winter.csv"), r"Read E:\old\winter.csv"),
    ("list_files", read(r"E:\old"), r"List E:\old"),
    ("search", read(r"E:\old"), r"Search E:\old"),
    (
      "web_search",
      search,
      "Search the web for csv blank line with Claude Code, Work, or another account if it can’t",
    ),
    ("web_fetch", page, "Read https://www.rfc-editor.org/rfc/rfc4180.html"),
    ("browser", opens, "Open http://localhost:8080/ script show(1);"),
    (
      "read_mcp_resource",
      resource(Some("repo://example/readme")),
      "Read repo://example/readme from GitHub",
    ),
    ("list_mcp_resources", resource(None), "List the resources of GitHub"),
  ] {
    let asks = asks(tool, [need]);
    let shown = format!("{asks:?}");
    assert_eq!(says(&mut screen, asks), expected, "{shown}");
  }
}

#[test]
fn approvals_name_what_is_lost_with_a_worktree() {
  let stage = stage();
  let mut screen = opened(&stage);
  let asks_with = |stand| {
    let worktree = Worktree {
      id: 1,
      branch: "draft".to_owned(),
      stage: Stands::Made,
      folder: format!(r"{FERRY_TIMES}\.simpleharness\worktrees\winter-feed"),
      from: Beginning::default(),
    };
    let look = Look {
      worktree,
      stand,
      chats: vec![CSV],
      busy: None,
    };
    asks("worktree_delete", [Need::DeleteWorktree(Box::new(look))])
  };
  let mut lost = contents("winter-feed", 3, 2, &["src/feed.rs", "notes.md", "a.txt"]);
  lost.uncommitted.count = 12;
  lost.ignored = names(&[".env"]);
  let question = asked(&mut screen, asks_with(Stand::There(lost)));
  let says = screen.text("approval-body");
  for part in [
    "Delete the worktree winter-feed",
    "12 files are not committed and will be lost:",
    "src/feed.rs",
    "notes.md",
    "Show more · 9",
    "1 file that git ignores goes too:",
    ".env",
    "Its 2 commits stay on the branch.",
  ] {
    assert!(says.contains(part), "{part}: {says}");
  }
  assert!(!screen.is_there("approval-offers"), "each one is asked for");
  screen.picture("worktree-to-delete");
  withdrawn(&mut screen, question);

  let unseen = Stand::Forgotten {
    unseen: Some("1".to_owned()),
  };
  asked(&mut screen, asks_with(unseen));
  let says = screen.text("approval-body");
  assert!(says.contains("can’t be named"), "{says}");
}

#[test]
fn approvals_say_when_an_agent_wants_to_go_on_how_often_and_until_when() {
  let stage = stage();
  let mut screen = opened(&stage);
  let words = "Read import.log of last night. If a line was skipped or the import didn’t run, find out why, and say which ferries \
               are missing because of it. Change nothing before I have seen it.";
  let later = |every, end: Option<(&str, u32)>| Need::Later {
    message: words.to_owned(),
    times: Times {
      next: time("2026-03-13 09:00"),
      every,
      clock: "09:00".to_owned(),
      end: end.map(|(last, times_left)| End {
        last: time(last),
        times_left,
      }),
    },
  };
  for (need, when, end) in [
    (later(None, None), "tomorrow at 9:00", ""),
    (
      later(Some(Every::Weekday), Some(("2026-03-19 09:00", 5))),
      "every weekday at 9:00",
      " 5 times, the last on 19 March.",
    ),
    (
      later(Some(Every::Minutes(30)), Some(("2026-03-13 11:30", 6))),
      "every 30 minutes, first tomorrow at 9:00,",
      " 6 times, the last tomorrow at 11:30.",
    ),
    (
      later(Some(Every::Day), Some(("2027-03-12 09:00", 365))),
      "every day at 9:00",
      " 365 times, the last on 12 March 2027.",
    ),
  ] {
    let question = asked(&mut screen, asks("schedule", [need]));
    let expected = format!("Go on {when} with Deny Allow {words}{end}");
    assert!(
      screen.text("approval").ends_with(&expected),
      "{}",
      screen.text("approval")
    );
    assert!(!screen.is_there("approval-offers"), "each one is asked for");
    withdrawn(&mut screen, question);
  }
  let every = |every, end| later(Some(every), Some(end));
  for (need, picture) in [
    (every(Every::Weekday, ("2026-03-19 09:00", 5)), "schedule-to-allow"),
    (
      every(Every::Minutes(30), ("2027-01-05 05:30", 6)),
      "schedule-to-allow-first",
    ),
  ] {
    let question = asked(&mut screen, asks("schedule", [need]));
    screen.picture(picture);
    withdrawn(&mut screen, question);
  }
}

#[test]
fn approvals_lead_to_the_change_wherever_a_language_names_the_files() {
  const GERMAN: Texts = Texts {
    language: "de",
    json_by_file: &[(
      "approvals",
      r#"{
        "edit_files": "{{files}} ändern",
        "files": { "one": "{{count}} Datei", "other": "{{count}} Dateien" },
        "list_resources": "{{resources}} auflisten",
        "resources": "die Ressourcen von {{server}}"
      }"#,
    )],
  };
  let stage = stage();
  let mut screen = opened(&stage);
  i18n::fall_back_on_english(screen.app(), |_| {});
  i18n::add(screen.app(), &GERMAN);
  i18n::speak(screen.app(), GERMAN.language);
  let resources = Need::ServerResource {
    server: "GitHub".to_owned(),
    uri: None,
  };
  assert_eq!(
    says(&mut screen, asks("list_mcp_resources", [resources])),
    "die Ressourcen von GitHub auflisten"
  );

  let question = asked(&mut screen, edit([file("src/a.rs"), file("src/b.rs")]));
  screen.desk.side.close(&Pane::Proposed { question });
  screen.settle();
  assert_eq!(screen.text("approval-body"), "2 Dateien ändern Show the change");
  assert_eq!(screen.text("approval-link-0"), "2 Dateien");
  screen.click("approval-link-0");
  screen.settle();
  assert!(shows_change(&screen, question));
}

#[test]
fn approvals_show_all_that_a_call_needs() {
  let stage = stage();
  let mut screen = opened(&stage);
  let read = Need::Read {
    path: ".env".to_owned(),
    outside: false,
    special: Some(Special::Keys),
  };
  let mut both = edit([file("src/a.rs"), file("src/b.rs")]);
  both.needs.insert(1, read);
  both.needs.push(runs("cargo test"));
  assert_eq!(
    says(&mut screen, both),
    "Edit 2 files Read .env likely to hold keys Run cargo test"
  );
}

#[test]
fn approvals_say_why_a_file_asks() {
  let stage = stage();
  let mut screen = opened(&stage);
  let of = |path: &str, special| File {
    special: Some(special),
    ..file(path)
  };
  let hook = Special::Runs(".git".to_owned());
  let repository = |folder: &str| Special::Repository(folder.to_owned());
  let outside = File {
    outside: true,
    ..file(r"E:\old\winter.csv")
  };
  let new = File {
    before: None,
    ..file("src/new.rs")
  };
  let gone = || File {
    after: None,
    ..file("src/old.rs")
  };
  for (file, expected) in [
    (file("src/import/csv.rs"), "Edit csv.rs"),
    (new, "Write new.rs"),
    (gone(), "Delete old.rs"),
    (outside, r"Edit E:\old\winter.csv outside the workspace"),
    (
      of(".git/hooks/pre-commit", hook),
      "Edit .git/hooks/pre-commit other programs run or obey what is in .git",
    ),
    (
      of("web/.npmrc", Special::Runs(".npmrc".to_owned())),
      "Edit web/.npmrc other programs run or obey it",
    ),
    (
      of("tools/bare/config", repository("tools/bare")),
      "Edit tools/bare/config git can run what is in tools/bare",
    ),
    (
      of("HEAD", repository(".")),
      "Edit HEAD git can run what is in the project",
    ),
    (of(".env", Special::Keys), "Edit .env likely to hold keys"),
  ] {
    assert_eq!(says(&mut screen, edit([file])), expected);
  }
  let vscode = Special::Runs(".vscode".to_owned());
  let several = [file("src/a.rs"), of(".vscode/tasks.json", vscode), gone()];
  assert_eq!(
    says(&mut screen, edit(several)),
    "Edit 3 files Among them .vscode/tasks.json other programs run or obey what is in .vscode"
  );
  assert_eq!(says(&mut screen, edit([gone(), gone()])), "Delete 2 files");
}

#[test]
fn approvals_say_what_was_left_out() {
  let stage = stage();
  let mut screen = opened(&stage);
  let changed = || File {
    before: left_out(12_000_000),
    after: left_out(12_400_000),
    ..file("sailings.json")
  };
  let new = File {
    before: None,
    after: left_out(17_000_000),
    ..file("sailings.json")
  };
  let typed = Need::Input {
    command: "sqlite3".to_owned(),
    text: Part::LeftOut { bytes: 17_000_000 },
    close: true,
  };
  let sent = Need::ServerTool {
    server: "GitHub".to_owned(),
    tool: "create_issue".to_owned(),
    arguments: Part::LeftOut { bytes: 17_000_000 },
  };
  let opened_by = Need::Open {
    url: "http://localhost:8080/".parse().unwrap(),
    script: Part::LeftOut { bytes: 17_000_000 },
  };
  for (asks, expected) in [
    (
      edit([changed()]),
      "Edit sailings.json 12 MB before, 12 MB after 24 MB left out, too large to be shown",
    ),
    (edit([new]), "Write sailings.json 17 MB left out, too large to be shown"),
    (
      asks("send_to_task", [typed]),
      "Type a text into sqlite3 and then close its input 17 MB left out, too large to be shown",
    ),
    (
      asks(
        "send_to_terminal",
        [Need::Terminal {
          typed: Part::LeftOut { bytes: 17_000_000 },
        }],
      ),
      "Type in the terminal a text 17 MB left out, too large to be shown",
    ),
    (
      asks("GitHub__create_issue", [sent]),
      "Use GitHub create_issue 17 MB left out, too large to be shown",
    ),
    (
      asks("browser", [opened_by]),
      "Open http://localhost:8080/ 17 MB left out, too large to be shown",
    ),
  ] {
    let number = asked(&mut screen, asks);
    assert_eq!(screen.text("approval-body"), expected);
    assert!(!shows_change(&screen, number), "there is nothing to compare");
    is_seen(&mut screen);
    screen.click("approval-allow");
    screen.settle();
    assert_eq!(answers(&stage), [(number, ONCE)], "{expected}");
  }

  let some = asked(&mut screen, edit([file("src/a.rs"), changed()]));
  assert!(shows_change(&screen, some));
  is_on_the_screen(&mut screen, some, false);
  assert_eq!(
    screen.text("approval-body"),
    "Edit 2 files +412 −96 Among them sailings.json 12 MB before, 12 MB after 24 MB left out, too large to be shown"
  );
}

#[test]
fn approvals_show_the_script_that_opens_a_site() {
  let stage = stage();
  let mut screen = opened(&stage);
  let code = "await page.goto(\"https://ferries.example/timetable\");\n\nshow(await page.look());";
  let call = ToolCall {
    id: "a1".to_owned(),
    tool: "browser".to_owned(),
    arguments: json!({ "code": code }),
  };
  let number = asked(&mut screen, scene::opens_a_site(call));
  assert_eq!(
    screen.text("approval-body"),
    format!("Open https://ferries.example/timetable script {code}")
  );
  screen.picture("approval-browser");
  is_seen(&mut screen);
  screen.click("approval-offers");
  screen.awaits_id("approval-offer-0");
  assert_eq!(screen.text("approval-offer-0"), "Allow this site in this chat");
  screen.click("approval-offer-0");
  screen.settle();
  assert_eq!(answers(&stage), [(number, Decision::Allow { offer: Some(0) })]);
}

#[test]
fn approvals_show_the_program_and_what_a_yes_means() {
  let stage = stage();
  let mut screen = opened(&stage);
  let script = "const win = computer.open(\"Explorer\").window();\nshow(win.look());";
  let note = "It can then do anything in this program, and start others from it.";
  let cases = [
    (
      "Explorer",
      Some("Microsoft"),
      r"C:\Windows\explorer.exe",
      Some(FarReaching::Explorer),
      "It can open, move and delete any of your files, and start other programs.",
      script,
    ),
    (
      "Microsoft Edge",
      Some("Microsoft"),
      r"C:\Program Files\Microsoft\Edge\msedge.exe",
      Some(FarReaching::Browser),
      "It can read, write and buy on sites where you are signed in. It can also start other programs.",
      "",
    ),
    (
      "Visual Studio Code",
      Some("Microsoft"),
      r"C:\Program Files\Microsoft VS Code\Code.exe",
      Some(FarReaching::Editor),
      "It can change any of your files, run commands and start other programs.",
      "",
    ),
    (
      "Settings",
      Some("Windows"),
      r"C:\Windows\ImmersiveControlPanel\SystemSettings.exe",
      Some(FarReaching::Settings),
      "It can change how this PC works and what protects it. It can also start other programs.",
      "",
    ),
    (
      "Parcel List",
      Some("North Harbours Software"),
      r"C:\Program Files\Parcels\parcel-list.exe",
      None,
      note,
      script,
    ),
  ];
  for (name, maker, file, far, says_so, code) in cases {
    let ask = app(name, maker, file, far, Part::Whole(code.to_owned()));
    let script = match code.is_empty() {
      true => String::new(),
      false => format!(" {code}"),
    };
    let expected = format!("Use {name} {} {says_so}{script}", maker.unwrap_or(""));
    assert_eq!(says(&mut screen, ask), expected);
  }

  let unknown = app(
    "Parcel \"List\"",
    None,
    r"C:\Tools\labels\label-printer.exe",
    None,
    Part::Whole(script.to_owned()),
  );
  assert_eq!(
    says(&mut screen, unknown),
    format!("Use Parcel \"List\" maker unknown C:\\Tools\\labels\\label-printer.exe {note} {script}")
  );
  let left_out = app(
    "Parcel List",
    Some("North Harbours Software"),
    r"C:\Program Files\Parcels\parcel-list.exe",
    None,
    Part::LeftOut { bytes: 17_000_000 },
  );
  assert_eq!(
    says(&mut screen, left_out),
    format!("Use Parcel List North Harbours Software {note} 17 MB left out, too large to be shown")
  );
  let mouse = asks(
    "computer",
    [Need::MouseAndKeyboard {
      script: Part::Whole("show(computer.mouse)".to_owned()),
    }],
  );
  assert_eq!(
    says(&mut screen, mouse),
    "Use your mouse and keyboard In every program that you allow in this chat. It waits when you use them. Esc stops it."
  );

  let number = asked(
    &mut screen,
    app(
      "Parcel List",
      Some("North Harbours Software"),
      r"C:\Program Files\Parcels\parcel-list.exe",
      None,
      Part::Whole(script.to_owned()),
    ),
  );
  assert_eq!(screen.text("approval-allow"), "Allow in this chat");
  assert!(!screen.is_there("approval-offers"));
  is_seen(&mut screen);
  screen.click("approval-allow");
  screen.settle();
  assert_eq!(answers(&stage), [(number, ONCE)]);
}

#[test]
fn approvals_of_programs_write_out_what_hides_and_fit_a_narrow_window() {
  let stage = stage();
  let mut screen = opened(&stage);
  screen.resize(640, 600);
  let name = format!("Parcel \u{202e}List {}", "with a very long name ".repeat(4));
  let file = format!(r"C:\Tools\Unexpected\Place For Labels\{}", "label-printer.exe");
  let ask = app(
    &name,
    None,
    &file,
    Some(FarReaching::Browser),
    Part::Whole("show(1);".to_owned()),
  );
  let number = asked(&mut screen, ask);
  assert_eq!(screen.sticks_out_of("approval"), [""; 0]);
  let said = screen.text("approval-body");
  assert!(said.contains(r"Parcel \u{202E}List"), "{said}");
  assert!(!said.contains('\u{202e}'));
  assert!(said.contains("maker unknown") && said.contains("Unexpected"));
  withdrawn(&mut screen, number);
}

#[test]
fn approvals_list_what_a_server_is_sent() {
  let stage = stage();
  let mut screen = opened(&stage);
  let mut sends = |arguments: Value| marked(&mut screen, sends(arguments));
  let issue = json!({
    "owner": "example",
    "title": "Import stops at a blank line",
    "body": "A blank line inside a CSV file goes to parse_row,\nwhich rejects it and stops the whole import.\n",
    "labels": ["bug"],
  });
  assert_eq!(
    sends(issue),
    "Use GitHub create_issue \
     owner example \
     title Import stops at a blank line \
     body A blank line inside a CSV file goes to parse_row,\nwhich rejects it and stops the whole import.[] 1 line end \
     labels [\"bug\"]"
  );
  assert_eq!(sends(json!({})), "Use GitHub create_issue");
  assert_eq!(sends(Value::Null), "Use GitHub create_issue");
  assert_eq!(sends(json!([1, "a"])), "Use GitHub create_issue [1,\"a\"]");
  assert_eq!(
    sends(json!({
      "draft": true,
      "labels": ["bug", "import"],
      "empty": "",
      "blank": " \n",
      "edge ": " a",
      "a name of many letters": 5,
      "assignees_and_reviewers": null,
      "code": "fn a() {\n    if b {\n                c();\n\n    }\n}",
      "json": "{\n  \"a\": 1\n}\n",
      "filter": {"path": "src/import/csv.rs", "since": "2026-03-12", "states": ["open", "closed"]},
    })),
    [
      "Use GitHub create_issue",
      "draft true",
      r#"labels ["bug","import"]"#,
      r#"empty """#,
      r#"blank " \n""#,
      r#""edge " " a""#,
      r#""a name of many letters" 5"#,
      "assignees_and_reviewers null",
      "code fn a() {\n    if b {\n                c();\n\n    }\n}",
      "json [] as text {\n  \"a\": 1\n}[] 1 line end",
      r#"filter {
  "path": "src/import/csv.rs",
  "since": "2026-03-12",
  "states": [
    "open",
    "closed"
  ]
}"#,
    ]
    .join(" ")
  );
}

#[test]
fn approvals_show_what_a_server_is_sent_as_what_it_is() {
  let stage = stage();
  let mut screen = opened(&stage);
  let mut of = |arguments: Value| {
    let says = marked(&mut screen, sends(arguments));
    says.strip_prefix("Use GitHub create_issue ").unwrap().to_owned()
  };
  for (text, says) in [
    ("rm -rf build", "text rm -rf build"),
    ("rm -rf build\n", r#"text "rm -rf build\n""#),
    ("rm -rf build\n\n", r#"text "rm -rf build\n\n""#),
    ("rm -rf build\r\n", r#"text "rm -rf build\r\n""#),
    ("\nrm -rf build", r#"text "\nrm -rf build""#),
    ("rm -rf build ", r#"text "rm -rf build ""#),
    ("cd ..\nrm", "text cd ..\nrm"),
    ("cd ..\nrm\n", "text cd ..\nrm[] 1 line end"),
    ("cd ..\nrm\r\n\r\n", "text cd ..\nrm[] 2 line ends"),
    ("cd ..\nrm ", "text cd ..\nrm[] 1 space"),
    ("cd ..\nrm \n", "text cd ..\nrm[][] 1 space 1 line end"),
    ("cd ..\nrm\n ", "text cd ..\nrm[][] 1 line end 1 space"),
    ("cd .. \nrm", "text cd ..[]\nrm 1 space"),
    ("cd ..\n  \nrm", "text cd ..\n[]\nrm 2 spaces"),
    ("cd ..\n\nrm", "text cd ..\n\nrm"),
    ("false", r#"text "false""#),
    ("5", r#"text "5""#),
    ("null", r#"text "null""#),
    ("[1]", r#"text "[1]""#),
    (r#""rm""#, r#"text "\"rm\"""#),
    ("[\n  1\n]", "text [] as text [\n  1\n]"),
  ] {
    assert_eq!(of(json!({ "text": text })), says, "{text:?}");
  }
  for (value, says) in [
    (json!(false), "text false"),
    (json!(5), "text 5"),
    (json!(null), "text null"),
    (json!([1]), "text [1]"),
  ] {
    assert_eq!(of(json!({ "text": value })), says);
  }
  assert_eq!(of(json!({ "": 1 })), r#""" 1"#);
  assert_eq!(of(json!({ r#""""#: 1 })), r#""\"\"" 1"#);
}

#[test]
fn approvals_open_a_change_by_itself_and_wait_until_it_is_seen() {
  let stage = stage();
  let mut screen = opened(&stage);
  let files = (0..14).map(|at| file(&format!("src/{at}.rs")));
  let question = asked(&mut screen, edit(files));
  assert!(shows_change(&screen, question));
  let tries = |screen: &mut Screen<'_>| {
    is_seen(screen);
    screen.click("approval-allow");
    screen.key("Ctrl+Enter");
    screen.settle();
    answers(&stage)
  };
  // As while the files are being compared.
  screen.desk.side.shown().set(None);
  screen.settle();
  assert_eq!(screen.text("approval-body"), "Edit 14 files");
  assert_eq!(tries(&mut screen), []);
  is_on_the_screen(&mut screen, question + 1, false);
  assert_eq!(screen.text("approval-body"), "Edit 14 files");
  assert_eq!(tries(&mut screen), []);
  is_on_the_screen(&mut screen, question, true);
  assert_eq!(screen.text("approval-body"), "Edit 14 files a line is cut +412 −96");
  assert_eq!(tries(&mut screen), []);
  is_on_the_screen(&mut screen, question, false);
  assert_eq!(screen.text("approval-body"), "Edit 14 files +412 −96");
  assert_eq!(tries(&mut screen), [(question, ONCE)]);
  assert!(!shows_change(&screen, question));
}

#[test]
fn approvals_deny_a_change_that_is_not_on_the_screen() {
  let stage = stage();
  let mut screen = opened(&stage);
  let question = asked(&mut screen, edit([file("src/a.rs")]));
  is_seen(&mut screen);
  screen.click("approval-deny");
  screen.settle();
  assert_eq!(answers(&stage), [(question, DENIED)]);
}

#[test]
fn approvals_open_the_change_again_with_its_question() {
  let stage = stage();
  let mut screen = opened(&stage);
  let question = asked(&mut screen, edit([file("src/a.rs")]));
  let pane = Pane::Proposed { question };
  screen.open(PARSER);
  assert!(!screen.desk.side.is_open(&pane));
  screen.open(CSV);
  screen.settle();
  assert!(screen.desk.side.shows(&pane));

  screen.desk.side.close(&pane);
  screen.settle();
  let next = asked(&mut screen, edit([file("src/b.rs")]));
  assert!(!screen.desk.side.is_open(&pane), "the person has closed it");
  screen.click("approval-link-0");
  screen.settle();
  assert!(screen.desk.side.shows(&pane));

  screen.desk.side.close(&pane);
  withdrawn(&mut screen, question);
  assert!(!shows_change(&screen, next), "they have closed it in this turn");
  screen.click("approval-link-0");
  screen.settle();
  assert!(shows_change(&screen, next));
}

fn in_a_turn() -> Stage {
  Stage::with(world_in_a_turn())
}

fn world_in_a_turn() -> World {
  let mut chat = scene::csv(Far::Passed);
  chat.wait(20);
  begins_a_turn(&mut chat);
  chat.ends_at(scene::now());
  scene::world_with(chat)
}

fn begins_a_turn(chat: &mut Conversation) {
  chat.said("Mend the others as well.");
  chat.begins(&scene::codex());
  chat.text(
    "I’ll mend one file after the other, and each of them is a change of its own that you see before it is made.",
  );
}

fn wants_to_edit(screen: &mut Screen<'_>, call: &str, path: &str) -> u64 {
  wants_to_edit_as(screen, who("Codex"), call, path)
}

fn wants_to_edit_as(screen: &mut Screen<'_>, who: Who, call: &str, path: &str) -> u64 {
  let mut approval = edit([file(path)]);
  approval.call.id = call.to_owned();
  asked_by(screen, who, approval)
}

fn answered(screen: &mut Screen<'_>, question: u64, decision: Decision) {
  let reply = Reply::Decision(decision);
  screen.stage.chat(CSV, |chat| chat.answered(question, reply));
  screen.settle();
}

fn is_applied(screen: &mut Screen<'_>, call: &str, who: Who, path: &str) {
  let edited = Edited {
    path: path.to_owned(),
    from: None,
    how: How::Changed,
    lines: Some(Lines { added: 1, removed: 1 }),
    who,
  };
  screen.stage.chat(CSV, |chat| chat.edits(call, edited));
  screen.settle();
}

fn turn_ends(screen: &mut Screen<'_>) {
  screen.stage.chat(CSV, |chat| chat.ends(Ended::Done));
  screen.settle();
}

fn proposes_something(screen: &Screen<'_>) -> bool {
  screen.desk.side.is_open(&Pane::Proposed { question: 0 })
}

#[test]
fn approvals_keep_the_change_where_it_is_until_the_turn_is_over() {
  for less_motion in [false, true] {
    let mut world = world_in_a_turn();
    // In others an agent works, and its ring turns.
    world.chats.truncate(1);
    let stage = Stage::with(world);
    let mut screen = opened(&stage);
    if less_motion {
      screen.reduce_motion();
    }
    let alone = screen.bounds("lines-in-sight");
    let mut question = wants_to_edit(&mut screen, "e0", "src/0.rs");
    screen.awaits_id("proposed-file-0");
    screen.hold_still();
    let place = |screen: &mut Screen<'_>| {
      let (lines, pane) = (screen.bounds("lines-in-sight"), screen.bounds("close-proposed"));
      (lines.x, lines.width, pane.x, pane.y)
    };
    let stood = place(&mut screen);
    assert!(stood.1 < alone.width, "the pane has its place beside the chat");
    let stays = |screen: &mut Screen<'_>, says: &str| {
      for _ in 0..5 {
        assert_eq!(place(screen), stood, "{says}");
        screen.after(Duration::from_millis(50));
      }
      screen.until(says, |screen| {
        screen.is_there("proposed-file-0") && screen.text("proposed-file-0").contains(says)
      });
      assert_eq!(place(screen), stood, "{says}");
    };
    for at in 0..4 {
      stays(&mut screen, "not applied yet");
      let (call, path) = (format!("e{at}"), format!("src/{at}.rs"));
      match at % 2 {
        0 => {
          answered(&mut screen, question, ONCE);
          stays(&mut screen, "not applied yet");
          is_applied(&mut screen, &call, who("Codex"), &path);
          stays(&mut screen, "by Codex");
        }
        _ => {
          answered(&mut screen, question, DENIED);
          stays(&mut screen, "not applied");
          assert!(!screen.text("proposed-file-0").contains("yet"));
        }
      }
      let says = screen.text("proposed-file-0");
      assert!(says.contains(&format!("{at}.rs")), "{at}: {says}");
      if at < 3 {
        question = wants_to_edit(&mut screen, &format!("e{}", at + 1), &format!("src/{}.rs", at + 1));
      }
    }
    turn_ends(&mut screen);
    screen.until("the pane is gone", |screen| !screen.is_there("close-proposed"));
    screen.after(Duration::from_millis(240));
    assert_eq!(screen.bounds("lines-in-sight").width, alone.width);
    screen.draws_in(Duration::from_millis(1000));
    assert_eq!(screen.draws_in(Duration::from_millis(1000)), 0);
  }
}

#[test]
fn approvals_open_no_change_again_that_was_put_away_in_this_turn() {
  let helpers = Pane::Helpers { helper: None };
  for puts_away in ["the cross", "another pane"] {
    let stage = in_a_turn();
    let mut screen = opened(&stage);
    let first = wants_to_edit(&mut screen, "e1", "src/1.rs");
    match puts_away {
      "the cross" => screen.click("close-proposed"),
      _ => screen.desk.side.open(helpers.clone()),
    }
    screen.settle();
    answered(&mut screen, first, ONCE);
    screen
      .stage
      .chat(CSV, |chat| chat.add(What::SaidMeanwhile("Go on.".to_owned())));
    let second = wants_to_edit(&mut screen, "e2", "src/2.rs");
    assert!(!proposes_something(&screen), "{puts_away}");
    assert_eq!(screen.is_there("tab-proposed"), puts_away != "the cross");
    assert_eq!(screen.desk.side.is_open(&helpers), puts_away != "the cross");
    screen.click("approval-link-0");
    screen.settle();
    assert!(shows_change(&screen, second), "{puts_away}");

    answered(&mut screen, second, ONCE);
    turn_ends(&mut screen);
    assert!(shows_change(&screen, second), "the person has opened it themself");
    screen.click("close-proposed");
    screen.settle();
    screen.stage.chat(CSV, begins_a_turn);
    let third = wants_to_edit(&mut screen, "e3", "src/3.rs");
    assert!(shows_change(&screen, third), "it is another turn");
  }
}

#[test]
fn approvals_let_a_change_wait_with_a_dot_where_the_pane_would_lie_over_the_chat() {
  let stage = in_a_turn();
  let mut screen = opened(&stage);
  screen.resize(760, 900);
  screen.click("message-text");
  let dot = |screen: &mut Screen<'_>, id: &str| screen.dot(id);
  let needs = Some("Needs you".to_owned());

  let first = wants_to_edit(&mut screen, "e1", "src/1.rs");
  assert!(!proposes_something(&screen) && !screen.is_there("place-of-panes"));
  assert_eq!(dot(&mut screen, "title-bar-panes"), needs);
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
  screen.desk.side.open(CHANGES);
  screen.settle();
  assert_eq!(dot(&mut screen, "tab-proposed"), needs);
  assert_eq!(dot(&mut screen, "title-bar-panes"), None, "it stands at the tab");
  screen.click("close-panes");
  screen.settle();
  assert_eq!(dot(&mut screen, "title-bar-panes"), needs);

  screen.click("approval-link-0");
  screen.settle();
  assert!(shows_change(&screen, first));
  assert_eq!(dot(&mut screen, "tab-proposed"), None);
  screen.click("close-panes");
  screen.settle();
  assert_eq!(dot(&mut screen, "title-bar-panes"), None, "it was seen");

  answered(&mut screen, first, ONCE);
  let second = wants_to_edit(&mut screen, "e2", "src/2.rs");
  assert!(!proposes_something(&screen));
  assert_eq!(dot(&mut screen, "title-bar-panes"), needs, "it is another one");
  answered(&mut screen, second, DENIED);
  assert_eq!(dot(&mut screen, "title-bar-panes"), None, "nothing waits any more");

  screen.resize(1440, 900);
  screen.desk.side.open(CHANGES);
  screen.desk.side.enlarge(true);
  screen.settle();
  turn_ends(&mut screen);
  screen.stage.chat(CSV, begins_a_turn);
  wants_to_edit(&mut screen, "e3", "src/3.rs");
  assert!(
    screen.desk.side.is_open(&CHANGES),
    "large it lies over the chat as well"
  );
  assert_eq!(dot(&mut screen, "tab-proposed"), needs);
}

#[test]
fn approvals_keep_a_change_that_was_opened_from_a_closed_narrow_pane_after_the_turn() {
  for was_put_away in [false, true] {
    let stage = in_a_turn();
    let mut screen = opened(&stage);
    screen.resize(if was_put_away { 1440 } else { 760 }, 900);
    let question = wants_to_edit(&mut screen, "e1", "src/1.rs");
    assert_eq!(proposes_something(&screen), was_put_away);
    if was_put_away {
      screen.click("close-panes");
      screen.settle();
    }
    screen.click("approval-link-0");
    screen.settle();
    assert!(shows_change(&screen, question));
    answered(&mut screen, question, ONCE);
    turn_ends(&mut screen);
    assert!(shows_change(&screen, question), "the person has opened it themself");
  }
}

#[test]
fn approvals_give_the_pane_of_the_person_back_after_the_turn() {
  let stage = in_a_turn();
  let mut screen = opened(&stage);
  screen.desk.side.open(CHANGES);
  let question = wants_to_edit(&mut screen, "e1", "src/1.rs");
  assert!(shows_change(&screen, question) && !screen.desk.side.is_open(&CHANGES));
  answered(&mut screen, question, ONCE);
  assert!(shows_change(&screen, question));
  turn_ends(&mut screen);
  assert!(!proposes_something(&screen) && screen.desk.side.is_open(&CHANGES));
}

#[test]
fn approvals_show_what_became_of_a_change_after_another_chat() {
  let stage = in_a_turn();
  let mut screen = opened(&stage);
  let question = wants_to_edit(&mut screen, "e1", "src/1.rs");
  answered(&mut screen, question, ONCE);
  is_applied(&mut screen, "e1", who("Codex"), "src/1.rs");
  screen.open(PARSER);
  screen.settle();
  assert!(!proposes_something(&screen));
  screen.open(CSV);
  screen.awaits_id("proposed-file-0");
  assert!(shows_change(&screen, question));
  assert!(screen.text("proposed-file-0").contains("by Codex"));

  screen.click("close-proposed");
  screen.open(PARSER);
  screen.open(CSV);
  wants_to_edit(&mut screen, "e2", "src/2.rs");
  assert!(
    !proposes_something(&screen),
    "it is still the turn in which they have closed it"
  );
}

#[test]
fn approvals_give_the_pane_of_the_person_back_when_the_next_turn_has_begun_elsewhere() {
  let stage = in_a_turn();
  let mut screen = opened(&stage);
  screen.desk.side.open(CHANGES);
  let first = wants_to_edit(&mut screen, "e1", "src/1.rs");
  answered(&mut screen, first, ONCE);
  assert!(shows_change(&screen, first));
  screen.open(PARSER);
  stage.chat(CSV, |chat| {
    chat.ends(Ended::Done);
    begins_a_turn(chat);
  });
  screen.open(CSV);
  screen.settle();
  assert!(!proposes_something(&screen) && screen.desk.side.is_open(&CHANGES));
  let second = wants_to_edit(&mut screen, "e2", "src/2.rs");
  assert!(shows_change(&screen, second));
}

#[test]
fn approvals_remember_that_a_change_was_put_away_when_the_window_has_let_go_of_the_chat() {
  let mut world = world_in_a_turn();
  let others: Vec<_> = (100..112).collect();
  for id in &others {
    let mut other = world.chat(PARSER).expect("it is there").clone();
    other.listed.id = *id;
    world.chats.push(other);
  }
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  let first = wants_to_edit(&mut screen, "e1", "src/1.rs");
  screen.click("close-proposed");
  screen.settle();
  answered(&mut screen, first, DENIED);
  let identity = |screen: &Screen<'_>| screen.desk.known.shown().get_untracked().identity;
  let before = identity(&screen);
  for id in others {
    screen.open(id);
  }
  let mut approval = edit([file("src/2.rs")]);
  approval.call.id = "e2".to_owned();
  let second = stage.chat(CSV, |chat| chat.asks(who("Codex"), Question::Approval(approval)));
  screen.open(CSV);
  screen.settle();
  assert_ne!(identity(&screen), before, "the window has let go of it");
  screen.awaits_id("approval");
  assert!(!proposes_something(&screen), "it is still the same turn");

  answered(&mut screen, second, DENIED);
  turn_ends(&mut screen);
  screen.stage.chat(CSV, begins_a_turn);
  let third = wants_to_edit(&mut screen, "e3", "src/3.rs");
  assert!(shows_change(&screen, third));
}

#[test]
fn approvals_keep_the_change_of_a_helper_that_works_on_after_the_turn() {
  let stage = in_a_turn();
  let mut screen = opened(&stage);
  let begun = HelperNews::Begun {
    by: scene::deepseek_flash(),
    name: "routes".to_owned(),
    task: "Mend the routes.".to_owned(),
    call: "d1".to_owned(),
    terms: Box::default(),
  };
  screen.stage.chat(CSV, |chat| {
    chat.helps(7, begun);
    chat.add(What::Ended(Ended::Done));
  });
  let deepseek = helper("DeepSeek", "Codex", 7);
  let question = wants_to_edit_as(&mut screen, deepseek.clone(), "e1", "src/1.rs");
  answered(&mut screen, question, ONCE);
  is_applied(&mut screen, "e1", deepseek, "src/1.rs");
  screen.awaits_id("proposed-file-0");
  assert!(screen.text("proposed-file-0").contains("by routes · DeepSeek"));
  screen
    .stage
    .chat(CSV, |chat| chat.helps(7, HelperNews::Ended(Ended::Done)));
  screen.settle();
  assert!(!proposes_something(&screen));
}

#[test]
fn approvals_leave_the_sidebar_over_the_page_when_only_the_change_is_another_one() {
  let stage = in_a_turn();
  let mut screen = opened(&stage);
  screen.resize(800, 900);
  let first = wants_to_edit(&mut screen, "e1", "src/1.rs");
  screen.click("title-bar-sidebar");
  screen.settle();
  assert!(screen.is_there("sidebar-over"));
  answered(&mut screen, first, ONCE);
  let second = wants_to_edit(&mut screen, "e2", "src/2.rs");
  assert!(shows_change(&screen, second) && screen.is_there("sidebar-over"));
}

#[test]
fn approvals_show_a_change_again_before_it_can_be_allowed() {
  let stage = Stage::with(scene::world_with(scene::csv_edit_asked()));
  let mut screen = opened(&stage);
  let is_compared = |screen: &Screen<'_>| screen.desk.side.shown().get_untracked().is_some();
  screen.until("the change is compared", |screen| is_compared(screen));
  assert_eq!(screen.text("approval-body"), "Edit csv.rs +1 −1");
  for opens in ["the button", "Ctrl+Enter"] {
    is_seen(&mut screen);
    screen.click("close-proposed");
    screen.settle();
    assert_eq!(screen.text("approval-body"), "Edit csv.rs Show the change");
    is_seen(&mut screen);
    match opens {
      "the button" => screen.click("approval-show"),
      _ => screen.key(opens),
    }
    screen.key("Ctrl+Enter");
    screen.until("the change is compared again", |screen| is_compared(screen));
    assert!(screen.is_there("close-proposed"), "{opens}");
    assert_eq!(screen.text("approval-body"), "Edit csv.rs +1 −1");
    screen.key("Ctrl+Enter");
    screen.click("approval-allow");
    screen.settle();
    assert_eq!(answers(&stage), [], "{opens}");
  }
  is_seen(&mut screen);
  screen.key("Ctrl+Enter");
  screen.settle();
  let [(_, answer)] = &answers(&stage)[..] else {
    panic!("it is allowed once")
  };
  assert_eq!(*answer, ONCE);
}

#[test]
fn approvals_lead_into_the_change_that_they_show_and_back() {
  let stage = Stage::with(scene::world_with(scene::csv_edit_asked()));
  for (width, has_another) in [(1440, false), (900, false), (1440, true)] {
    for opens in [
      "Enter",
      "a click",
      "a double click",
      "one with the clock set back",
      "the link",
    ] {
      let mut screen = Screen::on(&stage);
      screen.resize(width, 900);
      screen.open(CSV);
      let side = screen.desk.side.clone();
      screen.awaits_id("close-proposed");
      screen.click("close-proposed");
      if has_another {
        side.open(CHANGES);
      }
      is_seen(&mut screen);
      let show = screen.bounds("approval-show").center();
      match opens {
        "Enter" => {
          tabs_to(&mut screen, "approval-show");
          screen.key("Enter");
        }
        "a click" => screen.click("approval-show"),
        "a double click" | "one with the clock set back" => {
          screen.click("approval-show");
          screen.settle();
          if opens != "a double click" {
            stage.at("2026-03-01 08:00");
          }
          screen.click_at(show.0, show.1, MouseButton::Left, 2);
        }
        _ => screen.click("approval-link-0"),
      }
      screen.settle();
      let case = format!("{opens} at {width}, {has_another}");
      assert_eq!(screen.focus().as_deref(), Some("tab-proposed"), "{case}");
      screen.key("Esc");
      screen.settle();
      assert!(!screen.is_there("close-proposed"), "{case}");
      assert_eq!(side.is_open(&CHANGES), has_another, "{case}");
      assert_eq!(screen.focus().as_deref(), Some("approval-link-0"), "{case}");
    }
  }
}

#[test]
fn approvals_lead_back_to_the_other_tab_after_the_settings() {
  let stage = stage();
  let mut screen = opened(&stage);
  let side = screen.desk.side.clone();
  let question = asked(&mut screen, edit([file("src/a.rs")]));
  is_on_the_screen(&mut screen, question, false);
  screen.click("close-proposed");
  side.open(CHANGES);
  is_seen(&mut screen);
  tabs_to(&mut screen, "approval-show");
  screen.key("Enter");
  screen.settle();
  screen.key("Ctrl+,");
  screen.settle();
  assert_eq!(screen.focus().as_deref(), Some("settings-general"));
  screen.key(BACK);
  screen.settle();
  tabs_to(&mut screen, "enlarge-panes");
  screen.key("Esc");
  screen.settle();
  assert!(!screen.is_there("close-proposed") && side.is_open(&CHANGES));
  assert_eq!(screen.focus().as_deref(), Some("message-text"));
}

#[test]
fn approvals_lead_from_a_pane_to_the_tab_of_the_change_that_comes_before_it() {
  let of_a_file = "changed-file-src/import/csv.rs";
  for (width, begins, goes_to, goes_back) in [
    (1440, of_a_file, "tab-proposed", "tab-changes"),
    (900, of_a_file, "tab-proposed", "tab-changes"),
    (1440, "enlarge-panes", "enlarge-panes", "enlarge-panes"),
  ] {
    let stage = stage();
    let mut screen = opened(&stage);
    screen.resize(width, 900);
    screen.desk.side.open(CHANGES);
    screen.settle();
    tabs_to(&mut screen, begins);
    let is_in = |screen: &Screen<'_>, expected: &str, change: &str| {
      let focus = screen.focus();
      assert_eq!(focus.as_deref(), Some(expected), "{change} at {width}, from {begins}");
    };
    let first = asked(&mut screen, edit([file("src/a.rs")]));
    let next = asked(&mut screen, edit([file("src/b.rs")]));
    assert!(shows_change(&screen, first));
    is_in(&screen, goes_to, "the first");
    withdrawn(&mut screen, first);
    assert!(shows_change(&screen, next));
    is_in(&screen, goes_to, "the next");
    withdrawn(&mut screen, next);
    is_in(&screen, goes_back, "none any more");

    screen.click("message-text");
    let last = asked(&mut screen, edit([file("src/c.rs")]));
    assert!(shows_change(&screen, last));
    assert_eq!(screen.focus().as_deref(), Some("message-text"));
  }
}

#[test]
fn approvals_lead_on_from_a_change_that_is_closed_before_another_tab() {
  for (width, stop, key, comes_to) in [
    (1440, "close-proposed", "Enter", "tab-changes"),
    (900, "close-proposed", "Enter", "tab-changes"),
    (900, "tab-proposed", "Delete", "tab-changes"),
    (760, "enlarge-panes", "Esc", "message-text"),
  ] {
    let stage = stage();
    let mut screen = opened(&stage);
    screen.resize(width, 900);
    screen.desk.side.open(CHANGES);
    let question = asked(&mut screen, edit([file("src/a.rs")]));
    assert_eq!(
      shows_change(&screen, question),
      width != 760,
      "it would lie over the chat"
    );
    screen.desk.side.goes_to(Pane::Proposed { question });
    screen.settle();
    tabs_to(&mut screen, stop);
    screen.key(key);
    screen.settle();
    assert!(!shows_change(&screen, question), "{key} at {width}");
    assert_eq!(screen.desk.side.is_open(&CHANGES), key != "Esc", "{key} at {width}");
    assert_eq!(screen.focus().as_deref(), Some(comes_to), "{key} at {width}");
  }
}

#[test]
fn approvals_put_a_further_change_into_its_tab_behind_the_one_that_was_chosen() {
  let stage = in_a_turn();
  let mut screen = opened(&stage);
  screen.desk.side.open(CHANGES);
  let first = wants_to_edit(&mut screen, "e1", "src/1.rs");
  assert!(shows_change(&screen, first));
  screen.settle();
  screen.click("tab-changes");
  answered(&mut screen, first, ONCE);
  let second = wants_to_edit(&mut screen, "e2", "src/2.rs");
  let opened = screen.desk.side.opened().get_untracked();
  assert_eq!(*opened.tabs, [CHANGES, Pane::Proposed { question: second }]);
  assert!(screen.desk.side.is_open(&CHANGES), "nobody is taken away from it");
  screen.click("tab-proposed");
  assert!(shows_change(&screen, second));

  screen.click("tab-changes");
  answered(&mut screen, second, ONCE);
  turn_ends(&mut screen);
  assert!(!screen.is_there("tab-proposed"));
  screen.stage.chat(CSV, begins_a_turn);
  let third = wants_to_edit(&mut screen, "e3", "src/3.rs");
  assert!(shows_change(&screen, third), "it is another turn");
}

#[test]
fn approvals_leave_a_pane_put_away_for_the_rest_of_the_turn() {
  let stage = in_a_turn();
  let mut screen = opened(&stage);
  let first = wants_to_edit(&mut screen, "e1", "src/1.rs");
  screen.settle();
  screen.click("close-panes");
  answered(&mut screen, first, ONCE);
  let second = wants_to_edit(&mut screen, "e2", "src/2.rs");
  assert!(!proposes_something(&screen));
  screen.click("title-bar-panes");
  assert!(shows_change(&screen, second), "it is there for whoever wants it");
}

#[test]
fn approvals_open_a_change_only_when_it_is_its_turn() {
  let stage = stage();
  let mut screen = opened(&stage);
  let first = asked(&mut screen, command("cargo fmt"));
  let change = asked(&mut screen, edit([file("src/a.rs")]));
  assert!(!shows_change(&screen, change));
  withdrawn(&mut screen, first);
  assert!(shows_change(&screen, change));
}

#[test]
fn approvals_offer_what_the_runner_offers() {
  let stage = stage();
  let mut screen = opened(&stage);
  let named = str::to_owned;
  let archive = r"E:\code\ferry-archive";
  let still_asks = "Still asks for files outside the workspace, likely to hold keys or run by other programs.";
  for (offers, expected) in [
    (
      vec![Offer::Command(named("ls"))],
      vec!["Allow this command in this chat"],
    ),
    (
      vec![Offer::Secrets(vec![named("TOKEN")])],
      vec!["Allow this secret in this chat TOKEN"],
    ),
    (
      vec![Offer::File(named("a.csv")), Offer::Folder(named(archive))],
      vec!["Allow this file in this chat", "Trust this folder ferry-archive"],
    ),
    (
      vec![Offer::File(named("a.rs")), Offer::Tool(named("edit_file"))],
      vec![
        "Allow this file in this chat",
        "Allow changing parts of files in this chat",
      ],
    ),
    (
      vec![Offer::Tool(named("write_file"))],
      vec!["Allow writing whole files in this chat"],
    ),
    (
      vec![Offer::Tool(named("apply_patch"))],
      vec!["Allow patches in this chat"],
    ),
    (
      vec![
        Offer::ServerTool {
          server: named("GitHub"),
          tool: named("edit_file"),
        },
        Offer::Server(named("GitHub")),
      ],
      vec!["Allow edit_file in this chat", "Allow all of GitHub in this chat"],
    ),
    (
      vec![Offer::Site(named("www.rfc-editor.org"))],
      vec!["Allow this site in this chat"],
    ),
    (
      vec![Offer::Tool(named("web_search"))],
      vec!["Allow web searches in this chat"],
    ),
  ] {
    let is_command = matches!(&*offers, [Offer::Command(_)]);
    let changes_files = offers
      .iter()
      .any(|offer| matches!(offer, Offer::Tool(tool) if tool != "web_search"));
    let patches = offers.contains(&Offer::Tool(named("apply_patch")));
    let approval = Approval {
      offers,
      ..command("ls")
    };
    for chosen in 0..=expected.len() {
      let question = asked(&mut screen, approval.clone());
      is_seen(&mut screen);
      screen.click("approval-offers");
      screen.settle();
      assert!(screen.text("approval-once").starts_with("Allow once"));
      assert_eq!(screen.shows("Commands aren’t sandboxed."), is_command);
      assert_eq!(screen.shows(still_asks), changes_files);
      assert_eq!(screen.shows("A patch adds, changes, moves and deletes files."), patches);
      let shown = (0..).map(|at| format!("approval-offer-{at}"));
      let shown = shown.take_while(|offer| screen.is_there(offer));
      let shown: Vec<_> = shown.map(|offer| screen.text(&offer)).collect();
      assert_eq!(shown, expected);
      let (press, offer) = match chosen {
        0 => ("approval-once".to_owned(), None),
        at => (format!("approval-offer-{}", at - 1), Some(at - 1)),
      };
      screen.click(&press);
      screen.settle();
      assert_eq!(answers(&stage), [(question, Decision::Allow { offer })]);
    }
  }
}

#[test]
fn approvals_hear_ctrl_enter_wherever_the_focus_is() {
  let stage = stage();
  let mut screen = opened(&stage);
  let mut question = asked(&mut screen, command("ls"));
  is_seen(&mut screen);
  screen.key("Enter");
  screen.settle();
  assert_eq!(answers(&stage), []);
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), [(question, ONCE)]);

  question = asked(&mut screen, command("ls"));
  screen.desk.side.open(Pane::Changes { file: None });
  is_seen(&mut screen);
  screen.desk.dialogs.open(Dialog::Search);
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), []);
  screen.desk.dialogs.close_all();
  screen.settle();
  screen.click("approval-offers");
  screen.key("Esc");
  screen.settle();
  assert_eq!(answers(&stage), []);
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), [(question, ONCE)]);
}

#[test]
fn approvals_take_nothing_that_was_meant_for_what_was_there_before() {
  let stage = stage();
  let mut screen = opened(&stage);
  let first = asked(&mut screen, command("cargo fmt"));
  let second = asked(&mut screen, command("cargo test"));
  is_seen(&mut screen);
  screen.key("Ctrl+Enter");
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.click("approval-allow");
  screen.settle();
  assert_eq!(answers(&stage), [(first, ONCE)]);
  is_seen(&mut screen);

  stage.chat(PARSER, |chat| {
    chat.asks(who("Codex"), Question::Approval(command("ls")))
  });
  screen.open(PARSER);
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.click("approval-allow");
  screen.settle();
  screen.open(CSV);
  screen.settle();
  screen.key("Ctrl+Enter");
  screen.click("approval-allow");
  screen.settle();
  assert_eq!(answers(&stage), []);
  is_seen(&mut screen);
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), [(second, ONCE)]);
}

#[test]
fn approvals_draw_the_page_once_with_a_change_that_is_there_already() {
  let stage = stage();
  let mut screen = opened(&stage);
  let question = asked(&mut screen, edit([file("src/a.rs")]));
  screen.open(PARSER);
  let renders = screen.renders(|screen| screen.open(CSV));
  assert!(shows_change(&screen, question));
  assert_eq!(renders.get("Panes"), Some(&1), "{renders:?}");
  assert_eq!(
    renders.get("ApprovalRow"),
    Some(&2),
    "again once its lines are known: {renders:?}"
  );
}

#[test]
fn approvals_name_the_helper_that_asks() {
  let stage = stage();
  let mut screen = opened(&stage);
  let of_a_helper = asked_by(&mut screen, helper("DeepSeek", "Claude Code", 1), command("cargo test"));
  assert_eq!(
    screen.text("approval-body"),
    "tests · DeepSeek · Main · deepseek-flash Run cargo test"
  );
  withdrawn(&mut screen, of_a_helper);
  asked(&mut screen, command("cargo test"));
  assert_eq!(screen.text("approval-body"), "Run cargo test");
}

fn makes_a_package(begun: u64) -> Task {
  Task {
    id: 7,
    who: helper("DeepSeek", "Codex", 1),
    call: "far".to_owned(),
    command: "npm init".to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: Some("Makes a package".to_owned()),
    background: true,
    begun,
    state: TaskState::Running,
    from_terminal: false,
  }
}

fn typed() -> Approval {
  let need = Need::Input {
    command: "npm init".to_owned(),
    text: Part::Whole("yes\n".to_owned()),
    close: false,
  };
  let mut typed = asks("send_to_task", [need]);
  typed.call.arguments = json!({"task": 7, "text": "yes\n"});
  typed
}

#[test]
fn approvals_say_what_the_agent_says_of_its_command_as_soon_as_that_is_known() {
  let stage = stage();
  let mut screen = opened(&stage);
  asked_by(&mut screen, who("Claude Code"), typed());
  assert!(!screen.is_there("approval-command-0"), "the command is not known yet");
  let tells = |screen: &mut Screen<'_>, change: &dyn Fn(&mut Conversation)| {
    screen.renders(|screen| {
      screen.stage.chat(CSV, change);
      screen.settle();
    })
  };
  tells(&mut screen, &|chat| chat.runs(makes_a_package(chat.at)));
  assert!(screen.is_there("approval-command-0"));
  let renders = tells(&mut screen, &|chat| chat.is_over(7, 0));
  assert_eq!(renders.get("ApprovalRow"), None, "it says the same: {renders:?}");
}

#[test]
fn approvals_say_what_the_agent_says_of_its_command() {
  let stage = stage();
  stage.chat(CSV, |chat| chat.runs(makes_a_package(chat.at)));
  let mut screen = opened(&stage);
  let with = |arguments: Value, approval: Approval| Approval {
    call: ToolCall {
      arguments,
      ..approval.call
    },
    ..approval
  };
  let says = |description: Value| json!({ "command": "cargo test", "description": description });
  let long: String = (1..=40).map(|number| format!("echo {number}\n")).collect();
  for (approval, said) in [
    (
      with(says(json!("Runs the tests")), command("cargo test")),
      Some("Claude Code: Runs the tests"),
    ),
    (
      with(says(json!("Counts them all")), command(&long)),
      Some("Claude Code: Counts them all"),
    ),
    (with(says(json!(" ")), command("cargo test")), None),
    (with(says(json!(["Runs"])), command("cargo test")), None),
    (typed(), Some("DeepSeek, for Codex: Makes a package")),
    (
      with(json!({"task": 8, "text": "yes\n", "description": "Nothing"}), typed()),
      None,
    ),
  ] {
    let asked = asked_by(&mut screen, who("Claude Code"), approval);
    assert_eq!(screen.is_there("approval-command-0"), said.is_some(), "{said:?}");
    if let Some(said) = said {
      assert!(!screen.shows(said));
      let place = screen.bounds("approval-command-0");
      screen.hover_at(place.x + 10.0, place.y + 10.0);
      screen.wait(HALF_A_SECOND);
      screen.wait(HALF_A_SECOND);
      assert!(screen.shows(said), "{said}");
      screen.picture(&format!("approval-explained-{asked}"));
    }
    screen.leave();
    withdrawn(&mut screen, asked);
  }
}

#[test]
fn approvals_go_away_with_their_question() {
  let stage = stage();
  let mut screen = opened(&stage);
  let question = asked(&mut screen, edit([file("src/a.rs")]));
  assert!(screen.is_there("approval"));
  withdrawn(&mut screen, question);
  assert!(!screen.is_there("approval"));
  assert!(!shows_change(&screen, question));
  asked(&mut screen, command("ls"));
  stage.chat(CSV, |chat| chat.ends(Ended::Stopped));
  screen.settle();
  assert!(!screen.is_there("approval"));
}

#[test]
fn approvals_stay_when_the_answer_does_not_reach_the_runner() {
  let stage = stage();
  let mut screen = opened(&stage);
  let question = asked(&mut screen, command("cargo test"));
  is_seen(&mut screen);
  stage.refuses(is_answer, "The runner has no room for `answers`.");
  screen.click("approval-allow");
  screen.settle();
  assert_eq!(answers(&stage), [(question, ONCE)]);
  let expected = "The runner has no room for answers.";
  assert!(screen.text("approval").ends_with(expected));
  screen.open(PARSER);
  screen.open(CSV);
  screen.settle();
  assert!(screen.text("approval").ends_with(expected));
  stage.obeys();
  is_seen(&mut screen);
  screen.click("approval-deny");
  screen.settle();
  assert_eq!(answers(&stage), [(question, DENIED)]);
  screen.until_gone("approval");
}

#[test]
fn approvals_take_one_answer_for_each_question() {
  let stage = stage();
  let mut screen = opened(&stage);
  let question = asked(&mut screen, command("cargo test"));
  let is_busy = |screen: &mut Screen<'_>, part: &str| screen.said(part, "a11y_busy").as_deref() == Some("true");
  is_seen(&mut screen);
  let held = stage.holds(is_answer);
  screen.click("approval-allow");
  screen.settle();
  assert!(is_busy(&mut screen, "approval-allow"));
  screen.click("approval-deny");
  screen.key("Ctrl+Enter");
  screen.open(PARSER);
  screen.open(CSV);
  screen.settle();
  assert!(is_busy(&mut screen, "approval-allow"));
  is_seen(&mut screen);
  screen.click("approval-deny");
  let silent = stage.holds_news();
  held.go();
  screen.settle();
  assert!(is_busy(&mut screen, "approval-allow"), "the question is still there");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), [(question, ONCE)]);
  silent.go();
  screen.settle();
  screen.until_gone("approval");
}

#[test]
fn approvals_take_no_answer_without_a_runner() {
  let stage = stage();
  let mut screen = opened(&stage);
  let question = asked(&mut screen, command("cargo test"));
  is_seen(&mut screen);
  stage.reach(Reach::Fails("The runner is not there.".to_owned()));
  stage.cut();
  let known = screen.desk.known.clone();
  screen.until("the runner is away", |screen| {
    screen.wait(Duration::from_secs(1));
    known.is_away()
  });
  stage.forget_asked();
  screen.click("approval-deny");
  screen.click("approval-allow");
  screen.key("Ctrl+Enter");
  screen.settle();
  assert_eq!(answers(&stage), []);
  assert!(screen.text("approval").starts_with("Run cargo test Deny Allow"));
  assert!(
    !screen.text("approval").contains("not there"),
    "one line says it already"
  );
  stage.reach(Reach::Works);
  known.try_again();
  screen.until("the runner is there", |screen| {
    screen.settle();
    known.is_there()
  });
  is_seen(&mut screen);
  screen.click("approval-deny");
  screen.settle();
  assert_eq!(answers(&stage), [(question, DENIED)]);
}

#[test]
fn approvals_give_the_focus_to_the_message_box() {
  let stage = stage();
  let mut screen = opened(&stage);
  let wanted = |screen: &Screen<'_>| screen.desk.places.message_box().get_untracked();
  let first = asked(&mut screen, command("cargo fmt"));
  asked(&mut screen, command("cargo test"));
  is_seen(&mut screen);
  let before = wanted(&screen);
  screen.click("approval-allow");
  screen.settle();
  assert_eq!(answers(&stage), [(first, ONCE)]);
  assert_eq!(screen.focus().as_deref(), Some("approval-allow"));
  assert_eq!(wanted(&screen), before);
  is_seen(&mut screen);
  screen.key("Enter");
  screen.settle();
  screen.until_gone("approval");
  assert_eq!(wanted(&screen), before + 1);

  asked(&mut screen, command("ls"));
  is_seen(&mut screen);
  screen.key("Ctrl+Enter");
  screen.settle();
  screen.until_gone("approval");
  assert_eq!(wanted(&screen), before + 1, "the focus was elsewhere");

  let withdraws = asked(&mut screen, command("ls"));
  is_seen(&mut screen);
  tabs_to(&mut screen, "approval-deny");
  withdrawn(&mut screen, withdraws);
  assert_eq!(wanted(&screen), before + 1, "their Enter would send what is written");
}

#[test]
fn approvals_give_the_focus_to_the_message_box_when_a_card_follows() {
  let stage = stage();
  let mut screen = opened(&stage);
  let wanted = |screen: &Screen<'_>| screen.desk.places.message_box().get_untracked();
  asked(&mut screen, command("cargo fmt"));
  let choice = Choice {
    question: "Which one?".to_owned(),
    options: Vec::new(),
    several: false,
  };
  let card = screen
    .stage
    .chat(CSV, |chat| chat.asks(who("Codex"), Question::Choices(vec![choice])));
  is_seen(&mut screen);
  let before = wanted(&screen);
  screen.click("approval-allow");
  screen.settle();
  assert!(!screen.is_there("approval"));
  assert_eq!(wanted(&screen), before + 1);
  withdrawn(&mut screen, card);
  assert_eq!(wanted(&screen), before + 1);
}

#[test]
fn approvals_can_be_answered_with_the_keyboard() {
  let stage = stage();
  let mut screen = opened(&stage);
  let approval = Approval {
    offers: vec![Offer::File("a.rs".to_owned())],
    ..edit([file("src/a.rs")])
  };
  let question = asked(&mut screen, approval);
  is_on_the_screen(&mut screen, question, false);
  is_seen(&mut screen);
  let mut stops = Vec::new();
  for _ in 0..200 {
    screen.key("Tab");
    stops.extend(screen.focus().filter(|stop| stop.starts_with("approval")));
    if stops.len() == 4 {
      break;
    }
  }
  assert_eq!(
    stops,
    ["approval-link-0", "approval-deny", "approval-allow", "approval-offers"]
  );
  screen.key("Enter");
  screen.settle();
  assert!(screen.is_there("approval-offer-0"));
  let wanted = screen.desk.places.message_box().get_untracked();
  screen.key("Down");
  screen.key("Enter");
  screen.settle();
  assert_eq!(answers(&stage), [(question, Decision::Allow { offer: Some(0) })]);
  assert_eq!(screen.desk.places.message_box().get_untracked(), wanted + 1);
}

#[test]
fn approvals_have_room_for_long_and_strange_names() {
  let stage = stage();
  let mut screen = opened(&stage);
  screen.resize(900, 600);
  let long = "deep/".repeat(50) + "שלום.csv";
  let read = Need::Read {
    path: format!(r"E:\{}", long.replace('/', "\\")),
    outside: true,
    special: None,
  };
  let sent = Need::ServerTool {
    server: "server ".repeat(20),
    tool: "tool".repeat(50),
    arguments: Part::Whole(json!({ "name".repeat(40): "value".repeat(800) })),
  };
  let special = File {
    special: Some(Special::Runs(".git".to_owned())),
    ..file(&long)
  };
  for asks in [
    command(&"echo a; ".repeat(500)),
    asks("read_file", [read]),
    asks("a__b", [sent]),
    edit([special]),
    edit([file(&"a".repeat(200))]),
  ] {
    let number = asked_by(&mut screen, helper(&"DeepSeek ".repeat(20), "Claude Code", 1), asks);
    assert_eq!(screen.sticks_out_of("approval"), [""; 0]);
    let (row, deny) = (screen.bounds("approval"), screen.bounds("approval-deny"));
    assert!(row.height <= 300.5, "{}", row.height);
    assert!(deny.x > row.x && deny.y >= row.y && deny.y + deny.height <= row.y + row.height);
    withdrawn(&mut screen, number);
  }
}

#[test]
fn approvals_render_only_when_their_own_question_changes() {
  let stage = stage();
  let mut screen = opened(&stage);
  asked(&mut screen, command("cargo fmt"));
  let of = |renders: std::collections::BTreeMap<&'static str, usize>| {
    let own = ["Chat", "ApprovalRow", "Asking"].map(|name| renders.get(name).copied().unwrap_or_default());
    (own, renders)
  };
  let (own, all) = of(screen.renders(|screen| {
    asked(screen, command("cargo test"));
  }));
  // The place of the questions is called `Asking`, and so is what is in the row.
  assert!(
    own[0] == 0 && own[1] <= 1 && own[2] <= 2,
    "only to say that one more waits: {all:?}"
  );
  let (own, all) = of(screen.renders(|screen| {
    screen.stage.chat(CSV, |chat| chat.text("Meanwhile."));
    screen.settle();
  }));
  assert_eq!(own, [0; 3], "{all:?}");
  let (own, all) = of(screen.renders(|screen| {
    is_on_the_screen(screen, 1, false);
  }));
  assert_eq!(own, [0; 3], "{all:?}");
}

fn ends_now(mut chat: Conversation) -> Conversation {
  chat.ends_at(scene::now());
  chat
}

#[test]
fn approvals_stand_as_in_approval_needed() {
  let stage = Stage::with(scene::world_with(scene::csv(Far::Asked)));
  let mut screen = opened(&stage);
  screen.awaits_id("approval");
  assert_eq!(screen.text("approval-body"), "Run cargo test --test csv_rows");
}

#[test]
fn approvals_stand_as_in_approval_edit() {
  let chat = scene::csv_edit_asked();
  let question = scene::asked(&chat);
  let stage = Stage::with(scene::world_with(ends_now(chat)));
  let mut screen = opened(&stage);
  screen.awaits_id("approval");
  assert!(shows_change(&screen, question));
  screen.until("the pane says that the change is seen", |screen| {
    let shown = screen.desk.side.shown().get_untracked();
    shown.is_some_and(|shown| shown.question == question)
  });
  screen.settle();
  assert_eq!(screen.text("approval-body"), "Edit csv.rs +1 −1");
  assert_eq!(screen.desk.places.now().get_untracked(), Place::Chat(CSV));
}
