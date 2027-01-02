use std::collections::BTreeMap;
use std::time::Duration;

use serde_json::{Value as Json, json};
use simpleharness::known::{Attached, Seen};
use simpleharness_link::agent::{Installed, Limit, Model, Standing, Trial};
use simpleharness_link::approval::{Approval, Decision, FileChange, Mode, Need, Offer, Part};
use simpleharness_link::changes::{Edited, How, Lines};
use simpleharness_link::chat::{Begun, ChatId, Now, Outcome, Question, Reply};
use simpleharness_link::commands::{Offered, Whose};
use simpleharness_link::helper::Terms;
use simpleharness_link::messages::Refusal;
use simpleharness_link::project::{Contents, Page, Surroundings};
use simpleharness_link::question::Who;
use simpleharness_link::server::{Field, Server, ServerPlace, ServerState, ServerStatus, ServerTool, Value};
use simpleharness_link::settings::{Account, AgentKind, General, Project, Settings, deepseek};
use simpleharness_link::task::{Task, TaskState};
use simpleharness_link::told::Told;
use simpleharness_link::turn::{Ended, FailureKind, HelperNews, Image, Step, ToolCall, Usage};
use simpleharness_link::update::Update;
use simpleharness_ui::screen::png;
pub use simpleharness_ui::screen::{now, time, zone};
use url::Url;

use super::conversation::{Conversation, helper, who};
use super::world::{World, signed_out};

pub const FERRY_TIMES: &str = r"E:\code\ferry-times";
pub const PHOTO_SORTER: &str = r"E:\code\photo-sorter";
pub const NOTES_SITE: &str = r"E:\code\notes-site";

pub const CSV: ChatId = 7;
pub const PARSER: ChatId = 6;
pub const ROUTES: ChatId = 5;
pub const HEIC: ChatId = 4;
pub const DUPLICATES: ChatId = 3;
pub const LINKS: ChatId = 2;
pub const SEARCH: ChatId = 1;

pub const CLAUDE: &str = "claude-work";
pub const PERSONAL: &str = "claude-personal";
pub const CODEX: &str = "codex-work";
pub const NORTHWIND: &str = "codex-northwind";
pub const DEEPSEEK: &str = "deepseek-main";
pub const TEAM: &str = "deepseek-team";
pub const OPENROUTER: &str = "openrouter-main";
pub const OLLAMA: &str = "ollama-main";

const SECOND: u64 = 1000;
const MINUTE: u64 = 60 * SECOND;
const HOUR: u64 = 60 * MINUTE;
const DAY: u64 = 24 * HOUR;

pub fn world() -> World {
  world_with(csv(Far::Passed))
}

/// So many that the window lets go of the one it has shown before them.
pub fn with_many_others(world: &mut World) -> Vec<ChatId> {
  let others: Vec<_> = (100..112).collect();
  for id in &others {
    let mut other = world.chat(PARSER).expect("it is there").clone();
    other.listed.id = *id;
    world.chats.push(other);
  }
  others
}

pub fn world_with(csv: Conversation) -> World {
  World {
    settings: settings(),
    update: Update {
      version: "1.0.0".to_owned(),
      is_installed: true,
      ..Update::default()
    },
    servers: servers(),
    tools: BTreeMap::from([
      ("Figma".to_owned(), tools(&FIGMA_TOOLS)),
      ("Playwright".to_owned(), tools(&PLAYWRIGHT_TOOLS)),
    ]),
    limits: vec![Limit {
      account: PERSONAL.to_owned(),
      model: None,
      ran_as: Vec::new(),
      until: Some(time("2026-03-12 16:00")),
    }],
    chats: vec![
      csv,
      parser(),
      asked_and_done(
        ROUTES,
        FERRY_TIMES,
        "Speed up route search",
        "The search for a route takes a second. Can it be faster?",
        "It read every timetable again for each search. I keep them in memory now, and a search takes 8 ms.",
        2 * HOUR,
      ),
      asked_and_done(
        HEIC,
        PHOTO_SORTER,
        "Read HEIC photo dates",
        "Photos from a phone come as HEIC and are sorted under today. Read when they were taken.",
        "The date is read from the EXIF part of a HEIC file now, as it is for a JPEG.",
        DAY,
      ),
      asked_and_done(
        DUPLICATES,
        PHOTO_SORTER,
        "Skip duplicate imports from two cameras",
        "If two cameras took the same photo, import it once.",
        "Two photos count as the same if their pixels are. The second one is skipped and named in the log.",
        3 * DAY,
      ),
      asked_and_done(
        LINKS,
        NOTES_SITE,
        "Broken links on mobile",
        "On a phone the links in the footer lead nowhere.",
        "They were behind the cookie note, which is invisible but still there. It goes away now.",
        5 * DAY,
      ),
      asked_and_done(
        SEARCH,
        NOTES_SITE,
        "Move search to header",
        "Move the search field to the header.",
        "It is in the header on every page now.",
        7 * DAY,
      ),
    ],
    standings: standings(),
    installed: [("Claude Code", "2.1.312"), ("Codex", "0.164.0")]
      .map(|(agent, version)| (agent.to_owned(), installed(version, None)))
      .into(),
    models: models(),
    surroundings: BTreeMap::from([
      (
        FERRY_TIMES.to_owned(),
        Surroundings {
          branch: Some("main".to_owned()),
          instructions: vec!["AGENTS.md".to_owned()],
        },
      ),
      (
        PHOTO_SORTER.to_owned(),
        Surroundings {
          branch: Some("main".to_owned()),
          instructions: Vec::new(),
        },
      ),
    ]),
    pages: [
      (".claude/skills/release/SKILL.md", RELEASE.to_owned()),
      ("src/import/csv.rs", CSV_AFTER.to_owned()),
      ("tests/csv_rows.rs", CSV_ROWS.to_owned()),
      ("src/error.rs", ERROR_RS.to_owned()),
      ("AGENTS.md", AGENTS_MD.to_owned()),
    ]
    .map(|(path, text)| Page {
      path: path.to_owned(),
      contents: Contents::Text { text, missing: 0 },
    })
    .into(),
    offered: skills(),
    seen: Some(Seen {
      all_before: now() - 2 * DAY,
      chats: [CSV, PARSER, ROUTES].map(|chat| (chat, now())).into(),
      ..Seen::default()
    }),
    ..World::default()
  }
}

