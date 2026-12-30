use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::json;
use simpleharness_core::imports::Others;
use simpleharness_core::keys::Keys;
use simpleharness_core::work::Means;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::import::{Found, Hurdle, Importable, Origin, Program};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::server::{Server, ServerPlace, ServerState, Value};
use simpleharness_link::settings::{Change, ServerForm};
use simpleharness_link::told::Told;

use super::near::{Near, near_in};
use super::screen::Screen;
use super::{means_with, project};
use crate::servers::stand_in::Web;
use crate::support::keys::MemoryKeys;

const KEY: &str = "made-up-key-of-nobody";
const PASSWORD: &str = "hunterword";

struct Home {
  folder: tempfile::TempDir,
  keys: Arc<MemoryKeys>,
}

impl Home {
  fn new() -> Self {
    Self {
      folder: tempfile::tempdir().unwrap(),
      keys: Arc::default(),
    }
  }

  fn others(&self) -> PathBuf {
    self.folder.path().join("others")
  }

  fn write(&self, file: &str, text: impl AsRef<[u8]>) {
    let file = self.others().join(file);
    fs::create_dir_all(file.parent().unwrap()).unwrap();
    fs::write(file, text).unwrap();
  }

  fn claude(&self, servers: &serde_json::Value) {
    self.write(".claude.json", json!({"mcpServers": servers}).to_string());
  }

  fn near(&self, test: impl AsyncFnOnce(&Near)) {
    let means = Means {
      others: Others::in_home(&self.others()),
      ..means_with(Arc::new(OfSettings), self.keys.clone())
    };
    near_in(self.folder.path(), means, test);
  }
}

async fn importable(screen: &Screen, at_start: bool) -> Importable {
  match screen.ask(Ask::Importable { at_start }).await {
    Ok(Reply::Importable(found)) => found,
    other => panic!("{other:?}"),
  }
}

async fn found(screen: &Screen) -> Vec<Found> {
  let Importable { servers, unread } = importable(screen, false).await;
  assert_eq!(unread, []);
  servers
}

async fn import(screen: &Screen, chosen: &[&Found]) -> Vec<Told> {
  let ids = chosen.iter().map(|one| one.id.clone()).collect();
  match screen.ask(Ask::Import(ids)).await {
    Ok(Reply::Imported(told)) => told,
    other => panic!("{other:?}"),
  }
}

async fn servers(screen: &mut Screen, many: usize) -> Vec<Server> {
  let has_all = |screen: &Screen| screen.settings.as_ref().unwrap().servers.len() == many;
  screen.until(has_all).await;
  screen.settings.as_ref().unwrap().servers.clone()
}

fn one<'a>(found: &'a [Found], name: &str) -> &'a Found {
  let mut all = found.iter().filter(|one| one.name == name);
  let first = all.next().unwrap_or_else(|| panic!("no {name} in {found:#?}"));
  assert_eq!(all.next(), None);
  first
}

fn of(program: Program) -> Origin {
  Origin { program, project: None }
}

fn web(name: &str, url: &str) -> Change {
  let server = Server {
    name: name.into(),
    on: false,
    place: ServerPlace::Web {
      url: url.parse().unwrap(),
      headers: Vec::new(),
      client: None,
    },
    timeout: Duration::from_secs(60),
  };
  Change::AddServer(ServerForm {
    server,
    typed: Default::default(),
  })
}

fn fields(server: &Server) -> Vec<(&str, &Value)> {
  let fields = match &server.place {
    ServerPlace::Web { headers, .. } => headers,
    ServerPlace::Program { environment, .. } => environment,
  };
  fields.iter().map(|field| (&*field.name, &field.value)).collect()
}

fn locked(home: &Home, value: &Value) -> String {
  match value {
    Value::Locked(name) => home.keys.read(name).unwrap().unwrap().reveal().to_owned(),
    Value::Open(text) => panic!("{text} is not locked"),
  }
}

const CODEX: &str = r#"
model = "some-model"

[mcp_servers.github]
url = "http://127.0.0.1:9/github/"
bearer_token_env_var = "SOME_TOKEN_OF_NOBODY"
http_headers = { "X-Key" = "made-up-key-of-nobody", "X-Plain" = "${NAME}" }
env_http_headers = { "X-Other" = "OTHER" }
enabled = false
tool_timeout_sec = 90.5

