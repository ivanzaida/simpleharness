//! The accounts of the person, each an agent that can be asked.

use std::path::{Path, PathBuf};
use std::sync::Arc;

use url::Url;

use crate::agent::{Agent, Browser, ChatApi, ClaudeCode, Codex};
use crate::keys::unique;
use crate::secret::Secret;
use crate::settings::edit::{Edit, chosen, is_same_name, is_web, named};
use crate::settings::{Account, AgentKind, NewAccount, SettingsError, Typed, refused};
use crate::store::Store;

/// The agent of an account. `folder` is the account's own, if it has one, and `data` the runner's; `browser` is where the
/// person signs in to it, and `sessions` where our own loop keeps its conversations.
pub(crate) fn agent(
  account: &Account,
  folder: Option<PathBuf>,
  data: &Path,
  key: Option<Secret>,
  browser: Browser,
  sessions: Arc<Store>,
) -> Arc<dyn Agent> {
  match &account.agent {
    AgentKind::ClaudeCode { .. } => Arc::new(ClaudeCode::new(folder, data).with_browser(browser)),
    AgentKind::Codex { .. } => Arc::new(Codex::new(folder, data).with_browser(browser)),
    AgentKind::Api { name, address, images } => {
      let key = key.unwrap_or_else(|| Secret::new(""));
      let api = ChatApi::new(name, address.as_str(), key).with_sight(*images);
      Arc::new(api.with_sessions(sessions))
    }
  }
}

/// Whether `add_account` can have made this id: `codex-0123456789abcdef`. It is the name of the account's own folder, and
/// a folder with such a name that belongs to no account is removed.
pub(crate) fn is_id(id: &str) -> bool {
  let is_mark = |mark: &str| mark.len() == 16 && mark.bytes().all(|byte| matches!(byte, b'0'..=b'9' | b'a'..=b'f'));
  let is_kind = |kind: &str| !kind.is_empty() && kind.bytes().all(|byte| byte.is_ascii_lowercase() || byte == b'-');
  id.rsplit_once('-')
    .is_some_and(|(kind, mark)| is_kind(kind) && is_mark(mark))
}

impl Edit {
  pub(crate) fn account(&mut self, id: &str) -> Result<&mut Account, SettingsError> {
    self.has_account(Some(id))?;
    let account = self.settings.accounts.iter_mut().find(|account| account.id == id);
    account.map_or_else(|| refused("This account is no longer there."), Ok)
  }

  /// Gives back its id.
  pub(crate) fn add_account(&mut self, new: NewAccount) -> Result<String, SettingsError> {
    let mut agent = new.agent;
    let kind = match &mut agent {
      AgentKind::ClaudeCode { .. } => "claude-code",
      AgentKind::Codex { .. } => "codex",
      AgentKind::Api { name, address, .. } => {
        *name = named(name)?;
        is_api(address)?;
        "api"
      }
    };
    let accounts = &self.settings.accounts;
    let ours = [
      AgentKind::ClaudeCode { own_folder: false },
      AgentKind::Codex { own_folder: false },
    ];
    let mut known = accounts.iter().map(|account| &account.agent).chain(&ours);
    let known = known.find(|known| is_same_name(known.name(), agent.name()));
    if let AgentKind::Api { name, address, images } = &mut agent
      && let Some(known) = known
    {
      match known {
        AgentKind::Api {
          name: its_name,
          address: its_address,
          images: its_images,
        } if its_address == address && its_images == images => name.clone_from(its_name),
        AgentKind::Api { address, .. } => {
          return refused(format!(
            "There is an API `{name}` already, with the address {address} or other settings. Take another name."
          ));
        }
        _ => return refused(format!("`{name}` is an agent of its own. Take another name.")),
      }
    }

    let here = |agent: &AgentKind| !agent.has_own_folder() && !matches!(agent, AgentKind::Api { .. });
    if here(&agent)
      && let Some(other) = accounts.iter().find(|other| other.agent == agent)
    {
      let (agent, other) = (agent.name(), &other.name);
      return refused(format!(
        "The sign-in of {agent} on this computer is in the list already, as `{other}`."
      ));
    }
    if new.key.is_some() && kind != "api" {
      return refused(format!("{} has a sign-in and no key.", agent.name()));
    }

    let name = self.name_for(&new.name, agent.name(), None)?;
    let id = format!("{kind}-{}", unique().map_err(SettingsError::Keys)?);
    let key = new.key.map(|key| self.lock_key(&id, &key)).transpose()?;
    self.settings.accounts.push(Account {
      id: id.clone(),
      name,
      agent,
      key,
      model: chosen(new.model),
      effort: chosen(new.effort),
    });
    Ok(id)
  }

