use std::fmt::{Debug, Write};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::json;
use simpleharness_core::instructions::{self, About};
use simpleharness_core::question::Questions;
use simpleharness_core::skills;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::log::ToolLog;
use simpleharness_core::tools::path::OwnData;
use simpleharness_core::tools::skill::Skill;
use simpleharness_core::tools::{Desk, Door, ReadFile, Setup, Toolbox};
use tempfile::TempDir;
use tracing::field::{Field, Visit};
use tracing::span;

use crate::support::files::junction;
use crate::support::files::native;
use crate::support::no_chat;
use crate::support::project::{Project, call, refused, succeeds};

struct Place(TempDir);

impl Place {
  fn new(files: &[(&str, &str)]) -> Self {
    let place = Self(tempfile::tempdir().unwrap());
    for folder in ["repo/.git", "repo/packages/app", "elsewhere", "home"] {
      fs::create_dir_all(place.path(folder)).unwrap();
    }
    for (path, text) in files {
      place.write(path, text);
    }
    place
  }

  fn path(&self, path: &str) -> PathBuf {
    self.0.path().canonicalize().unwrap().join(native(path))
  }

  fn shown(&self, path: &str) -> String {
    self.path(path).to_str().unwrap().trim_start_matches(r"\\?\").to_owned()
  }

  fn write(&self, path: &str, text: impl AsRef<[u8]>) {
    let path = self.path(path);
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    fs::write(path, text).unwrap();
  }

  fn skill(&self, folder: &str, front: &str) {
    self.write(
      &format!("{folder}/SKILL.md"),
      format!("---\n{front}\n---\n\nSteps of {folder}.\n"),
    );
  }

  fn told(&self) -> String {
    instructions::write(&about(&self.path("repo/packages/app")))
  }

  fn rules(&self) -> Vec<(String, String)> {
    rules(&self.told())
  }

  fn skills(&self) -> skills::Found {
    let own = skills::kept_in(&self.path("home"));
    skills::find(&self.path("repo/packages/app"), &[], None, &own)
  }

  fn names(&self) -> Vec<String> {
    self.skills().skills.into_iter().map(|skill| skill.name).collect()
  }
}

fn rules(told: &str) -> Vec<(String, String)> {
  let files = told.split("<file path=\"").skip(1);
  files
    .map(|file| {
      let (path, text) = file.split_once("\">\n").unwrap();
      let (text, _) = text.split_once("\n</file>").unwrap();
      (path.to_owned(), text.to_owned())
    })
    .collect()
}

fn about(folder: &Path) -> About<'_> {
  About {
    folder,
    trusted: &[],
    system: "Windows 11",
    shells: &[],
    date: jiff::civil::date(2026, 12, 22),
    mode: Mode::Write,
    tools: &[],
    called: &str::to_owned,
    servers: &[],
    data: None,
    helper: false,
    only_reads: false,
    worktree: None,
  }
}

#[test]
fn instructions_take_nothing_from_the_folder_of_the_runner() {
  let place = Place::new(&[
    (
      "repo/packages/app/CLAUDE.md",
      "Rules. @data/more.md @linked/more.md @here.md",
    ),
    ("repo/packages/app/here.md", "Here."),
    ("repo/packages/app/data/more.md", "The chats."),
    ("repo/packages/app/data/AGENTS.md", "No rules."),
  ]);
  place.skill("repo/packages/app/data/skills/a", "description: Hidden.");
  let app = place.path("repo/packages/app");
  let data = app.join("data");
  junction(&app.join("linked"), &data);
  junction(&app.join(".agents"), &data);
  let of = |folder: &Path, data| rules(&instructions::write(&About { data, ..about(folder) }));
  let own = OwnData::new(&data, Vec::new());
  let texts = |rules: Vec<(String, String)>| rules.into_iter().map(|(_, text)| text).collect::<Vec<_>>();
  let first = "Rules. @data/more.md @linked/more.md @here.md";
  assert_eq!(texts(of(&app, None)), [first, "The chats.", "Here."]);
  assert_eq!(texts(of(&app, Some(&own))), [first, "Here."]);
  assert_eq!(texts(of(&data, Some(&own))), [first]);
  assert_eq!(skills::find(&app, &[], None, &[]).skills.len(), 1);
  assert_eq!(skills::find(&app, &[], Some(&own), &[]).skills.len(), 0);
}

