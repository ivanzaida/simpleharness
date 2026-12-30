use std::path::Path;

use simpleharness_link::approval::Mode;
use simpleharness_link::project::FolderKind;
use simpleharness_link::server::mark;
use simpleharness_link::told;
use url::{ParseError, Url};

use super::{Change, Project, ServerForm, Settings, SettingsError, Typed, refused};
use crate::agent::ToolAccess;
use crate::keys::unique;
use crate::mcp::{Server, ServerPlace, Value};
use crate::secret::Secret;

pub(crate) struct Edit {
  pub settings: Settings,
  /// Under the names that the settings have for them.
  pub secrets: Vec<(String, Secret)>,
}

impl Edit {
  /// A folder in `change` is as the disk spells it already.
  pub fn make(&mut self, change: Change, kind: FolderKind) -> Result<Option<String>, SettingsError> {
    let settings = &mut self.settings;
    match change {
      Change::StartWith(account) => {
        self.has_account(account.as_deref())?;
        self.settings.general.start_with_last = false;
        self.settings.general.start_with = account;
      }
      Change::StartWithLast { project } => match project {
        Some(folder) => {
          self.project(&folder)?.start_with_last = true;
        }
        None => {
          self.settings.general.start_with_last = true;
          self.settings.general.start_with = None;
        }
      },
      Change::Mode(mode) => settings.general.mode = mode,
      Change::Theme(theme) => settings.general.theme = theme,
      Change::Delegation(on) => settings.general.delegation = on,
      Change::SuggestNext(on) => settings.general.suggest_next = on,
      Change::Notify(notify) => settings.general.notify = notify,
      Change::Programs(on) => settings.general.programs = on,
      Change::LooksForUpdates(on) => settings.general.looks_for_updates = on,
      Change::CrashReports(reports) => settings.general.crash_reports = reports,
      Change::SearchWith(account) => {
        if let Some(account) = &account
          && let agent = &self.account(account)?.agent
          && !agent.can_search()
        {
          return refused(told!("account.cannot_search", agent = agent.name()));
        }
        self.settings.general.search_with = account;
      }

      Change::AddAccount(new) => return self.add_account(new).map(Some),
      Change::RenameAccount { account, name } => self.rename_account(&account, &name)?,
      Change::AccountModel { account, model, effort } => {
        let account = self.account(&account)?;
        (account.model, account.effort) = (chosen(model), chosen(effort));
      }
      Change::AccountKey { account, key } => self.replace_key(&account, key)?,
      Change::MoveAccount { account, to } => self.move_account(&account, to)?,
      Change::RemoveAccount(account) => self.remove_account(&account)?,
      Change::Api { name, address, images } => self.change_api(&name, address, images)?,

      Change::AddServer(form) => {
        let server = self.filled_in(form, None)?;
        self.settings.servers.push(server);
      }
      Change::ChangeServer { server, form } => {
        let at = self.server(&server)?;
        let old = self.settings.servers[at].clone();
        self.settings.servers[at] = self.filled_in(form, Some(&old))?;
      }
      Change::SwitchServer { server, on } => {
        let at = self.server(&server)?;
        self.settings.servers[at].on = on;
      }
      Change::RemoveServer(server) => {
        let at = self.server(&server)?;
        self.settings.servers.remove(at);
      }

      Change::AddProject(folder) => {
        if settings.project(&folder).is_none() {
          // Of a whole drive and of everything that is the person's nothing is changed before they were asked.
          let mode = (kind != FolderKind::Ordinary).then_some(Mode::Read);
          settings.projects.push(Project {
            folder: folder.clone(),
            mode,
            ..Project::default()
          });
        }
        return Ok(Some(folder));
      }
      Change::RemoveProject(project) => {
        self.project(&project)?;
        self.settings.projects.retain(|other| other.folder != project);
        self
          .settings
          .secrets
          .retain(|secret| secret.project.as_ref() != Some(&project));
      }
      Change::Trust { project, folder } => {
        let project = self.project(&project)?;
        if Path::new(&folder).starts_with(&project.folder) {
          return refused(told!("project.has_folder", folder));
        }
        if !project.trusted.contains(&folder) {
          project.trusted.push(folder.clone());
        }
        return Ok(Some(folder));
      }
      Change::Distrust { project, folder } => self.project(&project)?.trusted.retain(|other| *other != folder),
      Change::ProjectStartWith { project, account } => {
        self.has_account(account.as_deref())?;
        let project = self.project(&project)?;
        project.start_with_last = false;
        project.start_with = account;
      }
      Change::ProjectMode { project, mode } => self.project(&project)?.mode = mode,
      Change::ProjectInWorktree { project, on } => self.project(&project)?.in_worktree = on,

      Change::AddSecret(new) => return self.add_secret(new).map(Some),
      Change::ReplaceSecret { secret, value } => self.replace_secret(&secret, &value)?,
      Change::RemoveSecret(secret) => self.remove_secret(&secret)?,
    }
    Ok(None)
  }

  /// The name was never there before: whoever uses the settings then sees that something is new, and the old secret is
  /// good until the new one is saved.
  pub fn lock(&mut self, of: &str, value: &str) -> Result<String, SettingsError> {
    if value.is_empty() {
      return refused(told!("settings.empty_value"));
    }
    let name = format!("{of}/{}", unique().map_err(SettingsError::Keys)?);
    self.secrets.push((name.clone(), Secret::new(value)));
    Ok(name)
  }

