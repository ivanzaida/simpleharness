//! Codex has tools of its own that write, and no single switch turns them off, so a turn does not begin if one is left.
//! An event of such a tool is no barrier: Codex gives none for a refused patch or command, nor for a sub-agent.

use std::collections::VecDeque;
use std::env;
use std::ffi::OsString;
use std::mem;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use futures_util::future::BoxFuture;
use serde::Deserialize;
use serde_json::Value;
use simpleharness_link::agent::Quota;
use simpleharness_link::told;
use simpleharness_link::told::Told;
use tokio::task::{JoinHandle, spawn_blocking};
use tokio::time::{Instant, sleep, timeout};

use super::search::{Found, Query, SearchError};
use super::{
  Agent, AgentError, Browser, Endpoint, Fullness, LastLook, Look, Meanwhile, Model, Ran, SIGHT_OF_OPENAI, Source,
  Standing, Steps, ToolAccess, Turn, Turns, Unsettled, picture, served,
};
use crate::event::{Step, SumsUp, Usage, since_1970};
use crate::halves;
use crate::hands::Largest;
use crate::process::{self, Exit, Launch, Running};
use crate::tools::{Image, ToolAnswer, ToolCall};
use account::Login;
use calls::Calls;
use catalogue::Catalogue;
use files::Files;
use session::Record;

mod account;
mod app_server;
mod calls;
mod catalogue;
mod files;
mod found;
mod limit;
mod search;
mod session;
mod sign_in;
mod usage;

/// Nobody has looked at what an older one can write with by itself.
const OLDEST: (u32, u32, u32) = (0, 164, 0);

/// Codex says nothing if a switch has no effect any more, so [`Codex::prepare`] asks whether these are off.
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

/// `code_mode_host` is not here: without it a model that writes scripts cannot work at all. `unified_exec` stays on
/// whatever we say, and `shell_tool` takes it away.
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
  // With it a conversation keeps the instructions that it began with.
  "incremental_tools",
];

/// With this on, OpenAI's servers can change what Codex does after [`Codex::prepare`] has looked. 0.164.0 does not know
/// it, and does not begin with a switch that it does not know.
const DECIDED_AFAR: &str = "statsig_gates";

const RESOURCES: [&str; 3] = ["list_mcp_resources", "list_mcp_resource_templates", "read_mcp_resource"];

const TOKEN: &str = "HARNESS_TOKEN";
const KEY: &str = "HARNESS_MODEL_KEY";

/// A tool of ours may wait for a person, and Codex cannot be told to wait forever.
const TOOL_TIMEOUT: u32 = 24 * 60 * 60;

/// In tokens of 4 bytes: all that `read_file` gives. Without it Codex cuts at 12,000 and names a wrong number of tokens
/// left out. What a script returns is cut at 10,000 all the same, unless the model asks for more.
const LONGEST_ANSWER: u32 = 100_000;

const PATIENCE: Duration = Duration::from_secs(30);

/// `codex exec` looks for the account in `auth.json` only, because we keep the person's settings from it. Those may say
/// to use the Windows keyring.
const ACCOUNT_IN_THE_FILE: &str = "cli_auth_credentials_store='file'";

/// When the model changes within a conversation, Codex repeats the instructions of that moment in what was said, and no
/// setting keeps them out.
const NEWEST_COUNTS: &str = "Only the version of these instructions at the very beginning of the conversation counts. \
                             Another one further down, inside `<model_switch>`, is out of date.";

/// Of a call whose program was ended Codex says only `aborted`, whether it was held back for a message or at work at a
/// Stop. What the calls within a script have brought is lost with it, a denial too. No setting changes that.
const CUT_OFF_CALLS: &str = "# Calls that were cut off\n\nIf the only answer of a call is `aborted`, it was cut off, \
                             because a new message came for you or because your turn was stopped. That is not a failure \
                             and not a refusal, so do not report it as one.\n\n\
                             - A call of a tool did not run, or not to its end. If you still need it, call it again before \
                             you answer. If it was to change something, look first whether that is done already. If the \
                             user said no to a call, its answer says so. Do not repeat that one.\n\
                             - A script that you gave to `exec` is different. You do not hear what the calls in it have \
                             brought. Some may be done, and the user may have said no to one. If it only read what you \
                             can read without asking the user, run it again before you answer. If it did more, do not run \
                             it again as it was: look what is done already, and ask the user before you repeat a call that \
                             they may have said no to.\n\
                             - The same holds for a script that was still running when the last message came, even if its \
                             answer is `Script running`. It is gone, so do not wait for it.";

/// Codex does not begin without a word.
const ONLY_PICTURES: &str = "See the attached.";

const GOES_ON_AS_IT_WAS: &str = "[This comes from the app that you are in: it has held your turn for a moment, and the turn goes on \
                                 now. The call that you made last did not run, so make it again. Do nothing else a second \
                                 time.]";

const WHILE_SHORTENING: &str = "Error running remote compact task: ";

const AGAIN: &str = "Reconnecting... ";

/// 0.164.0 has the message on the disk some 30 ms after it has said that the turn begins, or much later if it shortens
/// the conversation before.
const FIRST_LOOK: Duration = Duration::from_millis(25);
const LATER_LOOK: Duration = Duration::from_secs(1);

/// 0.164.0 tells of a call before it has written down what the request with it has cost.
const LONGEST_COUNT: Duration = Duration::from_millis(1500);

pub struct Codex {
  codex_home: Option<PathBuf>,
  turns: Turns,
  access: Option<ToolAccess>,
  endpoint: Option<Endpoint>,
  path: Option<OsString>,
  line_wait: Duration,
  usage_wait: Duration,
  browser: Browser,
}