pub fn skill(name: &str, description: &str, whose: Whose) -> Offered {
  let folder = match &whose {
    Whose::Project => FERRY_TIMES,
    Whose::Above(folder) => folder,
    Whose::Person => r"C:\Users\Kim",
  };
  Offered {
    name: name.to_owned(),
    description: description.to_owned(),
    file: format!(r"{folder}\.claude\skills\{name}\SKILL.md"),
    whose,
    has_commands: false,
    is_script: false,
    input: String::new(),
    why_not: None,
  }
}

pub fn skills() -> Vec<Offered> {
  let project = |name: &str, says: &str| skill(name, says, Whose::Project);
  let harbour =
    "Compares our timetable with the pages of the harbour office, line by line, and says which departures are missing";
  let status = Offered {
    has_commands: true,
    ..project("status", "Says what is going on in the project")
  };
  let mut all = vec![
    project("release", "Publishes a new version with its notes"),
    project("harbour-times", harbour),
    skill("commit", "Writes a message for the change", Whose::Person),
    project("deploy:site", "Build the site, then copy it to the server"),
    status,
  ];
  all.extend((1..=7).map(|number| project(&format!("chore-{number}"), "Tidies up")));
  all.push(Offered {
    why_not: Some(Told::said("its front matter does not end with `---`")),
    ..project("broken", "")
  });
  all
}

fn settings() -> Settings {
  let account = |id: &str, name: &str, agent: AgentKind, model: &str, effort: Option<&str>| Account {
    id: id.to_owned(),
    name: name.to_owned(),
    key: matches!(agent, AgentKind::Api { .. }).then(|| format!("{id}/key")),
    agent,
    model: Some(model.to_owned()),
    effort: effort.map(str::to_owned),
  };
  let api = |name: &str, address: &str| AgentKind::Api {
    name: name.to_owned(),
    address: Url::parse(address).expect("it is an address"),
    images: false,
  };
  let claude = |own_folder| AgentKind::ClaudeCode { own_folder };
  let codex = |own_folder| AgentKind::Codex { own_folder };
  let project = |folder: &str| Project {
    folder: folder.to_owned(),
    ..Project::default()
  };
  Settings {
    server_marks: Default::default(),
    general: General {
      start_with: Some(CLAUDE.to_owned()),
      mode: Mode::Write,
      ..General::default()
    },
    accounts: vec![
      account(PERSONAL, "Personal", claude(false), "claude-opus-5-6", Some("high")),
      account(CLAUDE, "Work", claude(true), "claude-opus-5-6", Some("high")),
      account(CODEX, "Work", codex(false), "gpt-6.3-astra", Some("medium")),
      account(
        NORTHWIND,
        "Northwind client",
        codex(true),
        "gpt-6.3-astra",
        Some("medium"),
      ),
      account(DEEPSEEK, "Main", deepseek(), "deepseek-flash", None),
      account(TEAM, "Team", deepseek(), "deepseek-flash", None),
      account(
        OPENROUTER,
        "Main",
        api("OpenRouter", "https://openrouter.ai/api/v1"),
        "anthropic/claude-sonnet-5.6",
        None,
      ),
      Account {
        key: None,
        ..account(
          OLLAMA,
          "Main",
          api("Ollama in the studio", "http://192.168.1.20:11434/v1"),
          "qwen3-coder:30b",
          None,
        )
      },
    ],
    servers: vec![
      Server {
        name: "GitHub".to_owned(),
        on: true,
        place: ServerPlace::Web {
          url: Url::parse("https://api.githubcopilot.com/mcp/").expect("it is an address"),
          headers: vec![Field {
            name: "Authorization".to_owned(),
            value: Value::Locked("server/github".to_owned()),
          }],
          client: None,
        },
        timeout: Duration::from_secs(60),
      },
      program("Postgres", true, "uvx", &["postgres-mcp", "--access-mode=restricted"]),
      program(
        "Playwright",
        false,
        "npx",
        &[
          "-y",
          "@playwright/mcp@latest",
          "--browser",
          "msedge",
          "--isolated",
          "--caps",
          "vision,pdf",
          "--output-dir",
          r"E:\code\ferry-times\target\playwright",
        ],
      ),
      Server {
        name: "Figma".to_owned(),
        on: true,
        place: ServerPlace::Web {
          url: Url::parse("https://mcp.figma.com/mcp").expect("it is an address"),
          headers: Vec::new(),
          client: None,
        },
        timeout: Duration::from_secs(60),
      },
    ],
    projects: vec![
      Project {
        trusted: vec![
          r"E:\code\ferry-data".to_owned(),
          r"E:\shared\customers\northwind-ferries\timetables\winter-2026\checked-by-hand".to_owned(),
        ],
        ..project(FERRY_TIMES)
      },
      project(PHOTO_SORTER),
      project(NOTES_SITE),
    ],
    secrets: Vec::new(),
  }
}

