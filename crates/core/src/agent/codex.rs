//! Codex, run as `codex exec`. Checked against Codex 0.164.0.
//!
//! It has tools of its own that write, and no single switch turns them off. Three things see to it that only ours do:
//! the model is offered nothing else ([`catalogue`] and [`OFF`]), or the turn does not begin; the read-only sandbox
//! refuses what a later version might still offer; and an event of such a tool ends the turn.

use std::collections::HashSet;
use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::time::Duration;

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::Value;
use tokio::time::timeout;

use super::{Agent, AgentError, Endpoint, Steps, ToolAccess, Turn};
use crate::event::{Step, Usage};
use crate::process::{self, Exit, Launch};
use crate::tools::{ToolAnswer, ToolCall};
use catalogue::Catalogue;

mod catalogue;

/// The first version whose tools were looked at.
const OLDEST: (u32, u32, u32) = (0, 164, 0);

/// Codex refuses to start if it does not know one of these, so a switch that goes away does not go unnoticed.
/// `code_mode_host` stays on: without it a model that writes scripts cannot work at all.
const OFF: [&str; 21] = [
  "shell_tool",
  "unified_exec",
  "view_image",
  "multi_agent",
  "goals",
  "apps",
  "plugins",
  "remote_plugin",
  "browser_use",
  "browser_use_external",
  "computer_use",
  "image_generation",
  "in_app_browser",
  "hooks",
  "tool_suggest",
  "skill_search",
  "skill_mcp_dependency_install",
  "sleep_tool",
  "workspace_dependencies",
  "memories",
  "shell_snapshot",
];

/// Codex's own, for what an MCP server has beside tools. Ours has nothing there, and none of them writes.
const RESOURCES: [&str; 3] = ["list_mcp_resources", "list_mcp_resource_templates", "read_mcp_resource"];

/// The variables that hold the token of our server and the key of another model's address.
const TOKEN: &str = "HARNESS_TOKEN";
const KEY: &str = "HARNESS_MODEL_KEY";

/// A tool of ours may wait for a person. Codex cannot be told to wait forever, so it waits for a day.
const TOOL_TIMEOUT: u32 = 24 * 60 * 60;

/// How much of an answer of ours reaches the model, at 4 bytes a token: all that `read_file` gives. Without it Codex
/// cuts at 12,000 and names a wrong number of tokens left out. What a script returns is cut at 10,000 all the same,
/// unless the model asks for more; it is told so.
const LONGEST_ANSWER: u32 = 100_000;

/// For the short questions before the turn. The list of models may come over the network.
const PATIENCE: Duration = Duration::from_secs(30);

pub struct Codex {
  tools: ToolAccess,
  codex_home: Option<PathBuf>,
  endpoint: Option<Endpoint>,
  path: Option<OsString>,
}

impl Codex {
  /// `codex_home` is the folder of an account, Codex's own if there is none.
  pub fn new(tools: ToolAccess, codex_home: Option<PathBuf>) -> Self {
    Self {
      tools,
      codex_home,
      endpoint: None,
      path: None,
    }
  }

  pub fn with_endpoint(mut self, endpoint: Endpoint) -> Self {
    self.endpoint = Some(endpoint);
    self
  }

  /// Looks for the program in these folders, written like a PATH, instead of in the PATH.
  pub fn with_path(mut self, path: impl Into<OsString>) -> Self {
    self.path = Some(path.into());
    self
  }

  async fn work(&self, turn: Turn, steps: Steps) -> Result<(), AgentError> {
    let program = match &self.path {
      Some(path) => process::find_in("codex", path)?,
      None => process::find("codex")?,
    };
    let catalogue = self.prepare(&program).await?;
    if let Some(model) = turn.model.as_ref().filter(|model| !catalogue.has(model)) {
      return Err(AgentError::Failed(format!(
        "Codex has no model `{model}`. `codex debug models` lists those it has."
      )));
    }

    let mut running = self.exec(&program, &catalogue, turn).start()?;
    let mut reader = Reader::default();
    while reader.end.is_none() {
      let Some(line) = running.next_line().await? else { break };
      for step in reader.read(&line)? {
        steps.send(step).await;
      }
    }
    // It closes its connection to our server and ends by itself soon after the last event.
    let exit = running.finish().await;
    match reader.end {
      Some(Ok(())) => Ok(()),
      Some(Err(message)) => Err(self.failure(&message)),
      None => Err(broken_off(&exit, reader.trouble.as_deref())),
    }
  }

