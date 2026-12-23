//! Codex, run as `codex exec`. Checked against Codex 0.164.0.
//!
//! It has tools of its own that write, and no single switch turns them off. So the model is offered none of them
//! ([`catalogue`], [`WRITING`] and [`OTHERS`]), or the turn does not begin. Behind that stands the read-only sandbox,
//! which refuses the patch tool and commands. An event of such a tool ends the turn as well, but that is no barrier:
//! Codex gives none for a patch or a command that was refused, nor for a sub-agent.
//!
//! It does not work in the project's folder, for what it reads there by itself goes past our tools and nobody is asked.
//!
//! Codex keeps each conversation in the folder of the account and goes on with it by its number. Everything else is
//! given anew with every turn, so that nothing from an earlier one stays in force.

use std::env;
use std::ffi::OsString;
use std::fmt::Display;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::Value;
use tokio::time::{sleep, timeout};

use super::{Agent, AgentError, Browser, Endpoint, Model, Ran, Standing, Steps, ToolAccess, Turn, Turns, served};
use crate::event::{Step, Usage, since_1970};
use crate::halves;
use crate::process::{self, Exit, Launch};
use crate::tools::{ToolAnswer, ToolCall};
use account::Login;
use calls::Calls;
use catalogue::Catalogue;
use files::Files;
use session::Record;

mod account;
mod calls;
mod catalogue;
mod files;
mod limit;
mod session;
mod sign_in;

/// The first version whose tools were looked at.
const OLDEST: (u32, u32, u32) = (0, 164, 0);

/// Features that could change something without us, or bring in tools that can. Codex says nothing if a switch has no
/// effect any more, so [`Codex::prepare`] asks whether these are off.
const WRITING: [&str; 12] = [
  "shell_tool",
  "multi_agent",
  "apps",
  "plugins",
  "remote_plugin",
  "browser_use",
  "browser_use_external",
  "computer_use",
  "image_generation",
  "in_app_browser",
  "hooks",
  "skill_mcp_dependency_install",
];