fn pair(path: &str, text: &str) -> (String, String) {
  (path.into(), text.into())
}

#[test]
fn instructions_say_where_and_how() {
  let place = Place::new(&[]);
  let folder = place.path("repo/packages/app");
  let tools = ["read_file", "edit_file", "apply_patch", "run_command", "github__search"].map(String::from);
  let shells = ["PowerShell 5.1", "Git Bash"].map(String::from);
  let trusted = [place.path("elsewhere")];
  let about = About {
    trusted: &trusted,
    shells: &shells,
    tools: &tools,
    ..about(&folder)
  };
  let told = instructions::write(&about);
  for part in [
    &format!("`{}`, the folder of the project", place.shown("repo/packages/app")),
    &format!("part of the workspace: `{}`", place.shown("elsewhere")),
    "`@` before a path names a file or a folder of the workspace: `@src/main.rs`",
    "`@\"two words.csv\"`",
    "Windows 11",
    "PowerShell 5.1, unless you choose Git Bash",
    "2026-12-22",
    "and no others: `read_file`, `edit_file`, `apply_patch`, `run_command`, `github__search`.",
    "Reading and changing files in the workspace runs by itself",
    "Change text files with the file tools",
    "Rename, move or delete them with `apply_patch`",
    "Remove-Item, del, rm, mv",
    "Builds, git and formatters",
  ] {
    assert!(told.contains(part), "{part}\n\n{told}");
  }
  for part in [
    "`search`",
    "ask_user",
    "find_tools",
    "Claude",
    "Codex",
    "DeepSeek",
    r"\\?\",
    "rules of this project",
  ] {
    assert!(!told.contains(part), "{part}\n\n{told}");
  }
  assert!(told.len() < 3000, "{} bytes", told.len());

  let tools = ["read_file", "find_tools"].map(String::from);
  let more = instructions::write(&About { tools: &tools, ..about });
  assert!(
    more.contains("no others, except what `find_tools` finds: `read_file`"),
    "{more}"
  );
}

#[test]
fn instructions_name_the_tools_as_the_agent_calls_them() {
  let place = Place::new(&[(
    "repo/packages/app/AGENTS.md",
    "Look with `search`, never with `run_command`.",
  )]);
  let folder = place.path("repo/packages/app");
  let tools = [
    "read_file",
    "search",
    "edit_file",
    "apply_patch",
    "run_command",
    "ask_user",
    "present_plan",
    "update_plan",
    "skill",
    "find_tools",
    "github__search",
  ]
  .map(String::from);
  let as_ours = About {
    tools: &tools,
    ..about(&folder)
  };
  let short = instructions::write(&as_ours);
  let whole = instructions::write(&About {
    called: &|tool| format!("in_front__{tool}"),
    ..as_ours
  });

  let in_front = " In your list there may be something in front of a name.";
  let (ours, rules) = short.split_once("Look with `search`").unwrap();
  assert!(ours.contains(in_front), "{ours}");
  let mut expected = ours.replace(in_front, "");
  for tool in &tools {
    let named = format!("`{tool}`");
    // Some of them stand in the advice as well.
    let times = match tool.as_str() {
      "search" | "apply_patch" | "ask_user" | "present_plan" | "update_plan" | "skill" | "find_tools" => 2,
      _ => 1,
    };
    assert_eq!(ours.matches(&named).count(), times, "{named}: {ours}");
    expected = expected.replace(&named, &format!("`in_front__{tool}`"));
  }
  assert_eq!(whole, format!("{expected}Look with `search`{rules}"));
}

#[test]
fn instructions_follow_the_mode_and_tell_a_helper_what_it_is() {
  let place = Place::new(&[]);
  let folder = place.path("repo/packages/app");
  let told = |mode, helper| {
    instructions::write(&About {
      mode,
      helper,
      ..about(&folder)
    })
  };
  assert!(told(Mode::Read, false).contains("Before you change a file"));
  for (mode, keys, runs) in [
    (Mode::Read, true, false),
    (Mode::Write, true, true),
    (Mode::Autopilot, false, false),
  ] {
    let told = told(mode, false);
    assert_eq!(told.contains("likely to hold keys, such as `.env`"), keys, "{told}");
    assert_eq!(told.contains("anything in `.git` or `.vscode`"), runs, "{told}");
  }
  assert!(!told(Mode::Write, false).contains("Before you change a file"));
  assert!(told(Mode::Autopilot, false).contains("runs at once"));
  assert!(!told(Mode::Autopilot, false).contains("helper"));
  assert!(told(Mode::Autopilot, true).contains("only your last message"));
}