  /// Everything that has to be right before Codex may begin.
  async fn prepare(&self, program: &Path) -> Result<Catalogue, AgentError> {
    let mut models = vec!["debug".to_owned(), "models".into()];
    models.extend(settings(self.provider()));
    let (version, login, models) = tokio::join!(
      self.ask(program, ["--version"]),
      self.ask(program, ["login", "status"]),
      self.ask(program, models),
    );

    let (version, exit) = version?;
    let Some(version) = number(&version) else {
      return Err(AgentError::Failed(format!(
        "Codex did not say its version{}",
        because(&exit, None)
      )));
    };
    if version < OLDEST {
      let written = |(major, minor, patch)| format!("{major}.{minor}.{patch}");
      return Err(AgentError::Failed(format!(
        "Codex {} is too old: simpleharness needs {} or newer. Update it with `codex update`.",
        written(version),
        written(OLDEST)
      )));
    }
    // Without an account Codex would try for 15 seconds before it gives up. Another address needs none.
    let (_, login) = login?;
    if self.endpoint.is_none() && login.errors.contains("Not logged in") {
      return Err(SIGNED_OUT);
    }
    let (models, exit) = models?;
    if exit.code != Some(0) {
      return Err(AgentError::Failed(format!(
        "Codex did not give its list of models{}",
        because(&exit, None)
      )));
    }
    tokio::task::spawn_blocking(move || Catalogue::write(&models))
      .await
      .expect("writing the list neither panics nor is cancelled")
  }

  /// Runs Codex for one short answer.
  async fn ask(
    &self,
    program: &Path,
    arguments: impl IntoIterator<Item = impl Into<OsString>>,
  ) -> Result<(String, Exit), AgentError> {
    // Not in the project: here Codex reads the person's settings, and those may tell it to read the project's as well.
    let launch = self.launch(program, &std::env::temp_dir()).args(arguments);
    let answer = async {
      let mut running = launch.start()?;
      let mut said = String::new();
      while let Some(line) = running.next_line().await? {
        said += &line;
        said.push('\n');
      }
      Ok((said, running.finish().await))
    };
    timeout(PATIENCE, answer)
      .await
      .unwrap_or_else(|_| Err(AgentError::Failed("Codex did not answer. Try again.".into())))
  }

  fn exec(&self, program: &Path, catalogue: &Catalogue, turn: Turn) -> Launch {
    // Without `required` it would begin with no tools at all when it cannot reach our server.
    let server = format!(
      "mcp_servers.{}={{url={},bearer_token_env_var='{TOKEN}',required=true,default_tools_approval_mode='approve',\
       tool_timeout_sec={TOOL_TIMEOUT}}}",
      ToolAccess::SERVER,
      quoted(&self.tools.url),
    );
    let list = format!("model_catalog_json={}", quoted(&catalogue.path().to_string_lossy()));
    // Codex runs `git` in the project and sends the address of its remote along. No setting turns that off, but `git`
    // finds nothing when it is told to look here.
    let no_repository = catalogue.path().with_file_name("no-repository");
    let fixed = [
      "web_search='disabled'".to_owned(),
      // The person's own choice does not count here, because their settings stay out.
      "analytics.enabled=false".into(),
      // Codex reads nothing of the project by itself, but for a skill that the prompt names with a `$`. No setting
      // keeps out the `AGENTS.md` in `CODEX_HOME`, which is the person's own.
      "project_doc_max_bytes=0".into(),
      "skills.include_instructions=false".into(),
      format!("tool_output_token_limit={LONGEST_ANSWER}"),
      list,
      server,
    ];
    self
      .launch(program, &turn.workspace)
      .args(["exec", "--json", "--ephemeral", "--skip-git-repo-check"])
      // Without these the person's own MCP servers, plugins and notifications come along. The account stays. The
      // project's settings stay out too: only the person's could say that Codex trusts them.
      .args(["--ignore-user-config", "--ignore-rules"])
      .args(["-s", "read-only", "-C"])
      .arg(&turn.workspace)
      .args(OFF.iter().flat_map(|feature| ["--disable", feature]))
      .args(settings(fixed.into_iter().chain(self.provider())))
      .args(turn.model.iter().flat_map(|model| ["-m", model]))
      .arg("-")
      .env(TOKEN, self.tools.token.reveal())
      .env("GIT_DIR", no_repository)
      .reach_us_directly()
      .input(turn.prompt)
  }

  /// What every start of Codex has in common.
  fn launch(&self, program: &Path, folder: &Path) -> Launch {
    // `CODEX_API_KEY` would take the place of the account, and others change where and how Codex works.
    let mut launch = Launch::new(program.into(), folder).hide_env("CODEX_");
    for kept in ["CODEX_HOME", "CODEX_CA_CERTIFICATE"] {
      if let Some(value) = std::env::var_os(kept) {
        launch = launch.env(kept, value);
      }
    }
    if let Some(home) = &self.codex_home {
      launch = launch.env("CODEX_HOME", home);
    }
    match &self.endpoint {
      Some(endpoint) => launch.env(KEY, endpoint.key.reveal()),
      None => launch,
    }
  }