  pub fn has_account(&self, id: Option<&str>) -> Result<(), SettingsError> {
    match id {
      Some(id) if self.settings.account(id).is_none() => refused(told!("account.gone")),
      _ => Ok(()),
    }
  }

  fn server(&self, name: &str) -> Result<usize, SettingsError> {
    let at = self.settings.servers.iter().position(|server| server.name == name);
    at.map_or_else(|| refused(told!("server.gone", name)), Ok)
  }

  pub(super) fn project(&mut self, folder: &str) -> Result<&mut Project, SettingsError> {
    let project = self
      .settings
      .projects
      .iter_mut()
      .find(|project| project.folder == folder);
    project.map_or_else(|| refused(told!("project.gone", folder)), Ok)
  }

  fn filled_in(&mut self, form: ServerForm, old: Option<&Server>) -> Result<Server, SettingsError> {
    let ServerForm { mut server, typed } = form;
    server.name = named(&server.name)?;
    if is_same_name(&server.name, ToolAccess::SERVER) {
      return refused(told!("server.has_our_name", name = ToolAccess::SERVER));
    }
    let mut others = self.settings.servers.iter().filter(|other| Some(*other) != old);
    if others.any(|other| is_same_name(&other.name, &server.name)) {
      return refused(told!("server.is_there", name = &server.name));
    }
    check(&server)?;

    let had = old.map(locked).unwrap_or_default();
    let stays = old.is_some_and(|old| is_same_receiver(&old.place, &server.place));
    let mut locks = |name: &str| match typed.get(name).map(Typed::reveal) {
      Some(value) => self.lock("server", value),
      // Any other name could be the key of an account, which would then go to this server.
      None if !had.iter().any(|had| had == name) => refused(told!("server.value_gone")),
      None if !stays => refused(told!("server.values_of_another")),
      None => Ok(name.to_owned()),
    };
    for name in locked_mut(&mut server) {
      *name = locks(name)?;
    }
    server
      .place
      .exchange_marks(|name| locks(name).map(|name| mark(&name)))?;
    Ok(server)
  }
}

/// One wrong letter would hand the locked values to a stranger.
fn is_same_receiver(old: &ServerPlace, new: &ServerPlace) -> bool {
  match (old, new) {
    (ServerPlace::Web { url: old, .. }, ServerPlace::Web { url: new, .. }) => old.origin() == new.origin(),
    (
      ServerPlace::Program {
        command: old_command,
        arguments: old_arguments,
        folder: old_folder,
        ..
      },
      ServerPlace::Program {
        command,
        arguments,
        folder,
        ..
      },
      // In `npx some-server` it is the argument that says which program gets them, and in `node server.js` the folder
      // too.
    ) => (old_command, old_arguments, old_folder) == (command, arguments, folder),
    _ => false,
  }
}

fn check(server: &Server) -> Result<(), SettingsError> {
  if server.timeout < *Server::TIMEOUTS.start() {
    return refused(told!("server.no_time"));
  }
  if server.timeout > *Server::TIMEOUTS.end() {
    return refused(told!("server.too_much_time"));
  }
  let fields = match &server.place {
    ServerPlace::Web { url, headers, client } => {
      is_web(url)?;
      if client.as_ref().is_some_and(|client| client.id.trim().is_empty()) {
        return refused(told!("server.no_client"));
      }
      headers
    }
    ServerPlace::Program {
      command, environment, ..
    } => {
      if command.trim().is_empty() {
        return refused(told!("server.no_command"));
      }
      environment
    }
  };
  if fields.iter().any(|field| field.name.trim().is_empty()) {
    return refused(told!("server.no_field_name"));
  }
  Ok(())
}

pub(super) fn locked(server: &Server) -> Vec<String> {
  let mut names = server.place.marked();
  let mut server = server.clone();
  names.extend(locked_mut(&mut server).into_iter().map(|name| name.clone()));
  names
}

impl From<ParseError> for SettingsError {
  fn from(_: ParseError) -> Self {
    Self::Refused(told!("server.value_gone"))
  }
}

fn locked_mut(server: &mut Server) -> Vec<&mut String> {
  let (fields, client) = match &mut server.place {
    ServerPlace::Web { headers, client, .. } => (headers, client.as_mut()),
    ServerPlace::Program { environment, .. } => (environment, None),
  };
  let fields = fields.iter_mut().filter_map(|field| match &mut field.value {
    Value::Locked(name) => Some(name),
    Value::Open(_) => None,
  });
  fields.chain(client.and_then(|client| client.secret.as_mut())).collect()
}

/// A secret in an address would be in the database, and in every error that names the address.
pub(crate) fn is_web(address: &Url) -> Result<(), SettingsError> {
  if !matches!(address.scheme(), "http" | "https") {
    return refused(told!("settings.no_web_address"));
  }
  if !address.username().is_empty() || address.password().is_some() {
    return refused(told!("settings.password_in_address"));
  }
  Ok(())
}

pub(crate) fn named(name: &str) -> Result<String, SettingsError> {
  match name.trim() {
    "" => refused(told!("settings.no_name")),
    name => Ok(name.into()),
  }
}

/// Nobody tells `GitHub` from `github`.
pub(crate) fn is_same_name(one: &str, other: &str) -> bool {
  one.to_lowercase() == other.to_lowercase()
}

/// An empty box in the window means that nothing was chosen.
pub(crate) fn chosen(text: Option<String>) -> Option<String> {
  text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
}