fn program(name: &str, on: bool, command: &str, arguments: &[&str]) -> Server {
  Server {
    name: name.to_owned(),
    on,
    place: ServerPlace::Program {
      command: command.to_owned(),
      arguments: arguments.iter().map(|argument| (*argument).to_owned()).collect(),
      folder: None,
      environment: Vec::new(),
    },
    timeout: Duration::from_secs(60),
  }
}

fn servers() -> Vec<ServerStatus> {
  let status = |name: &str, state| ServerStatus {
    name: name.to_owned(),
    state,
    signed_in: false,
  };
  vec![
    status("GitHub", ready(&GITHUB_TOOLS)),
    status("Postgres", ready(&POSTGRES_TOOLS)),
    status("Playwright", ServerState::Off),
    status("Figma", ServerState::NeedsSignIn),
  ]
}

pub fn ready(own: &[(&str, &str)]) -> ServerState {
  ServerState::Ready {
    tools: tools(own),
    left_out: Vec::new(),
  }
}

fn tools(own: &[(&str, &str)]) -> Vec<ServerTool> {
  let own = own.iter().map(|(name, description)| ServerTool {
    name: (*name).to_owned(),
    description: (*description).to_owned(),
  });
  own.collect()
}

const GITHUB_TOOLS: [(&str, &str); 18] = [
  ("create_issue", "Create a new issue in a GitHub repository"),
  (
    "create_pull_request",
    "Create a new pull request in a GitHub repository",
  ),
  ("search_code", "Search for code across GitHub repositories"),
  (
    "list_issues",
    "List issues in a GitHub repository with filtering options",
  ),
  (
    "list_pull_requests",
    "List and filter the pull requests of a repository",
  ),
  (
    "get_file_contents",
    "Get the contents of a file or directory from a GitHub repository",
  ),
  ("get_issue", "Get details of a specific issue in a GitHub repository"),
  ("merge_pull_request", "Merge a pull request"),
  (
    "list_commits",
    "Get a list of commits of a branch in a GitHub repository",
  ),
  ("add_issue_comment", "Add a comment to an existing issue"),
  ("create_branch", "Create a new branch in a GitHub repository"),
  (
    "create_or_update_file",
    "Create or update a single file in a GitHub repository",
  ),
  ("create_repository", "Create a new GitHub repository in your account"),
  (
    "fork_repository",
    "Fork a GitHub repository to your account or an organization",
  ),
  (
    "push_files",
    "Push several files to a GitHub repository in a single commit",
  ),
  (
    "search_issues",
    "Search for issues and pull requests across GitHub repositories",
  ),
  ("search_repositories", "Search for GitHub repositories"),
  ("update_issue", "Update an existing issue in a GitHub repository"),
];

const POSTGRES_TOOLS: [(&str, &str); 6] = [
  ("list_schemas", "List all schemas in the database"),
  ("list_objects", "List objects in a schema"),
  (
    "get_object_details",
    "Show detailed information about a database object",
  ),
  ("explain_query", "Explains the execution plan for a SQL query"),
  ("execute_sql", "Execute a read-only SQL query"),
  ("analyze_db_health", "Analyzes database health"),
];

const FIGMA_TOOLS: [(&str, &str); 4] = [
  ("get_design_context", "Get the design of a layer or selection as code"),
  ("get_variable_defs", "Get the variables and styles of a selection"),
  ("get_metadata", "Get the layers of a selection with their sizes"),
  ("get_screenshot", "Take a screenshot of a selection"),
];

const PLAYWRIGHT_TOOLS: [(&str, &str); 4] = [
  ("browser_navigate", "Navigate to a URL"),
  ("browser_snapshot", "Capture accessibility snapshot of the current page"),
  ("browser_click", "Perform click on a web page"),
  ("browser_take_screenshot", "Take a screenshot of the current page"),
];

pub fn installed(version: &str, trial: Option<Trial>) -> Installed {
  let version = version.to_owned();
  Installed { version, trial }
}

fn standings() -> BTreeMap<String, Result<Standing, Refusal>> {
  let standing = |name: Option<&str>, plan: Option<&str>| {
    Ok(Standing {
      name: name.map(str::to_owned),
      plan: plan.map(str::to_owned),
    })
  };
  BTreeMap::from(
    [
      (PERSONAL, standing(Some("personal@example.com"), Some("Max"))),
      (CLAUDE, standing(Some("work@example.com"), Some("Team"))),
      (CODEX, standing(Some("work@example.com"), None)),
      (NORTHWIND, Err(signed_out("Codex"))),
      (DEEPSEEK, standing(None, None)),
      (TEAM, Err(key_refused())),
      (OPENROUTER, standing(None, None)),
      (OLLAMA, standing(None, None)),
    ]
    .map(|(id, standing)| (id.to_owned(), standing)),
  )
}

fn key_refused() -> Refusal {
  Refusal {
    kind: FailureKind::KeyRefused,
    told: Told::said("DeepSeek does not accept the key."),
  }
}