  /// The settings that send Codex to another address for its model.
  fn provider(&self) -> Vec<String> {
    let Some(endpoint) = &self.endpoint else {
      return Vec::new();
    };
    let address = quoted(&format!("{}/v1", endpoint.url));
    vec![
      "model_provider='endpoint'".into(),
      format!(
        "model_providers.endpoint={{name='endpoint',base_url={address},env_key='{KEY}',wire_api='responses',\
         request_max_retries=0,stream_max_retries=0}}"
      ),
    ]
  }

  /// What `turn.failed` means for the person.
  fn failure(&self, message: &str) -> AgentError {
    // An account that is no longer good ends with "Please log out and sign in again."
    let signed_out = message.contains("401 Unauthorized") || message.contains("sign in again");
    if signed_out && self.endpoint.is_none() {
      return SIGNED_OUT;
    }
    // An answer of the model's server comes as it is, sometimes as JSON.
    let inner = serde_json::from_str::<Value>(message).ok();
    let inner = inner.as_ref().and_then(|value| {
      let text = value.pointer("/error/message").or_else(|| value.get("detail"));
      text?.as_str()
    });
    AgentError::Failed(format!("Codex did not finish: {}", shortened(inner.unwrap_or(message))))
  }
}

impl Agent for Codex {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(self.work(turn, steps))
  }
}

const SIGNED_OUT: AgentError = AgentError::SignedOut {
  agent: "Codex",
  command: "codex login",
};

/// Codex ended without saying how the turn went.
fn broken_off(exit: &Exit, trouble: Option<&str>) -> AgentError {
  if exit.errors.contains("required MCP servers failed to initialize") {
    return AgentError::Failed("Codex could not connect to simpleharness's tools, so the turn did not begin.".into());
  }
  AgentError::Failed(format!(
    "Codex ended in the middle of the turn{}",
    because(exit, trouble)
  ))
}

/// Goes behind a sentence about a Codex that gave up: why it did, then its last trouble, or else its exit code.
fn because(exit: &Exit, trouble: Option<&str>) -> String {
  // The lines before are warnings, which come with every start.
  let said = exit.errors.rsplit_once("\nError").map(|(_, said)| said);
  let said = said.or_else(|| exit.errors.strip_prefix("Error"));
  match (
    said.map(|said| said.trim_start_matches([':', ' '])).or(trouble),
    exit.code,
  ) {
    (Some(why), _) => format!(": {}", shortened(why)),
    (None, Some(code)) => format!(" (exit code {code})."),
    (None, None) => ".".into(),
  }
}

fn shortened(text: &str) -> String {
  const MOST: usize = 500;
  let text = text.trim();
  match text.char_indices().nth(MOST) {
    Some((end, _)) => format!("{}...", &text[..end]),
    None => text.into(),
  }
}

fn settings(of: impl IntoIterator<Item = String>) -> impl Iterator<Item = String> {
  of.into_iter().flat_map(|setting| ["-c".to_owned(), setting])
}

/// As a string in TOML, which `-c` wants. One of JSON is that too.
fn quoted(text: &str) -> String {
  Value::from(text).to_string()
}

/// `codex-cli 0.164.0`, also with something like `-alpha.1` behind it.
fn number(said: &str) -> Option<(u32, u32, u32)> {
  let version = said.split_whitespace().last()?.split('-').next()?;
  let mut parts = version.split('.').map(str::parse);
  let mut part = || parts.next()?.ok();
  Some((part()?, part()?, part()?))
}

