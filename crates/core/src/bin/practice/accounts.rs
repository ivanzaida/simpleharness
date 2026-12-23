//! The agents. Each account of the settings has one of these, whichever agent it is of, also one that is added later.
//!
//! Nothing here looks for a program, a sign-in or a server of anybody. Whether an account works is made up from what the
//! settings say of it and from what [`Place`] remembers.

use std::sync::Arc;

use futures_util::future::BoxFuture;
use simpleharness_core::agent::{Agent, AgentError, Browser, Model, Ran, Standing, Steps, Turn};
use simpleharness_core::event::Step;
use simpleharness_core::keys::Keys;
use simpleharness_core::mcp::SignIn;
use simpleharness_core::process::ProcessError;
use simpleharness_core::settings::{Account, AgentKind, SettingsError, SettingsStore};
use simpleharness_core::work::room::Agents;

use super::keys::MemoryKeys;
use super::models;
use super::place::{Memory, Place};
use super::scene::{Scene, unique};
use super::site::Site;
use super::told::{Told, first_word, repeated};
use super::words;

/// A key or an address with this in it is a wrong one.
const WRONG: &str = "wrong";

pub struct Practising {
  pub place: Place,
  pub site: Site,
  /// Those that somebody has typed in here.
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
      let gone = || SettingsError::Refused("This account is no longer there.".into());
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

/// One account. It knows by heart what to say.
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

  /// Fails like a real one would with an account that cannot be used.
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
          return Err(AgentError::Failed(format!("{name} cannot be reached at {address}.")));
        }
        match self.has_good_key(address.scheme()) {
          true => Ok(()),
          false => Err(AgentError::KeyRefused { provider: name.clone() }),
        }
      }
      AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. } => Ok(()),
    }
  }

  /// An API on the web wants a key, one in the house does not. A key that is in the settings and not in the memory was
  /// typed in before the runner was started again, and counts as a good one.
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
    let told = Told::of(&turn.prompt);
    let word = told.message.map_or_else(|| before.word.clone(), first_word);
    let window = models::window(&self.account.agent, turn.model.as_deref());
    let mut memory = Memory {
      word: word.clone(),
      ..before
    };
    // Before anything is done, so that it knows what it was at if this turn is cut off.
    self.remember(&session, &memory)?;
    steps.send(Step::Session(session.clone())).await;

    let mut scene = Scene::new(self.name(), &self.place, steps, turn, &memory, window);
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
    let done = words::act(&word, &mut scene, told.is_begun).await;
    memory.tokens = scene.end().await;
    self.remember(&session, &memory)?;
    done
  }

  fn remember(&self, session: &str, memory: &Memory) -> Result<(), AgentError> {
    let kept = self.place.remember(session, memory);
    kept.map_err(|error| AgentError::Failed(format!("The conversation of {} is not saved: {error}.", self.name())))
  }
}

impl Agent for Actor {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    Box::pin(async move { self.work(&turn, &steps).await.map(|()| Ran::default()) })
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    Box::pin(async {
      self.check()?;
      let account = &self.account.name;
      let (plan, version) = match (&self.account.agent, account.as_str()) {
        // A key has no name and no plan, and an API no version.
        (AgentKind::Api { .. }, _) => return Ok(Standing::default()),
        (AgentKind::ClaudeCode { .. }, "Personal") => ("Max", "2.1.312"),
        (AgentKind::ClaudeCode { .. }, _) => ("Team", "2.1.312"),
        (AgentKind::Codex { .. }, _) => ("Plus", "0.164.0"),
      };
      let mailbox = account.to_lowercase().replace(' ', ".");
      Ok(Standing {
        name: Some(format!("{mailbox}@practice.example")),
        plan: Some(plan.into()),
        version: Some(version.into()),
      })
    })
  }

  fn models(&self) -> BoxFuture<'_, Result<Vec<Model>, AgentError>> {
    Box::pin(async { self.check().map(|()| models::of(&self.account.agent)) })
  }

  /// Shows a page of our own site. That is only possible on the way of the MCP servers, for the page of an account has to
  /// be on the web. What it brings is thrown away; that it came to its end is what counts.
  fn sign_in(&self) -> BoxFuture<'_, Result<(), AgentError>> {
    Box::pin(async {
      match self.check() {
        Ok(()) | Err(AgentError::SignedOut { .. }) => {}
        Err(error) => return Err(error),
      }
      if let AgentKind::Api { .. } = self.account.agent {
        return Err(AgentError::Failed("This account has a key and no sign-in.".into()));
      }
      let server = self.site.account(&self.account.id);
      let sign_in = SignIn::new(server, None, Arc::new(MemoryKeys::default()));
      let done = sign_in.begin(None, &self.browser).await;
      done.map_err(|error| AgentError::Failed(error.to_string()))?;
      let kept = self.place.sign_in(&self.account.id);
      kept.map_err(|error| AgentError::Failed(format!("The sign-in is not saved: {error}.")))
    })
  }
}