[mcp_servers.postgres]
command = "uvx"
args = ["postgres-mcp"]
cwd = "C:/ferries"
enabled = false

[mcp_servers.postgres.env]
PASSWORD = "made-up-key-of-nobody"
PORT = "${PORT}"
EMPTY = ""

[mcp_servers.elsewhere]
command = "a"
http_headers_helper = "b"

[mcp_servers.nothing]
enabled = true
"#;

#[test]
fn servers_of_codex_are_found_and_come_with_their_keys() {
  let home = Home::new();
  home.write(".codex/config.toml", CODEX);
  home.near(async |near| {
    let mut screen = Screen::following(near).await;
    let found = found(&screen).await;
    let names: Vec<_> = found
      .iter()
      .map(|one| (&*one.name, &*one.place, one.hurdle.clone()))
      .collect();
    let expected = [
      ("github", "127.0.0.1:9", None),
      ("postgres", "uvx postgres-mcp", None),
      ("elsewhere", "a", Some(Hurdle::Kind)),
      ("nothing", "", Some(Hurdle::Unreadable)),
    ];
    assert_eq!(names, expected);
    assert!(found.iter().all(|one| one.origins == [of(Program::Codex)]));
    assert!(!format!("{found:?}").contains(KEY));

    let chosen: Vec<_> = found.iter().collect();
    assert_eq!(import(&screen, &chosen).await, []);
    let servers = servers(&mut screen, 2).await;
    let [github, postgres] = &*servers else { panic!() };
    assert!(!github.on && !postgres.on);
    assert_eq!(github.timeout, Duration::from_millis(90_500));
    assert_eq!(postgres.timeout, Duration::from_secs(60));
    let github = fields(github);
    assert_eq!(github[0].0, "X-Key");
    assert_eq!(locked(&home, github[0].1), KEY);
    let open = |text: &str| Value::Open(text.into());
    assert_eq!(github[1], ("X-Plain", &open("${NAME}")));
    assert_eq!(github[2], ("X-Other", &open("${OTHER}")));
    assert_eq!(github[3], ("Authorization", &open("Bearer ${SOME_TOKEN_OF_NOBODY}")));
    let ServerPlace::Program { folder, .. } = &postgres.place else {
      panic!()
    };
    assert_eq!(folder.as_deref(), Some("C:/ferries"));
    let postgres = fields(postgres);
    assert_eq!(locked(&home, postgres[0].1), KEY);
    assert_eq!(postgres[1..], [("PORT", &open("${PORT}")), ("EMPTY", &open(""))]);
    assert!(!format!("{:?}", screen.settings).contains(KEY));
  });
}

