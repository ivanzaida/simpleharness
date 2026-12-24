use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::{fs, io};

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use simpleharness_core::agent::{Agent, Browser, ClaudeCode, Codex, Endpoint};
use simpleharness_core::browser::Options;
use simpleharness_core::secret::Secret;
use simpleharness_core::settings::{AgentKind, SettingsError, SettingsStore};
use simpleharness_core::tools::web_search::Engine;
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_core::work::usage::NOT_TWICE_WITHIN;
use simpleharness_core::work::{Means, program};
use simpleharness_link::local::Local;
use url::Url;

use super::arguments::Who;
use super::keys::MemoryKeys;
use super::model::Model;

pub const RUNNER: &str = "runner";
const CLAUDE: &str = "--claude";
const CODEX: &str = "--codex";
const ENGINE: &str = "--engine";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandIns {
  claude: Option<String>,
  codex: Option<String>,
  pub engine: Option<Url>,
}

impl StandIns {
  /// An API gets its address with its account, from [`super::window::Window::hire`].
  pub fn put(&mut self, who: Who, model: &Model) {
    let place = match who {
      Who::Claude => &mut self.claude,
      Who::Codex => &mut self.codex,
      Who::DeepSeek => return,
    };
    *place = Some(model.url.clone());
  }
}

/// A runner that is there already keeps the stand-ins that it was started with.
pub fn local(data: &Path, instead: &StandIns) -> io::Result<Local> {
  let runner = Local::new(std::env::current_exe()?, data).arg(RUNNER);
  let engine = instead.engine.as_ref().map(Url::to_string);
  let named = [
    (CLAUDE, instead.claude.clone()),
    (CODEX, instead.codex.clone()),
    (ENGINE, engine),
  ];
  let given = named.into_iter().filter_map(|(name, address)| Some((name, address?)));
  Ok(given.fold(runner, |runner, (name, address)| runner.arg(name).arg(address)))
}

pub fn run(arguments: Vec<OsString>) -> ExitCode {
  let Some((folder, instead)) = read(arguments) else {
    eprintln!("This is the runner of a proof, and only `prove` itself starts it.");
    return ExitCode::from(2);
  };
  match means(&folder, instead) {
    Ok(means) => program::run(&folder, means),
    Err(error) => {
      eprintln!("The folders of this proof cannot be made: {error}.");
      ExitCode::FAILURE
    }
  }
}

fn read(mut arguments: Vec<OsString>) -> Option<(PathBuf, StandIns)> {
  let folder = arguments.pop()?.into();
  let mut instead = StandIns::default();
  let mut words = arguments.into_iter().map(|word| word.into_string().ok());
  while let Some(name) = words.next() {
    let address = words.next()??;
    match name?.as_str() {
      CLAUDE => instead.claude = Some(address),
      CODEX => instead.codex = Some(address),
      ENGINE => instead.engine = Some(Url::parse(&address).ok()?),
      _ => return None,
    }
  }
  Some((folder, instead))
}

fn means(data: &Path, instead: StandIns) -> io::Result<Means> {
  let folder = |name: &str| {
    let folder = data.join("proof").join(name);
    fs::create_dir_all(&folder).map(|()| folder)
  };
  let agents = Scripted {
    claude: instead.claude.map(at),
    codex: instead.codex.map(at),
    data: data.into(),
    // With an empty one they are signed out. Codex does not start if it is not there.
    account: folder("account")?,
  };
  Ok(Means {
    keys: Arc::new(MemoryKeys::default()),
    // Not the person's own, for their skills are in there.
    home: Some(folder("home")?),
    agents: Arc::new(agents),
    browser: Options {
      profiles: folder("browser")?,
      ..Options::default()
    },
    engine: instead.engine.map_or_else(Engine::google, |address| Engine {
      name: "the search engine of this proof".into(),
      address,
      asks_first: None,
      nothing: vec!["Nothing was found".into()],
    }),
    usage_not_twice_within: NOT_TWICE_WITHIN,
  })
}

fn at(url: String) -> Endpoint {
  Endpoint {
    url,
    key: Secret::new("scripted"),
  }
}

struct Scripted {
  claude: Option<Endpoint>,
  codex: Option<Endpoint>,
  data: PathBuf,
  account: PathBuf,
}

impl Agents for Scripted {
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let own = || Some(self.account.clone());
    let now = settings.now();
    let agent: Arc<dyn Agent> = match (
      now.account(account).map(|account| &account.agent),
      &self.claude,
      &self.codex,
    ) {
      (Some(AgentKind::ClaudeCode { .. }), Some(model), _) => {
        Arc::new(ClaudeCode::new(own(), &self.data).with_endpoint(model.clone()))
      }
      (Some(AgentKind::Codex { .. }), _, Some(model)) => {
        Arc::new(Codex::new(own(), &self.data).with_endpoint(model.clone()))
      }
      _ => return OfSettings.agent(settings, account, browser),
    };
    Box::pin(async { Ok(agent) })
  }
}