fn models() -> BTreeMap<String, Result<Vec<Model>, Refusal>> {
  let model = |id: &str, name: &str, efforts: &[&str], window: Option<u64>| Model {
    id: id.to_owned(),
    name: name.to_owned(),
    efforts: efforts.iter().map(|effort| (*effort).to_owned()).collect(),
    context_window: window,
    limited_as: None,
    sees_pictures: None,
  };
  // Claude Code says how much fits into a model only when it has worked with it.
  let claude: Vec<Model> = [
    ("claude-opus-5-6", "Opus 5.6"),
    ("claude-opus-5-5", "Opus 5.5"),
    ("claude-fable-5-2", "Fable 5.2"),
    ("claude-sonnet-5-6", "Sonnet 5.6"),
    ("claude-haiku-5-5", "Haiku 5.5"),
    ("claude-fable-5-1", "Fable 5.1"),
    ("claude-sonnet-5-5", "Sonnet 5.5"),
    ("claude-opus-5", "Opus 5"),
    ("claude-sonnet-5", "Sonnet 5"),
  ]
  .iter()
  .map(|(id, name)| model(id, name, &["low", "medium", "high", "xhigh", "max"], None))
  .collect();
  let codex: Vec<Model> = [
    ("gpt-6.3-astra", "GPT-6.3-Astra"),
    ("gpt-6.2-astra", "GPT-6.2-Astra"),
    ("gpt-6.2-sol", "GPT-6.2-Sol"),
    ("gpt-6.1-terra", "GPT-6.1 Terra"),
    ("gpt-6.1-sol", "GPT-6.1-Sol"),
    ("gpt-6-astra", "GPT-6-Astra"),
    ("gpt-6-sol", "GPT-6-Sol"),
    ("gpt-6-luna", "GPT-6-Luna"),
    ("gpt-5.6-codex", "GPT-5.6-Codex"),
  ]
  .iter()
  .map(|(id, name)| model(id, name, &["low", "medium", "high", "xhigh"], Some(272_000)))
  .collect();
  let deepseek = vec![
    Model {
      sees_pictures: Some(true),
      ..model("deepseek-flash", "deepseek-flash", &[], Some(1_000_000))
    },
    Model {
      sees_pictures: Some(false),
      ..model("deepseek-v4-pro", "deepseek-v4-pro", &["high", "max"], Some(1_000_000))
    },
  ];
  let openrouter: Vec<Model> = [
    "anthropic/claude-sonnet-5.6",
    "anthropic/claude-sonnet-5.5",
    "google/gemini-4-pro",
    "meta-llama/llama-5-maverick",
    "mistralai/mistral-large-3",
    "openai/gpt-6.3-astra",
    "qwen/qwen3-coder",
    "x-ai/grok-5",
  ]
  .iter()
  .map(|id| model(id, id, &[], Some(200_000)))
  .collect();
  let ollama = vec![
    model("qwen3-coder:30b", "qwen3-coder:30b", &[], Some(256_000)),
    model("gpt-oss:120b", "gpt-oss:120b", &[], Some(128_000)),
  ];
  BTreeMap::from(
    [
      (PERSONAL, Ok(claude.clone())),
      (CLAUDE, Ok(claude)),
      (CODEX, Ok(codex)),
      (NORTHWIND, Err(signed_out("Codex"))),
      (DEEPSEEK, Ok(deepseek)),
      (TEAM, Err(key_refused())),
      (OPENROUTER, Ok(openrouter)),
      (OLLAMA, Ok(ollama)),
    ]
    .map(|(id, models)| (id.to_owned(), models)),
  )
}

pub fn takes_default(world: &mut World, limited_as: Option<&str>, limits: Vec<Limit>) {
  let default = match limited_as {
    Some(kind) => format!("Default ({kind} 5.6)"),
    None => "Default (recommended)".to_owned(),
  };
  let model = |(id, name, limited_as): (&str, &str, Option<&str>)| Model {
    id: id.to_owned(),
    name: name.to_owned(),
    efforts: Vec::new(),
    context_window: None,
    limited_as: limited_as.map(str::to_owned),
    sees_pictures: None,
  };
  let models = [
    ("default", &*default, limited_as),
    ("opus", "Opus 5.6", Some("Opus")),
    ("sonnet", "Sonnet 5.6", Some("Sonnet")),
  ];
  for account in [CLAUDE, PERSONAL] {
    world.models.insert(account.to_owned(), Ok(models.map(model).to_vec()));
  }
  for account in &mut world.settings.accounts {
    (account.model, account.effort) = (None, None);
  }
  world.limits = limits;
}

pub fn opus_is_used_up(ran_as: &str) -> Limit {
  Limit {
    account: CLAUDE.to_owned(),
    model: Some("Opus".to_owned()),
    ran_as: vec![ran_as.to_owned()],
    until: Some(time("2026-03-16 09:00")),
  }
}

pub fn claude() -> Begun {
  begun("Claude Code", CLAUDE, "claude-opus-5-6", Some("high"))
}

pub fn codex() -> Begun {
  begun("Codex", CODEX, "gpt-6.3-astra", Some("medium"))
}

pub fn deepseek_flash() -> Begun {
  begun("DeepSeek", DEEPSEEK, "deepseek-flash", None)
}

fn begun(agent: &str, account: &str, model: &str, effort: Option<&str>) -> Begun {
  Begun {
    agent: agent.to_owned(),
    account: account.to_owned(),
    model: Some(model.to_owned()),
    effort: effort.map(str::to_owned),
  }
}