impl Codex {
  pub fn new(codex_home: Option<PathBuf>, data: &Path) -> Self {
    Self {
      codex_home,
      turns: Turns::of(data),
      access: None,
      endpoint: None,
      path: None,
      line_wait: calls::LINE_WAIT,
      usage_wait: PATIENCE,
      browser: Browser::nowhere(),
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

  pub fn with_line_wait(mut self, wait: Duration) -> Self {
    self.line_wait = wait;
    self
  }

  pub fn with_usage_wait(mut self, wait: Duration) -> Self {
    self.usage_wait = wait;
    self
  }

  pub fn with_browser(mut self, browser: Browser) -> Self {
    self.browser = browser;
    self
  }

  async fn work(&self, mut turn: Turn, steps: Steps) -> Result<Ran, AgentError> {
    // Given anything else, Codex begins a new conversation and does not say so.
    if turn.session.as_deref().is_some_and(|id| !session::is_id(id)) {
      return Err(lost());
    }
    let ready = self.prepare(self.program()?).await?;
    let Ready { catalogue, login, .. } = &ready;
    let entry = catalogue.choose(&mut turn, self.with_key(login))?;
    let Some(own) = &entry.instructions else {
      let model = &entry.model.id;
      return Err(AgentError::Failed(told!("codex.no_instructions", model)));
    };
    let instructions = match turn.instructions.trim() {
      "" => own.clone(),
      ours => format!("{}\n\n{ours}\n\n{CUT_OFF_CALLS}\n\n{NEWEST_COUNTS}\n", own.trim_end()),
    };
    if turn.prompt.trim().is_empty() && !turn.images.is_empty() {
      turn.prompt = ONLY_PICTURES.into();
    }
    let begins_with = Arc::new((catalogue.list.to_string(), instructions));
    let mut files = self.files(&begins_with, turn.images.clone()).await?;
    let (own_home, session, message) = (self.home(), turn.session.clone(), turn.prompt.clone());
    let record = blocking(move || {
      let mut record = Record::open(&own_home?, &session?, None)?;
      record.awaits(&message);
      Some(record)
    })
    .await;
    // A copy counts on from what the conversation had spent, too.
    let before = match &record {
      Some(record) => Some(record.spent),
      None => turn.session.is_none().then(Tokens::default),
    };
    // Of one that leaves no trace there is no file.
    let record = record.filter(|_| !turn.leaves_no_trace);

    let mut reader = Reader {
      // The copy that it goes on with gets a name of its own.
      asked_for: turn.session.clone().filter(|_| !turn.leaves_no_trace),
      before,
      context_window: entry.model.context_window,
      ..Reader::default()
    };
    let written = Written {
      home: self.home().filter(|_| !turn.leaves_no_trace),
      session: None,
      message: turn.prompt.clone(),
      told: record.as_ref().and_then(|record| record.context),
      told_summaries: record.as_ref().map_or(0, |record| record.summaries),
      counts_too_late: false,
      record,
      look: None,
    };
    let calls = Arc::new(Calls::of(turn.tools, self.line_wait, steps.mail().clone()));
    turn.tools = calls.clone();
    // Declared before the program, so that it goes after the program has ended.
    let (access, _server) = served(&self.access, &turn, "Codex").await?;
    let launch = self.answer(&ready, &files, &access, &entry.model.id, &turn);
    let mut work = steps.guard(Work {
      running: launch.start()?,
      written,
      given: Vec::new(),
    });
    let Work {
      running,
      written,
      given,
    } = work.get();
    // Kept back until the message of this turn is in the conversation. No line says when that is.
    let mut named = None;
    let mut pause = FIRST_LOOK;
    while reader.end.is_none() {
      let mut said = tokio::select! {
        biased;
        line = running.next_line() => match line? {
          Some(line) => {
            if !given.is_empty() || calls.is_steered() {
              pause = FIRST_LOOK;
            }
            reader.read(&line)?
          }
          None => break,
        },
        () = sleep(pause), if named.is_some() || !given.is_empty() || calls.is_steered() => {
          pause = LATER_LOOK.min(pause * 2);
          Vec::new()
        }
      };
      if let [Step::Session(id)] = &said[..] {
        let is_new = written.session.replace(id.clone()).is_none();
        named = said.pop().filter(|_| is_new);
      }
      // If it is not where it is looked for, it is looked for no more: that takes a while where there are many.
      if named.is_some() || written.record.is_some() {
        written.look().await;
      }
      // When the model says something, the message is there. A retry shows nothing: while Codex shortens the
      // conversation, it asks before it has written the message down.
      let is_answered = said.iter().any(|step| !matches!(step, Step::Retry { .. }));
      if written.has_message() || is_answered {
        send(named.take(), &steps).await;
        steps.took_all(given).await;
      }
      if named.is_none() && written.session.is_some() {
        send(written.news(), &steps).await;
      }
      let mut said = VecDeque::from(said);
      loop {
        let has_all_answers = written.model_has_all_answers(reader.calls_done);
        let is_between_steps = match said.front() {
          Some(Step::ToolCall(_)) if has_all_answers && reader.open.len() == 1 => {
            between_steps(&calls, written, &steps, entry.model.context_window).await
          }
          // Its next request has just begun without the message, and is given up for one that has it.
          None if has_all_answers && calls.is_steered() && reader.open.is_empty() && reader.end.is_none() => {
            calls.hold().map(|held| (held, Room::IsThere))
          }
          _ => None,
        };
        if let Some((held, room)) = is_between_steps {
          held.is_steered_no_more();
          let mut is_cut_off = false;
          if room == Room::IsWanted {
            // First, for only one program at a time may have the conversation.
            running.cut_off().await;
            held.forget_all();
            written.look().await;
            send(written.news(), &steps).await;
            steps.mail().make_room().await;
            is_cut_off = true;
          }
          let messages = steps.mail().waiting().await;
          let (mut prompt, images) = together(&messages);
          if is_cut_off {
            prompt = match messages.is_empty() {
              true => GOES_ON_AS_IT_WAS.into(),
              false => format!("{GOES_ON_AS_IT_WAS}\n\n{prompt}"),
            };
          }
          // First, for Codex takes not every kind of picture. These messages then begin a turn that can say so.
          let (more, messages) = match self.files(&begins_with, images).await {
            Ok(more) if is_cut_off || !messages.is_empty() => (Some(more), messages),
            Err(_) if is_cut_off => {
              prompt = GOES_ON_AS_IT_WAS.into();
              (Some(self.files(&begins_with, Vec::new()).await?), Vec::new())
            }
            Ok(_) | Err(_) => (None, messages),
          };
          if let Some(more) = more {
            if !is_cut_off {
              running.cut_off().await;
              held.forget_all();
              written.look().await;
              send(written.news(), &steps).await;
            }
            reader = reader.of_the_next_program(written.session.clone(), written.not_in_spent());
            written.awaits(&prompt);
            (turn.prompt, turn.session, files) = (prompt, written.session.clone(), more);
            let launch = self.answer(&ready, &files, &access, &entry.model.id, &turn);
            *running = launch.start()?;
            *given = messages.iter().map(|message| message.number).collect();
            pause = FIRST_LOOK;
            break;
          }
        }
        let Some(step) = said.pop_front() else { break };
        calls.hand_on(step, &reader.open, &steps).await;
      }
    }
    let exit = running.finish().await;
    written.look().await;
    send(named, &steps).await;
    if written.has_message() {
      steps.took_all(given).await;
    }
    send(written.news(), &steps).await;
    if written.record.is_none() {
      tracing::debug!("the conversation of Codex is not where it is looked for, so nobody knows how full it is");
    }
    let (model, goes_on) = (&entry.model.id, turn.session.is_some());
    match reader.end {
      Some(Ok(())) => Ok(Ran {
        model: Some(model.clone()),
      }),
      Some(Err(message)) => Err(self.failure(&message, model, goes_on)),
      None => Err(broken_off(&exit, reader.trouble.as_deref())),
    }
  }

  async fn files(&self, begins_with: &Arc<(String, String)>, pictures: Vec<Image>) -> Result<Files, AgentError> {
    let (turns, begins_with) = (self.turns.clone(), begins_with.clone());
    blocking(move || Files::write(&turns, &begins_with.0, &begins_with.1, &pictures)).await
  }

  fn program(&self) -> Result<PathBuf, AgentError> {
    Ok(match &self.path {
      Some(path) => process::find_in("codex", path)?,
      None => crate::agent::installed("codex", ("LOCALAPPDATA", r"Programs\OpenAI\Codex\bin"))?,
    })
  }

  fn home(&self) -> Option<PathBuf> {
    let set = || env::var_os("CODEX_HOME").filter(|set| !set.is_empty());
    let own = self.codex_home.clone().or_else(|| set().map(PathBuf::from));
    own.or_else(|| Some(env::home_dir()?.join(".codex")))
  }

  fn with_key(&self, login: &Login) -> bool {
    self.endpoint.is_some() || matches!(login, Login::Key(_))
  }

  async fn prepare(&self, program: PathBuf) -> Result<Ready, AgentError> {
    let (version, login, features, models) = tokio::join!(
      self.ask(&program, ["--version"]),
      self.login(&program),
      self.ask(&program, ["features", "list"].into_iter().chain(switches())),
      self.list(&program),
    );
    is_new_enough(&program, version?)?;
    // Without an account Codex would try for 15 seconds before it gives up.
    let login = login?;
    if login == Login::Out {
      return Err(SIGNED_OUT);
    }
    let (features, exit) = features?;
    if exit.code != Some(0) {
      return Err(AgentError::Failed(match why(&exit, None) {
        Why::Said(why) => told!("codex.unknown_features_because", why),
        Why::Code(code) => told!("codex.unknown_features_code", code),
        Why::Unknown => told!("codex.unknown_features"),
      }));
    }
    if let Some(feature) = WRITING.into_iter().find(|feature| !is_off(&features, feature)) {
      return Err(not_kept_from_writing(told!("codex.stays_on", feature)));
    }
    let is_listed = |line: &str| line.split_whitespace().next() == Some(DECIDED_AFAR);
    Ok(Ready {
      catalogue: models?,
      login,
      is_decided_afar: features.lines().any(is_listed),
      program,
    })
  }

  async fn login(&self, program: &Path) -> Result<Login, AgentError> {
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
    let account = [ACCOUNT_IN_THE_FILE.to_owned()];
    arguments.extend(settings(account.into_iter().chain(self.provider("endpoint"))));
    let (models, exit) = self.ask(program, arguments).await?;
    if exit.code != Some(0) {
      return Err(AgentError::Failed(match why(&exit, None) {
        Why::Said(why) => told!("codex.no_list_because", why),
        Why::Code(code) => told!("codex.no_list_code", code),
        Why::Unknown => told!("codex.no_list"),
      }));
    }
    Catalogue::read(&models)
  }

  async fn look_at_account(&self) -> Look {
    let mut version = None;
    let standing = async {
      let program = self.program()?;
      let (said, login) = tokio::join!(self.ask(&program, ["--version"]), self.login(&program));
      let said = said?;
      version = number(&said.0).and_then(|_| said.0.split_whitespace().last().map(Into::into));
      is_new_enough(&program, said)?;
      let (login, home) = (login?, self.home());
      blocking(move || login.standing(home.as_deref())).await
    }
    .await;
    Look { version, standing }
  }

  async fn list_models(&self) -> Result<Vec<Model>, AgentError> {
    let program = self.program()?;
    let (version, login, models) = tokio::join!(
      self.ask(&program, ["--version"]),
      self.login(&program),
      self.list(&program)
    );
    is_new_enough(&program, version?)?;
    let login = login?;
    // Codex would give the list that came with the program.
    if login == Login::Out {
      return Err(SIGNED_OUT);
    }
    Ok(models?.offered(self.with_key(&login)))
  }

  async fn sign_in_to_chatgpt(&self) -> Result<(), AgentError> {
    if self.endpoint.is_some() {
      return Err(AgentError::Failed(told!("agent.has_no_sign_in")));
    }
    let program = self.program()?;
    is_new_enough(&program, self.ask(&program, ["--version"]).await?)?;
    if let Some(home) = self.codex_home.clone() {
      // Codex does not make it, and stops without it.
      let made = blocking(move || std::fs::create_dir_all(home)).await;
      made.map_err(|error| AgentError::Failed(told!("codex.no_folder", why = &error)))?;
    }
    sign_in::sign_in(self.app_server(&program), &self.browser).await
  }

  fn app_server(&self, program: &Path) -> Launch {
    let fixed = [ACCOUNT_IN_THE_FILE, "analytics.enabled=false"].map(str::to_owned);
    let launch = self.launch(program, &env::temp_dir()).arg("app-server");
    launch.args(switches()).args(settings(fixed))
  }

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
      .unwrap_or_else(|_| Err(AgentError::Failed(told!("codex.no_answer"))))
  }

  fn answer(&self, ready: &Ready, files: &Files, access: &ToolAccess, model: &str, turn: &Turn) -> Launch {
    // Without `required` it would begin with no tools at all when it cannot reach our server.
    let server = format!(
      "mcp_servers.{}={{url={},bearer_token_env_var='{TOKEN}',required=true,default_tools_approval_mode='approve',\
       tool_timeout_sec={TOOL_TIMEOUT}}}",
      ToolAccess::SERVER,
      quoted(&access.url),
    );
    let effort = turn.effort.iter();
    let effort = effort.map(|effort| format!("model_reasoning_effort={}", quoted(effort)));
    let own = ["web_search='disabled'".to_owned(), server].into_iter().chain(effort);
    self
      .exec(ready, files, own.chain(self.provider("endpoint")))
      // `-i` takes everything up to the next option for a picture.
      .args(files.pictures().iter().flat_map(|picture| ["-i", picture]))
      // Always, because our instructions begin with those of this model.
      .args(["-m", model])
      .args(turn.leaves_no_trace.then_some("--ephemeral"))
      // An ephemeral `resume` of 0.180.0 writes into the conversation all the same.
      .args(turn.session.iter().flat_map(|id| [if turn.leaves_no_trace { "fork" } else { "resume" }, id]))
      .arg("-")
      .env(TOKEN, access.token.reveal())
      .reach_us_directly()
      .input(turn.prompt.clone())
  }

  fn exec(&self, ready: &Ready, files: &Files, own: impl Iterator<Item = String>) -> Launch {
    // A folder above ours can belong to a repository, and the `git status` that Codex runs starts the programs that its
    // `.git/config` names as filters. No setting turns it off, so `git` is told to look where nothing is.
    let no_repository = files.nowhere();
    let file = |setting: &str, path: PathBuf| format!("{setting}={}", quoted(&path.to_string_lossy()));
    let fixed = [
      "analytics.enabled=false".to_owned(),
      // No setting keeps out the `AGENTS.md` in `CODEX_HOME`, nor a skill of theirs that the prompt names with a `$`.
      "project_doc_max_bytes=0".into(),
      "skills.include_instructions=false".into(),
      // Both tell the model that the project can only be read. That holds for Codex's own tools and not for ours, and a
      // real model did not edit because of it.
      "include_permissions_instructions=false".into(),
      "include_environment_context=false".into(),
      // Here this tool only says that it is not available. The model asks with our `ask_user`.
      "tools.experimental_request_user_input={enabled=false}".into(),
      // 0.164.0 does so by itself. A newer one takes what was saved with the conversation, and can ask another model.
      "approval_policy='never'".into(),
      format!("tool_output_token_limit={LONGEST_ANSWER}"),
      file("model_catalog_json", files.list()),
      // Also where it goes on: the conversation has its first instructions with it, and would keep them.
      file("model_instructions_file", files.instructions()),
    ];
    self
      // The names of the pictures are relative to this folder.
      .launch(&ready.program, self.turns.path())
      .args(["exec", "--json", "--skip-git-repo-check"])
      // Otherwise it ignores a setting that it does not know, and without our list of models the patch tool is back.
      .arg("--strict-config")
      // These keep out the project's settings too, for only the person's could say that Codex trusts them.
      .args(["--ignore-user-config", "--ignore-rules"])
      // Not in the project: Codex looks for a repository where it works, whatever the settings and `GIT_DIR` say, and a
      // file `.git` can lead it to any computer, where Windows then signs in as the person.
      .args(["-s", "read-only", "-C"])
      .arg(files.empty())
      .args(switches())
      .args(ready.is_decided_afar.then_some(["--disable", DECIDED_AFAR]).into_iter().flatten())
      .args(settings(fixed.into_iter().chain(own)))
      .env("GIT_DIR", no_repository)
  }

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

  fn provider(&self, name: &str) -> Vec<String> {
    let Some(endpoint) = &self.endpoint else {
      return Vec::new();
    };
    let address = quoted(&format!("{}/v1", endpoint.url));
    vec![
      "model_provider='endpoint'".into(),
      format!(
        "model_providers.endpoint={{name='{name}',base_url={address},env_key='{KEY}',wire_api='responses',\
         request_max_retries=0,stream_max_retries=0}}"
      ),
    ]
  }

  fn failure(&self, message: &str, model: &str, goes_on: bool) -> AgentError {
    let shortening = message.strip_prefix(WHILE_SHORTENING);
    let message = shortening.unwrap_or(message);
    // The one that shortens can be that of the turn or the one before it, and nothing says which.
    let asked = shortening.is_none().then_some(model);
    if let Some(limit) = limit::reached(message, asked) {
      tracing::info!(message, "Codex is at its limit");
      return limit;
    }
    if says_signed_out(message) && self.endpoint.is_none() {
      return SIGNED_OUT;
    }
    let inner = halves::read::<Value>(message).ok();
    let inner = inner.as_ref().and_then(|value| {
      let text = value.pointer("/error/message").or_else(|| value.get("detail"));
      text?.as_str()
    });
    let message = inner.unwrap_or(message);
    // The model's thinking is saved so that only its own account can read it, and another one was signed in since.
    if goes_on && message.contains("encrypted content") && message.contains("could not be verified") {
      return lost();
    }
    AgentError::Failed(told!("codex.not_finished", why = shortened(message)))
  }
}

impl Agent for Codex {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    Box::pin(self.work(turn, steps))
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async { self.look_at_account().await.standing })
  }

  fn look(&self) -> BoxFuture<'_, Look> {
    Box::pin(self.look_at_account())
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(self.list_models())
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
    Box::pin(self.sign_in_to_chatgpt())
  }

  /// Every model that Codex 0.180.0 lists sees. What it knows of each comes only with a turn.
  fn sight(&self, _model: Option<&str>) -> Option<Largest> {
    Some(SIGHT_OF_OPENAI)
  }

  fn takes_messages(&self) -> bool {
    true
  }

  fn search<'a>(&'a self, query: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    Box::pin(self.search_the_web(query))
  }
}