/// Features that change nothing by themselves, but take up room or tell the model things. `unified_exec` is another
/// form of the shell; it stays on whatever we say, and `shell_tool` takes it away. `code_mode_host` is not here:
/// without it a model that writes scripts cannot work at all. With `incremental_tools` a conversation keeps the
/// instructions it began with, and changed ones are added to what was said.
const OTHERS: [&str; 10] = [
  "unified_exec",
  "view_image",
  "goals",
  "tool_suggest",
  "skill_search",
  "sleep_tool",
  "workspace_dependencies",
  "memories",
  "shell_snapshot",
  "incremental_tools",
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

/// `codex exec` looks for the account in the file `auth.json` only, because we keep the person's settings from it. So
/// the account is looked for and put there, even if they say to use the Windows keyring.
const ACCOUNT_IN_THE_FILE: &str = "cli_auth_credentials_store='file'";

/// Goes behind our instructions. When the model changes within a conversation, Codex repeats the instructions of that
/// moment in what was said, and no setting keeps them out. They would be an old copy once ours change.
const NEWEST_COUNTS: &str = "Only the version of these instructions at the very beginning of the conversation counts. \
                             Another one further down, inside `<model_switch>`, is out of date.";

/// What the model hears if the person has added pictures and no word. Codex does not begin without one.
const ONLY_PICTURES: &str = "See the attached.";

/// Stands before the reason when a turn fails because Codex could not shorten the conversation. It does that first if
/// the conversation is long, or if it was held with a model of another kind, which then has to do it.
const WHILE_SHORTENING: &str = "Error running remote compact task: ";

/// Stands before the reason when Codex asks its model again.
const AGAIN: &str = "Reconnecting... ";

/// How long to wait before the first look for the message of the turn, and at most before a later one. 0.164.0 has it on
/// the disk some 30 ms after it has said that the turn begins, or, if it shortens the conversation before, much later.
const FIRST_LOOK: Duration = Duration::from_millis(25);
const LATER_LOOK: Duration = Duration::from_secs(1);

pub struct Codex {
  codex_home: Option<PathBuf>,
  turns: Turns,
  access: Option<ToolAccess>,
  endpoint: Option<Endpoint>,
  path: Option<OsString>,
  browser: Browser,
}

impl Codex {
  /// `codex_home` is the folder of an account, Codex's own if there is none. `data` is the runner's data folder.
  pub fn new(codex_home: Option<PathBuf>, data: &Path) -> Self {
    Self {
      codex_home,
      turns: Turns::of(data),
      access: None,
      endpoint: None,
      path: None,
      browser: Browser::of_this_computer(),
    }
  }

  /// Sends the agent to this server instead of serving the tools of the turn. For tests.
  pub fn with_access(mut self, access: ToolAccess) -> Self {
    self.access = Some(access);
    self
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

  /// Signs in there instead of in the browser of this computer.
  pub fn with_browser(mut self, browser: Browser) -> Self {
    self.browser = browser;
    self
  }

  async fn work(&self, mut turn: Turn, steps: Steps) -> Result<Ran, AgentError> {
    // Given anything else, Codex begins a new conversation and does not say so.
    if turn.session.as_deref().is_some_and(|id| !session::is_id(id)) {
      return Err(lost());
    }
    let program = self.program()?;
    let (catalogue, login) = self.prepare(&program).await?;
    let entry = catalogue.choose(&turn, self.with_key(&login))?;
    let Some(own) = &entry.instructions else {
      return Err(AgentError::Failed(format!(
        "Codex's list does not say what `{}` is told, so the turn did not begin.",
        entry.model.id
      )));
    };
    let instructions = match turn.instructions.trim() {
      "" => own.clone(),
      ours => format!("{}\n\n{ours}\n\n{NEWEST_COUNTS}\n", own.trim_end()),
    };
    if turn.prompt.trim().is_empty() && !turn.images.is_empty() {
      turn.prompt = ONLY_PICTURES.into();
    }
    let (list, pictures) = (catalogue.list.to_string(), turn.images.clone());
    let (home, session, message) = (self.home(), turn.session.clone(), turn.prompt.clone());
    let turns = self.turns.clone();
    let (files, record) = blocking(move || {
      let mut record = session.and_then(|id| Record::open(&home?, &id, None));
      if let Some(record) = &mut record {
        record.awaits(&message);
      }
      Files::write(&turns, &list, &instructions, &pictures).map(|files| (files, record))
    })
    .await?;

    let mut reader = Reader {
      asked_for: turn.session.clone(),
      before: match &record {
        Some(record) => Some(record.spent),
        // It begins with nothing, unless there was to be a record.
        None => turn.session.is_none().then(Tokens::default),
      },
      context_window: entry.model.context_window,
      ..Reader::default()
    };
    let mut written = Written {
      home: self.home(),
      session: None,
      message: turn.prompt.clone(),
      told: record.as_ref().and_then(|record| record.context),
      record,
    };
    let calls = Arc::new(Calls::of(turn.tools));
    turn.tools = calls.clone();
    // Declared before the program, so that it goes after the program has ended.
    let (access, _server) = served(&self.access, &turn, "Codex").await?;
    let mut running = self.exec(&program, &files, &access, &entry.model.id, turn).start()?;
    // The name of the conversation, until the message of this turn is in there. No line says when that is.
    let mut named = None;
    let mut pause = FIRST_LOOK;
    while reader.end.is_none() {
      let mut said = tokio::select! {
        biased;
        line = running.next_line() => match line? {
          Some(line) => reader.read(&line)?,
          None => break,
        },
        () = sleep(pause), if named.is_some() => {
          pause = LATER_LOOK.min(pause * 2);
          Vec::new()
        }
      };
      if let [Step::Session(id)] = &said[..] {
        written.session = Some(id.clone());
        named = said.pop();
      }
      // If it is not where it is looked for, it is looked for no more: that takes a while where there are many.
      if named.is_some() || written.record.is_some() {
        written.look().await;
      }
      // What the model says is about the message, so that is there by then. To ask again shows nothing: while Codex shortens
      // the conversation, it asks before it has written the message down.
      let is_answered = said.iter().any(|step| !matches!(step, Step::Retry { .. }));
      if written.has_message() || is_answered {
        send(named.take(), &steps).await;
      }
      // Before what the line tells of there was an answer of the model, and by now Codex may have counted it.
      if named.is_none() && written.session.is_some() {
        send(written.news(), &steps).await;
      }
      for step in said {
        calls.hand_on(step, &reader.open, &steps).await;
      }
    }
    // It closes its connection to our server and ends by itself soon after the last event.
    let exit = running.finish().await;
    written.look().await;
    send(named, &steps).await;
    send(written.news(), &steps).await;
    if written.record.is_none() {
      tracing::debug!("the conversation of Codex is not where it is looked for, so nobody knows how full it is");
    }
    let (model, goes_on) = (&entry.model.id, reader.asked_for.is_some());
    match reader.end {
      Some(Ok(())) => Ok(Ran {
        model: Some(model.clone()),
      }),
      Some(Err(message)) => Err(self.failure(&message, model, goes_on)),
      None => Err(broken_off(&exit, reader.trouble.as_deref())),
    }
  }

  fn program(&self) -> Result<PathBuf, AgentError> {
    Ok(match &self.path {
      Some(path) => process::find_in("codex", path)?,
      None => process::find("codex")?,
    })
  }

  /// Codex's folder: the account's own, or the one that Codex itself would take.
  fn home(&self) -> Option<PathBuf> {
    let set = || env::var_os("CODEX_HOME").filter(|set| !set.is_empty());
    let own = self.codex_home.clone().or_else(|| set().map(PathBuf::from));
    own.or_else(|| Some(env::home_dir()?.join(".codex")))
  }

  /// Whether the models are paid for by use. Then some may be missing that a plan of ChatGPT has.
  fn with_key(&self, login: &Login) -> bool {
    self.endpoint.is_some() || matches!(login, Login::Key(_))
  }

  /// Everything that has to be right before Codex may begin.
  async fn prepare(&self, program: &Path) -> Result<(Catalogue, Login), AgentError> {
    let (version, login, features, models) = tokio::join!(
      self.ask(program, ["--version"]),
      self.login(program),
      self.ask(program, ["features", "list"].into_iter().chain(switches())),
      self.list(program),
    );
    is_new_enough(version?)?;
    // Without an account Codex would try for 15 seconds before it gives up.
    let login = login?;
    if login == Login::Out {
      return Err(SIGNED_OUT);
    }
    let (features, exit) = features?;
    if exit.code != Some(0) {
      return Err(AgentError::Failed(format!(
        "Codex did not say which of its features are on{}",
        because(&exit, None)
      )));
    }
    if let Some(feature) = WRITING.into_iter().find(|feature| !is_off(&features, feature)) {
      return Err(not_kept_from_writing(format_args!("`{feature}` does not turn off")));
    }
    Ok((models?, login))
  }

  /// Who is signed in.
  async fn login(&self, program: &Path) -> Result<Login, AgentError> {
    // Another address needs no account.
    if self.endpoint.is_some() {
      return Ok(Login::Other);
    }
    let (_, exit) = self
      .ask(program, ["login", "status", "-c", ACCOUNT_IN_THE_FILE])
      .await?;
    Login::read(&exit)
  }

  async fn list(&self, program: &Path) -> Result<Catalogue, AgentError> {
    let mut arguments = vec!["debug".to_owned(), "models".into()];
    // The list belongs to an account as well.
    let account = [ACCOUNT_IN_THE_FILE.to_owned()];
    arguments.extend(settings(account.into_iter().chain(self.provider())));
    let (models, exit) = self.ask(program, arguments).await?;
    if exit.code != Some(0) {
      return Err(AgentError::Failed(format!(
        "Codex did not give its list of models{}",
        because(&exit, None)
      )));
    }
    Catalogue::read(&models)
  }

  async fn look_at_account(&self) -> Result<Standing, AgentError> {
    let program = self.program()?;
    let (version, login) = tokio::join!(self.ask(&program, ["--version"]), self.login(&program));
    let version = version?;
    let number = version.0.split_whitespace().last().map(Into::into);
    is_new_enough(version)?;
    let (login, home) = (login?, self.home());
    let standing = blocking(move || login.standing(home.as_deref())).await?;
    Ok(Standing {
      version: number,
      ..standing
    })
  }

  async fn list_models(&self) -> Result<Vec<Model>, AgentError> {
    let program = self.program()?;
    let (version, login, models) = tokio::join!(
      self.ask(&program, ["--version"]),
      self.login(&program),
      self.list(&program)
    );
    is_new_enough(version?)?;
    let login = login?;
    // The list would be the one that came with the program.
    if login == Login::Out {
      return Err(SIGNED_OUT);
    }
    Ok(models?.offered(self.with_key(&login)))
  }

  async fn sign_in_to_chatgpt(&self) -> Result<(), AgentError> {
    if self.endpoint.is_some() {
      return Err(AgentError::Failed("This account has a key and no sign-in.".into()));
    }
    let program = self.program()?;
    is_new_enough(self.ask(&program, ["--version"]).await?)?;
    if let Some(home) = self.codex_home.clone() {
      // Codex does not make it, and stops without it.
      let made = blocking(move || std::fs::create_dir_all(home)).await;
      made.map_err(|error| AgentError::Failed(format!("The folder for the account could not be made: {error}.")))?;
    }
    let launch = self
      .launch(&program, &env::temp_dir())
      .arg("app-server")
      .args(switches())
      .args(settings(
        [ACCOUNT_IN_THE_FILE, "analytics.enabled=false"].map(str::to_owned),
      ));
    sign_in::sign_in(launch, &self.browser).await
  }

  /// Runs Codex for one short answer.
  async fn ask(
    &self,
    program: &Path,
    arguments: impl IntoIterator<Item = impl Into<OsString>>,
  ) -> Result<(String, Exit), AgentError> {
    // Not in the project: here Codex reads the person's settings, and those may tell it to read the project's as well.
    let launch = self.launch(program, &env::temp_dir()).args(arguments);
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

  fn exec(&self, program: &Path, files: &Files, access: &ToolAccess, model: &str, turn: Turn) -> Launch {
    // Without `required` it would begin with no tools at all when it cannot reach our server.
    let server = format!(
      "mcp_servers.{}={{url={},bearer_token_env_var='{TOKEN}',required=true,default_tools_approval_mode='approve',\
       tool_timeout_sec={TOOL_TIMEOUT}}}",
      ToolAccess::SERVER,
      quoted(&access.url),
    );
    // Codex also runs `git` where it works. A folder above ours can belong to a repository, such as one that the person
    // keeps their whole folder in. Then the address of its remote is sent along, and `git status` starts the programs
    // that its `.git/config` names as filters. No setting turns it off, but `git` finds neither when it is told to look
    // somewhere else.
    let no_repository = files.nowhere();
    let file = |setting: &str, path: PathBuf| format!("{setting}={}", quoted(&path.to_string_lossy()));
    let effort = turn.effort.iter();
    let effort = effort.map(|effort| format!("model_reasoning_effort={}", quoted(effort)));
    let fixed = [
      "web_search='disabled'".to_owned(),
      // The person's own choice does not count here, because their settings stay out.
      "analytics.enabled=false".into(),
      // Of files it reads only what the person has for every project: no setting keeps out the `AGENTS.md` in
      // `CODEX_HOME`, nor a skill of theirs that the prompt names with a `$`.
      "project_doc_max_bytes=0".into(),
      "skills.include_instructions=false".into(),
      // Both tell the model that the project can only be read. That holds for Codex's own tools and not for ours, and a
      // real model did not edit because of it. With the second go the folder and the date; our tools take paths
      // relative to the project.
      "include_permissions_instructions=false".into(),
      "include_environment_context=false".into(),
      format!("tool_output_token_limit={LONGEST_ANSWER}"),
      file("model_catalog_json", files.list()),
      // Also where it goes on: the conversation has its first instructions with it, and would keep them.
      file("model_instructions_file", files.instructions()),
      server,
    ];
    self
      // From here Codex finds the pictures by a name that says nothing.
      .launch(program, self.turns.path())
      .args(["exec", "--json", "--skip-git-repo-check"])
      // Else it ignores a setting it does not know without a word. Without our list of models the patch tool is back.
      .arg("--strict-config")
      // Without these the person's own MCP servers, plugins and notifications come along. The account stays. The
      // project's settings stay out too: only the person's could say that Codex trusts them.
      .args(["--ignore-user-config", "--ignore-rules"])
      // It takes everything up to the next option for a picture.
      .args(files.pictures().iter().flat_map(|picture| ["-i", picture]))
      // Not in the project. Codex looks for a repository where it works, whatever the settings and `GIT_DIR` say, and a
      // file `.git` can lead it to any computer, where Windows then signs in as the person. A conversation goes on in
      // another folder than it began in: 0.164.0 finds it by its number alone.
      .args(["-s", "read-only", "-C"])
      .arg(files.empty())
      .args(switches())
      .args(settings(fixed.into_iter().chain(effort).chain(self.provider())))
      // Always, because our instructions begin with those of this model.
      .args(["-m", model])
      .args(turn.session.iter().flat_map(|id| ["resume", id]))
      .arg("-")
      .env(TOKEN, access.token.reveal())
      .env("GIT_DIR", no_repository)
      .reach_us_directly()
      .input(turn.prompt)
  }

  /// What every start of Codex has in common.
  fn launch(&self, program: &Path, folder: &Path) -> Launch {
    // `CODEX_API_KEY` would take the place of the account, and others change where and how Codex works.
    let mut launch = Launch::new(program.into(), folder).hide_env("CODEX_");
    for kept in ["CODEX_HOME", "CODEX_CA_CERTIFICATE"] {
      if let Some(value) = env::var_os(kept) {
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

  /// What `turn.failed` means for the person. `model` is that of the turn.
  fn failure(&self, message: &str, model: &str, goes_on: bool) -> AgentError {
    let shortening = message.strip_prefix(WHILE_SHORTENING);
    let message = shortening.unwrap_or(message);
    // The one that shortens can be that of the turn or the one before it, and nothing says which.
    let asked = shortening.is_none().then_some(model);
    if let Some(limit) = limit::reached(message, asked) {
      tracing::info!(message, "Codex is at its limit");
      return limit;
    }
    // An account that is no longer good ends with "Please log out and sign in again."
    let signed_out = message.contains("401 Unauthorized") || message.contains("sign in again");
    if signed_out && self.endpoint.is_none() {
      return SIGNED_OUT;
    }
    // An answer of the model's server comes as it is, sometimes as JSON.
    let inner = halves::read::<Value>(message).ok();
    let inner = inner.as_ref().and_then(|value| {
      let text = value.pointer("/error/message").or_else(|| value.get("detail"));
      text?.as_str()
    });
    let message = inner.unwrap_or(message);
    // What the model thought is saved so that only its own account can read it. Another one was signed in since.
    if goes_on && message.contains("encrypted content") && message.contains("could not be verified") {
      return lost();
    }
    AgentError::Failed(format!("Codex did not finish: {}", shortened(message)))
  }
}

impl Agent for Codex {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    Box::pin(self.work(turn, steps))
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(self.look_at_account())
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(self.list_models())
  }

  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(self.sign_in_to_chatgpt())
  }
}

/// What `codex exec` does not say, but Codex writes down: that the conversation has the message of the turn, and after each
/// answer of the model how full it is.
struct Written {
  home: Option<PathBuf>,
  /// The conversation, once Codex has named it.
  session: Option<String>,
  /// What the person says in this turn.
  message: String,
  /// Found as soon as there is one: the file of a new conversation need not be there when its first line comes.
  record: Option<Record>,
  /// The number that was sent last, or that was there before the turn.
  told: Option<u64>,
}

impl Written {
  /// Reads what has come since the last time.
  async fn look(&mut self) {
    let (record, home, message) = (self.record.take(), self.home.clone(), self.message.clone());
    let session = self.session.clone();
    self.record = blocking(move || {
      let Some(mut record) = record else {
        return Record::open(&home?, &session?, Some(&message));
      };
      // What cannot be read now is there the next time.
      let _ = record.read_on();
      Some(record)
    })
    .await;
  }

  /// How full it is, if that is another number by now.
  fn news(&mut self) -> Option<Step> {
    let context = self.record.as_ref()?.context?;
    let is_new = self.told.replace(context) != Some(context);
    is_new.then_some(Step::Context(context))
  }

  fn has_message(&self) -> bool {
    self.record.as_ref().is_some_and(Record::has_message)
  }
}

async fn send(step: Option<Step>, steps: &Steps) {
  if let Some(step) = step {
    steps.send(step).await;
  }
}

/// Work that blocks, on a thread for it.
async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
  let done = tokio::task::spawn_blocking(work).await;
  done.expect("what is done here neither panics nor is cancelled")
}

const SIGNED_OUT: AgentError = AgentError::SignedOut {
  agent: "Codex",
  // Without the setting, somebody whose own settings name the keyring would sign in there and still be signed out here.
  command: "codex login -c cli_auth_credentials_store=file",
};

fn lost() -> AgentError {
  AgentError::SessionLost { agent: "Codex".into() }
}

/// Takes what `codex --version` said.
fn is_new_enough((version, exit): (String, Exit)) -> Result<(), AgentError> {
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
  Ok(())
}

/// Something of Codex's own could still write.
fn not_kept_from_writing(why: impl Display) -> AgentError {
  AgentError::Failed(format!(
    "Codex cannot be kept from writing by itself, so the turn did not begin: {why}."
  ))
}

/// Codex ended without saying how the turn went.
fn broken_off(exit: &Exit, trouble: Option<&str>) -> AgentError {
  if exit.errors.contains("required MCP servers failed to initialize") {
    // Codex sets the variables in that file for itself, over those we give it.
    return AgentError::Failed(
      "Codex could not connect to simpleharness's tools, so the turn did not begin. If there is a `.env` in Codex's \
       folder (usually `~/.codex`), see whether it sets a proxy."
        .into(),
    );
  }
  // Deleted, put away with `codex archive`, or damaged. Then what it said is all that is left of the conversation.
  let gone = [
    "no rollout found for thread id",
    "is archived",
    "failed to read session metadata",
  ];
  if exit.errors.contains("thread/resume failed") && gone.iter().any(|why| exit.errors.contains(why)) {
    return lost();
  }
  if exit.errors.contains("already has an active writer") {
    return AgentError::Failed("Another Codex is at work in this conversation. Wait until it is done.".into());
  }
  if let Some((_, why)) = exit.errors.split_once("Error loading config.toml: ") {
    return AgentError::Failed(format!(
      "Codex does not take the settings simpleharness gives it, so the turn did not begin: {}",
      shortened(why)
    ));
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

fn switches() -> impl Iterator<Item = &'static str> {
  let features = WRITING.into_iter().chain(OTHERS);
  features.flat_map(|feature| ["--disable", feature])
}

/// Looks for the feature in what `codex features list` said: its name, its stage and `true` or `false` in each line.
/// One that is `removed` does not count, because there `false` only repeats our switch.
fn is_off(features: &str, feature: &str) -> bool {
  let mut lines = features.lines().map(|line| line.split_whitespace().collect::<Vec<_>>());
  lines.any(|words| matches!(words[..], [name, stage, .., "false"] if name == feature && stage != "removed"))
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
  #[serde(rename = "thread.started")]
  Named { thread_id: String },
  #[serde(rename = "turn.started")]
  Begun,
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
  /// Codex's own look at the resources of the servers. It shows it like a call, under "codex" or the name of the server
  /// that is asked, without the spaces around it. We have two tools of the same names, but those ask a server of the
  /// person and never ours, which no other can be called like.
  ///
  /// It is harmless whichever server it names, for it reaches only those in Codex's own settings, and reads. We start
  /// Codex with ours alone: `--ignore-user-config` keeps the person's out, and 0.164.0 then says of each of them that it
  /// does not know it. That leaves the file an administrator can make for the whole computer, in `ProgramData`. A tool of
  /// a server from there ends the turn like any other that is not ours.
  ///
  /// A model that asks our own tools for `harness` is taken for this too, for Codex tells of both in the same way. Neither
  /// finds anything there.
  fn is_look(&self) -> bool {
    let asked = self.arguments["server"].as_str().map(str::trim);
    let is_own = self.server == "codex" || asked == Some(self.server.as_str());
    is_own && RESOURCES.contains(&self.tool.as_str())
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

/// Counted from the beginning of the conversation.
#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
struct Tokens {
  input_tokens: u64,
  cached_input_tokens: u64,
  output_tokens: u64,
}

const LEFT_OPEN: &str =
  "The turn ended before this call had an answer. What it was to do may have been done all the same.";

/// Makes steps of the lines of one turn.
#[derive(Default)]
struct Reader {
  /// The conversation to go on with, if there is one.
  asked_for: Option<String>,
  /// What the conversation had taken before this turn, if that is known.
  before: Option<Tokens>,
  context_window: Option<u64>,
  /// The number of the conversation, until it was passed on.
  named: Option<String>,
  /// The last step was text.
  in_text: bool,
  /// The calls that were sent and have no answer yet, in order.
  open: Vec<String>,
  trouble: Option<String>,
  /// How often it has asked its model again since that last answered.
  repeats: u32,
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
    if !matches!(line, Line::Trouble { .. }) {
      self.repeats = 0;
    }
    let mut steps = Vec::new();
    match line {
      Line::Named { thread_id } => {
        // It has begun another one instead of going on.
        if self.asked_for.as_ref().is_some_and(|asked_for| *asked_for != thread_id) {
          return Err(lost());
        }
        self.named = Some(thread_id);
      }
      // By now the conversation is on the disk, also if Codex is ended the next moment.
      Line::Begun => steps.extend(self.named.take().map(Step::Session)),
      Line::Started { item } | Line::Completed { item } if is_own(&item) => {
        return Err(AgentError::Failed(format!(
          "Codex used a tool that is not simpleharness's (`{}`), so the turn was stopped.",
          name(&item).unwrap_or(&kind[1])
        )));
      }
      Line::Started {
        item: Item::McpToolCall(call),
      } if is_ours(&call) => {
        self.open.push(call.id.clone());
        steps.push(self.call(&call));
      }
      Line::Completed {
        item: Item::McpToolCall(call),
      } if is_ours(&call) => {
        match self.open.iter().position(|open| *open == call.id) {
          Some(place) => {
            self.open.remove(place);
          }
          None => steps.push(self.call(&call)),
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
        // A script can go on while its call is still at work, and the model may end the turn before that has an answer.
        steps.extend(self.open.drain(..).map(|id| Step::ToolResult {
          id,
          answer: ToolAnswer::failed(LEFT_OPEN),
        }));
        // No number is better than one that counts the turns before again.
        steps.extend(usage.zip(self.before).map(|(now, before)| {
          Step::Usage(Usage {
            input: now.input_tokens.saturating_sub(before.input_tokens),
            cached_input: now.cached_input_tokens.saturating_sub(before.cached_input_tokens),
            output: now.output_tokens.saturating_sub(before.output_tokens),
            context_window: self.context_window,
          })
        }));
        self.end = Some(Ok(()));
      }
      Line::Failed { error } => self.end = Some(Err(error.message)),
      Line::Trouble { message } => {
        tracing::info!(message, "Codex has trouble");
        steps.extend(self.retry(&message));
        self.trouble = Some(message);
      }
      Line::Started { .. } | Line::Completed { .. } | Line::Other => {
        tracing::debug!(kind = kind.join(" "), "skipped an event of Codex");
      }
    }
    Ok(steps)
  }

  /// `Reconnecting... 2/5 (stream disconnected before completion)`: this counts the times that it asks again and not the first
  /// one, and it does so 0.2 to 3.5 seconds later. Without a network it says every 20 seconds or so
  /// `Reconnecting... waiting for network (Connection failed: error sending request)`, and has no end.
  fn retry(&mut self, trouble: &str) -> Option<Step> {
    let said = trouble.strip_prefix(AGAIN)?;
    let counted = said.split_whitespace().next().and_then(|word| word.split_once('/'));
    let counted = counted.and_then(|(number, of)| Some((number.parse().ok()?, of.parse::<u32>().ok()?)));
    self.repeats = counted.map_or(self.repeats.saturating_add(1), |(number, _)| number);
    Some(Step::Retry {
      attempt: self.repeats.saturating_add(1),
      of: counted.map(|(_, of)| of.saturating_add(1)),
      at: since_1970(&SystemTime::now())?,
    })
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
    Item::McpToolCall(call) => call.server != ToolAccess::SERVER && !call.is_look(),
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
      images: Vec::new(),
      failed: call.status != "completed",
    },
  };
  Step::ToolResult { id: call.id, answer }
}
