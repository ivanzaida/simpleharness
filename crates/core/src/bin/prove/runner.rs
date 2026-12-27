use std::ffi::OsString;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Arc;
use std::{fs, io};

use futures_util::future::BoxFuture;
use serde::{Deserialize, Serialize};
use simpleharness_core::agent::search::{Found, Hit, Query, SearchError, Searcher, Searchers};
use simpleharness_core::agent::{Agent, AgentError, Browser, ClaudeCode, Codex, Endpoint};
use simpleharness_core::browser::Options;
use simpleharness_core::clock::windows::WindowsClock;
use simpleharness_core::hands::Wish;
use simpleharness_core::question::Who as Asker;
use simpleharness_core::secret::Secret;
use simpleharness_core::settings::{AgentKind, SettingsError, SettingsStore};
use simpleharness_core::tools::computer::{self, Allow, Form, Named, Proof, Start};
use simpleharness_core::work::notices::Nobody;
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_core::work::usage::NOT_TWICE_WITHIN;
use simpleharness_core::work::{Means, program};
use simpleharness_link::local::Local;

use super::arguments::Who;
use super::computer::Terms;
use super::keys::MemoryKeys;
use super::model::Model;

pub const RUNNER: &str = "runner";
pub const SCREEN: &str = "screen";
const CLAUDE: &str = "--claude";
const CODEX: &str = "--codex";
const SEARCH: &str = "--search";
const COMPUTER: &str = "--computer";

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StandIns {
  claude: Option<String>,
  codex: Option<String>,
  /// Only a search for this finds something then, and nothing leaves this computer.
  pub search: Option<String>,
  pub computer: Option<Terms>,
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

  fn arguments(&self) -> io::Result<Vec<(&'static str, String)>> {
    let computer = self.computer.as_ref().map(serde_json::to_string).transpose()?;
    let named = [
      (CLAUDE, self.claude.clone()),
      (CODEX, self.codex.clone()),
      (SEARCH, self.search.clone()),
      (COMPUTER, computer),
    ];
    Ok(
      named
        .into_iter()
        .filter_map(|(name, value)| Some((name, value?)))
        .collect(),
    )
  }
}

/// A runner that is there already keeps the stand-ins that it was started with.
pub fn local(data: &Path, instead: &StandIns) -> io::Result<Local> {
  let runner = Local::new(std::env::current_exe()?, data).arg(RUNNER);
  let given = instead.arguments()?;
  Ok(
    given
      .into_iter()
      .fold(runner, |runner, (name, value)| runner.arg(name).arg(value)),
  )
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
      SEARCH => instead.search = Some(address),
      COMPUTER => instead.computer = Some(serde_json::from_str(&address).ok()?),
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
    searchers: instead
      .search
      .map(|words| Arc::new(MadeUp { words }) as Arc<dyn Searchers>),
    usage_not_twice_within: NOT_TWICE_WITHIN,
    notifier: Arc::new(Nobody),
    clock: Arc::new(WindowsClock::default()),
    git: None,
    computer: instead
      .computer
      .map_or_else(|| Ok(computer::Means::default()), computer)?,
  })
}

fn computer(terms: Terms) -> io::Result<computer::Means> {
  let usual = computer::Means::default();
  let named = Named(terms.apps);
  let allow: Arc<dyn Allow> = match terms.without_input {
    true => Arc::new(WithoutInput(named)),
    false => Arc::new(named),
  };
  let form = if terms.list { Form::List } else { Form::Script };
  let sees = terms.sees;
  Ok(computer::Means {
    // Its windows are where nobody sees them, and nothing is to be drawn on the screen for them.
    screen: match terms.without_input {
      true => Start {
        program: std::env::current_exe()?,
        arguments: vec![SCREEN.into()],
      },
      false => usual.screen,
    },
    proof: Some(Proof { allow, form, sees }),
    ..usual
  })
}

struct WithoutInput(Named);

impl Allow for WithoutInput {
  fn may<'a>(&'a self, who: &'a Asker, wish: &'a Wish) -> BoxFuture<'a, Result<(), String>> {
    match wish {
      Wish::App(_) => self.0.may(who, wish),
      Wish::MouseAndKeyboard(_) => {
        Box::pin(async { Err("In this proof nobody gets the mouse and the keyboard.".into()) })
      }
    }
  }
}

fn at(url: String) -> Endpoint {
  Endpoint {
    url,
    key: Secret::new("scripted"),
  }
}

struct MadeUp {
  words: String,
}

impl Searchers for MadeUp {
  fn best_first(&self, _: Option<&str>) -> Vec<Searcher> {
    vec![Searcher {
      account: String::new(),
      name: "the search of this proof".into(),
      asks: false,
    }]
  }

  fn is_ready<'a>(&'a self, _: &'a Searcher) -> BoxFuture<'a, Result<(), AgentError>> {
    Box::pin(async { Ok(()) })
  }

  fn search<'a>(&'a self, _: &'a Searcher, query: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    let hit = || Hit {
      title: "Comma separated values".into(),
      address: "https://formats.example/csv".into(),
      piece: "One line for each record.".into(),
    };
    let found = Found {
      hits: (query.words == self.words).then(hit).into_iter().collect(),
      said: String::new(),
    };
    Box::pin(async { Ok(found) })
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

#[cfg(test)]
mod tests {
  use simpleharness_core::hands::{App, Largest, Program};

  use super::*;

  fn read_again(computer: Option<Terms>) -> computer::Means {
    let folder = tempfile::tempdir().unwrap();
    let instead = StandIns {
      computer,
      ..StandIns::default()
    };
    let given = instead
      .arguments()
      .unwrap()
      .into_iter()
      .flat_map(|(name, value)| [name.into(), value.into()]);
    let given = given.chain([folder.path().into()]).collect();
    let (data, read) = read(given).unwrap();
    assert_eq!((&*data, &read), (folder.path(), &instead));
    means(&data, read).unwrap().computer
  }

  #[test]
  fn prove_gives_its_runner_the_tool_for_apps_only_on_its_terms() {
    assert!(read_again(None).proof.is_none());
    let terms = |without_input| Terms {
      apps: vec![
        Program::File(r"C:\Windows\a form.exe".into()),
        Program::AppId("Contoso.Notes_8wekyb3d8bbwe!App".into()),
      ],
      list: true,
      sees: Some(Largest {
        side: 1300,
        pixels: 1300 * 1300,
      }),
      without_input,
    };
    let computer = read_again(Some(terms(false)));
    let proof = computer.proof.unwrap();
    assert_eq!((proof.form, proof.sees.unwrap().side), (Form::List, 1300));
    assert!(computer.screen.program.ends_with("simpleharness.exe"));
    let unseen = read_again(Some(terms(true)));
    assert_eq!(unseen.screen.arguments, [SCREEN]);
  }

  #[tokio::test]
  async fn prove_gives_nobody_the_mouse_when_it_works_without_input() {
    let app = App {
      name: "A form".into(),
      program: Program::File(r"C:\Windows\a form.exe".into()),
      signer: None,
    };
    let who = Asker {
      agent: "tester".into(),
      helper_of: None,
      helper: None,
      script: None,
    };
    let allow = WithoutInput(Named(vec![app.program.clone()]));
    let answer = allow.may(&who, &Wish::MouseAndKeyboard(app)).await;
    assert!(answer.unwrap_err().contains("nobody gets the mouse"));
  }
}
