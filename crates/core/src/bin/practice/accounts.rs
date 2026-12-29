use std::sync::Arc;
use std::time::Duration;

use futures_util::future::BoxFuture;
use simpleharness_core::agent::search::{Found, Query, SearchError};
use simpleharness_core::agent::{
  Agent, AgentError, Browser, Look, Model, Ran, SIGHT_OF_CLAUDE, Source, Standing, Steps, Turn,
};
use simpleharness_core::event::Step;
use simpleharness_core::hands::Largest;
use simpleharness_core::keys::Keys;
use simpleharness_core::mcp::SignIn;
use simpleharness_core::process::ProcessError;
use simpleharness_core::settings::{Account, AgentKind, SettingsError, SettingsStore};
use simpleharness_core::work::room::Agents;
use simpleharness_link::agent::Quota;
use simpleharness_link::told;
use tokio::time::sleep;

use super::keys::MemoryKeys;
use super::models;
use super::place::{Memory, Place};
use super::scene::{Scene, unique};
use super::site::{self, Site};
use super::told::{Told, first_word, in_short, keep, last_said, picked, repeated, wants_next, wants_plan};
use super::{usage, words};

const WRONG: &str = "wrong";

fn failed(why: String) -> AgentError {
  AgentError::Failed(told::Told::said(why))
}

pub struct Practising {
  pub place: Place,
  pub site: Site,
  pub keys: Arc<dyn Keys>,
}

impl Agents for Practising {
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let account = settings.now().account(account).cloned();
    Box::pin(async {
      let gone = || SettingsError::Refused(told!("account.gone"));
      let agent: Arc<dyn Agent> = Arc::new(Actor {
        account: account.ok_or_else(gone)?,
        place: self.place.clone(),
        site: self.site.clone(),
        keys: self.keys.clone(),
        browser,
      });
      Ok(agent)
    })
  }
}

struct Actor {
  account: Account,
  place: Place,
  site: Site,
  keys: Arc<dyn Keys>,
  browser: Browser,
}

impl Actor {
  fn name(&self) -> &str {
    self.account.agent.name()
  }

  fn check(&self) -> Result<(), AgentError> {
    let signed_out = |agent, command| AgentError::SignedOut { agent, command };
    let is_signed_in = |own_folder: bool| !own_folder || self.place.is_signed_in(&self.account.id);
    match &self.account.agent {
      AgentKind::ClaudeCode { own_folder } if !is_signed_in(*own_folder) => {
        Err(signed_out("Claude Code", "claude auth login"))
      }
      AgentKind::Codex { .. } if !self.place.has_codex() => {
        let program = "codex".into();
        Err(ProcessError::NotFound { program }.into())
      }
      AgentKind::Codex { own_folder } if !is_signed_in(*own_folder) => Err(signed_out("Codex", "codex login")),
      AgentKind::Api { name, address, .. } => {
        if address.as_str().contains(WRONG) {
          return Err(failed(format!("{name} cannot be reached at {address}.")));
        }
        match self.has_good_key(address.scheme()) {
          true => Ok(()),
          false => Err(AgentError::KeyRefused { provider: name.clone() }),
        }
      }
      AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => Ok(()),
    }
  }

  /// A key that is in the settings and not in the memory was typed in before the runner was started again, and counts
  /// as good.
  fn has_good_key(&self, scheme: &str) -> bool {
    let Some(name) = &self.account.key else {
      return scheme != "https";
    };
    let key = self.keys.read(name).ok().flatten();
    key.is_none_or(|key| !key.reveal().contains(WRONG))
  }

  async fn work(&self, turn: &Turn, steps: &Steps) -> Result<(), AgentError> {
    self.check()?;
    let lost = || AgentError::SessionLost {
      agent: self.name().into(),
    };
    let (session, before) = match &turn.session {
      Some(session) => (session.clone(), self.place.recall(session).ok_or_else(lost)?),
      None => (unique(), Memory::default()),
    };
    if let Some(keep) = keep(&turn.prompt).filter(|_| turn.leaves_no_trace) {
      let window = models::window(&self.account.agent, turn.model.as_deref());
      let mut scene = Scene::new(self.name(), &self.place, &self.site, steps, turn, &before, window);
      words::write_memory(&mut scene, keep, &before.word).await?;
      scene.end().await;
      return Ok(());
    }
    if turn.leaves_no_trace && wants_next(&turn.prompt) {
      let mut scene = Scene::new(self.name(), &self.place, &self.site, steps, turn, &before, 0);
      words::suggest(&mut scene, &before.word).await;
      scene.end().await;
      return Ok(());
    }
    if turn.leaves_no_trace {
      let mut scene = Scene::new(self.name(), &self.place, &self.site, steps, turn, &before, 0);
      if scene.has("judge") {
        words::judge(&mut scene, &turn.prompt).await;
        scene.end().await;
        return Ok(());
      }
    }
    let told = Told::of(&turn.prompt);
    let word = match told.messages.last().copied().or(told.memory.and_then(last_said)) {
      Some(message) => first_word(message),
      None => before.word.clone(),
    };
    let window = models::window(&self.account.agent, turn.model.as_deref());
    let mut memory = Memory {
      word: word.clone(),
      ..before
    };
    // Before anything is done, so that it knows what it was at if this turn is cut off.
    self.remember(&session, &memory)?;
    steps.send(Step::Session(session.clone())).await;

    let mut scene = Scene::new(self.name(), &self.place, &self.site, steps, turn, &memory, window);
    if let Some(memory) = told.memory {
      let known = format!(
        "Of what was before I have only the memory of this chat:\n\n{}",
        repeated(memory)
      );
      scene.say(&known).await;
    }
    if let Some(said) = told.before {
      let known = format!("I know what was said here while I was away:\n\n{}", repeated(said));
      scene.say(&known).await;
    }
    match turn.images.len() {
      0 => {}
      1 => scene.say("I got a picture with it.").await,
      count => scene.say(&format!("I got {count} pictures with it.")).await,
    }
    if told.is_begun {
      scene.say("I go on where this was cut off.").await;
    }
    let done = match told.by_app {
      Some(by_app) if told.messages.is_empty() && !told.is_begun => words::go_on(&word, &mut scene, by_app).await,
      by_app => {
        if let Some(by_app) = by_app {
          let short = in_short(by_app);
          scene.say(&format!("The app has told me this:\n\n{short}")).await;
        }
        match told.messages[..] {
          [] => words::act(&word, &mut scene, told.is_begun).await,
          [message] => does(message, &mut scene, told.is_begun).await,
          ref all => {
            let count = all.len();
            let said = format!("I got {count} messages together, and do one after the other.");
            scene.say(&said).await;
            let mut done = Ok(());
            for message in all {
              if done.is_ok() {
                done = does(message, &mut scene, told.is_begun).await;
              }
            }
            done
          }
        }
      }
    };
    memory.tokens = scene.end().await;
    self.remember(&session, &memory)?;
    done
  }

