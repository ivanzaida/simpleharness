use std::collections::{HashMap, HashSet};
use std::env;
use std::ffi::OsString;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use simpleharness_link::agent::{LoginMethod, Quota, UsedLimit};
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tempfile::TempDir;
use tokio::time::{Instant, sleep_until};

use super::search::{Found, Query, SearchError};
use super::{
  Agent, AgentError, Browser, Endpoint, Fullness, LastLook, Look, Meanwhile, Model, Part, Ran, SIGHT_OF_CLAUDE, Source,
  Standing, Steps, ToolAccess, Turn, Turns, Unsettled, UsedUpModel, picture, served,
};
use crate::event::{Step, SumsUp, Usage, since_1970};
use crate::halves;
use crate::hands::Largest;
use crate::process::{Launch, ProcessError, Running, find_in};
use crate::tools::path::plain;
use crate::tools::{Image, ToolAnswer, ToolCall};
use coming::{Coming, Streamed};
use handing::{EndedStep, Posted};
use unmarked::{Unmarked, WithPictures};

mod coming;
mod found;
mod handing;
mod models;
mod names;
mod search;
mod sign_in;
mod unmarked;
mod usage;

const TOKEN: &str = "HARNESS_TOKEN";
const FOLDER: &str = "CLAUDE_CONFIG_DIR";
/// Not the project's folder: Claude Code runs `git` where it works, and what a project has in its `.git` can lead that
/// to any computer, where Windows then signs in as the person. The model is told this name, and when it changes.
const EMPTY: &str = "not-the-project";
/// Without a time of its own Claude Code gives a tool call up after 60 seconds, and an approval takes longer.
const TOOL_TIMEOUT_MS: u64 = 24 * 60 * 60 * 1000;
const PATIENCE: Duration = Duration::from_secs(30);
/// It takes some 15 seconds.
const USAGE_WAIT: Duration = Duration::from_secs(60);

pub struct ClaudeCode {
  config_dir: Option<PathBuf>,
  empty: PathBuf,
  turns: Turns,
  access: Option<ToolAccess>,
  endpoint: Option<Endpoint>,
  path: Option<OsString>,
  browser: Browser,
  version_wait: Duration,
  usage_wait: Duration,
}

impl ClaudeCode {
  pub fn new(config_dir: Option<PathBuf>, data: &Path) -> Self {
    Self {
      config_dir,
      empty: data.join(EMPTY),
      turns: Turns::of(data),
      access: None,
      endpoint: None,
      path: None,
      browser: Browser::nowhere(),
      version_wait: sign_in::VERSION_WAIT,
      usage_wait: USAGE_WAIT,
    }
  }

  pub fn with_access(mut self, access: ToolAccess) -> Self {
    self.access = Some(access);
    self
  }

  pub fn with_endpoint(mut self, endpoint: Endpoint) -> Self {
    self.endpoint = Some(endpoint);
    self
  }

  pub fn with_path(mut self, path: impl Into<OsString>) -> Self {
    self.path = Some(path.into());
    self
  }

  pub fn with_browser(mut self, browser: Browser) -> Self {
    self.browser = browser;
    self
  }

  pub fn with_version_wait(mut self, wait: Duration) -> Self {
    self.version_wait = wait;
    self
  }

  pub fn with_usage_wait(mut self, wait: Duration) -> Self {
    self.usage_wait = wait;
    self
  }

