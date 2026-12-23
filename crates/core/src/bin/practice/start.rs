//! What the practice begins with: accounts and servers like those of the drawings.

use std::collections::BTreeMap;
use std::io;
use std::path::Path;
use std::sync::Arc;
use std::time::Duration;

use simpleharness_core::keys::Keys;
use simpleharness_core::settings::{SettingsError, SettingsStore};
use simpleharness_core::store::Store;
use simpleharness_link::server::{Server, ServerPlace};
use simpleharness_link::settings::{AgentKind, Change, NewAccount, ServerForm, Typed, deepseek};
use tokio::runtime::Builder;
use url::Url;

use super::keys::MemoryKeys;
use super::place::Place;
use super::site::{FIGMA, GITHUB, Site};
use super::{BROKEN_SERVER, models};

/// The accounts that every database has from the start.
const CLAUDE_CODE: &str = "claude-code";
const CODEX: &str = "codex";

/// Opens the site, and makes the settings if there are none yet. An error is a whole sentence.
pub fn begin(place: &Place, keys: &Arc<MemoryKeys>) -> Result<Site, String> {
  let before = place.ports()?;
  let last = before.as_ref().and_then(|ports| ports.last().copied());
  let site = Site::open(last).map_err(|error| format!("The pages to practise with cannot be shown: {error}."))?;
  let failed = |why: String| format!("The accounts to practise with cannot be made: {why}.");
  let keep = |ports: &[u16]| place.keep_ports(ports).map_err(|error| failed(error.to_string()));
  match before {
    None => {
      // Those of a runner that was ended in the middle of this. All of it is ours, see `Place::open`.
      for name in ["simpleharness.db", "simpleharness.db-wal", "simpleharness.db-shm"] {
        match std::fs::remove_file(place.data().join(name)) {
          Err(error) if error.kind() != io::ErrorKind::NotFound => return Err(failed(error.to_string())),
          _ => {}
        }
      }
      with_settings(place, keys, async |settings| fill(place, &site, &settings).await).map_err(failed)?;
    }
    Some(mut ports) if ports != [site.port()] => {
      // All of them, so that the next runner moves the rest if this one is ended in the middle of it.
      ports.push(site.port());
      keep(&ports)?;
      with_settings(place, keys, async |settings| {
        move_servers(&site, &ports, &settings).await
      })
      .map_err(failed)?;
    }
    Some(_) => return Ok(site),
  }
  keep(&[site.port()])?;
  Ok(site)
}

/// The next runner has this project. An error is a whole sentence.
pub fn add_project(place: &Place, project: &Path) -> Result<(), String> {
  let added = with_settings(place, &Arc::default(), async |settings| {
    let folder = project.to_string_lossy().into_owned();
    // Of a project that is there already this gives only the name.
    settings.change(Change::AddProject(folder)).await.map(|_| ())
  });
  added.map_err(|why| format!("The project cannot be added: {why}."))
}

/// Before the runner itself opens the database.
fn with_settings(
  place: &Place,
  keys: &Arc<MemoryKeys>,
  change: impl AsyncFnOnce(SettingsStore) -> Result<(), SettingsError>,
) -> Result<(), String> {
  let runtime = Builder::new_multi_thread().worker_threads(1).enable_all().build();
  let runtime = runtime.map_err(|error| error.to_string())?;
  let done = runtime.block_on(async {
    let store = Arc::new(Store::open(&place.database())?);
    change(SettingsStore::open(store, keys.clone() as Arc<dyn Keys>, place.data()).await?).await
  });
  // Without the full stop, for it stands in a sentence of ours.
  done.map_err(|error| error.to_string().trim_end_matches('.').to_owned())
}

async fn fill(place: &Place, site: &Site, settings: &SettingsStore) -> Result<(), SettingsError> {
  let rename = |account: &str, name: &str| Change::RenameAccount {
    account: account.into(),
    name: name.into(),
  };
  let begins_with = |account: &str, model: &str, effort: &str| Change::AccountModel {
    account: account.into(),
    model: Some(model.into()),
    effort: Some(effort.into()),
  };
  let claude = |name: &str| NewAccount {
    name: name.into(),
    agent: AgentKind::ClaudeCode { own_folder: true },
    key: None,
    model: Some(models::CLAUDE.into()),
    effort: Some("high".into()),
  };
  let with_key = |agent: AgentKind, model: &str| NewAccount {
    name: "Main".into(),
    agent,
    key: Some(Typed::new("a key to practise with")),
    model: Some(model.into()),
    effort: None,
  };

  settings.change(rename(CLAUDE_CODE, "Personal")).await?;
  settings
    .change(begins_with(CLAUDE_CODE, models::CLAUDE, "high"))
    .await?;
  let work = settings.change(Change::AddAccount(claude("Work"))).await?;
  let work = work.ok_or(SettingsError::Broken)?;
  place.sign_in(&work).map_err(SettingsError::Keys)?;
  // Nobody has signed in to this one.
  settings.change(Change::AddAccount(claude("Northwind client"))).await?;
  settings.change(rename(CODEX, "Work")).await?;
  settings.change(begins_with(CODEX, models::CODEX, "medium")).await?;
  let accounts = [
    with_key(deepseek(), models::DEEPSEEK),
    with_key(
      AgentKind::Api {
        name: "OpenRouter".into(),
        address: address("https://openrouter.ai/api/v1"),
        images: true,
      },
      models::OPENROUTER,
    ),
  ];
  for account in accounts {
    settings.change(Change::AddAccount(account)).await?;
  }
  settings.change(Change::StartWith(Some(work))).await?;

  let web = |path: &str| ServerPlace::Web {
    url: site.at(path),
    headers: Vec::new(),
    client: None,
  };
  let this = std::env::current_exe().map_err(SettingsError::Keys)?;
  let broken = ServerPlace::Program {
    command: this.to_string_lossy().into_owned(),
    arguments: vec![BROKEN_SERVER.into()],
    folder: Some(place.home().to_string_lossy().into_owned()),
    environment: Vec::new(),
  };
  for (name, place) in [(GITHUB, web("github")), ("Postgres", broken), (FIGMA, web("figma"))] {
    let server = Server {
      name: name.into(),
      on: true,
      place,
      timeout: Duration::from_secs(60),
    };
    let form = ServerForm {
      server,
      typed: BTreeMap::new(),
    };
    settings.change(Change::AddServer(form)).await?;
  }
  Ok(())
}

fn address(text: &str) -> Url {
  Url::parse(text).expect("it is written correctly")
}

/// The port that the site had is somebody else's now, so its servers are at another one.
async fn move_servers(site: &Site, before: &[u16], settings: &SettingsStore) -> Result<(), SettingsError> {
  for mut server in settings.now().servers.clone() {
    let ServerPlace::Web { url, .. } = &mut server.place else {
      continue;
    };
    if !site.was_at(url, before) {
      continue;
    }
    *url = site.at(url.path());
    let change = Change::ChangeServer {
      server: server.name.clone(),
      form: ServerForm {
        server,
        typed: BTreeMap::new(),
      },
    };
    match settings.change(change).await {
      // One that got a locked value since then: that is not sent to another address. It shows that nobody answers there.
      Err(SettingsError::Refused(_)) => {}
      done => _ = done?,
    }
  }
  Ok(())
}