struct Ready {
  program: PathBuf,
  catalogue: Catalogue,
  login: Login,
  is_decided_afar: bool,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Room {
  IsWanted,
  IsThere,
}

/// `None` if there is no reason to cut it off here, or if it cannot be. A script that has made calls already is not cut off,
/// for its model would never hear what came of them.
async fn between_steps<'a>(
  calls: &'a Calls,
  written: &mut Written,
  steps: &Steps,
  fits: Option<u64>,
) -> Option<(calls::Held<'a>, Room)> {
  let mail = steps.mail();
  let held = calls.hold()?;
  if mail.is_empty() && !mail.can_make_room() {
    return None;
  }
  if !written.counts_the_call().await {
    tracing::warn!("Codex has not written down what a request has cost, so it is not cut off here");
    return None;
  }
  // How full it is, the app knows only from these.
  send(written.news(), steps).await;
  let room = match mail.wants_room(Fullness { holds: None, fits }).await {
    true => Room::IsWanted,
    false if mail.is_empty() => return None,
    false => Room::IsThere,
  };
  Some((held, room))
}

fn together(messages: &[Meanwhile]) -> (String, Vec<Image>) {
  let texts = messages.iter().map(|message| message.text.trim());
  let texts: Vec<_> = texts.filter(|text| !text.is_empty()).collect();
  let prompt = match texts.is_empty() {
    true => ONLY_PICTURES.into(),
    false => texts.join("\n\n"),
  };
  let images = messages.iter().flat_map(|message| message.images.clone());
  (prompt, images.collect())
}