  async fn work(&self, mut turn: Turn, steps: Steps) -> Result<Ran, AgentError> {
    let unmarked = Unmarked::default();
    let tools = Arc::new(WithPictures {
      tools: turn.tools,
      unmarked: unmarked.clone(),
    });
    let (tools, mut post) = handing::before(Arc::new(names::Described(tools)), steps.mail().clone());
    turn.tools = Arc::new(tools);
    // Both are declared before the program, so that they go after the program has ended.
    let (access, _server) = served(&self.access, &turn, "Claude Code").await?;
    let folder = self.turns.begin().map_err(unwritten)?;

    let is_going_on = turn.session.is_some();
    let asked = turn.model.clone().unwrap_or_else(|| models::DEFAULT.into());
    let mut work = steps.guard(Work {
      running: self.launch(turn, &access, &folder).await?.start()?,
      transcript: Transcript {
        is_going_on,
        unmarked,
        ..Transcript::default()
      },
    });
    let Work { running, transcript } = work.get();
    let mut ended: Option<EndedStep> = None;
    loop {
      if let Some(step) = ended.take_if(|step| post.has_told_of(&step.id)) {
        if steps.mail().wants_room(Fullness::default()).await {
          // Claude Code hears of the answer only after this, and tells of it only then.
          transcript.told_answers.insert(step.id.clone());
          let (id, answer) = (step.id, step.answer);
          steps.send(Step::ToolResult { id, answer }).await;
          steps.mail().make_room().await;
        }
        let _ = step.goes_on.send(());
      }
      let too_long = ended.as_ref().map(|step| step.until);
      let line = tokio::select! {
        biased;
        () = sleep_until(too_long.unwrap_or_else(Instant::now)), if too_long.is_some() => {
          ended = None;
          continue;
        }
        Some(posted) = post.next() => {
          let handed = match posted {
            Posted::Handed(handed) => handed,
            Posted::Ended(step) => {
              ended = Some(step);
              continue;
            }
          };
          let messages = handed.messages.iter();
          let lines = messages.map(|message| Ok(format!("{}\n", transcript.hands_over(message)?)));
          let lines = lines.collect::<Result<String, AgentError>>()?;
          running.write(lines, handed.written);
          continue;
        }
        line = running.next_line() => line?,
      };
      let Some(line) = line else { break };
      match transcript.read(&line)? {
        Said::Steps(said) => {
          for step in said {
            post.sees(&step);
            steps.send(step).await;
          }
          steps.took_all(&mut transcript.taken).await;
        }
        Said::Limit(limit) => steps.renew(limit),
        Said::End { steps: said, failure } => {
          for step in said {
            steps.send(step).await;
          }
          match transcript.handed.is_empty() {
            true => {
              running.close_input();
              // It still saves its conversation and takes leave of our server.
              running.finish().await;
            }
            // With what it has not taken it would now begin another turn.
            false => _ = running.cut_off().await,
          }
          return match failure {
            None => Ok(Ran {
              model: transcript.wrote.as_deref().and_then(limited).map(Into::into),
            }),
            Some(failure) => {
              let began_with = transcript.model.as_deref().and_then(limited);
              Err(self.explain(failure, began_with, asked))
            }
          };
        }
      }
    }
    let exit = running.finish().await;
    if is_going_on && exit.errors.contains(OF_ANOTHER) {
      return Err(self.explain(Failure::SessionLost, None, asked));
    }
    let words = last_words(&exit.errors);
    Err(AgentError::Failed(match exit.code {
      Some(code) => told!("claude_code.ended_with", code = code.to_string(), words),
      None => told!("claude_code.ended", words),
    }))
  }

  async fn launch(&self, turn: Turn, access: &ToolAccess, folder: &TempDir) -> Result<Launch, AgentError> {
    let folder = folder.path();
    let message = message_of(&turn);
    let servers = folder.join("mcp.json");
    write(&servers, &servers_file(access).to_string()).await?;
    let instructions = folder.join("instructions.md");
    let names = names::told(&*turn.tools);
    let told = [names, self.folders(&turn.workspace), turn.instructions];
    write(&instructions, &told.join("\n\n")).await?;
    tokio::fs::create_dir_all(&self.empty).await.map_err(unwritten)?;
    let launch = self
      .printing(Some(&self.empty)).await?
      .args(["-p", "--output-format", "stream-json", "--verbose"])
      .args(["--tools", "", "--strict-mcp-config", "--mcp-config"])
      .arg(servers)
      .args(["--setting-sources", "", "--allowedTools"])
      // The name of the server alone allows all of its tools.
      .arg(ToolAccess::IN_FRONT.trim_end_matches("__"));
    let mut launch = with_nothing_of_its_own(launch, folder)
      // As plain text it could have no pictures and would end at 10 MB.
      .args(["--input-format", "stream-json"])
      // Then it says when it takes one that comes while it works.
      .arg("--replay-user-messages")
      .keep_input_open()
      .input(format!("{}\n", message))
      .arg("--include-partial-messages")
      // Without this a conversation keeps the instructions of its first turn, whatever a later one brings.
      .args(["--system-prompt-snapshot", "off"])
      // Without this its first line comes before the conversation is on disk, and a turn that is stopped then is lost.
      // It is in no documentation: `live_claude_code_goes_on_after_a_stop` shows whether it still works.
      .env("CLAUDE_CODE_EAGER_FLUSH", "1")
      // Of a model that holds a million it would otherwise sum up at 400,000 by itself, long before the app does. A smaller
      // one keeps its own limit.
      .env("CLAUDE_CODE_AUTO_COMPACT_WINDOW", "1000000")
      // Without a name it would go on with the model of the turn before.
      .arg("--model")
      .arg(turn.model.unwrap_or_else(|| models::DEFAULT.into()))
      .env(TOKEN, access.token.reveal())
      .reach_us_directly();
    if let Some(effort) = turn.effort {
      launch = launch.arg("--effort").arg(effort);
    }
    launch = launch.arg("--append-system-prompt-file").arg(instructions);
    if let Some(session) = turn.session {
      launch = launch.arg("--resume").arg(session);
    }
    if turn.leaves_no_trace {
      launch = launch.arg("--no-session-persistence");
    }
    Ok(launch)
  }