#[test]
fn instructions_say_to_write_what_you_can_and_that_a_command_asks_the_user() {
  let place = Place::new(&[]);
  let folder = place.path("repo/packages/app");
  let told = |mode, helper, tools: &[String], only_reads| {
    instructions::write(&About {
      mode,
      helper,
      tools,
      only_reads,
      ..about(&folder)
    })
  };
  let writes = "What you can answer by writing, write: run no command only to count, format or check what you wrote \
                yourself, unless the user wants it exact.";
  let asks = "A command asks the user first.";
  let commands = ["read_file", "run_command"].map(String::from);
  let reads = ["read_file"].map(String::from);
  let none: [String; 0] = [];
  for mode in [Mode::Read, Mode::Write, Mode::Autopilot] {
    for helper in [false, true] {
      for tools in [&commands[..], &reads[..], &none[..]] {
        let prompt = told(mode, helper, tools, false);
        assert!(
          prompt.contains(writes),
          "{mode:?}, helper={helper}, {tools:?}: {prompt}"
        );
        let asking = matches!(mode, Mode::Read | Mode::Write) && tools.iter().any(|tool| tool == "run_command");
        assert_eq!(
          prompt.contains(asks),
          asking,
          "{mode:?}, helper={helper}, {tools:?}: {prompt}"
        );
        if mode == Mode::Autopilot {
          assert!(
            !prompt.contains("the user is asked") && !prompt.contains(asks),
            "{prompt}"
          );
        }
      }
    }
  }
  let only_reads = told(Mode::Write, true, &commands, true);
  assert!(only_reads.contains(writes), "{only_reads}");
  assert!(!only_reads.contains(asks), "{only_reads}");
}

#[test]
fn instructions_ask_for_a_plan_before_a_change_only_in_workspace_read() {
  let place = Place::new(&[]);
  let folder = place.path("repo/packages/app");
  let told = |mode, tools: &[String]| {
    instructions::write(&About {
      mode,
      tools,
      ..about(&folder)
    })
  };
  let (with, without) = (
    ["read_file", "present_plan"].map(String::from),
    ["read_file".to_owned()],
  );
  let first = "Before you change anything";
  for (mode, comes_first) in [(Mode::Read, true), (Mode::Write, false), (Mode::Autopilot, false)] {
    let with = told(mode, &with);
    assert_eq!(with.contains(first), comes_first, "{with}");
    assert_eq!(with.contains("If the user asks for a plan"), !comes_first, "{with}");
    let without = told(mode, &without);
    assert!(!without.contains("plan"), "{without}");
  }
}

#[test]
fn instructions_hold_the_rules_from_the_repository_down_to_the_project() {
  let place = Place::new(&[
    ("AGENTS.md", "above the repository"),
    ("repo/AGENTS.md", "\u{feff}of the repository\r\n"),
    ("repo/CLAUDE.md", "not this one"),
    ("repo/packages/CLAUDE.md", "of the packages"),
    ("repo/packages/app/AGENTS.md", "of the app, see @notes.md"),
    ("repo/packages/app/notes.md", "only a CLAUDE.md brings in files"),
    ("repo/packages/app/src/AGENTS.md", "further down"),
  ]);
  assert_eq!(
    place.rules(),
    [
      pair(&place.shown("repo/AGENTS.md"), "of the repository"),
      pair(&place.shown("repo/packages/CLAUDE.md"), "of the packages"),
      pair("AGENTS.md", "of the app, see @notes.md"),
    ]
  );

  fs::remove_dir(place.path("repo/.git")).unwrap();
  place.write("repo/packages/app/AGENTS.md", "changed");
  assert_eq!(place.rules(), [pair("AGENTS.md", "changed")]);
  fs::remove_file(place.path("repo/packages/app/AGENTS.md")).unwrap();
  assert_eq!(place.rules(), []);
}