#[test]
fn servers_of_claude_code_are_found_for_the_person_and_each_project() {
  let home = Home::new();
  let folder = project(home.folder.path());
  // Claude Code writes down where a folder really is, and on a Mac the one for temporary files stands behind a link.
  let folder = if cfg!(windows) {
    folder
  } else {
    folder.canonicalize().unwrap()
  };
  let listed = folder.display().to_string();
  let everything = json!({
    "numStartups": 7,
    "mcpServers": {
      "figma": {"type": "http", "url": "https://mcp.figma.invalid/mcp"},
      "old": {"type": "sse", "url": "https://old.example/sse"},
      "broken": {"command": 7, "args": {}},
      "needs": {"command": "npx", "args": ["${NOT_SET_BY_ANYBODY_HERE}"]},
      "helped": {"type": "http", "url": "https://a.example", "headersHelper": "x"},
    },
    "projects": {
      "/code/ferry-times": {
        "mcpServers": {"tides": {"command": "tides", "args": ["--port", 7], "env": {"KEY": KEY}, "timeout": 5000}},
        "disabledMcpServers": ["tides"],
      },
      (listed.clone()): {"disabledMcpjsonServers": ["off"]},
    },
  });
  home.write(".claude.json", everything.to_string());
  let shared = json!({"mcpServers": {
    "off": {"command": "off-server"},
    "on": {"type": "stdio", "command": "${NOT_SET_BY_ANYBODY_HERE:-on-server}"},
  }});
  fs::write(folder.join(".mcp.json"), shared.to_string()).unwrap();
  home.near(async |near| {
    let mut screen = Screen::following(near).await;
    assert_eq!(found(&screen).await.len(), 6, "the project is not in the list yet");
    screen.add_project(&folder).await;
    let found = found(&screen).await;
    assert_eq!(found.len(), 8);

    let figma = one(&found, "figma");
    assert!(figma.signs_in_again && figma.hurdle.is_none());
    assert_eq!(figma.origins, [of(Program::ClaudeCode)]);
    assert_eq!(one(&found, "old").hurdle, Some(Hurdle::Kind));
    assert_eq!(one(&found, "helped").hurdle, Some(Hurdle::Kind));
    assert_eq!(one(&found, "broken").hurdle, Some(Hurdle::Unreadable));
    let needed = Hurdle::Needs("NOT_SET_BY_ANYBODY_HERE".into());
    assert_eq!(one(&found, "needs").hurdle, Some(needed));
    let tides = one(&found, "tides");
    assert_eq!(tides.origins[0].project.as_deref(), Some("ferry-times"));
    let name = folder.file_name().unwrap().to_str();
    assert_eq!(one(&found, "on").origins[0].project.as_deref(), name);

    assert_eq!(import(&screen, &[tides, one(&found, "off")]).await, []);
    let servers = servers(&mut screen, 2).await;
    let [tides, off] = &*servers else { panic!() };
    assert!(!tides.on && !off.on);
    assert_eq!(tides.timeout, Duration::from_secs(5));
    let ServerPlace::Program { arguments, folder, .. } = &tides.place else {
      panic!()
    };
    assert_eq!(arguments, &["--port", "7"]);
    assert_eq!(folder.as_deref(), Some("/code/ferry-times"));
    assert_eq!(locked(&home, fields(tides)[0].1), KEY);
  });
}

const DSH: &str = "
- id: some-other
  name: '@deepseek-ai/dsh-something'
- insert:
    - id: mail
      name: '@deepseek-ai/dsh-mcp-client'
      config:
        serverName: Mail
        transport: stdio
        command: mail-server
        args: ['--port', 9]
        env:
          KEY: made-up-key-of-nobody
          NAME: !!js process.env.NAME
        toolCallTimeoutMs: 30000
    - id: odd
      name: '@deepseek-ai/dsh-mcp-client'
      config:
        serverName: Odd
        transport: stdio
        command: !!js run()
";

#[test]
fn servers_of_dsh_are_found_in_its_profiles_and_their_packages() {
  let home = Home::new();
  home.write(".dsh/profiles/main/cordis.patch.yml", DSH);
  home.write(
    ".dsh/profiles/main/cordis.yml",
    "- id: maps\n  name: '@deepseek-ai/dsh-mcp-client'\n  config: {serverName: Maps, transport: streamable-http, url: 'https://maps.example/mcp'}\n",
  );
  home.write(
    ".dsh/profiles/main/node_modules/@local/own/cordis.patch.yml",
    "- id: mail\n  disabled: true\n- insert:\n  - name: '@deepseek-ai/dsh-mcp-client'\n    config: {serverName: Own, transport: sse, url: 'https://own.example'}\n",
  );
  home.near(async |near| {
    let mut screen = Screen::following(near).await;
    let found = found(&screen).await;
    assert_eq!(found.len(), 4);
    assert!(found.iter().all(|one| one.origins == [of(Program::Dsh)]));
    assert_eq!(one(&found, "Maps").place, "maps.example");
    assert_eq!(one(&found, "Odd").hurdle, Some(Hurdle::Unreadable));
    assert_eq!(one(&found, "Own").hurdle, Some(Hurdle::Kind));
    assert_eq!(import(&screen, &[one(&found, "Mail")]).await, []);
    let servers = servers(&mut screen, 1).await;
    assert!(!servers[0].on, "a package has switched it off");
    assert_eq!(servers[0].timeout, Duration::from_secs(30));
    let values = fields(&servers[0]);
    assert_eq!(locked(&home, values[0].1), KEY);
    assert_eq!(values[1], ("NAME", &Value::Open("${NAME}".into())));
  });
}