struct Work {
  running: Running,
  written: Written,
  given: Vec<u64>,
}

impl Unsettled for Work {
  fn settle(mut self) -> Option<LastLook> {
    if self.given.is_empty() {
      return None;
    }
    self.running.end();
    Some(Box::pin(async move {
      self.running.cut_off().await;
      self.written.look().await;
      match self.written.has_message() {
        true => self.given,
        false => Vec::new(),
      }
    }))
  }
}

struct Written {
  home: Option<PathBuf>,
  session: Option<String>,
  message: String,
  /// The file of a new conversation need not be there when its first line comes.
  record: Option<Record>,
  /// Has the record as long as it goes on.
  look: Option<JoinHandle<Option<Record>>>,
  told: Option<u64>,
  told_summaries: u64,
  counts_too_late: bool,
}

impl Written {
  async fn look(&mut self) {
    // The one before was dropped halfway, and may have come too early.
    self.end_look().await;
    let (record, home, message) = (self.record.take(), self.home.clone(), self.message.clone());
    let session = self.session.clone();
    self.look = Some(spawn_blocking(move || {
      let Some(mut record) = record else {
        return Record::open(&home?, &session?, Some(&message));
      };
      // What cannot be read now is there the next time.
      let _ = record.read_on();
      Some(record)
    }));
    self.end_look().await;
  }