  /// Claude Code tells its model where it works, further down than our instructions, and no setting keeps it from that.
  fn folders(&self, workspace: &Path) -> String {
    format!(
      "The project that you work on is in `{}`, and a relative path begins there. What you are told elsewhere about your \
       environment names another folder as your primary working directory, `{}`, and says whether that one is a git \
       repository. It is an empty folder that has nothing to do with the project. Look for nothing there, and put \
       nothing into it. The user knows nothing of that folder, so do not mention it: not where you worked, and not where \
       you did not.",
      plain(workspace),
      plain(&self.empty)
    )
  }

  fn program(&self, folder: Option<&Path>) -> Result<Launch, ProcessError> {
    let program = match &self.path {
      Some(path) => find_in("claude", path),
      None => crate::agent::installed("claude", ("USERPROFILE", r".local\bin")),
    }?;
    let own = program.parent().expect("it was found in a folder").to_owned();
    let mut launch = Launch::new(program, folder.unwrap_or(&own))
      // When we were started by Claude Code ourselves, there are dozens of these, and they change how it runs.
      .hide_env("CLAUDE")
      .hide_env("ANTHROPIC");
    // Hidden above as well, but the person may have moved the folder for all that they start.
    let set = || env::var_os(FOLDER).filter(|set| !set.is_empty());
    if let Some(folder) = self.config_dir.clone().map(OsString::from).or_else(set) {
      launch = launch.env(FOLDER, folder);
    }
    if let Some(endpoint) = &self.endpoint {
      launch = launch
        .env("ANTHROPIC_BASE_URL", &endpoint.url)
        .env("ANTHROPIC_API_KEY", endpoint.key.reveal())
        .env("CLAUDE_CODE_DISABLE_NONESSENTIAL_TRAFFIC", "1");
    }
    Ok(launch)
  }

  fn explain(&self, failure: Failure, began_with: Option<&str>, asked: String) -> AgentError {
    match (failure, &self.endpoint) {
      (Failure::NotLetIn, Some(endpoint)) => AgentError::KeyRefused {
        provider: endpoint.url.clone(),
      },
      (Failure::NotLetIn, None) => sign_in::signed_out(),
      (Failure::UsedUp { model, until }, _) => AgentError::AtLimit {
        agent: "Claude Code".into(),
        model: model.map(|name| UsedUpModel {
          name: name.into(),
          // It can have gone on with another one than it was asked for.
          ran_as: (began_with == Some(name)).then_some(asked),
        }),
        until,
      },
      (Failure::SessionLost, _) => AgentError::SessionLost {
        agent: "Claude Code".into(),
      },
      (Failure::Other(text), _) => AgentError::Failed(told!("claude_code.gave_up", why = text)),
    }
  }
}

struct Work {
  running: Running,
  transcript: Transcript,
}

impl Unsettled for Work {
  fn settle(mut self) -> Option<LastLook> {
    if self.transcript.handed.is_empty() && self.transcript.taken.is_empty() {
      return None;
    }
    self.running.end();
    Some(Box::pin(async move {
      for line in self.running.cut_off().await {
        // Whatever else is wrong with it, the turn is over.
        let _ = self.transcript.read(&line);
      }
      self.transcript.taken
    }))
  }
}

impl Agent for ClaudeCode {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    Box::pin(self.work(turn, steps))
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(self.account())
  }

  fn look(&self) -> BoxFuture<'_, Look> {
    Box::pin(self.look_at_account())
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(self.listed_models())
  }

  fn source_of_usage(&self) -> Source {
    match self.endpoint {
      Some(_) => Source::Nobody,
      None => Source::Program,
    }
  }

  fn usage(&self) -> BoxFuture<'_, Result<Option<Quota>, AgentError>> {
    Box::pin(self.asked_for_usage())
  }

  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    self.sign_in_with(None)
  }

  fn sign_in_with(&self, method: Option<LoginMethod>) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(self.login(method))
  }

  fn search<'a>(&'a self, query: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    Box::pin(self.search_the_web(query))
  }

  fn tool_name(&self, tool: &str) -> String {
    names::whole(tool)
  }

  fn sight(&self, _model: Option<&str>) -> Option<Largest> {
    Some(SIGHT_OF_CLAUDE)
  }

  fn takes_messages(&self) -> bool {
    true
  }

  /// It saves a message when that is over, and one that was cut off never: neither its words nor its calls.
  fn keeps_what_was_cut_off(&self) -> bool {
    false
  }
}