#[test]
fn instructions_bring_in_the_files_that_claude_md_names() {
  let place = Place::new(&[
    (
      "repo/packages/app/CLAUDE.md",
      "@docs/style.md\nSee @README, (and @./docs/two\\ words.md).\n`@code.md` a@b.md @none.md @docs\n```\n@code.md\n~~~\n```\n",
    ),
    ("repo/packages/app/README", "the readme"),
    ("repo/packages/app/code.md", "named only in code"),
    (
      "repo/packages/app/docs/style.md",
      "the style, @more/tests.md @../CLAUDE.md",
    ),
    ("repo/packages/app/docs/more/tests.md", "the tests"),
    ("repo/packages/app/docs/two words.md", "two words"),
  ]);
  let rules = place.rules();
  assert_eq!(rules[0].0, "CLAUDE.md");
  assert_eq!(
    rules[1..],
    [
      pair("docs/style.md", "the style, @more/tests.md @../CLAUDE.md"),
      pair("docs/more/tests.md", "the tests"),
      pair("README", "the readme"),
      pair("docs/two words.md", "two words"),
    ]
  );

  for n in 0..7 {
    place.write(&format!("repo/packages/app/{n}.md"), format!("@{}.md", n + 1));
  }
  place.write("repo/packages/app/CLAUDE.md", "@0.md");
  let paths: Vec<_> = place.rules().into_iter().map(|(path, _)| path).collect();
  assert_eq!(paths, ["CLAUDE.md", "0.md", "1.md", "2.md", "3.md"]);
}

#[test]
fn instructions_bring_in_nothing_that_an_agent_would_have_to_ask_for() {
  let place = Place::new(&[
    ("elsewhere/secret.md", "a secret"),
    ("repo/secret.md", "a secret"),
    ("repo/packages/app/.env", "KEY=a secret"),
  ]);
  junction(&place.path("repo/packages/app/linked"), &place.path("elsewhere"));
  let outside = place.shown("elsewhere/secret.md");
  let named = format!(
    "@{outside} @{} @linked/secret.md @../../secret.md @.env @~/secret.md @//server.invalid/share/secret.md @C:secret.md",
    outside.replace('\\', "/")
  );
  place.write("repo/packages/app/CLAUDE.md", &named);
  assert_eq!(place.rules(), [pair("CLAUDE.md", &named)]);
}

#[test]
fn instructions_pass_over_files_that_are_no_text() {
  let place = Place::new(&[
    ("repo/packages/CLAUDE.md", "of the packages"),
    ("repo/packages/app/AGENTS.md", " \n"),
  ]);
  place.write("repo/packages/AGENTS.md", b"\xff\xfeU\0T\0F\0");
  fs::create_dir(place.path("repo/AGENTS.md")).unwrap();
  assert_eq!(
    place.rules(),
    [pair(&place.shown("repo/packages/CLAUDE.md"), "of the packages")]
  );
}

#[test]
fn instructions_have_a_limit_and_say_what_was_cut() {
  let place = Place::new(&[
    ("repo/AGENTS.md", "far away"),
    // Two bytes each, and one before them, so that the limit is in the middle of one.
    ("repo/packages/AGENTS.md", &format!("a{}", "ä".repeat(50_000))),
    ("repo/packages/app/AGENTS.md", "near by"),
  ]);
  let rules = place.rules();
  let kept = 64 * 1024 - "near by".len();
  let kept = kept - (kept - 1) % 2;
  assert_eq!(rules[2], pair("AGENTS.md", "near by"));
  let (text, note) = rules[1].1.split_once("\n[Cut here").unwrap();
  assert_eq!(text.len(), kept);
  assert!(note.contains(&format!("{} more bytes", 100_001 - kept)), "{note}");
  assert!(rules[0].1.contains("8 more bytes"), "{rules:?}");
}