  async fn end_look(&mut self) {
    if let Some(look) = &mut self.look {
      self.record = look.await.expect(NEVER_FAILS);
      self.look = None;
    }
  }

  /// Only here does Codex say that it has summed something up, and not before it is done.
  fn news(&mut self) -> Vec<Step> {
    let Some(record) = &self.record else {
      return Vec::new();
    };
    let is_summed_up = mem::replace(&mut self.told_summaries, record.summaries) < record.summaries;
    let context = record.context.filter(|context| self.told != Some(*context));
    self.told = context.or(self.told);
    let summed_up = is_summed_up.then_some(Step::SumsUp(SumsUp::Done));
    summed_up.into_iter().chain(context.map(Step::Context)).collect()
  }

  fn has_message(&self) -> bool {
    self.record.as_ref().is_some_and(Record::has_message)
  }

  fn not_in_spent(&self) -> Tokens {
    self
      .record
      .as_ref()
      .map(|record| record.not_in_spent)
      .unwrap_or_default()
  }

  fn awaits(&mut self, message: &str) {
    if let Some(record) = &mut self.record {
      record.awaits(message);
    }
  }

  fn model_has_all_answers(&self, calls_done: u64) -> bool {
    let record = self.record.as_ref();
    record.is_some_and(|record| record.model_has_all_answers(calls_done))
  }