/// By itself it would run a prompt that begins with `/`, read a file that the prompt names as `@file`, and tell the model its
/// memory of the project and what `git status` says.
fn with_nothing_of_its_own(launch: Launch, folder: &Path) -> Launch {
  launch
    .arg("--disable-slash-commands")
    .env("CLAUDE_CODE_DISABLE_ATTACHMENTS", "1")
    .env("CLAUDE_CODE_DISABLE_AUTO_MEMORY", "1")
    .env("CLAUDE_CODE_DISABLE_GIT_INSTRUCTIONS", "1")
    // A folder above ours can belong to a repository. Here is nothing, so `git` does not find that one.
    .env("GIT_DIR", folder.join("no-repository"))
    // It leaves a copy of each picture there.
    .env("CLAUDE_CODE_TMPDIR", folder)
}

fn unwritten(error: io::Error) -> AgentError {
  AgentError::Failed(told!("claude_code.not_written", why = &error))
}

async fn write(file: &Path, text: &str) -> Result<(), AgentError> {
  tokio::fs::write(file, text).await.map_err(unwritten)
}

/// Each message of the person is a block of its own if there are several.
fn message_of(turn: &Turn) -> Value {
  let is_of_person = |part: &Part| !part.is_earlier && !part.is_from_app;
  if turn.parts.iter().filter(|part| is_of_person(part)).count() < 2 {
    return message(&turn.prompt, &turn.images);
  }
  let blocks = turn
    .parts
    .chunk_by(|one, next| !is_of_person(one) && !is_of_person(next));
  let content = blocks.flat_map(|parts| {
    let texts: Vec<_> = parts.iter().map(|part| &*part.text).collect();
    let images = parts.iter().flat_map(|part| &part.images);
    blocks_of(&texts.join("\n\n"), images)
  });
  of_user(content.collect())
}

fn message(prompt: &str, images: &[Image]) -> Value {
  of_user(blocks_of(prompt, images.iter()))
}

fn of_user(content: Vec<Value>) -> Value {
  json!({"type": "user", "message": {"role": "user", "content": content}})
}

fn blocks_of<'a>(prompt: &str, images: impl Iterator<Item = &'a Image>) -> Vec<Value> {
  let mut content = Vec::new();
  // The API refuses a text of nothing but white space.
  let mut images = images.peekable();
  if images.peek().is_none() || !prompt.trim().is_empty() {
    // With its commands disabled it still answers `/usage` without the model, unless something comes before it.
    content.push(json!({"type": "text", "text": format!("\n{prompt}")}));
  }
  content.extend(images.map(|image| {
    let data = BASE64_STANDARD.encode(&image.bytes);
    json!({"type": "image", "source": {"type": "base64", "media_type": image.media_type, "data": data}})
  }));
  content
}

/// Claude Code leaves a message out if one with the same number is in the conversation already.
fn number() -> Result<String, AgentError> {
  let mut bytes = [0; 16];
  getrandom::fill(&mut bytes).map_err(|error| unwritten(io::Error::other(error)))?;
  // Those two say that it is made of chance.
  bytes[6] = bytes[6] & 0x0f | 0x40;
  bytes[8] = bytes[8] & 0x3f | 0x80;
  let digits: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
  let parts = [
    &digits[..8],
    &digits[8..12],
    &digits[12..16],
    &digits[16..20],
    &digits[20..],
  ];
  Ok(parts.join("-"))
}

fn servers_file(access: &ToolAccess) -> Value {
  json!({"mcpServers": {ToolAccess::SERVER: {
    "type": "http",
    "url": access.url,
    "headers": {"Authorization": format!("Bearer ${{{TOKEN}}}")},
    "timeout": TOOL_TIMEOUT_MS,
  }}})
}

fn last_words(errors: &str) -> Told {
  let mut words: Vec<_> = errors
    .lines()
    .rev()
    .map(str::trim)
    .filter(|line| !line.is_empty())
    .take(3)
    .collect();
  words.reverse();
  if words.is_empty() {
    told!("claude_code.nothing")
  } else {
    Told::said(words.join(" "))
  }
}

/// Only these can be used up while the others still work. Each is a whole family with one limit together.
const LIMITED: [&str; 3] = ["Opus", "Sonnet", "Fable"];

fn limited(id: &str) -> Option<&'static str> {
  LIMITED.into_iter().find(|name| id.contains(&name.to_ascii_lowercase()))
}

const OF_FABLE: &str = "seven_day_overage_included";

/// What Claude Code names as the model of a message that it wrote itself.
const NO_MODEL: &str = "<synthetic>";

const LOST: [&str; 2] = ["No conversation found with session ID", "Failed to resume session"];

