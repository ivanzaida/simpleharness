use std::collections::HashSet;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use simpleharness_link::settings::KeptSecret;
use tokio::task::spawn_blocking;

use crate::conversation::Cover;
use crate::hidden::Hidden;
use crate::secret::Secret;
use crate::settings::SettingsStore;
use crate::settings::secrets::is_same_name;
use crate::tasks::now;

/// A person may have to unlock the store of the system first, and a text comes in many pieces.
const LOOKS_AGAIN_AFTER: Duration = Duration::from_secs(1);

/// Without settings there are none.
#[derive(Clone, Default)]
pub struct Secrets {
  /// The project of the chat, also where it works in a worktree or a helper has one of its own.
  of: Option<(Arc<SettingsStore>, String)>,
  hidden: Hidden,
  /// The chat and what is saved go by these. What no command has had an agent still reads in a file as it is.
  whole: Hidden,
}

/// After a start the runner knows no secret until a command has used it, and one can be older in the chat than in the
/// settings.
pub struct Covers {
  secrets: Secrets,
  known: Mutex<HashSet<String>>,
  last_read: Mutex<Option<LastRead>>,
}

struct LastRead {
  count_of_hidden: u64,
  failed_at: Option<Instant>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Named {
  /// By this it is known again: a secret that is added later under the same name is another one.
  pub id: String,
  pub name: String,
}

impl Secrets {
  pub fn new(settings: Arc<SettingsStore>, project: &str, hidden: Hidden) -> Self {
    Self {
      of: Some((settings, project.into())),
      hidden,
      whole: Hidden::default(),
    }
  }

  pub fn hidden(&self) -> &Hidden {
    &self.hidden
  }

  pub fn all(&self) -> Vec<KeptSecret> {
    let Some((settings, project)) = &self.of else {
      return Vec::new();
    };
    settings.now().secrets_of(project).into_iter().cloned().collect()
  }

  pub fn count_of_hidden(&self) -> Option<u64> {
    let (settings, project) = self.of.as_ref()?;
    Some(settings.count_of_hidden(project))
  }

  pub fn has(&self, name: &str) -> bool {
    self.all().iter().any(|secret| is_same_name(&secret.name, name))
  }

  /// Also those of every project that have the name of one of this project.
  fn of_project(&self) -> Vec<KeptSecret> {
    let Some((settings, project)) = &self.of else {
      return Vec::new();
    };
    let mut secrets = settings.now().secrets.clone();
    secrets.retain(|secret| secret.project.as_ref().is_none_or(|its| its == project));
    secrets
  }

  /// All that a command of this project can have used, and none counts as used by it. It blocks. `known` has the keys of those
  /// that are hidden already.
  fn hide_all(&self, known: &mut HashSet<String>) -> Result<(), String> {
    let Some((settings, _)) = &self.of else {
      return Ok(());
    };
    let mut failed = None;
    for secret in self.of_project() {
      if known.contains(&secret.key) {
        continue;
      }
      match settings.value_of(&secret.id) {
        Ok(value) => {
          self.whole.add_any(&value);
          known.insert(secret.key.clone());
        }
        // The person has just removed it.
        Err(why) if why.key == "secret.gone" => {}
        Err(why) => {
          let why = why.whole().sentence;
          failed.get_or_insert(format!(
            "Nothing can be told of the chat, for a secret in it could not be hidden. {why}"
          ));
        }
      }
    }
    failed.map_or(Ok(()), Err)
  }

  /// It blocks.
  fn count_as_used_if_in(&self, text: &str) -> Result<(), String> {
    let Some((settings, _)) = &self.of else {
      return Ok(());
    };
    for secret in self.of_project() {
      let value = match settings.value_of(&secret.id) {
        Ok(value) => value,
        // The person has just removed it.
        Err(why) if why.key == "secret.gone" => continue,
        Err(why) => return Err(why.whole().sentence),
      };
      let alone = Hidden::default();
      alone.add_any(&value);
      if alone.finds_something(text) {
        self.hidden.add_any(&value);
      }
    }
    Ok(())
  }

  /// Each once, in the order in which they are named.
  pub fn find(&self, names: &[String]) -> Result<Vec<Named>, String> {
    let all = self.all();
    let mut found: Vec<Named> = Vec::new();
    for name in names {
      let Some(secret) = all.iter().find(|secret| is_same_name(&secret.name, name)) else {
        return Err(missing(name, &all));
      };
      if found.iter().all(|other| other.id != secret.id) {
        found.push(Named {
          id: secret.id.clone(),
          name: secret.name.clone(),
        });
      }
    }
    Ok(found)
  }