  async fn counts_the_call(&mut self) -> bool {
    // Else every call of a version that never writes it in time would take that much longer.
    let longest = if self.counts_too_late {
      FIRST_LOOK
    } else {
      LONGEST_COUNT
    };
    let until = Instant::now() + longest;
    while !self.record.as_ref().is_some_and(Record::has_counted_the_call) {
      if Instant::now() >= until {
        self.counts_too_late = true;
        return false;
      }
      sleep(FIRST_LOOK).await;
      self.look().await;
    }
    self.counts_too_late = false;
    true
  }
}

async fn send(said: impl IntoIterator<Item = Step>, steps: &Steps) {
  for step in said {
    steps.send(step).await;
  }
}

const NEVER_FAILS: &str = "what is done here neither panics nor is cancelled";

async fn blocking<T: Send + 'static>(work: impl FnOnce() -> T + Send + 'static) -> T {
  spawn_blocking(work).await.expect(NEVER_FAILS)
}

const SIGNED_OUT: AgentError = AgentError::SignedOut {
  agent: "Codex",
  // Without the setting, somebody whose own settings name the keyring would sign in there and still be signed out here.
  command: "codex login -c cli_auth_credentials_store=file",
};

fn says_signed_out(message: &str) -> bool {
  message.contains("401 Unauthorized") || message.contains("sign in again")
}

fn lost() -> AgentError {
  AgentError::SessionLost { agent: "Codex".into() }
}

fn is_new_enough(program: &Path, (version, exit): (String, Exit)) -> Result<(), AgentError> {
  let Some(version) = number(&version) else {
    return Err(AgentError::Failed(match why(&exit, None) {
      Why::Said(why) => told!("codex.unknown_version_because", why),
      Why::Code(code) => told!("codex.unknown_version_code", code),
      Why::Unknown => told!("codex.unknown_version"),
    }));
  };
  if version < OLDEST {
    let written = |(major, minor, patch)| format!("{major}.{minor}.{patch}");
    let (version, oldest) = (written(version), written(OLDEST));
    return Err(AgentError::Failed(told!(
      "codex.too_old",
      version,
      oldest,
      path = program.display().to_string()
    )));
  }
  Ok(())
}

fn not_kept_from_writing(why: Told) -> AgentError {
  AgentError::Failed(told!("codex.can_write", why))
}

fn check_network(message: &str) -> Result<(), AgentError> {
  let trouble = message.strip_prefix(WHILE_SHORTENING).unwrap_or(message);
  // Unlike a numbered retry, Codex repeats this event indefinitely, even in a one-shot search.
  if trouble
    .strip_prefix(AGAIN)
    .is_some_and(|why| why.starts_with("waiting for network"))
  {
    return Err(AgentError::Failed(told!("connection.offline").whole()));
  }
  Ok(())
}

fn broken_off(exit: &Exit, trouble: Option<&str>) -> AgentError {
  if exit.errors.contains("required MCP servers failed to initialize") {
    return AgentError::Failed(told!("codex.no_tools"));
  }
  let gone = [
    "no rollout found for thread id",
    "is archived",
    "failed to read session metadata",
  ];
  let is_gone = exit.errors.contains("thread/resume failed") && gone.iter().any(|why| exit.errors.contains(why));
  // What 0.180.0 says if it is to go on with a copy of it.
  if is_gone || exit.errors.contains("thread/read failed: thread not loaded") {
    return lost();
  }
  if exit.errors.contains("already has an active writer") {
    return AgentError::Failed(told!("codex.busy"));
  }
  if let Some(why) = refused(&exit.errors) {
    return AgentError::Failed(told!("codex.settings_refused", why = shortened(why)));
  }
  AgentError::Failed(match why(exit, trouble) {
    Why::Said(why) => told!("codex.ended_because", why),
    Why::Code(code) => told!("codex.ended_code", code),
    Why::Unknown => told!("codex.ended"),
  })
}

/// Of a setting that it does not know 0.164.0 says the first of these, and 0.180.0 the second.
fn refused(errors: &str) -> Option<&str> {
  let beginnings = [
    "Error loading config.toml: ",
    "Error: unknown configuration field",
    "Error: Unknown feature flag",
    "error: unexpected argument",
  ];
  let said = beginnings.iter().find_map(|beginning| errors.find(beginning));
  let (_, why) = errors[said?..].split_once(": ")?;
  // After an empty line comes how Codex is to be used.
  why.split("\n\n").next()
}

enum Why {
  Said(String),
  Code(String),
  Unknown,
}