/// Newer versions can refuse what another account has begun, and name this switch with the reason.
const OF_ANOTHER: &str = "--allow-account-switch";

/// With this display the reasoning comes empty, and a thinking block with words is a note to the person between two steps.
const NOTES: &str = "updates";

#[derive(Default)]
struct Transcript {
  /// Set once its tools were found to be ours alone.
  model: Option<String>,
  coming: Coming,
  thinking: bool,
  half: Option<u16>,
  begun: BegunMessage,
  told_context_of: Option<String>,
  /// Not always the one it began with: when that refuses to answer, Claude Code can go on with another one.
  wrote: Option<String>,
  context: Option<u64>,
  limits: Value,
  failure: Option<Failure>,
  is_going_on: bool,
  handed: HashMap<Uuid, u64>,
  taken: Vec<u64>,
  is_summing_up: bool,
  unmarked: Unmarked,
  told_answers: HashSet<String>,
}

#[derive(Default)]
struct BegunMessage {
  number: u64,
  id: Option<String>,
  tokens: Option<u64>,
}

type Uuid = String;

enum Said {
  Steps(Vec<Step>),
  Limit(UsedLimit),
  End { steps: Vec<Step>, failure: Option<Failure> },
}

enum Failure {
  NotLetIn,
  UsedUp {
    model: Option<&'static str>,
    until: Option<SystemTime>,
  },
  SessionLost,
  Other(String),
}

impl Transcript {
  fn read(&mut self, written: &str) -> Result<Said, AgentError> {
    // The last line of a program that died can be cut off. What that means is decided when nothing follows.
    let Ok(line) = halves::read::<Value>(written) else {
      tracing::warn!(bytes = written.len(), "Claude Code wrote a line that is not JSON");
      return Ok(Said::Steps(Vec::new()));
    };
    let steps = match (line["type"].as_str(), line["subtype"].as_str()) {
      (Some("system"), Some("init")) => self.begin(needed(line)?)?,
      (Some("system"), Some("api_retry")) => {
        // What it tells next of a summary counts anew, for the line about it is gone.
        self.is_summing_up = false;
        Vec::from_iter(retry(&line))
      }
      (Some("system"), Some("status" | "compact_boundary")) => Vec::from_iter(self.sums_up(&line)),
      (Some("stream_event"), _) => self.piece(&line, written)?,
      (Some("assistant"), _) => self.assistant(needed(line)?)?,
      (Some("user"), _) if line["isReplay"] == true => {
        // The message that the turn began with comes back as well, with a number that is not ours.
        let handed = line["uuid"].as_str().and_then(|own| self.handed.remove(own));
        self.taken.extend(handed);
        Vec::new()
      }
      (Some("user"), _) => self.user(needed(line)?),
      (Some("result"), _) => return self.end(needed(line)?),
      (Some("rate_limit_event"), _) => {
        self.limits = line["rate_limit_info"].clone();
        match usage::renewed(&self.limits) {
          Some(limit) => return Ok(Said::Limit(limit)),
          None => Vec::new(),
        }
      }
      (kind, subtype) => {
        tracing::debug!(kind, subtype, "Claude Code wrote a line we have no use for");
        Vec::new()
      }
    };
    Ok(Said::Steps(steps))
  }

  fn hands_over(&mut self, handed: &Meanwhile) -> Result<Value, AgentError> {
    let mut line = message(&handed.text, &handed.images);
    let own = self::number()?;
    line["uuid"] = own.as_str().into();
    self.handed.insert(own, handed.number);
    Ok(line)
  }

  /// Claude Code says which tools it has some 30 ms before it asks the model, and 2.1.358 only 12 ms. So on a busy computer
  /// the model can have been asked by now. Ending it here is still in time: without an answer no tool is used.
  fn begin(&mut self, init: Init) -> Result<Vec<Step>, AgentError> {
    let others: Vec<_> = init
      .tools
      .iter()
      .map(String::as_str)
      .filter(|tool| names::own(tool).is_none())
      .collect();
    if !others.is_empty() {
      let tools = others.join(", ");
      return Err(AgentError::Failed(told!("claude_code.other_tools", tools)));
    }
    let server = init
      .mcp_servers
      .into_iter()
      .find(|server| server.name == ToolAccess::SERVER);
    let status = server.map(|server| server.status);
    if status.as_deref() != Some("connected") || init.tools.is_empty() {
      let status = status.map_or_else(|| told!("claude_code.missing"), Told::said);
      return Err(AgentError::Failed(told!("claude_code.no_tools", status)));
    }
    self.model = Some(init.model);
    Ok(vec![Step::Session(init.session_id)])
  }

  fn checked(&self) -> Result<&str, AgentError> {
    self
      .model
      .as_deref()
      .ok_or_else(|| AgentError::Failed(told!("claude_code.unknown_tools")))
  }