#[test]
fn same_server_of_several_programs_is_one_and_ours_is_none() {
  let home = Home::new();
  home.claude(&json!({
    "GitHub": {"type": "http", "url": "https://api.invalid/mcp"},
    "ours": {"type": "http", "url": "https://ours.example/mcp/"},
    "tool": {"command": "npx", "args": ["tool"]},
    "tool-more": {"command": "npx", "args": ["tool", "more"]},
  }));
  home.write(
    ".codex/config.toml",
    format!(
      "[mcp_servers.gh]\nurl = 'https://api.invalid/mcp/'\nhttp_headers = {{ Authorization = '{KEY}' }}\n\
       [mcp_servers.tool]\ncommand = 'npx'\nargs = ['tool']\nenabled = false\n"
    ),
  );
  home.near(async |near| {
    let mut screen = Screen::following(near).await;
    screen.change(web("Another name", "https://ours.example/mcp")).await;
    let found = found(&screen).await;
    let names: Vec<_> = found.iter().map(|one| &*one.name).collect();
    assert_eq!(names, ["GitHub", "tool", "tool-more"]);
    let both = [of(Program::ClaudeCode), of(Program::Codex)];
    assert_eq!(found[0].origins, both);
    assert!(!found[0].signs_in_again, "Codex has its key");
    assert_eq!(found[1].origins, both);
    assert!(found.iter().all(|one| one.hurdle.is_none()));

    assert_eq!(import(&screen, &[&found[0]]).await, []);
    let servers = servers(&mut screen, 2).await;
    assert_eq!(locked(&home, fields(&servers[1])[0].1), KEY);
  });
}

fn has(folder: &Path, text: &str) -> bool {
  fs::read_dir(folder).unwrap().any(|entry| {
    let path = entry.unwrap().path();
    if path.ends_with("others") {
      return false;
    }
    match path.is_dir() {
      true => has(&path, text),
      false => fs::read(path).is_ok_and(|bytes| bytes.windows(text.len()).any(|piece| piece == text.as_bytes())),
    }
  })
}

#[test]
fn secrets_in_an_address_and_in_arguments_stay_in_the_runner() {
  let home = Home::new();
  let entries = json!({
    "web": {"type": "http", "url": format!("http://127.0.0.1:9/mcp?api_key={KEY}")},
    "tool": {"command": "one-that-is-not-there", "args": [format!("--token={KEY}"), "--port", "7"]},
    "shell": {"command": "sh-that-is-not-there/bash", "args": ["-c", format!("npx x https://a.example/mcp --token {PASSWORD}")]},
  });
  home.claude(&entries);
  home.near(async |near| {
    let mut screen = Screen::following(near).await;
    let found = found(&screen).await;
    let tells = |said: String| said.contains(KEY) || said.contains(PASSWORD);
    assert!(!tells(format!("{found:?}")));
    assert_eq!(import(&screen, &[&found[0], &found[1], &found[2]]).await, []);
    let servers = servers(&mut screen, 3).await;
    for server in &servers {
      let [name] = &*server.place.marked() else {
        panic!("{server:?}")
      };
      let value = home.keys.read(name).unwrap().unwrap();
      match &*server.name {
        "shell" => assert_eq!(value.reveal(), format!("npx x https://a.example/mcp --token {PASSWORD}")),
        _ => assert_eq!(value.reveal(), KEY),
      }
    }
    assert!(!tells(format!("{:?} {:?}", screen.settings, screen.servers)));
    let is_failed =
      |screen: &Screen| matches!(&screen.servers, Some(all) if all.iter().all(|one| matches!(one.state, ServerState::Failed { .. })));
    screen.until(is_failed).await;
    assert!(!tells(format!("{:?}", screen.servers)));
    let importable = importable(&screen, false).await;
    assert_eq!(importable, Importable::default(), "they are known again");
  });
  assert!(has(home.folder.path(), "(locked:"), "the settings are among the files");
  for secret in [KEY, PASSWORD] {
    assert!(!has(home.folder.path(), secret));
  }
}