#[test]
fn skills_are_found_where_the_agents_keep_them() {
  let place = Place::new(&[
    ("repo/packages/app/.claude/skills/README.md", "no skill"),
    ("repo/packages/app/.claude/skills/none/notes.md", "no skill"),
  ]);
  place.skill("repo/packages/app/.agents/skills/a", "name: a\ndescription: nearest");
  place.skill("repo/packages/app/.claude/skills/b", "description: by its folder");
  place.skill("repo/packages/app/.codex/skills/c", "name: c\ndescription: Codex");
  place.skill("repo/.claude/skills/x", "name: A\ndescription: not this one");
  place.skill("repo/.claude/skills/d", "name: d\ndescription: of the repository");
  place.skill("home/.claude/skills/b", "name: b\ndescription: not this one");
  place.skill(
    "home/.claude/skills/synced/1/e",
    "name: e\ndescription: further down\nwhen_to_use: Always.",
  );
  place.skill("home/.codex/skills/.system/f", "name: f\ndescription: of the program");
  place.skill("home/.codex/skills/g", "name: g\ndescription: Codex");
  place.skill("home/.agents/skills/h", "name: h\ndescription: mine");
  place.skill("home/.agents/skills/h/examples/i", "name: i\ndescription: an example");
  place.skill(
    "repo/packages/app/src/.claude/skills/j",
    "name: j\ndescription: further down",
  );
  let found: Vec<_> = place
    .skills()
    .skills
    .into_iter()
    .map(|skill| (skill.name, skill.description))
    .collect();
  let expected = [
    ("a", "nearest"),
    ("b", "by its folder"),
    ("c", "Codex"),
    ("d", "of the repository"),
    ("h", "mine"),
    ("e", "further down Always."),
    ("g", "Codex"),
  ];
  assert_eq!(found, expected.map(|(name, description)| pair(name, description)));
}

#[test]
fn skills_of_a_project_are_not_taken_from_elsewhere() {
  let place = Place::new(&[]);
  place.skill("elsewhere/a", "name: a\ndescription: elsewhere");
  for folder in [
    "repo/packages/app/.claude/skills",
    "repo/.agents/skills",
    "home/.agents/skills",
  ] {
    fs::create_dir_all(place.path(folder)).unwrap();
  }
  junction(
    &place.path("repo/packages/app/.claude/skills/a"),
    &place.path("elsewhere/a"),
  );
  junction(&place.path("repo/packages/app/.codex"), &place.path("elsewhere"));
  junction(&place.path("repo/.agents/skills/b"), &place.path("elsewhere"));
  assert_eq!(place.names(), Vec::<String>::new());

  junction(&place.path("home/.agents/skills/b"), &place.path("elsewhere"));
  junction(&place.path("elsewhere/again"), &place.path("elsewhere"));
  assert_eq!(place.names(), ["a"]);
}

#[tokio::test]
async fn skills_that_are_called_like_keys_are_not_read() {
  let place = Place::new(&[("repo/packages/app/.ssh/a/SKILL.md", "LIGHTHOUSE")]);
  fs::create_dir_all(place.path("repo/packages/app/.claude/skills")).unwrap();
  junction(
    &place.path("repo/packages/app/.claude/skills/a"),
    &place.path("repo/packages/app/.ssh/a"),
  );
  let project = Project::with_tools(vec![Arc::new(Skill::new(place.skills()))]);
  let answer = project.call("skill", json!({"skill": "a"})).await;
  refused(answer, "was left out: it is called like a file with keys.");
}

#[test]
fn skills_are_not_hidden_by_a_big_folder_beside_them() {
  let place = Place::new(&[]);
  let kept = "home/.claude/skills";
  for n in 0..1000 {
    fs::create_dir_all(place.path(&format!("{kept}/node_modules/{n:04}"))).unwrap();
  }
  for name in ["node_modules/last", "pdf", "release"] {
    let name = format!("{kept}/{name}");
    place.skill(&name, "description: a skill");
  }
  assert_eq!(place.names(), ["pdf", "release"]);
}