  /// While Claude Code writes a summary it says so again every 30 seconds.
  fn sums_up(&mut self, line: &Value) -> Option<Step> {
    let how = if line["subtype"] == "compact_boundary" {
      SumsUp::Done
    } else if line["status"] == "compacting" && !self.is_summing_up {
      SumsUp::Begun
    } else if line["compact_result"] == "failed" {
      SumsUp::CameToNothing
    } else {
      return None;
    };
    self.is_summing_up = how == SumsUp::Begun;
    Some(Step::SumsUp(how))
  }

  /// All of it comes whole as well, so what is not understood here is no error.
  fn piece(&mut self, line: &Value, written: &str) -> Result<Vec<Step>, AgentError> {
    self.checked()?;
    let event = &line["event"];
    // An agent below this one has a conversation of its own.
    if !line["parent_tool_use_id"].is_null() {
      return Ok(Vec::new());
    }
    let is_note = event["delta"]["type"] == "thinking_delta" && line["thinking_display"] == NOTES;
    match event["type"].as_str() {
      Some("message_start") => {
        self.thinking = false;
        self.half = None;
        let message = &event["message"];
        self.begun = BegunMessage {
          number: self.begun.number + 1,
          id: message["id"].as_str().map(Into::into),
          tokens: tokens_of(&message["usage"]),
        };
      }
      Some("content_block_delta") if event["delta"]["type"] == "thinking_delta" && !is_note => {
        if let Ok(Streamed { event }) = serde_json::from_str(written) {
          let (text, half) = event.delta.text.after(self.half.take());
          self.half = half;
          if !text.is_empty() {
            self.thinking = true;
            return Ok(vec![Step::Thought(text)]);
          }
        }
      }
      Some("content_block_delta") if event["delta"]["type"] == "text_delta" || is_note => {
        // Read anew, for in `line` half an emoji is a letter that is missing.
        if let Ok(Streamed { event }) = serde_json::from_str(written) {
          let Self {
            begun,
            told_context_of,
            context,
            coming,
            ..
          } = self;
          let place = (begun.number, event.index);
          return Ok(coming.piece(place, event.delta.text, || {
            told_context_of.clone_from(&begun.id);
            grown(context, begun.tokens.take())
          }));
        }
      }
      _ => {}
    }
    Ok(Vec::new())
  }

  fn assistant(&mut self, line: Assistant) -> Result<Vec<Step>, AgentError> {
    self.checked()?;
    if line.is_api_error_message {
      // Not the model's words. If it ends the turn, the last line says it again.
      tracing::warn!(error = line.error, "Claude Code reports an error");
      self.failure = line.meaning(&self.limits);
      return Ok(Vec::new());
    }
    let mut steps = Vec::new();
    // An agent below this one has a conversation of its own.
    if line.parent_tool_use_id.is_none() {
      if self.told_context_of.is_none() || self.told_context_of != line.message.id {
        steps.extend(self.coming.take_back());
        steps.extend(grown(&mut self.context, tokens_of(&line.message.usage)));
      }
      if line.message.model.as_deref() != Some(NO_MODEL) {
        self.wrote = line.message.model;
      }
    }
    // Each line has whole blocks, and no block comes twice.
    for block in line.message.content.blocks() {
      match block {
        Block::Thinking { thinking }
          if line.parent_tool_use_id.is_none()
            && line.thinking_display.as_deref() == Some(NOTES)
            && !thinking.trim().is_empty() =>
        {
          steps.extend(self.coming.whole(thinking));
        }
        Block::Thinking { thinking } if line.parent_tool_use_id.is_none() => {
          self.half = None;
          if !std::mem::take(&mut self.thinking) && !thinking.trim().is_empty() {
            steps.push(Step::Thought(thinking));
          }
        }
        Block::Text { text } if !text.is_empty() => steps.extend(self.coming.whole(text)),
        Block::ToolUse { id, name, input } => {
          steps.extend(self.coming.take_back());
          self.coming.is_interrupted();
          steps.push(Step::ToolCall(ToolCall {
            id,
            tool: names::own(&name).unwrap_or(&name).to_owned(),
            arguments: input,
          }));
        }
        _ => {}
      }
    }
    Ok(steps)
  }