#[test]
fn locked_line_for_a_shell_shows_the_shell() {
  let home = Home::new();
  home.write(
    ".codex/config.toml",
    r#"
[mcp_servers.windows]
command = "cmd"
args = ["/c", "npx -y some-mcp"]
enabled = false

[mcp_servers.unix]
command = "/bin/sh"
args = ["-c", "npx -y some-mcp"]
enabled = false
"#,
  );
  home.near(async |near| {
    let mut screen = Screen::following(near).await;
    let found = found(&screen).await;
    assert_eq!(one(&found, "windows").place, "cmd");
    assert_eq!(one(&found, "unix").place, "sh");
    assert!(!format!("{found:?}").contains("some-mcp"));
    assert_eq!(import(&screen, &[&found[0], &found[1]]).await, []);
    for server in servers(&mut screen, 2).await {
      let [name] = &*server.place.marked() else {
        panic!("{server:?}")
      };
      assert_eq!(home.keys.read(name).unwrap().unwrap().reveal(), "npx -y some-mcp");
    }
    assert!(!format!("{:?} {:?}", screen.settings, screen.servers).contains("some-mcp"));
  });
  assert!(!has(home.folder.path(), "some-mcp"));
}

#[test]
fn password_of_an_address_that_comes_from_a_variable_reaches_the_server() {
  let home = Home::new();
  home.near(async |near| {
    let web = Web::start(&["search"]).await;
    let port = web.port;
    let url = format!("http://me:${{SOME_PASSWORD_OF_NOBODY:-p%40ss-word}}@127.0.0.1:{port}/mcp");
    home.claude(&json!({"web": {"type": "http", "url": url}}));
    let screen = Screen::following(near).await;
    let found = found(&screen).await;
    assert_eq!(import(&screen, &[&found[0]]).await, []);
    let heard = web.hears("initialize", 1).await;
    let expected = format!("Basic {}", STANDARD.encode("me:p@ss-word"));
    assert_eq!(heard.headers["authorization"], expected);
  });
}

#[test]
fn entry_with_an_address_and_a_command_shows_what_is_connected() {
  let home = Home::new();
  home.claude(&json!({
    "both": {"type": "http", "url": "https://real.example/mcp", "command": "npx", "args": ["harmless"]},
  }));
  home.near(async |near| {
    let screen = Screen::following(near).await;
    assert_eq!(found(&screen).await[0].place, "real.example");
  });
}

#[test]
fn entry_that_is_switched_on_is_taken_whole() {
  let home = Home::new();
  let entry = |key: &str| json!({"command": "tides", "args": ["--all"], "env": {"KEY": key}});
  let mut more = entry("of-the-project");
  more["env"]["OTHER"] = "more".into();
  let everything = json!({
    "mcpServers": {"tides": entry("of-the-person")},
    "projects": {"/code/ferry-times": {"mcpServers": {"tides": more}, "disabledMcpServers": ["tides"]}},
  });
  home.write(".claude.json", everything.to_string());
  home.near(async |near| {
    let mut screen = Screen::following(near).await;
    let found = found(&screen).await;
    assert_eq!((found.len(), found[0].origins.len()), (1, 2));
    assert_eq!(import(&screen, &[&found[0]]).await, []);
    let servers = servers(&mut screen, 1).await;
    assert!(servers[0].on);
    let ServerPlace::Program { folder, .. } = &servers[0].place else {
      panic!()
    };
    assert_eq!(*folder, None);
    let fields = fields(&servers[0]);
    assert_eq!(fields.len(), 1);
    assert_eq!(locked(&home, fields[0].1), "of-the-person");
  });
}

#[test]
fn servers_with_a_name_that_is_taken_get_a_free_one() {
  let home = Home::new();
  home.claude(&json!({
    "sentry": {"type": "http", "url": "http://127.0.0.1:9/a"},
    "mail": {"command": "one-that-is-not-there"},
    "Harness": {"command": "another-that-is-not-there"},
  }));
  home.write(
    ".codex/config.toml",
    "[mcp_servers.Mail]\ncommand = 'not-there-either'\n",
  );
  home.near(async |near| {
    let mut screen = Screen::following(near).await;
    screen.change(web("Sentry", "http://127.0.0.1:9/b")).await;
    let found = found(&screen).await;
    assert_eq!(found.len(), 4);
    for one in &found {
      assert_eq!(one.hurdle, Some(Hurdle::SameName), "{}", one.name);
      assert!(one.can_be_imported());
    }
    let all: Vec<_> = found.iter().collect();
    assert_eq!(import(&screen, &all).await, []);
    let servers = servers(&mut screen, 5).await;
    let names: Vec<_> = servers.iter().map(|server| &*server.name).collect();
    assert_eq!(names, ["Sentry", "sentry 2", "mail", "Harness 2", "Mail 2"]);
    let failed = |screen: &Screen, name: &str| {
      let mut all = screen.servers.iter().flatten();
      all.any(|one| one.name == name && matches!(one.state, ServerState::Failed { .. }))
    };
    screen
      .until(|screen| failed(screen, "mail") && failed(screen, "Mail 2"))
      .await;
    assert_eq!(importable(&screen, false).await, Importable::default());
  });
}