  /// Only for a command that the person has allowed to have them, right before it begins.
  pub async fn take(&self, wanted: Vec<Named>) -> Result<Vec<(String, Secret)>, String> {
    if wanted.is_empty() {
      return Ok(Vec::new());
    }
    let Some((settings, _)) = self.of.clone() else {
      return Err("There are no secrets here.".into());
    };
    let (hidden, whole) = (self.hidden.clone(), self.whole.clone());
    let taken = spawn_blocking(move || {
      let take = |Named { id, name }: &Named| {
        let value = settings.value_of(id).map_err(|why| why.whole().sentence)?;
        hidden.add_any(&value);
        whole.add_any(&value);
        Ok((name.clone(), value))
      };
      let taken = wanted.iter().map(take).collect::<Result<Vec<_>, String>>()?;
      settings.have_been_used(wanted.into_iter().map(|secret| secret.id).collect(), now());
      Ok(taken)
    });
    taken
      .await
      .unwrap_or_else(|_| Err("A fault in simpleharness kept it from reading a secret. Tell the user.".into()))
  }
}

impl Covers {
  pub fn of(secrets: Secrets) -> Arc<Self> {
    Arc::new(Self {
      secrets,
      known: Mutex::default(),
      last_read: Mutex::default(),
    })
  }

  pub fn whole(&self) -> &Hidden {
    &self.secrets.whole
  }

  pub fn count_of_hidden(&self) -> Option<u64> {
    self.secrets.count_of_hidden()
  }

  /// If one cannot be read, the others are hidden all the same.
  pub async fn renew(self: &Arc<Self>) {
    let last_read = || self.last_read.lock().unwrap_or_else(PoisonError::into_inner);
    let Some(count_of_hidden) = self.count_of_hidden() else {
      return;
    };
    let is_read = last_read().as_ref().is_some_and(|last| {
      let waits = last.failed_at.is_none_or(|at| at.elapsed() < LOOKS_AGAIN_AFTER);
      last.count_of_hidden == count_of_hidden && waits
    });
    if is_read {
      return;
    }
    let failed = self.read().await.err();
    let mut last_read = last_read();
    if let Some(why) = &failed
      && last_read.as_ref().is_none_or(|last| last.failed_at.is_none())
    {
      tracing::warn!(why, "what an agent writes can show a secret");
    }
    *last_read = Some(LastRead {
      count_of_hidden,
      failed_at: failed.map(|_| Instant::now()),
    });
  }

  async fn read(self: &Arc<Self>) -> Result<(), String> {
    let covers = self.clone();
    let read = spawn_blocking(move || {
      let mut known = covers.known.lock().unwrap_or_else(PoisonError::into_inner);
      covers.secrets.hide_all(&mut known)
    });
    read.await.unwrap_or_else(|_| {
      Err("A fault in simpleharness kept it from reading the secrets to hide. Tell the user.".into())
    })
  }

  /// A command gets the text as it is, so what it shows, keeps or runs hides the secrets in there as if it had used them.
  pub async fn are_given_in(self: &Arc<Self>, text: &str) -> Result<(), String> {
    self.read().await?;
    if !self.whole().finds_something(text) {
      return Ok(());
    }
    let (secrets, text) = (self.secrets.clone(), text.to_owned());
    let counted = spawn_blocking(move || secrets.count_as_used_if_in(&text));
    counted.await.unwrap_or_else(|_| {
      Err("A fault in simpleharness kept it from reading the secrets to hide. Tell the user.".into())
    })
  }

  pub async fn cover(self: &Arc<Self>) -> Result<Cover, String> {
    self.read().await?;
    let hidden = self.whole().clone();
    Ok(Arc::new(move |text| hidden.text(text)))
  }
}

fn missing(name: &str, all: &[KeptSecret]) -> String {
  let name = crate::tools::path::shortened(name);
  let there = match all {
    [] => "There are none for this project.".into(),
    all => {
      let names: Vec<_> = all.iter().map(|secret| format!("`{}`", secret.name)).collect();
      format!("There are {}.", names.join(", "))
    }
  };
  format!(
    "There is no secret `{name}`. {there} Only the user can add one, in the settings of the project under \"Secrets\". Ask them to, \
     and never ask for its value in the chat."
  )
}