pub fn begins(chat: &mut Conversation, by: &Begun) {
  chat.begins(by);
  chat.step(session(by));
}

fn session(by: &Begun) -> Step {
  let name = match &*by.agent {
    "Claude Code" => "5b0c6b0e-2f6f-4b7e-9a63-0f6f3d1f7a21",
    "Codex" => "019ce2b4-7a51-7d30-8c1e-4be5a2f0c9d6",
    _ => "3f9a41c07be25d86",
  };
  Step::Session(name.to_owned())
}

fn asked_and_done(id: ChatId, project: &str, title: &str, asked: &str, answer: &str, ago: u64) -> Conversation {
  let mut chat = Conversation::new(id, project, title, 0);
  chat.said(asked);
  begins(&mut chat, &claude());
  chat.wait(40);
  chat.text(answer);
  chat.ends(Ended::Done);
  chat.ends_at(now() - ago);
  chat
}

fn parser() -> Conversation {
  let mut chat = Conversation::new(PARSER, FERRY_TIMES, "Winter timetable parser", 0);
  chat.said("The harbour office sends the winter timetable as a PDF. Write a parser for it.");
  begins(&mut chat, &codex());
  chat.text("I’ll look at how the summer timetable is read first.");
  chat.calls("w1", "read_file", json!({"path": "src/import/pdf.rs"}));
  chat.ends_at(now() - 4 * MINUTE);
  chat
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Far {
  Found,
  Delegated,
  Fixed,
  Asked,
  Runs,
  Passed,
}

pub fn asked(chat: &Conversation) -> u64 {
  *chat.open_questions().last().expect("nobody has answered it")
}

pub fn csv(until: Far) -> Conversation {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.said("The timetable import loses the last row of some CSV files. Find out why, fix it and add tests.");
  begins(&mut chat, &claude());
  chat.wait(6);
  chat.uses(
    "c1",
    "search",
    json!({"pattern": r"read_line|\.lines\(\)", "path": "src"}),
    "src/import/csv.rs\n44:    while input.read_line(&mut line)? > 0 && line.ends_with('\\n') {\n",
  );
  chat.wait(2);
  chat.uses(
    "c2",
    "read_file",
    json!({"path": "src/import/csv.rs"}),
    &numbered(CSV_BEFORE),
  );
  chat.wait(9);
  chat.text(
    "The loop only keeps lines that end with a newline, so a file without one at the end loses its last row. I’ll \
     remove that check.",
  );
  if until >= Far::Delegated {
    changes_the_loop(&mut chat);
    delegates(&mut chat, until);
  }
  if until >= Far::Fixed {
    chat.text("Fixed. A last line without a newline is now kept, and three tests cover it. I haven’t run them yet.");
    chat.step(Step::Context(220_000));
    chat.step(Step::Usage(Usage {
      input: 905_000,
      cached_input: 780_000,
      output: 6_200,
      context_window: Some(1_000_000),
    }));
    chat.ends(Ended::Done);
  }
  if until >= Far::Asked {
    chat.wait(35);
    chat.said("Run the tests and review the change.");
    begins(&mut chat, &codex());
    chat.wait(4);
    chat.uses(
      "x1",
      "read_file",
      json!({"path": "src/import/csv.rs"}),
      &numbered(CSV_AFTER),
    );
    chat.uses(
      "x2",
      "read_file",
      json!({"path": "tests/csv_rows.rs"}),
      &numbered(CSV_ROWS),
    );
    chat.uses("x3", "read_file", json!({"path": "src/error.rs"}), &numbered(ERROR_RS));
    chat.wait(11);
    chat.text("The fix looks right. I’ll run the new tests to be sure.");
    runs_the_tests(&mut chat, until);
  }
  if until >= Far::Passed {
    chat.wait(8);
    chat.text(
      "All three tests pass and the fix is right. One thing that was there before: a blank line inside a file goes to \
       parse_row, which rejects it and stops the import. I haven’t changed that.",
    );
    chat.step(Step::Context(93_000));
    chat.step(Step::Usage(Usage {
      input: 310_000,
      cached_input: 262_000,
      output: 2_400,
      context_window: Some(272_000),
    }));
    chat.ends(Ended::Done);
  }
  chat.ends_at(now());
  chat
}

pub fn changes_the_loop(chat: &mut Conversation) {
  chat.calls("c3", "edit_file", loop_edit());
  chat.edits("c3", loop_edited());
  chat.changes.push(loop_change());
  chat.gives("c3", "Replaced the text in `src/import/csv.rs`, on line 44.");
  chat.wait(3);
}

fn loop_edit() -> Json {
  json!({
    "path": "src/import/csv.rs",
    "old_string": "    while input.read_line(&mut line)? > 0 && line.ends_with('\\n') {",
    "new_string": "    while input.read_line(&mut line)? > 0 {",
  })
}

fn loop_edited() -> Edited {
  Edited {
    path: "src/import/csv.rs".to_owned(),
    from: None,
    how: How::Changed,
    lines: Some(Lines { added: 1, removed: 1 }),
    who: who("Claude Code"),
  }
}

pub fn loop_change() -> FileChange {
  FileChange {
    path: "src/import/csv.rs".to_owned(),
    before: Some(Part::Whole(CSV_BEFORE.to_owned())),
    after: Some(Part::Whole(CSV_AFTER.to_owned())),
  }
}

pub fn tests_change() -> FileChange {
  FileChange {
    path: "tests/csv_rows.rs".to_owned(),
    before: None,
    after: Some(Part::Whole(CSV_ROWS.to_owned())),
  }
}

const TESTS_TASK: &str = "Add tests for read_rows: a file that ends with a newline, one that doesn’t, and one with only \
                          a header.";
const TESTS_DONE: &str = "I added three tests in tests/csv_rows.rs: a file that ends with a newline, one that doesn’t, \
                          and one with only a header. I haven’t run them.";

fn delegates(chat: &mut Conversation, until: Far) {
  let tests = json!({"agent": "DeepSeek", "name": "tests", "task": TESTS_TASK});
  chat.calls("c4", "delegate", tests);
  chat.helps(
    1,
    HelperNews::Begun {
      by: deepseek_flash(),
      name: "tests".to_owned(),
      task: TESTS_TASK.to_owned(),
      call: "c4".to_owned(),
      terms: Box::new(Terms {
        works_for: Some(claude()),
        ..Terms::default()
      }),
    },
  );
  chat.as_helper(1, |chat| {
    chat.step(session(&deepseek_flash()));
    chat.wait(7);
    chat.uses(
      "h1",
      "read_file",
      json!({"path": "src/import/csv.rs"}),
      &numbered(CSV_AFTER),
    );
    chat.uses("h2", "read_file", json!({"path": "src/error.rs"}), &numbered(ERROR_RS));
    chat.wait(13);
    chat.text("I’ll put three tests in a new file, tests/csv_rows.rs.");
    chat.wait(20);
    let file = json!({"path": "tests/csv_rows.rs", "content": CSV_ROWS});
    chat.calls("h3", "write_file", file);
    chat.wait(8);
    if until == Far::Delegated {
      return;
    }
    chat.wait(4);
    chat.edits(
      "h3",
      Edited {
        path: "tests/csv_rows.rs".to_owned(),
        from: None,
        how: How::New,
        lines: Some(Lines { added: 22, removed: 0 }),
        who: helper("DeepSeek", "Claude Code", 1),
      },
    );
    chat.changes.push(tests_change());
    chat.gives("h3", "Made `tests/csv_rows.rs`. It has 22 lines.");
    chat.wait(22);
    chat.text(TESTS_DONE);
    chat.step(Step::Context(18_000));
  });
  if until > Far::Delegated {
    chat.helps(1, HelperNews::Ended(Ended::Done));
    chat.gives(
      "c4",
      &format!(
        "Helper 1 (`DeepSeek`) is done. To go on with it, call `delegate` with `helper` 1. It says:\n\n{TESTS_DONE}"
      ),
    );
    chat.wait(5);
  }
}

fn runs_the_tests(chat: &mut Conversation, until: Far) {
  let command = "cargo test --test csv_rows";
  let call = ToolCall {
    id: "x4".to_owned(),
    tool: "run_command".to_owned(),
    arguments: json!({"command": command, "description": "Runs the new tests"}),
  };
  chat.step(Step::ToolCall(call.clone()));
  let question = chat.asks(who("Codex"), runs(call, command, false));
  if until == Far::Asked {
    return;
  }
  chat.wait(3);
  chat.answered(question, Reply::Decision(Decision::Allow { offer: None }));
  chat.runs(Task {
    id: 1,
    who: who("Codex"),
    call: "x4".to_owned(),
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: Some("Runs the new tests".to_owned()),
    background: false,
    begun: chat.at,
    state: TaskState::Running,
    from_terminal: false,
  });
  chat.prints(1, "   Compiling ferry-times v0.4.0\n");
  chat.wait(4);
  if until == Far::Runs {
    return;
  }
  chat.prints(1, &TESTS_PRINTED["   Compiling ferry-times v0.4.0\n".len()..]);
  chat.wait(2);
  chat.is_over(1, 0);
  chat.gives("x4", &format!("Exit code 0 after 6.0 s.\n\n{TESTS_PRINTED}"));
}

pub fn runs(call: ToolCall, command: &str, background: bool) -> Question {
  Question::Approval(Approval {
    call,
    needs: vec![Need::Command {
      command: command.to_owned(),
      shell: "PowerShell".to_owned(),
      folder: FERRY_TIMES.to_owned(),
      is_own_folder: true,
      background,
      secrets: Vec::new(),
    }],
    changes: Vec::new(),
    offers: vec![Offer::Command(command.to_owned())],
  })
}

pub fn opens_a_site(call: ToolCall) -> Approval {
  let script = call.arguments["code"].as_str().unwrap().to_owned();
  Approval {
    needs: vec![Need::Open {
      url: "https://ferries.example/timetable".parse().unwrap(),
      script: Part::Whole(script),
    }],
    changes: Vec::new(),
    offers: vec![Offer::Site("ferries.example".to_owned())],
    call,
  }
}

pub fn calls_a_server(call: ToolCall, server: &str, tool: &str) -> Question {
  let (server, tool) = (server.to_owned(), tool.to_owned());
  Question::Approval(Approval {
    needs: vec![Need::ServerTool {
      server: server.clone(),
      tool: tool.clone(),
      arguments: Part::Whole(call.arguments.clone()),
    }],
    call,
    changes: Vec::new(),
    offers: vec![
      Offer::ServerTool {
        server: server.clone(),
        tool,
      },
      Offer::Server(server),
    ],
  })
}

pub fn csv_edit_asked() -> Conversation {
  let mut chat = csv(Far::Found);
  chat.listed.mode = Mode::Read;
  let call = ToolCall {
    id: "c3".to_owned(),
    tool: "edit_file".to_owned(),
    arguments: loop_edit(),
  };
  chat.step(Step::ToolCall(call.clone()));
  let change = Need::Change {
    path: "src/import/csv.rs".to_owned(),
    outside: false,
    special: None,
  };
  let question = Question::Approval(Approval {
    call,
    needs: vec![change],
    changes: vec![loop_change()],
    offers: vec![
      // The whole path, for a helper can work in another folder.
      Offer::File(format!(r"{FERRY_TIMES}\src\import\csv.rs")),
      Offer::Tool("edit_file".to_owned()),
    ],
  });
  chat.asks(who("Claude Code"), question);
  chat
}

pub fn csv_server_runs() -> Conversation {
  let mut chat = csv(Far::Passed);
  chat.wait(20);
  chat.said("Start the server so I can try the import.");
  begins(&mut chat, &codex());
  chat.wait(5);
  let command = "cargo run -- serve";
  let call = ToolCall {
    id: "x5".to_owned(),
    tool: "run_command".to_owned(),
    arguments: json!({"command": command, "description": "Starts the server", "run_in_background": true}),
  };
  chat.step(Step::ToolCall(call.clone()));
  let question = chat.asks(who("Codex"), runs(call, command, true));
  chat.wait(4);
  chat.answered(question, Reply::Decision(Decision::Allow { offer: None }));
  chat.runs(Task {
    id: 2,
    who: who("Codex"),
    call: "x5".to_owned(),
    command: command.to_owned(),
    shell: "PowerShell".to_owned(),
    folder: FERRY_TIMES.to_owned(),
    description: Some("Starts the server".to_owned()),
    background: true,
    begun: chat.at,
    state: TaskState::Running,
    from_terminal: false,
  });
  chat.prints(2, SERVER_PRINTED);
  chat.gives(
    "x5",
    "It runs in the background, as task 2. `task_output` reads what it prints, `send_to_task` types into it, and \
     `stop_task` ends it.",
  );
  chat.wait(6);
  chat.text(
    "The server is running at http://localhost:8080. It keeps running while we talk, and I can stop it when you’re done.",
  );
  chat.ends(Ended::Done);
  chat.wait(174);
  chat.ends_at(now());
  chat
}

pub fn csv_issue_opened() -> Conversation {
  let mut chat = csv(Far::Passed);
  chat.wait(20);
  chat.said("Open a GitHub issue for the blank line.");
  begins(&mut chat, &codex());
  chat.wait(4);
  chat.text("I’ll open one in example/ferry-times.");
  let call = ToolCall {
    id: "x5".to_owned(),
    tool: "GitHub__create_issue".to_owned(),
    arguments: json!({
      "owner": "example",
      "repo": "ferry-times",
      "title": "Import stops at a blank line",
      "body": "A blank line inside a CSV file goes to parse_row, which rejects it and stops the whole import.",
    }),
  };
  chat.step(Step::ToolCall(call.clone()));
  let question = chat.asks(who("Codex"), calls_a_server(call, "GitHub", "create_issue"));
  chat.wait(5);
  chat.answered(question, Reply::Decision(Decision::Allow { offer: None }));
  chat.wait(1);
  chat.gives(
    "x5",
    r#"{"number":212,"state":"open","url":"https://github.com/example/ferry-times/issues/212"}"#,
  );
  chat.wait(2);
  chat.text("I opened issue 212, “Import stops at a blank line”.");
  chat.ends(Ended::Done);
  chat.ends_at(now());
  chat
}

pub fn just_sent(id: ChatId, project: &str, text: &str, by: &Begun) -> Conversation {
  let mut chat = Conversation::new(id, project, "", 0);
  chat.said(text);
  chat.begins(by);
  chat.ends_at(now());
  chat
}

fn numbered(text: &str) -> String {
  let lines = text.lines().enumerate();
  lines.map(|(at, line)| format!("{}\t{line}\n", at + 1)).collect()
}

pub fn asker(agent: &str, helps: Option<&str>) -> Who {
  match helps {
    Some(of) => helper(agent, of, 1),
    None => who(agent),
  }
}

pub fn picture() -> Image {
  picture_of(1280, 800, [248, 249, 252])
}

pub fn attached() -> Attached {
  Attached {
    image: picture(),
    name: Some("timetable.png".to_owned()),
  }
}

pub fn photo() -> Image {
  picture_of(900, 1200, [214, 203, 178])
}

pub fn picture_of(width: u32, height: u32, paper: [u8; 3]) -> Image {
  let (margin, line) = (width / 12, (height / 24).max(1));
  let ink = paper.map(|part| part / 3);
  let is_ink = |x: u32, y: u32| {
    let is_line = y / line % 3 == 2 && y > margin && y + margin < height;
    let end = width - margin - (y / line * 37) % (width / 3).max(1);
    is_line && (margin..end).contains(&x)
  };
  let rows = (0..height).flat_map(|y| (0..width).map(move |x| (x, y)));
  let pixels = rows.flat_map(|(x, y)| {
    let [red, green, blue] = if is_ink(x, y) { ink } else { paper };
    [red, green, blue, 255]
  });
  Image {
    media_type: "image/png".to_owned(),
    bytes: png(width, height, pixels.collect()).into(),
  }
}

pub fn stands(chat: &mut Conversation, now: Now, ended: Option<Outcome>) {
  (chat.listed.now, chat.listed.ended) = (now, ended);
}

const RELEASE: &str = "Write the notes, then tag it.\n";

pub const CSV_BEFORE: &str = r#"//! Reads timetable files in CSV form.

use std::io::BufRead;

use crate::error::ImportError;
use crate::time::{parse_time, Time};

/// One departure from a timetable file.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub route: String,
    pub leaves: Time,
}