  fn user(&mut self, line: User) -> Vec<Step> {
    let mut steps = Vec::new();
    for block in line.message.content.blocks() {
      if let Block::ToolResult {
        tool_use_id,
        content,
        is_error,
      } = block
      {
        self.coming.is_interrupted();
        let is_unmarked = self.unmarked.take(&tool_use_id);
        if self.told_answers.remove(&tool_use_id) {
          continue;
        }
        let (mut texts, mut images) = (Vec::new(), Vec::new());
        for block in content.blocks() {
          match block {
            // Claude Code says below a picture where it has put a file of it.
            Block::Text { text } if !images.is_empty() && text.starts_with("[Image: source: ") => {}
            Block::Text { text } => texts.push(text),
            Block::Image { source } => images.extend(picture(&source["media_type"], &source["data"])),
            _ => {}
          }
        }
        steps.push(Step::ToolResult {
          id: tool_use_id,
          answer: ToolAnswer {
            text: texts.join("\n"),
            images,
            failed: is_error || is_unmarked,
          },
        });
      }
    }
    steps
  }

  fn end(&mut self, end: End) -> Result<Said, AgentError> {
    let failure = end.is_error.then(|| {
      let said = end.result.filter(|text| !text.is_empty());
      let said = said.or_else(|| {
        end
          .errors
          .map(|errors| errors.join(" "))
          .filter(|text| !text.is_empty())
      });
      let said = said.unwrap_or(end.subtype);
      self.failure.take().unwrap_or_else(|| {
        let is_lost = LOST.iter().any(|lost| said.starts_with(lost)) || said.contains(OF_ANOTHER);
        if self.is_going_on && is_lost {
          Failure::SessionLost
        } else {
          Failure::Other(said)
        }
      })
    });
    if failure.is_none() {
      self.checked()?;
    }
    // The lines before do not count what came of their message. This one does, if the API gave the number of the last
    // message by itself. Otherwise there is only the sum of all.
    let context = last_go(&end.usage).and_then(tokens);
    let mut steps = Vec::from_iter(self.coming.take_back());
    if failure.is_some() && !steps.is_empty() {
      // The words of a request that broke off are all that is there of its answer, so they stay.
      steps.clear();
    } else {
      steps.extend(grown(&mut self.context, context));
    }
    // `usage` beside them leaves out what helper models were asked, and `modelUsage` has all turns of the conversation.
    let models = end
      .model_usage_since_last_result
      .or(end.model_usage)
      .unwrap_or_default();
    if !models.is_empty() {
      steps.push(Step::Usage(Usage {
        input: added(models.values().map(ModelUsage::input)),
        cached_input: added(models.values().map(|model| model.cache_read_input_tokens)),
        output: added(models.values().map(|model| model.output_tokens)),
        context_window: self.model.as_ref().and_then(|model| models.get(model)?.context_window),
      }));
    }
    Ok(Said::End { steps, failure })
  }
}

fn grown(context: &mut Option<u64>, tokens: Option<u64>) -> Option<Step> {
  let tokens = tokens.filter(|tokens| *context != Some(*tokens))?;
  *context = Some(tokens);
  Some(Step::Context(tokens))
}

/// Claude Code counts the repeats and not the first try.
fn retry(line: &Value) -> Option<Step> {
  let number = |field: &str| line[field].as_u64();
  let repeats = |field| Some(u32::try_from(number(field)?).ok()?.saturating_add(1));
  let wait = Duration::from_millis(number("retry_delay_ms").unwrap_or_default());
  Some(Step::Retry {
    attempt: repeats("attempt")?,
    of: repeats("max_retries"),
    at: since_1970(&SystemTime::now().checked_add(wait)?)?,
  })
}

/// The API can answer one request in several goes, each with its own number of tokens. How full the conversation is now
/// stands in the last one of the model itself.
fn last_go(usage: &Value) -> Option<&Value> {
  let goes = usage["iterations"].as_array()?;
  let of_the_model = |go: &&Value| matches!(go["type"].as_str(), Some("message" | "fallback_message"));
  goes.iter().rev().find(of_the_model)
}

fn tokens_of(usage: &Value) -> Option<u64> {
  tokens(last_go(usage).unwrap_or(usage))
}

/// A message that Claude Code wrote itself has only zeros.
fn tokens(usage: &Value) -> Option<u64> {
  let kinds = [
    "input_tokens",
    "cache_creation_input_tokens",
    "cache_read_input_tokens",
    "output_tokens",
  ];
  let sum = added(kinds.iter().filter_map(|kind| usage[*kind].as_u64()));
  (sum > 0).then_some(sum)
}

fn added(numbers: impl IntoIterator<Item = u64>) -> u64 {
  numbers.into_iter().fold(0, u64::saturating_add)
}

fn needed<T: DeserializeOwned>(line: Value) -> Result<T, AgentError> {
  let kind = line["type"].as_str().unwrap_or_default().to_owned();
  serde_json::from_value(line)
    .map_err(|error| AgentError::Failed(told!("claude_code.not_understood", kind, why = error.to_string())))
}