#[tokio::test]
async fn skill_that_is_left_out_says_why_and_the_log_says_it_once() {
  let place = Place::new(&[]);
  let folder = "repo/packages/app/.claude/skills";
  place.skill(&format!("{folder}/good"), "name: good\ndescription: good");
  place.skill(&format!("{folder}/quotes"), "name: quotes\ndescription: \"open");
  place.skill(&format!("{folder}/nothing"), "name: nothing");
  place.skill(
    &format!("{folder}/long"),
    &format!("name: {}\ndescription: long", "x".repeat(65)),
  );
  place.write(&format!("{folder}/plain/SKILL.md"), "# No front matter");
  place.write(&format!("{folder}/binary/SKILL.md"), b"---\nname: \xff\0");
  place.skill(
    &format!("{folder}/brackets"),
    "name: \"Secret Plan\"\ntags: [secret\ndescription: b",
  );
  assert_eq!(place.names(), ["good"]);
  let reasons = [
    ("quotes", "the quotes of `description` do not close at its end"),
    ("nothing", "it has no `description`"),
    ("long", "its name is longer than 64 characters"),
    ("plain", "it does not begin with `---`"),
    ("binary", "it is not UTF-8 text"),
    ("brackets", "the brackets that open in line 3 do not close"),
  ];

  let skill = Arc::new(Skill::new(skills::Found::default()));
  let project = Project::with_tools(vec![skill.clone()]);
  let said = Said::default();
  let logged = || std::mem::take(&mut *said.0.lock().unwrap());
  let offer = || tracing::subscriber::with_default(said.clone(), || skill.offer(place.skills()));
  offer();
  let mut lines = logged();
  lines.sort_unstable();
  let mut expected = reasons.map(|(_, why)| format!("left out a skill {why} "));
  expected.sort_unstable();
  assert_eq!(lines, expected, "one line for each, and no name in it");
  offer();
  assert_eq!(logged(), Vec::<String>::new());

  let load = |name: &str| project.call("skill", json!({"skill": name}));
  for (name, why) in reasons {
    let said = format!(
      "There is no skill `{name}`. The one in the folder `{name}` was left out: {why}. The skills are:\n- good: good"
    );
    refused(load(name).await, &said);
  }
  refused(
    load("secret plan").await,
    "The one in the folder `brackets` was left out",
  );
  refused(load("other").await, "There is no skill `other`. The skills are:");

  place.skill(&format!("{folder}/nothing"), "name: [nothing");
  place.skill(&format!("{folder}/plain"), "description: plain");
  offer();
  assert_eq!(
    logged(),
    ["left out a skill the brackets that open in line 2 do not close "]
  );
  succeeds(load("plain").await);
}