  pub(crate) fn rename_account(&mut self, id: &str, name: &str) -> Result<(), SettingsError> {
    let agent = self.account(id)?.agent.name().to_owned();
    let name = self.name_for(name, &agent, Some(id))?;
    self.account(id)?.name = name;
    Ok(())
  }

  pub(crate) fn replace_key(&mut self, id: &str, key: Option<Typed>) -> Result<(), SettingsError> {
    let account = self.account(id)?;
    if !matches!(account.agent, AgentKind::Api { .. }) {
      return refused(format!("{} has a sign-in and no key.", account.agent.name()));
    }
    let key = key.map(|key| self.lock_key(id, &key)).transpose()?;
    self.account(id)?.key = key;
    Ok(())
  }

  pub(crate) fn move_account(&mut self, id: &str, to: usize) -> Result<(), SettingsError> {
    self.has_account(Some(id))?;
    let accounts = &mut self.settings.accounts;
    let Some(from) = accounts.iter().position(|account| account.id == id) else {
      return Ok(());
    };
    let account = accounts.remove(from);
    let is_other = |other: &Account| other.agent.name() == account.agent.name();
    let others = accounts.iter().enumerate().filter(|(_, other)| is_other(other));
    let others: Vec<_> = others.map(|(at, _)| at).collect();
    let behind_all = others.last().map_or(from, |last| last + 1);
    accounts.insert(others.get(to).copied().unwrap_or(behind_all), account);
    Ok(())
  }

  pub(crate) fn remove_account(&mut self, id: &str) -> Result<(), SettingsError> {
    self.has_account(Some(id))?;
    let settings = &mut self.settings;
    settings.accounts.retain(|account| account.id != id);
    let projects = settings.projects.iter_mut().map(|project| &mut project.start_with);
    for start_with in projects.chain([&mut settings.general.start_with]) {
      start_with.take_if(|account| account == id);
    }
    Ok(())
  }

  pub(crate) fn change_api(&mut self, api: &str, new: Url, sees: bool) -> Result<(), SettingsError> {
    is_api(&new)?;
    // The next turn would send them there.
    let keyed = self.settings.accounts.iter().filter(|account| match &account.agent {
      AgentKind::Api { name, address, .. } => name == api && address.origin() != new.origin() && account.key.is_some(),
      _ => false,
    });
    let keyed: Vec<_> = keyed.map(|account| format!("`{}`", account.name)).collect();
    if !keyed.is_empty() {
      return refused(format!(
        "{api} has keys that were typed in for another address: {}. Take them away first, and type them in again for \
         the new one.",
        keyed.join(", ")
      ));
    }
    let mut found = false;
    for account in &mut self.settings.accounts {
      if let AgentKind::Api { name, address, images } = &mut account.agent
        && name == api
      {
        found = true;
        (*address, *images) = (new.clone(), sees);
      }
    }
    if !found {
      return refused(format!("There is no API `{api}` any more."));
    }
    Ok(())
  }

  fn lock_key(&mut self, id: &str, key: &Typed) -> Result<String, SettingsError> {
    // What is copied from a web page often has a line end behind it.
    self.lock(&format!("account/{id}"), key.reveal().trim())
  }

  /// A name that no other account of the agent has.
  fn name_for(&self, name: &str, agent: &str, id: Option<&str>) -> Result<String, SettingsError> {
    let name = named(name)?;
    let mut others = self.settings.accounts.iter().filter(|other| Some(&*other.id) != id);
    if others.any(|other| other.agent.name() == agent && is_same_name(&other.name, &name)) {
      return refused(format!(
        "{agent} has an account `{name}` already. Take another name, to tell them apart."
      ));
    }
    Ok(name)
  }
}

fn is_api(address: &Url) -> Result<(), SettingsError> {
  is_web(address)?;
  if address.query().is_some() || address.fragment().is_some() {
    return refused("Give the address only up to what comes before `/chat/completions`.");
  }
  Ok(())
}