/// One line of `codex exec --json`, as far as it matters here.
#[derive(Deserialize)]
#[serde(tag = "type")]
enum Line {
  #[serde(rename = "item.started")]
  Started { item: Item },
  #[serde(rename = "item.completed")]
  Completed { item: Item },
  #[serde(rename = "turn.completed")]
  Done {
    #[serde(default)]
    usage: Option<Tokens>,
  },
  #[serde(rename = "turn.failed")]
  Failed { error: Message },
  /// Something went wrong and Codex may still go on, as with "Reconnecting... 1/5".
  #[serde(rename = "error")]
  Trouble { message: String },
  #[serde(other)]
  Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Item {
  AgentMessage {
    text: String,
  },
  McpToolCall(Call),
  CommandExecution,
  FileChange,
  /// A sub-agent, which has tools of its own.
  CollabToolCall,
  #[serde(other)]
  Other,
}

#[derive(Deserialize)]
struct Call {
  id: String,
  server: String,
  tool: String,
  #[serde(default)]
  arguments: Value,
  /// `failed` also when our tool refused.
  status: String,
  #[serde(default)]
  result: Option<Output>,
  /// Codex itself could not make the call.
  #[serde(default)]
  error: Option<Message>,
}

impl Call {
  /// A look at the resources of the servers. Codex shows it like a call, under "codex" or the name of the server.
  fn is_look(&self) -> bool {
    RESOURCES.contains(&self.tool.as_str())
  }
}

#[derive(Deserialize)]
struct Output {
  content: Vec<Value>,
}

#[derive(Deserialize)]
struct Message {
  message: String,
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Tokens {
  input_tokens: u64,
  cached_input_tokens: u64,
  output_tokens: u64,
}

/// Makes steps of the lines of one turn.
#[derive(Default)]
struct Reader {
  /// The last step was text.
  in_text: bool,
  /// The calls that were sent and have no answer yet.
  open: HashSet<String>,
  trouble: Option<String>,
  /// How the turn went, once Codex has said it.
  end: Option<Result<(), String>>,
}

impl Reader {
  /// An error is something the turn must not go on after.
  fn read(&mut self, line: &str) -> Result<Vec<Step>, AgentError> {
    let value = serde_json::from_str::<Value>(line).unwrap_or_default();
    if !value["type"].is_string() {
      tracing::debug!(length = line.len(), "skipped a line of Codex that is not an event");
      return Ok(Vec::new());
    }
    let kind = [&value["type"], &value["item"]["type"]].map(|kind| kind.as_str().unwrap_or_default().to_owned());
    let line = serde_json::from_value(value).map_err(|error| {
      AgentError::Failed(format!(
        "Codex reports `{}` in a way simpleharness does not know: {}.",
        kind.join(" "),
        shortened(&error.to_string())
      ))
    })?;
    let mut steps = Vec::new();
    match line {
      Line::Started { item } | Line::Completed { item } if is_own(&item) => {
        return Err(AgentError::Failed(format!(
          "Codex used a tool that is not simpleharness's (`{}`), so the turn was stopped.",
          name(&item).unwrap_or(&kind[1])
        )));
      }
      Line::Started {
        item: Item::McpToolCall(call),
      } if is_ours(&call) => {
        self.open.insert(call.id.clone());
        steps.push(self.call(&call));
      }
      Line::Completed {
        item: Item::McpToolCall(call),
      } if is_ours(&call) => {
        if !self.open.remove(&call.id) {
          steps.push(self.call(&call));
        }
        steps.push(answer(call));
      }
      Line::Completed {
        item: Item::AgentMessage { text },
      } => {
        steps.push(Step::Text(if self.in_text { format!("\n\n{text}") } else { text }));
        self.in_text = true;
      }
      Line::Done { usage } => {
        steps.extend(usage.map(|tokens| {
          Step::Usage(Usage {
            input: tokens.input_tokens,
            cached_input: tokens.cached_input_tokens,
            output: tokens.output_tokens,
            context_window: None,
          })
        }));
        self.end = Some(Ok(()));
      }
      Line::Failed { error } => self.end = Some(Err(error.message)),
      Line::Trouble { message } => {
        tracing::info!(message, "Codex has trouble");
        self.trouble = Some(message);
      }
      Line::Started { .. } | Line::Completed { .. } | Line::Other => {
        tracing::debug!(kind = kind.join(" "), "skipped an event of Codex");
      }
    }
    Ok(steps)
  }

  fn call(&mut self, call: &Call) -> Step {
    self.in_text = false;
    Step::ToolCall(ToolCall {
      id: call.id.clone(),
      tool: call.tool.clone(),
      arguments: call.arguments.clone(),
    })
  }
}

/// A tool that Codex brought and that could write, or one of a server that is not ours.
fn is_own(item: &Item) -> bool {
  match item {
    Item::CommandExecution | Item::FileChange | Item::CollabToolCall => true,
    Item::McpToolCall(call) => call.server != ToolAccess::SERVER && !(call.server == "codex" && call.is_look()),
    Item::AgentMessage { .. } | Item::Other => false,
  }
}

/// A call that goes through our door.
fn is_ours(call: &Call) -> bool {
  call.server == ToolAccess::SERVER && !call.is_look()
}

fn name(item: &Item) -> Option<&str> {
  match item {
    Item::McpToolCall(call) => Some(&call.tool),
    _ => None,
  }
}

fn answer(call: Call) -> Step {
  let answer = match (call.error, call.result) {
    (Some(error), _) => ToolAnswer::failed(error.message),
    (None, result) => ToolAnswer {
      text: result
        .iter()
        .flat_map(|output| &output.content)
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n"),
      failed: call.status != "completed",
    },
  };
  Step::ToolResult { id: call.id, answer }
}