#[derive(Deserialize)]
struct Init {
  session_id: String,
  tools: Vec<String>,
  #[serde(default)]
  mcp_servers: Vec<Server>,
  #[serde(default)]
  model: String,
}

#[derive(Deserialize)]
struct Server {
  name: String,
  status: String,
}

#[derive(Deserialize)]
struct Assistant {
  message: Message,
  parent_tool_use_id: Option<String>,
  thinking_display: Option<String>,
  #[serde(default)]
  is_api_error_message: bool,
  error: Option<String>,
  api_error: Option<String>,
  #[serde(default)]
  api_error_params: Value,
}

impl Assistant {
  fn meaning(&self, limits: &Value) -> Option<Failure> {
    match (self.error.as_deref(), self.api_error.as_deref()) {
      (Some("authentication_failed"), _) => Some(Failure::NotLetIn),
      (Some("billing_error"), _) => Some(Failure::UsedUp {
        model: None,
        until: None,
      }),
      // Neither `error` nor the `rate_limit_event` tells: both are the same when too much is asked at once, or when an
      // organization has turned Claude Code off.
      (_, Some("usage_limit_reached")) => Some(self.used_up(&self.api_error_params["rate_limit_info"])),
      // The limit of Fable comes like this, and is then only in the event. The same word comes when an account has no
      // Fable without credits, and then nothing is used up.
      (_, Some("model_requires_usage_credits"))
        if limits["status"] == "rejected" && limits["rateLimitType"] == OF_FABLE =>
      {
        Some(self.used_up(limits))
      }
      _ => None,
    }
  }

  fn used_up(&self, limit: &Value) -> Failure {
    let model = match limit["rateLimitType"].as_str() {
      Some("seven_day_opus") => Some("Opus"),
      // On some plans this is the weekly limit of everything, and only the sentence says so.
      Some("seven_day_sonnet") if !self.message.content.says("weekly limit") => Some("Sonnet"),
      Some(OF_FABLE) => Some("Fable"),
      _ => None,
    };
    let until = limit["resetsAt"].as_u64().or(limit["overageResetsAt"].as_u64());
    Failure::UsedUp {
      model,
      until: until.and_then(|seconds| SystemTime::UNIX_EPOCH.checked_add(Duration::from_secs(seconds))),
    }
  }
}

#[derive(Deserialize)]
struct User {
  message: Message,
}

#[derive(Deserialize)]
struct Message {
  id: Option<String>,
  model: Option<String>,
  content: Content,
  /// Not typed: a turn must not fail because this looks different one day.
  #[serde(default)]
  usage: Value,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum Content {
  Text(String),
  Blocks(Vec<Block>),
}

impl Default for Content {
  fn default() -> Self {
    Self::Blocks(Vec::new())
  }
}

impl Content {
  fn blocks(self) -> Vec<Block> {
    match self {
      Self::Text(text) => vec![Block::Text { text }],
      Self::Blocks(blocks) => blocks,
    }
  }

  fn says(&self, words: &str) -> bool {
    match self {
      Self::Text(text) => text.contains(words),
      Self::Blocks(blocks) => blocks
        .iter()
        .any(|block| matches!(block, Block::Text { text } if text.contains(words))),
    }
  }
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Block {
  Thinking {
    #[serde(default)]
    thinking: String,
  },
  Text {
    text: String,
  },
  Image {
    #[serde(default)]
    source: Value,
  },
  ToolUse {
    id: String,
    name: String,
    input: Value,
  },
  ToolResult {
    tool_use_id: String,
    #[serde(default)]
    content: Content,
    #[serde(default)]
    is_error: bool,
  },
  #[serde(other)]
  Other,
}

#[derive(Deserialize)]
struct End {
  is_error: bool,
  /// `success` also for a turn that failed at the API.
  #[serde(default)]
  subtype: String,
  result: Option<String>,
  errors: Option<Vec<String>>,
  /// Of the whole turn, but for its `iterations`, which are those of the last message.
  #[serde(default)]
  usage: Value,
  #[serde(rename = "modelUsage")]
  model_usage: Option<HashMap<String, ModelUsage>>,
  model_usage_since_last_result: Option<HashMap<String, ModelUsage>>,
}

#[derive(Default, Deserialize)]
#[serde(default, rename_all = "camelCase")]
struct ModelUsage {
  /// Only what neither came from the cache nor went into it.
  input_tokens: u64,
  cache_read_input_tokens: u64,
  cache_creation_input_tokens: u64,
  output_tokens: u64,
  context_window: Option<u64>,
}

impl ModelUsage {
  fn input(&self) -> u64 {
    added([
      self.input_tokens,
      self.cache_read_input_tokens,
      self.cache_creation_input_tokens,
    ])
  }
}
