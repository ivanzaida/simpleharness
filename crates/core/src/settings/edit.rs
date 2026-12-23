use std::path::Path;

use simpleharness_link::approval::Mode;
use simpleharness_link::project::FolderKind;
use url::Url;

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
        self.settings.general.start_with = account;
      }
      Change::Mode(mode) => settings.general.mode = mode,
      Change::Theme(theme) => settings.general.theme = theme,
      Change::Delegation(on) => settings.general.delegation = on,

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
      }
      Change::Trust { project, folder } => {
        let project = self.project(&project)?;
        if Path::new(&folder).starts_with(&project.folder) {
          return refused(format!(
            "`{folder}` is in the project already, so agents can use it anyway."
          ));
        }
        if !project.trusted.contains(&folder) {
          project.trusted.push(folder.clone());
        }
        return Ok(Some(folder));
      }
      Change::Distrust { project, folder } => self.project(&project)?.trusted.retain(|other| *other != folder),
      Change::ProjectStartWith { project, account } => {
        self.has_account(account.as_deref())?;
        self.project(&project)?.start_with = account;
      }
      Change::ProjectMode { project, mode } => self.project(&project)?.mode = mode,
    }
    Ok(None)
  }

  /// The name was never there before: whoever uses the settings then sees that something is new, and the old secret is
  /// good until the new one is saved.
  pub fn lock(&mut self, of: &str, value: &str) -> Result<String, SettingsError> {
    if value.is_empty() {
      return refused("A key or a locked value cannot be empty.");
    }
    let name = format!("{of}/{}", unique().map_err(SettingsError::Keys)?);
    self.secrets.push((name.clone(), Secret::new(value)));
    Ok(name)
  }

  pub fn has_account(&self, id: Option<&str>) -> Result<(), SettingsError> {
    match id {
      Some(id) if self.settings.account(id).is_none() => refused("This account is no longer there."),
      _ => Ok(()),
    }
  }

  fn server(&self, name: &str) -> Result<usize, SettingsError> {
    let at = self.settings.servers.iter().position(|server| server.name == name);
    at.map_or_else(|| refused(format!("There is no server `{name}` any more.")), Ok)
  }

  fn project(&mut self, folder: &str) -> Result<&mut Project, SettingsError> {
    let project = self
      .settings
      .projects
      .iter_mut()
      .find(|project| project.folder == folder);
    project.map_or_else(|| refused(format!("There is no project `{folder}` any more.")), Ok)
  }

  fn filled_in(&mut self, form: ServerForm, old: Option<&Server>) -> Result<Server, SettingsError> {
    let ServerForm { mut server, typed } = form;
    server.name = named(&server.name)?;
    if is_same_name(&server.name, ToolAccess::SERVER) {
      return refused(format!(
        "The agents know simpleharness's own tools as `{}`, so no server can be called that. Take another name.",
        ToolAccess::SERVER
      ));
    }
    let mut others = self.settings.servers.iter().filter(|other| Some(*other) != old);
    if others.any(|other| is_same_name(&other.name, &server.name)) {
      return refused(format!(
        "There is a server `{}` already. Take another name.",
        server.name
      ));
    }
    check(&server)?;

    let had = old.map(locked).unwrap_or_default();
    let stays = old.is_some_and(|old| is_same_receiver(&old.place, &server.place));
    for name in locked_mut(&mut server) {
      match typed.get(name).map(Typed::reveal) {
        Some(value) => *name = self.lock("server", value)?,
        // Any other name could be the key of an account, which would then go to this server.
        None if !had.contains(name) => return refused("A locked value is no longer there. Type it in again."),
        None if !stays => {
          return refused(
            "The locked values were typed in for another address or command, and would now go to this one. Type them in \
             again.",
          );
        }
        None => {}
      }
    }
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
  if server.timeout.is_zero() {
    return refused("A call to a server needs some time. Give it a second at least.");
  }
  let fields = match &server.place {
    ServerPlace::Web { url, headers, client } => {
      is_web(url)?;
      if client.as_ref().is_some_and(|client| client.id.trim().is_empty()) {
        return refused("The client ID is missing.");
      }
      headers
    }
    ServerPlace::Program {
      command, environment, ..
    } => {
      if command.trim().is_empty() {
        return refused("The command is missing.");
      }
      environment
    }
  };
  if fields.iter().any(|field| field.name.trim().is_empty()) {
    return refused("A header or variable has no name.");
  }
  Ok(())
}

pub(super) fn locked(server: &Server) -> Vec<String> {
  let mut server = server.clone();
  locked_mut(&mut server).into_iter().map(|name| name.clone()).collect()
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
    return refused("The address has to begin with `https://` or `http://`.");
  }
  if !address.username().is_empty() || address.password().is_some() {
    return refused(
      "The address has a name or a password in it. Take it out, and give it as a key or a locked header.",
    );
  }
  Ok(())
}

pub(crate) fn named(name: &str) -> Result<String, SettingsError> {
  match name.trim() {
    "" => refused("The name is missing."),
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