const HEADER: &str = "route,leaves";

/// Refuses a file whose first line isn't the header.
fn check_header(line: &str) -> Result<(), ImportError> {
    let found = line.trim_end();
    if found == HEADER {
        Ok(())
    } else {
        Err(ImportError::Header {
            found: found.to_string(),
        })
    }
}

/// Reads every row after the header line.
///
/// # Errors
///
/// Stops at the first row that can't be read, and says
/// which value was wrong.
pub fn read_rows(
    mut input: impl BufRead,
) -> Result<Vec<Row>, ImportError> {
    let mut rows = Vec::new();
    let mut line = String::new();
    input.read_line(&mut line)?;
    check_header(&line)?;
    line.clear();

    while input.read_line(&mut line)? > 0 && line.ends_with('\n') {
        rows.push(parse_row(line.trim_end())?);
        line.clear();
    }
    Ok(rows)
}

/// Reads one line, such as `A1,07:40`.
fn parse_row(line: &str) -> Result<Row, ImportError> {
    let Some((route, leaves)) = line.split_once(',') else {
        return Err(ImportError::Columns { line: line.into() });
    };
    Ok(Row {
        route: route.to_string(),
        leaves: parse_time(leaves)?,
    })
}
"#;

pub const CSV_AFTER: &str = r#"//! Reads timetable files in CSV form.