  fn remember(&self, session: &str, memory: &Memory) -> Result<(), AgentError> {
    let kept = self.place.remember(session, memory);
    kept.map_err(|error| failed(format!("The conversation of {} is not saved: {error}.", self.name())))
  }
}

async fn does(message: &str, scene: &mut Scene<'_>, goes_on: bool) -> Result<(), AgentError> {
  let word = first_word(message);
  match picked(message) {
    Some(_) if wants_plan(message) => words::plan_first(&word, scene, goes_on).await,
    Some(picked) => {
      let said = format!("This is what I was told with it:\n\n{}", repeated(picked));
      scene.say(&said).await;
      Ok(())
    }
    None => words::act(&word, scene, goes_on).await,
  }
}

impl Agent for Actor {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    Box::pin(async move { self.work(&turn, &steps).await.map(|()| Ran::default()) })
  }

  fn look(&self) -> BoxFuture<'_, Look> {
    let version = match &self.account.agent {
      AgentKind::ClaudeCode { .. } => Some("2.1.312"),
      AgentKind::Codex { .. } if self.place.has_codex() => Some("0.164.0"),
      AgentKind::Codex { .. } | AgentKind::Api { .. } => None,
    };
    Box::pin(async move {
      Look {
        version: version.map(Into::into),
        standing: self.standing().await,
      }
    })
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async {
      self.check()?;
      let account = &self.account.name;
      let plan = match (&self.account.agent, account.as_str()) {
        // A key has no name and no plan.
        (AgentKind::Api { .. }, _) => return Ok(Standing::default()),
        (AgentKind::ClaudeCode { .. }, "Personal") => "Max",
        (AgentKind::ClaudeCode { .. }, _) => "Team",
        (AgentKind::Codex { .. }, _) => "Plus",
      };
      let mailbox = account.to_lowercase().replace(' ', ".");
      Ok(Standing {
        name: Some(format!("{mailbox}@practice.example")),
        plan: Some(plan.into()),
      })
    })
  }

  fn sight(&self, _: Option<&str>) -> Option<Largest> {
    match self.account.agent {
      AgentKind::Api { images: false, .. } => None,
      _ => Some(SIGHT_OF_CLAUDE),
    }
  }

  fn takes_messages(&self) -> bool {
    true
  }

  fn source_of_usage(&self) -> Source {
    match &self.account.agent {
      agent if !usage::is_told(agent) => Source::Nobody,
      AgentKind::Api { .. } => Source::Server,
      AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => Source::Program,
    }
  }

  fn usage(&self) -> BoxFuture<'_, Result<Option<Quota>, AgentError>> {
    Box::pin(async {
      // Long enough to see in the window that it is asked.
      sleep(Duration::from_secs(1)).await;
      self.check().map(|()| Some(usage::of(&self.account)))
    })
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(async { self.check().map(|()| models::of(&self.account.agent)) })
  }

  fn search<'a>(&'a self, query: &'a Query) -> BoxFuture<'a, Result<Found, SearchError>> {
    Box::pin(async {
      self.check()?;
      Ok(site::search(query))
    })
  }

  /// Goes the way of the MCP servers, for the page of an account would have to be on the web. What it brings is thrown
  /// away; that it came to its end is what counts.
  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async {
      match self.check() {
        Ok(()) | Err(AgentError::SignedOut { .. }) => {}
        Err(error) => return Err(error),
      }
      if let AgentKind::Api { .. } = self.account.agent {
        return Err(AgentError::Failed(told!("agent.has_no_sign_in")));
      }
      let server = self.site.account(&self.account.id);
      let sign_in = SignIn::new(self.account.agent.name(), server, None, Arc::new(MemoryKeys::default()));
      let done = sign_in.begin(None, &self.browser).await;
      done.map_err(|error| AgentError::Failed(error.told()))?;
      let kept = self.place.sign_in(&self.account.id);
      kept.map_err(|error| failed(format!("The sign-in is not saved: {error}.")))
    })
  }
}