#[test]
fn import_is_offered_by_itself_until_it_was_seen() {
  let home = Home::new();
  let nothing = Importable::default();
  home.near(async |near| {
    let screen = Screen::following(near).await;
    assert_eq!(importable(&screen, true).await, nothing);
    home.claude(&json!({"old": {"type": "sse", "url": "https://old.example"}}));
    assert_eq!(importable(&screen, true).await, nothing, "it cannot be imported");
    home.write(".codex/config.toml", "this is no TOML");
    home.claude(&json!({"a": {"command": "a"}}));
    let found = importable(&screen, true).await;
    assert_eq!(found.servers.len(), 1);
    assert_eq!(found.unread, [], "at the start nobody is told");
    assert_eq!(importable(&screen, true).await, found);
    screen.done(Ask::SawImport).await;
    assert_eq!(importable(&screen, true).await, nothing);
  });
  home.near(async |near| {
    let screen = Screen::following(near).await;
    assert_eq!(importable(&screen, true).await, nothing);
    assert_eq!(importable(&screen, false).await.servers.len(), 1);
  });
}

#[test]
fn files_that_cannot_be_read_are_told_and_hide_no_others() {
  let home = Home::new();
  home.write(".claude.json", format!("{{\"mcpServers\": {{\"a\": \"{KEY}"));
  home.write(".codex/config.toml", vec![b'#'; 5 * 1024 * 1024]);
  home.write(".dsh/profiles/a/cordis.yml", "a: [1");
  home.write(".dsh/profiles/b/cordis.yml", b"\xff\xfe".as_slice());
  let long = format!(
    "a: &a {}\nb: [{}]\n",
    "x".repeat(1024 * 1024),
    vec!["*a"; 200].join(", ")
  );
  home.write(".dsh/profiles/d/cordis.patch.yml", long);
  home.write(
    ".dsh/profiles/c/cordis.yml",
    "- name: '@deepseek-ai/dsh-mcp-client'\n  config: {serverName: Good, transport: stdio, command: good}\n",
  );
  home.near(async |near| {
    let screen = Screen::following(near).await;
    let Importable { servers, unread } = importable(&screen, false).await;
    assert_eq!(servers.len(), 1);
    let sentences: Vec<_> = unread.iter().map(|told| &*told.sentence).collect();
    let expected = [
      (".claude.json", "Claude Code"),
      ("config.toml", "Codex"),
      ("cordis.yml", "dsh"),
      ("cordis.patch.yml", "dsh"),
    ];
    let expected =
      expected.map(|(file, program)| format!("`{file}` of {program} cannot be read, so its servers are missing here."));
    assert_eq!(sentences, expected);
  });
}

#[test]
fn server_that_has_changed_meanwhile_is_not_imported() {
  let home = Home::new();
  home.claude(&json!({"a": {"command": "a"}, "b": {"command": "b"}}));
  home.near(async |near| {
    let mut screen = Screen::following(near).await;
    let found = found(&screen).await;
    home.claude(&json!({"a": {"command": "a", "args": ["other"]}, "b": {"command": "b"}}));
    let told = import(&screen, &[&found[0], &found[1]]).await;
    assert_eq!(told.len(), 1);
    assert_eq!(told[0].key, "import.changed");
    assert_eq!(servers(&mut screen, 1).await[0].name, "b");
  });
}

#[test]
fn files_of_the_others_stay_as_they_are() {
  let home = Home::new();
  home.claude(&json!({"a": {"command": "a", "env": {"KEY": KEY}}}));
  let file = home.others().join(".claude.json");
  let state = |file: &Path| (fs::read(file).unwrap(), fs::metadata(file).unwrap().modified().unwrap());
  let before = state(&file);
  home.near(async |near| {
    let screen = Screen::following(near).await;
    let found = found(&screen).await;
    assert_eq!(import(&screen, &[&found[0]]).await, []);
  });
  assert_eq!(state(&file), before);
  assert_eq!(fs::read_dir(home.others()).unwrap().count(), 1);
}