use std::io::BufRead;

use crate::error::ImportError;
use crate::time::{parse_time, Time};

/// One departure from a timetable file.
#[derive(Debug, Clone, PartialEq)]
pub struct Row {
    pub route: String,
    pub leaves: Time,
}

const HEADER: &str = "route,leaves";

/// Refuses a file whose first line isn't the header.
fn check_header(line: &str) -> Result<(), ImportError> {
    let found = line.trim_end();
    if found == HEADER {
        Ok(())
    } else {
        Err(ImportError::Header {
            found: found.to_string(),
        })
    }
}

/// Reads every row after the header line.
///
/// # Errors
///
/// Stops at the first row that can't be read, and says
/// which value was wrong.
pub fn read_rows(
    mut input: impl BufRead,
) -> Result<Vec<Row>, ImportError> {
    let mut rows = Vec::new();
    let mut line = String::new();
    input.read_line(&mut line)?;
    check_header(&line)?;
    line.clear();

    while input.read_line(&mut line)? > 0 {
        rows.push(parse_row(line.trim_end())?);
        line.clear();
    }
    Ok(rows)
}

/// Reads one line, such as `A1,07:40`.
fn parse_row(line: &str) -> Result<Row, ImportError> {
    let Some((route, leaves)) = line.split_once(',') else {
        return Err(ImportError::Columns { line: line.into() });
    };
    Ok(Row {
        route: route.to_string(),
        leaves: parse_time(leaves)?,
    })
}
"#;

