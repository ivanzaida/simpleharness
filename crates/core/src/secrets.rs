use std::collections::HashSet;
use std::sync::Arc;

use simpleharness_link::settings::KeptSecret;

use crate::hidden::Hidden;
use crate::secret::Secret;
use crate::settings::SettingsStore;
use crate::settings::secrets::is_same_name;
use crate::tasks::now;

/// Without settings there are none.
#[derive(Clone, Default)]
pub struct Secrets {
  /// The project of the chat, also where it works in a worktree or a helper has one of its own.
  of: Option<(Arc<SettingsStore>, String)>,
  hidden: Hidden,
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

  /// All that a command of this project can have used, and none counts as used by it. It blocks. `known` has the keys of those
  /// that are hidden already.
  pub fn hide_all_in(&self, hidden: &Hidden, known: &mut HashSet<String>) -> Result<(), String> {
    let Some((settings, project)) = &self.of else {
      return Ok(());
    };
    let mut failed = None;
    for secret in &settings.now().secrets {
      let is_here = secret.project.as_ref().is_none_or(|its| its == project);
      if !is_here || known.contains(&secret.key) {
        continue;
      }
      match settings.value_of(&secret.id) {
        Ok(value) => {
          hidden.add_any(&value);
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
    let hidden = self.hidden.clone();
    let taken = tokio::task::spawn_blocking(move || {
      let take = |Named { id, name }: &Named| {
        let value = settings.value_of(id).map_err(|why| why.whole().sentence)?;
        hidden.add_any(&value);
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