fn why(exit: &Exit, trouble: Option<&str>) -> Why {
  // The lines before are warnings, which come with every start.
  let said = exit.errors.rsplit_once("\nError").map(|(_, said)| said);
  let said = said.or_else(|| exit.errors.strip_prefix("Error"));
  match (
    said.map(|said| said.trim_start_matches([':', ' '])).or(trouble),
    exit.code,
  ) {
    (Some(why), _) => Why::Said(shortened(why)),
    (None, Some(code)) => Why::Code(code.to_string()),
    (None, None) => Why::Unknown,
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

/// One that is `removed` does not count, because there `false` only repeats our switch.
fn is_off(features: &str, feature: &str) -> bool {
  let mut lines = features.lines().map(|line| line.split_whitespace().collect::<Vec<_>>());
  lines.any(|words| matches!(words[..], [name, stage, .., "false"] if name == feature && stage != "removed"))
}

/// `-c` wants a string in TOML, and one in JSON is that too.
fn quoted(text: &str) -> String {
  Value::from(text).to_string()
}

/// The version can have something like `-alpha.1` behind it.
fn number(said: &str) -> Option<(u32, u32, u32)> {
  let version = said.split_whitespace().last()?.split('-').next()?;
  let mut parts = version.split('.').map(str::parse);
  let mut part = || parts.next()?.ok();
  Some((part()?, part()?, part()?))
}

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
    /// Counted from the beginning of the conversation.
    #[serde(default)]
    usage: Option<Tokens>,
  },
  #[serde(rename = "turn.failed")]
  Failed { error: Message },
  #[serde(rename = "error")]
  Trouble { message: String },
  #[serde(other)]
  Other,
}

#[derive(Deserialize)]
#[serde(tag = "type", rename_all = "snake_case")]
enum Item {
  Reasoning {
    #[serde(default)]
    text: Option<String>,
  },
  AgentMessage {
    text: String,
  },
  McpToolCall(Call),
  CommandExecution,
  FileChange,
  CollabToolCall,
  SubAgentActivity,
  HookPrompt,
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
  #[serde(default)]
  error: Option<Message>,
}

impl Call {
  /// Codex shows its own look at the resources of a server like a call, under "codex" or the name of the server that is
  /// asked. It only reads, and `--ignore-user-config` leaves it no server of the person's.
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

#[derive(Clone, Copy, Default, Deserialize)]
#[serde(default)]
struct Tokens {
  input_tokens: u64,
  cached_input_tokens: u64,
  output_tokens: u64,
}

impl Tokens {
  fn and(self, more: Self) -> Self {
    Self {
      input_tokens: self.input_tokens.saturating_add(more.input_tokens),
      cached_input_tokens: self.cached_input_tokens.saturating_add(more.cached_input_tokens),
      output_tokens: self.output_tokens.saturating_add(more.output_tokens),
    }
  }

  fn without(self, before: Self) -> Self {
    Self {
      input_tokens: self.input_tokens.saturating_sub(before.input_tokens),
      cached_input_tokens: self.cached_input_tokens.saturating_sub(before.cached_input_tokens),
      output_tokens: self.output_tokens.saturating_sub(before.output_tokens),
    }
  }
}

const LEFT_OPEN: &str =
  "The turn ended before this call had an answer. What it was to do may have been done all the same.";

#[derive(Default)]
struct Reader {
  asked_for: Option<String>,
  before: Option<Tokens>,
  /// By programs that were cut off. The one after them does not count it.
  spent_besides: Tokens,
  context_window: Option<u64>,
  named: Option<String>,
  /// Each program counts its items from 0.
  programs_before: u32,
  in_text: bool,
  open: Vec<String>,
  calls_done: u64,
  trouble: Option<String>,
  repeats: u32,
  end: Option<Result<(), String>>,
}

impl Reader {
  fn of_the_next_program(self, conversation: Option<String>, spent_besides: Tokens) -> Self {
    Self {
      asked_for: conversation,
      before: self.before,
      spent_besides: self.spent_besides.and(spent_besides),
      context_window: self.context_window,
      programs_before: self.programs_before + 1,
      ..Self::default()
    }
  }

  fn numbered(&self, mut call: Call) -> Call {
    if self.programs_before > 0 {
      call.id = format!("{}.{}", call.id, self.programs_before);
    }
    call
  }

  fn read(&mut self, line: &str) -> Result<Vec<Step>, AgentError> {
    let value = serde_json::from_str::<Value>(line).unwrap_or_default();
    if !value["type"].is_string() {
      tracing::debug!(length = line.len(), "skipped a line of Codex that is not an event");
      return Ok(Vec::new());
    }
    let kind = [&value["type"], &value["item"]["type"]].map(|kind| kind.as_str().unwrap_or_default().to_owned());
    let line = serde_json::from_value(value).map_err(|error| {
      let (event, why) = (kind.join(" "), shortened(&error.to_string()));
      AgentError::Failed(told!("codex.not_understood", event, why))
    })?;
    if !matches!(line, Line::Trouble { .. }) {
      self.repeats = 0;
    }
    if let Line::Completed {
      item: Item::McpToolCall(_),
    } = &line
    {
      self.calls_done += 1;
    }
    let mut steps = Vec::new();
    match line {
      Line::Named { thread_id } => {
        if self.asked_for.as_ref().is_some_and(|asked_for| *asked_for != thread_id) {
          return Err(lost());
        }
        self.named = Some(thread_id);
      }
      // By now the conversation is on the disk, also if Codex is ended the next moment.
      Line::Begun => steps.extend(self.named.take().map(Step::Session)),
      Line::Started { item } | Line::Completed { item } if is_own(&item) => {
        let tool = name(&item).unwrap_or(&kind[1]);
        return Err(AgentError::Failed(told!("codex.other_tool", tool)));
      }
      Line::Started {
        item: Item::McpToolCall(call),
      } if is_ours(&call) => {
        let call = self.numbered(call);
        self.open.push(call.id.clone());
        steps.push(self.call(&call));
      }
      Line::Completed {
        item: Item::McpToolCall(call),
      } if is_ours(&call) => {
        let call = self.numbered(call);
        match self.open.iter().position(|open| *open == call.id) {
          Some(place) => {
            self.open.remove(place);
          }
          None => steps.push(self.call(&call)),
        }
        steps.push(answer(call));
      }
      Line::Completed {
        item: Item::Reasoning { text: Some(text) },
      } if !text.trim().is_empty() => steps.push(Step::Thought(text)),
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
          let spent = now.without(before).and(self.spent_besides);
          Step::Usage(Usage {
            input: spent.input_tokens,
            cached_input: spent.cached_input_tokens,
            output: spent.output_tokens,
            context_window: self.context_window,
          })
        }));
        self.end = Some(Ok(()));
      }
      Line::Failed { error } => {
        check_network(&error.message)?;
        self.end = Some(Err(error.message));
      }
      Line::Trouble { message } => {
        check_network(&message)?;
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

  // Codex counts the times it asks again and leaves out the first attempt.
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

fn is_own(item: &Item) -> bool {
  match item {
    Item::CommandExecution | Item::FileChange | Item::CollabToolCall | Item::SubAgentActivity | Item::HookPrompt => {
      true
    }
    Item::McpToolCall(call) => call.server != ToolAccess::SERVER && !call.is_look(),
    Item::AgentMessage { .. } | Item::Reasoning { .. } | Item::Other => false,
  }
}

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
  let content = || call.result.iter().flat_map(|output| &output.content);
  let answer = match &call.error {
    Some(error) => ToolAnswer::failed(error.message.clone()),
    None => ToolAnswer {
      text: content()
        .filter_map(|block| block["text"].as_str())
        .collect::<Vec<_>>()
        .join("\n"),
      images: content()
        .filter_map(|block| picture(&block["mimeType"], &block["data"]))
        .collect(),
      failed: call.status != "completed",
    },
  };
  Step::ToolResult { id: call.id, answer }
}