#[tokio::test]
async fn skill_gives_its_text_and_its_folder() {
  let project = Project::new();
  let folder = project.path(".claude/skills/pdf");
  fs::create_dir_all(&folder).unwrap();
  let text =
    "---\nname: PDF\ndescription: Reads PDFs\n---\n\n# Steps\n\n1. Read forms.md\n2. ${CLAUDE_SKILL_DIR}/a.ps1\n";
  fs::write(folder.join("SKILL.md"), text).unwrap();
  fs::write(folder.join("forms.md"), "how forms work").unwrap();
  let find = || skills::find(&project.path("."), &[], None, &[]);
  let skill = Arc::new(Skill::new(find()));

  let setup = Setup {
    workspace: project.path("."),
    trusted: Vec::new(),
    data: None,
    mode: Mode::Read,
    log: ToolLog::open(&project.folder.path().join("strict.jsonl")).unwrap(),
    questions: Questions::new().0,
    changes: no_chat(),
  };
  let shelf: Vec<Arc<dyn simpleharness_core::tools::tool::Tool>> = vec![skill.clone(), Arc::new(ReadFile)];
  let door = Door::new(Desk::open(setup).unwrap(), vec![Arc::new(shelf)]);
  let load = |name: &str| call("skill", json!({"skill": name}));

  assert!(door.definitions()[0].description.contains("\n- PDF: Reads PDFs"));
  let shown = folder.canonicalize().unwrap();
  let shown = shown.to_str().unwrap().trim_start_matches(r"\\?\");
  assert_eq!(
    succeeds(door.call("tester", load("pdf")).await),
    format!(
      "The skill `PDF` is in `{shown}`. A relative path in it begins there.\n\n# Steps\n\n1. Read forms.md\n2. \
       {shown}/a.ps1\n"
    )
  );
  let forms = json!({"path": native(&format!("{shown}/forms.md"))});
  assert_eq!(
    succeeds(door.call("tester", call("read_file", forms)).await),
    "1\thow forms work\n"
  );

  refused(
    door.call("tester", load("doc")).await,
    "There is no skill `doc`. The skills are:\n- PDF",
  );
  let unknown = call("skill", json!({"skill": "PDF", "path": "a"}));
  refused(door.call("tester", unknown).await, "unknown field `path`");

  fs::remove_dir_all(&folder).unwrap();
  refused(door.call("tester", load("PDF")).await, "can no longer be read");
  skill.offer(find());
  refused(
    door.call("tester", load("PDF")).await,
    "There is no skill `PDF`. There are no skills",
  );
}

#[tokio::test]
async fn skill_that_only_the_person_starts_is_not_in_the_list() {
  let place = Place::new(&[]);
  place.skill(
    "home/.claude/skills/deploy",
    "name: deploy\ndescription: Puts it online\ndisable-model-invocation: true",
  );
  let project = Project::with_tools(vec![Arc::new(Skill::new(place.skills()))]);
  let description = &project.tools.definitions()[0].description;
  assert!(!description.contains("deploy"), "{description}");
  assert!(succeeds(project.call("skill", json!({"skill": "deploy"})).await).contains("Steps of"));
}

#[tokio::test]
async fn skill_that_is_very_long_is_cut() {
  let place = Place::new(&[]);
  let text = format!("---\nname: long\ndescription: long\n---\n{}", "x".repeat(300_000));
  place.write("home/.claude/skills/long/SKILL.md", &text);
  let project = Project::with_tools(vec![Arc::new(Skill::new(place.skills()))]);
  let told = succeeds(project.call("skill", json!({"skill": "long"})).await);
  let missing = text.len() - 256 * 1024;
  assert!(told.ends_with(&format!(
    "\n[Cut here: {missing} more bytes are in `{}`.]\n",
    place.shown("home/.claude/skills/long/SKILL.md")
  )));
}

/// Claude Code 2.1.312 cuts the description of a tool after 4,096 characters.
#[test]
fn skill_lists_as_much_as_there_is_room_for() {
  let place = Place::new(&[]);
  let described = |count: usize| {
    for n in 0..count {
      let front = format!("name: skill-{n}\ndescription: {n} {}", "word ".repeat(200));
      place.skill(&format!("home/.claude/skills/{n:03}"), &front);
    }
    let tool = Project::with_tools(vec![Arc::new(Skill::new(place.skills()))]);
    let description = tool.tools.definitions()[0].description.clone();
    assert!(description.len() <= 4096, "{}", description.len());
    description
  };
  assert!(!described(2).contains("..."));

  let alone = |description: &str| {
    let place = Place::new(&[]);
    place.skill("home/.claude/skills/a", &format!("description: {description}"));
    let tool = Project::with_tools(vec![Arc::new(Skill::new(place.skills()))]);
    tool.tools.definitions()[0].description.clone()
  };
  let long = "ж".repeat(600);
  assert!(alone(&long).ends_with(&format!("\n- a: {long}")));
  let longer = alone(&"ж".repeat(3000));
  assert!(
    longer.ends_with("ж...") && (3500..=4096).contains(&longer.len()),
    "{longer}"
  );

  let some = described(20);
  assert_eq!(some.matches("\n- skill-").count(), 20);
  assert!(some.ends_with("...") && some.len() > 3000, "{some}");

  let many = described(700);
  let shown = many.matches("\n- skill-").count();
  assert!(shown > 200, "{shown}");
  assert!(
    many.ends_with(&format!("[{} more have no room here.]", 700 - shown)),
    "{many}"
  );
}

#[derive(Clone, Default)]
struct Said(Arc<Mutex<Vec<String>>>);

impl tracing::Subscriber for Said {
  fn enabled(&self, _: &tracing::Metadata) -> bool {
    true
  }

  fn new_span(&self, _: &span::Attributes) -> span::Id {
    span::Id::from_u64(1)
  }

  fn record(&self, _: &span::Id, _: &span::Record) {}

  fn record_follows_from(&self, _: &span::Id, _: &span::Id) {}

  fn event(&self, event: &tracing::Event) {
    struct Line(String);
    impl Visit for Line {
      fn record_str(&mut self, _: &Field, value: &str) {
        let _ = write!(self.0, "{value} ");
      }

      fn record_debug(&mut self, _: &Field, value: &dyn Debug) {
        let _ = write!(self.0, "{value:?} ");
      }
    }
    let mut line = Line(String::new());
    event.record(&mut line);
    self.0.lock().unwrap().push(line.0);
  }

  fn enter(&self, _: &span::Id) {}

  fn exit(&self, _: &span::Id) {}
}