pub const CSV_ROWS: &str = r#"use ferry_times::import::read_rows;

#[test]
fn keeps_last_row_with_newline() {
    let csv = "route,leaves\nA1,07:40\n";
    let rows = read_rows(csv.as_bytes()).unwrap();
    assert_eq!(rows.len(), 1);
}

#[test]
fn keeps_last_row_without_newline() {
    let csv = "route,leaves\nA1,07:40";
    let rows = read_rows(csv.as_bytes()).unwrap();
    assert_eq!(rows.len(), 1);
}

#[test]
fn keeps_header_only_file_empty() {
    let csv = "route,leaves\n";
    let rows = read_rows(csv.as_bytes()).unwrap();
    assert!(rows.is_empty());
}
"#;

const ERROR_RS: &str = r#"//! What can be wrong with a file that is imported.

use std::fmt;
use std::io;

#[derive(Debug)]
pub enum ImportError {
    Read(io::Error),
    Header { found: String },
    Columns { line: String },
    Time { value: String },
}

impl fmt::Display for ImportError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Read(error) => write!(f, "the file cannot be read: {error}"),
            Self::Header { found } => write!(f, "`{found}` is not the header of a timetable"),
            Self::Columns { line } => write!(f, "`{line}` has no departure in it"),
            Self::Time { value } => write!(f, "`{value}` is no time"),
        }
    }
}
"#;

const AGENTS_MD: &str = "# ferry-times\n\nTimetables of the ferries, and a small server that shows them.\n\n- Run \
                         `cargo test` before you say that something works.\n- Times are local to the harbour.\n";

pub const TESTS_PRINTED: &str = r"   Compiling ferry-times v0.4.0
    Finished `test` profile in 3.42s
     Running tests\csv_rows.rs

running 3 tests
test keeps_header_only_file_empty ... ok
test keeps_last_row_with_newline ... ok
test keeps_last_row_without_newline ... ok

test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 0.01s
";

pub const SERVER_PRINTED: &str = r"   Compiling ferry-times v0.4.0
    Finished `dev` profile in 4.10s
     Running `target\debug\ferry-times.exe serve`

Listening on http://localhost:8080
GET  /          200    3 ms
GET  /routes    200    8 ms
POST /import    200   41 ms
Imported harbour.csv, 128 rows
GET  /routes    200    7 ms
";