#[cfg(test)]
mod tests {
  use std::fs::{self, File};
  use std::io::Write as _;
  use std::pin::pin;
  use std::sync::Mutex;

  use futures_util::poll;
  use serde_json::json;
  use tokio::sync::mpsc;

  use super::*;
  use crate::agent::{Letters, Mail};
  use crate::event::Event;
  use crate::tools::{ToolDefinition, Toolbox};

  struct NoTools;

  impl Toolbox for NoTools {
    fn definitions(&self) -> Vec<ToolDefinition> {
      Vec::new()
    }

    fn call<'a>(&'a self, _: &'a str, _: ToolCall) -> BoxFuture<'a, ToolAnswer> {
      Box::pin(async { ToolAnswer::failed("no") })
    }
  }

  struct Asked {
    events: Mutex<mpsc::Receiver<Event>>,
    knew: Arc<Mutex<Vec<Option<u64>>>>,
  }

  impl Letters for Asked {
    fn is_empty(&self) -> bool {
      true
    }

    fn give(&self) -> BoxFuture<'_, Vec<Meanwhile>> {
      Box::pin(async { Vec::new() })
    }

    fn can_make_room(&self) -> bool {
      true
    }

    fn wants_room(&self, _: Fullness) -> BoxFuture<'_, bool> {
      let told = self.events.lock().unwrap().try_recv().ok();
      let knew = match told {
        Some(Event::Step(Step::Context(tokens))) => Some(tokens),
        _ => None,
      };
      self.knew.lock().unwrap().push(knew);
      Box::pin(async { true })
    }
  }

  #[tokio::test]
  async fn codex_is_asked_for_room_only_once_its_last_request_is_counted() {
    const ID: &str = "01a2adca-aa23-7563-b090-6ad8a0a9f3a1";
    let home = tempfile::tempdir().unwrap();
    let sessions = home.path().join("sessions");
    fs::create_dir_all(&sessions).unwrap();
    let file = sessions.join(format!("rollout-{ID}.jsonl"));
    let counted = |total: u64| json!({"input_tokens": total, "output_tokens": 0, "total_tokens": total});
    let before = json!({"type": "event_msg", "payload": {"type": "token_count", "info": {
      "total_token_usage": counted(850), "last_token_usage": counted(850), "model_context_window": 1000,
    }}});
    let call = json!({"type": "response_item", "payload": {
      "type": "function_call", "name": "hold", "arguments": "{}", "call_id": "1",
    }});
    fs::write(&file, format!("{before}\n{call}\n")).unwrap();
    let mut written = Written {
      home: Some(home.path().into()),
      session: Some(ID.into()),
      message: String::new(),
      record: None,
      look: None,
      told: Some(850),
      told_summaries: 0,
      counts_too_late: false,
    };
    written.look().await;
    assert!(!written.record.as_ref().unwrap().has_counted_the_call());

    let (events, told) = mpsc::channel(8);
    let knew = Arc::<Mutex<Vec<_>>>::default();
    let steps = Steps {
      events,
      renewed: None,
      mail: Mail::new(Asked {
        events: Mutex::new(told),
        knew: knew.clone(),
      }),
      last_looks: mpsc::unbounded_channel().0,
    };
    let calls = Calls::of(Arc::new(NoTools), calls::LINE_WAIT, Mail::default());
    {
      let mut asks = pin!(between_steps(&calls, &mut written, &steps, Some(1_000)));
      assert!(poll!(&mut asks).is_pending());
      assert!(knew.lock().unwrap().is_empty());
      let count = json!({"type": "token_usage_record", "payload": {"usage": counted(920)}});
      let mut file = File::options().append(true).open(&file).unwrap();
      writeln!(file, "{count}").unwrap();
      let (_, room) = asks.await.unwrap();
      assert!(room == Room::IsWanted);
    }
    assert_eq!(*knew.lock().unwrap(), [Some(920)]);
  }
}
