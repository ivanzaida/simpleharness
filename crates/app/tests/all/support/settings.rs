use simpleharness_link::approval::Mode;
use simpleharness_link::messages::Refusal;
use simpleharness_link::project::FolderKind;
use simpleharness_link::server::{Field, Server, ServerPlace, ServerState, ServerStatus, Value};
use simpleharness_link::settings::{
  Account, AgentKind, Change, KeptSecret, NewAccount, NewSecret, Project, SHORTEST_SECRET, ServerForm, Typed,
  is_same_variable,
};
use simpleharness_link::turn::FailureKind;
use simpleharness_link::update::Stands;
use url::Url;

use super::world::{NO_ACCOUNT, World, refused};

impl World {
  pub fn set(&mut self, change: Change) -> Result<Option<String>, Refusal> {
    match change {
      Change::StartWith(account) => {
        self.has_account(account.as_deref())?;
        self.settings.general.start_with_last = false;
        self.settings.general.start_with = account;
      }
      Change::StartWithLast { project } => match project {
        Some(folder) => {
          let first = self.settings.accounts.first().map(|account| account.id.clone());
          let project = self.project(&folder)?;
          project.start_with_last = true;
          project.start_with = first;
        }
        None => {
          self.settings.general.start_with_last = true;
          self.settings.general.start_with = None;
        }
      },
      Change::SearchWith(account) => {
        self.has_account(account.as_deref())?;
        self.settings.general.search_with = account;
      }
      Change::Mode(mode) => self.settings.general.mode = mode,
      Change::Theme(theme) => self.settings.general.theme = theme,
      Change::Delegation(on) => self.settings.general.delegation = on,
      Change::SuggestNext(on) => self.settings.general.suggest_next = on,
      Change::Notify(notify) => self.settings.general.notify = notify,
      Change::CrashReports(reports) => self.settings.general.crash_reports = reports,
      Change::Programs(on) => self.settings.general.programs = on,
      Change::LooksForUpdates(on) => {
        self.settings.general.looks_for_updates = on;
        if !on {
          (self.update.looked, self.update.offer) = (None, None);
          self.update.stands = Stands::AtRest;
        }
      }

      Change::AddAccount(new) => return self.add_account(new).map(Some),
      Change::RenameAccount { account, name } => {
        let agent = self.account(&account)?.agent.name().to_owned();
        let name = self.name_for(&name, &agent, Some(&account))?;
        self.account(&account)?.name = name;
      }
      Change::AccountModel { account, model, effort } => {
        let account = self.account(&account)?;
        (account.model, account.effort) = (chosen(model), chosen(effort));
      }
      Change::AccountKey { account, key } => self.replace_key(&account, key)?,
      Change::MoveAccount { account, to } => self.move_account(&account, to)?,
      Change::RemoveAccount(account) => self.remove_account(&account)?,
      Change::Api { name, address, images } => self.change_api(&name, &address, images)?,

      Change::AddServer(form) => {
        let server = self.filled_in(form, None)?;
        self.servers.push(status(&server, self.is_signed_in(&server)));
        self.marks_anew(&server.name);
        self.settings.servers.push(server);
      }
      Change::ChangeServer { server, form } => self.change_server(&server, form)?,
      Change::SwitchServer { server, on } => {
        let at = self.place_of(&server)?;
        self.settings.servers[at].on = on;
        self.takes_switches_back(&server);
        self.marks_anew(&server);
        self.connects_what_is_on();
      }
      Change::RemoveServer(server) => {
        let at = self.place_of(&server)?;
        self.settings.servers.remove(at);
        self.servers.retain(|other| other.name != server);
        self.takes_switches_back(&server);
      }

      Change::AddProject(folder) => {
        let folder = self.folder(&folder)?;
        if self.settings.project(&folder.path).is_none() {
          self.settings.projects.push(Project {
            folder: folder.path.clone(),
            mode: (folder.kind != FolderKind::Ordinary).then_some(Mode::Read),
            ..Project::default()
          });
        }
        return Ok(Some(folder.path));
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
        let folder = self.folder(&folder)?.path;
        let project = self.project(&project)?;
        if folder
          .strip_prefix(&project.folder)
          .is_some_and(|rest| rest.starts_with('\\'))
        {
          return refused(&format!(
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
        let project = self.project(&project)?;
        project.start_with_last = false;
        project.start_with = account;
      }
      Change::ProjectMode { project, mode } => self.project(&project)?.mode = mode,
      Change::ProjectInWorktree { project, on } => self.project(&project)?.in_worktree = on,

      Change::AddSecret(new) => return self.add_secret(new).map(Some),
      Change::ReplaceSecret { secret, value } => {
        can_be_hidden(&value)?;
        self.secret(&secret)?.key = format!("secret/{}", self.given.mark());
      }
      Change::RemoveSecret(secret) => {
        self.secret(&secret)?;
        self.settings.secrets.retain(|other| other.id != secret);
      }
    }
    Ok(None)
  }

  fn project(&mut self, folder: &str) -> Result<&mut Project, Refusal> {
    let mut projects = self.settings.projects.iter_mut();
    let project = projects.find(|project| project.folder == folder);
    project.map_or_else(|| refused(&format!("There is no project `{folder}` any more.")), Ok)
  }

  fn secret(&mut self, id: &str) -> Result<&mut KeptSecret, Refusal> {
    let secret = self.settings.secrets.iter_mut().find(|secret| secret.id == id);
    secret.map_or_else(|| refused("This secret is no longer there."), Ok)
  }

  fn add_secret(&mut self, new: NewSecret) -> Result<String, Refusal> {
    let NewSecret {
      name,
      value,
      purpose,
      project,
    } = new;
    if name.is_empty()
      || !name
        .chars()
        .all(|letter| letter.is_ascii_alphanumeric() || letter == '_')
    {
      return refused("A name has only letters, digits and `_`, and begins with no digit: `GITHUB_TOKEN`.");
    }
    can_be_hidden(&value)?;
    let mut others = self.settings.secrets.iter();
    if others.any(|other| other.project == project && is_same_variable(&other.name, &name)) {
      return refused(&format!(
        "There is a secret `{name}` in the same place already. Replace its value, or take another name."
      ));
    }
    let id = self.given.mark();
    self.settings.secrets.push(KeptSecret {
      key: format!("secret/{id}"),
      id: id.clone(),
      name,
      purpose,
      project,
      used: None,
    });
    Ok(id)
  }

  fn has_account(&self, id: Option<&str>) -> Result<(), Refusal> {
    match id {
      Some(id) if self.settings.account(id).is_none() => refused(NO_ACCOUNT),
      _ => Ok(()),
    }
  }

  fn account(&mut self, id: &str) -> Result<&mut Account, Refusal> {
    let account = self.settings.accounts.iter_mut().find(|account| account.id == id);
    account.map_or_else(|| refused(NO_ACCOUNT), Ok)
  }

  fn add_account(&mut self, new: NewAccount) -> Result<String, Refusal> {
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
          return refused(&format!(
            "There is an API `{name}` already, with the address {address} or other settings. Take another name."
          ));
        }
        _ => return refused(&format!("`{name}` is an agent of its own. Take another name.")),
      }
    }
    if kind != "api"
      && !agent.has_own_folder()
      && let Some(other) = accounts.iter().find(|other| other.agent == agent)
    {
      return refused(&format!(
        "The sign-in of {} on this computer is in the list already, as `{}`.",
        agent.name(),
        other.name
      ));
    }
    if new.key.is_some() && kind != "api" {
      return refused(&format!("{} has a sign-in and no key.", agent.name()));
    }

    let name = self.name_for(&new.name, agent.name(), None)?;
    let id = format!("{kind}-{}", self.given.mark());
    let key = new.key.map(|key| self.lock_key(&id, &key)).transpose()?;
    if agent.has_own_folder() {
      self.is_signed_out(&id, agent.name());
    }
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

  fn name_for(&self, name: &str, agent: &str, id: Option<&str>) -> Result<String, Refusal> {
    let name = named(name)?;
    let mut others = self.settings.accounts.iter().filter(|other| Some(&*other.id) != id);
    if others.any(|other| other.agent.name() == agent && is_same_name(&other.name, &name)) {
      return refused(&format!(
        "{agent} has an account `{name}` already. Take another name, to tell them apart."
      ));
    }
    Ok(name)
  }

  fn replace_key(&mut self, id: &str, key: Option<Typed>) -> Result<(), Refusal> {
    let agent = &self.account(id)?.agent;
    if !matches!(agent, AgentKind::Api { .. }) {
      return refused(&format!("{} has a sign-in and no key.", agent.name()));
    }
    let key = key.map(|key| self.lock_key(id, &key)).transpose()?;
    if key.is_some() {
      self.can_be_used(id, |why| *why == FailureKind::KeyRefused);
    }
    self.account(id)?.key = key;
    // With another key it may be another account.
    self.forget_what_is_used(id);
    Ok(())
  }

  fn move_account(&mut self, id: &str, to: usize) -> Result<(), Refusal> {
    self.has_account(Some(id))?;
    let accounts = &mut self.settings.accounts;
    let Some(from) = accounts.iter().position(|account| account.id == id) else {
      return Ok(());
    };
    let account = accounts.remove(from);
    let is_other = |other: &Account| other.agent.name() == account.agent.name();
    let others: Vec<_> = (0..accounts.len()).filter(|at| is_other(&accounts[*at])).collect();
    let behind_all = others.last().map_or(from, |last| last + 1);
    accounts.insert(others.get(to).copied().unwrap_or(behind_all), account);
    Ok(())
  }

  fn remove_account(&mut self, id: &str) -> Result<(), Refusal> {
    self.has_account(Some(id))?;
    let settings = &mut self.settings;
    settings.accounts.retain(|account| account.id != id);
    let projects = settings.projects.iter_mut().map(|project| &mut project.start_with);
    let general = &mut settings.general;
    for chosen in projects.chain([&mut general.start_with, &mut general.search_with]) {
      chosen.take_if(|account| account == id);
    }
    self.forget_what_is_used(id);
    Ok(())
  }

  fn change_api(&mut self, api: &str, new: &Url, sees: bool) -> Result<(), Refusal> {
    is_api(new)?;
    let keyed = self.settings.accounts.iter().filter(|account| match &account.agent {
      AgentKind::Api { name, address, .. } => name == api && address.origin() != new.origin() && account.key.is_some(),
      _ => false,
    });
    let keyed: Vec<_> = keyed.map(|account| format!("`{}`", account.name)).collect();
    if !keyed.is_empty() {
      return refused(&format!(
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
    match found {
      true => Ok(()),
      false => refused(&format!("There is no API `{api}` any more.")),
    }
  }

  fn lock_key(&mut self, id: &str, key: &Typed) -> Result<String, Refusal> {
    self.lock(&format!("account/{id}"), key.reveal().trim())
  }

  fn lock(&mut self, of: &str, value: &str) -> Result<String, Refusal> {
    match value {
      "" => refused("A key or a locked value cannot be empty."),
      _ => Ok(format!("{of}/{}", self.given.mark())),
    }
  }

  fn place_of(&self, server: &str) -> Result<usize, Refusal> {
    let at = self.settings.servers.iter().position(|other| other.name == server);
    at.map_or_else(|| refused(&format!("There is no server `{server}` any more.")), Ok)
  }

  fn marks_anew(&mut self, server: &str) {
    let mark = self.given.mark();
    self.settings.server_marks.insert(server.to_owned(), mark);
  }

  fn change_server(&mut self, name: &str, form: ServerForm) -> Result<(), Refusal> {
    let at = self.place_of(name)?;
    let old = self.settings.servers[at].clone();
    let server = self.filled_in(form, Some(&old))?;
    if server == old {
      return Ok(());
    }
    let signed_in = self.is_signed_in(&server);
    self.server(name, begins(server.on));
    if let Some(tools) = self.tools.remove(name) {
      self.tools.insert(server.name.clone(), tools);
    }
    if let Some(own) = self.servers.iter_mut().find(|status| status.name == name) {
      *own = status(&server, signed_in);
    }
    for chat in &mut self.chats {
      if let Some(on) = chat.listed.servers.remove(name) {
        chat.listed.servers.insert(server.name.clone(), on);
      }
    }
    let mark = self.settings.mark_of_server(name).to_owned();
    self.settings.server_marks.remove(name);
    self.settings.server_marks.insert(server.name.clone(), mark);
    if server.on != old.on {
      self.takes_switches_back(&server.name);
      self.marks_anew(&server.name);
    }
    self.settings.servers[at] = server;
    Ok(())
  }

  fn filled_in(&mut self, form: ServerForm, old: Option<&Server>) -> Result<Server, Refusal> {
    let ServerForm { mut server, typed } = form;
    server.name = named(&server.name)?;
    if is_same_name(&server.name, "harness") {
      return refused(
        "The agents know simpleharness's own tools as `harness`, so no server can be called that. Take another name.",
      );
    }
    let mut others = self.settings.servers.iter().filter(|other| Some(*other) != old);
    if others.any(|other| is_same_name(&other.name, &server.name)) {
      return refused(&format!(
        "There is a server `{}` already. Take another name.",
        server.name
      ));
    }
    check(&server)?;

    let mut before = old.cloned();
    let had: Vec<String> = before
      .iter_mut()
      .flat_map(locked_mut)
      .map(|name| name.clone())
      .collect();
    let stays = old.is_some_and(|old| is_same_receiver(&old.place, &server.place));
    for name in locked_mut(&mut server) {
      match typed.get(name).map(Typed::reveal) {
        Some(value) => *name = self.lock("server", value)?,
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

fn can_be_hidden(value: &Typed) -> Result<(), Refusal> {
  match value.reveal().trim().chars().count() < SHORTEST_SECRET {
    true => refused("A value needs 6 characters at least. A shorter one could not be blacked out in what comes back."),
    false => Ok(()),
  }
}

pub fn begins(on: bool) -> ServerState {
  match on {
    true => ServerState::Connecting,
    false => ServerState::Off,
  }
}

fn status(server: &Server, signed_in: bool) -> ServerStatus {
  ServerStatus {
    name: server.name.clone(),
    state: begins(server.on),
    signed_in,
  }
}

/// Servers with the same address and client share one sign-in.
pub(super) fn sign_in_of(server: &Server) -> Option<(&Url, Option<&str>)> {
  // Whoever sets this header has another way in.
  let is_own = |field: &Field| field.name.eq_ignore_ascii_case("authorization");
  match &server.place {
    ServerPlace::Web { url, headers, client } if !headers.iter().any(is_own) => {
      Some((url, client.as_ref().map(|client| &*client.id)))
    }
    ServerPlace::Web { .. } | ServerPlace::Program { .. } => None,
  }
}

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
    ) => (old_command, old_arguments, old_folder) == (command, arguments, folder),
    _ => false,
  }
}

fn check(server: &Server) -> Result<(), Refusal> {
  if server.timeout < *Server::TIMEOUTS.start() {
    return refused("A call to a server needs some time. Give it a second at least.");
  }
  if server.timeout > *Server::TIMEOUTS.end() {
    return refused("A call to a server can take 24 hours at most.");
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
  match fields.iter().any(|field| field.name.trim().is_empty()) {
    true => refused("A header or variable has no name."),
    false => Ok(()),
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

fn is_web(address: &Url) -> Result<(), Refusal> {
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

fn is_api(address: &Url) -> Result<(), Refusal> {
  is_web(address)?;
  if address.query().is_some() || address.fragment().is_some() {
    return refused("Give the address only up to what comes before `/chat/completions`.");
  }
  Ok(())
}

fn named(name: &str) -> Result<String, Refusal> {
  match name.trim() {
    "" => refused("The name is missing."),
    name => Ok(name.to_owned()),
  }
}

fn is_same_name(one: &str, other: &str) -> bool {
  one.to_lowercase() == other.to_lowercase()
}

fn chosen(text: Option<String>) -> Option<String> {
  text.map(|text| text.trim().to_owned()).filter(|text| !text.is_empty())
}
