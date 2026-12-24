mod question;
mod remove;

use std::sync::Arc;

use simpleharness_link::approval::Mode;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::settings::Change;
use simpleharness_ui::signals::set;

pub use self::question::{FolderQuestion, FolderQuestionProps};
pub use self::remove::{RemoveProject, RemoveProjectProps};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Known;
use crate::place::{Dialog, Opened, Place};

pub fn add(desk: &Desk, errand: &Errand) {
  choose(desk, errand, None, None);
}

pub fn trust(desk: &Desk, project: &str, errand: &Errand) {
  choose(desk, errand, Some(project.to_owned()), None);
}

enum Chosen {
  Nothing,
  Taken(String),
  Asks(Folder),
}

fn choose(desk: &Desk, errand: &Errand, trusted_by: Option<String>, asked: Option<Opened>) {
  let choosing = {
    let (desk, trusted_by) = (desk.clone(), trusted_by.clone());
    async move {
      // Without a title Windows gives its own, in the language that the rest of its dialog has.
      let chosen = desk.outside.folder("", &desk.window).await;
      let Some(path) = chosen else {
        return Ok(Chosen::Nothing);
      };
      let asked = Ask::Folder(path.to_string_lossy().into_owned());
      let Reply::Folder(folder) = desk.known.ask(asked).await? else {
        return Ok(Chosen::Nothing);
      };
      let settings = desk.known.settings().get_untracked();
      if trusted_by.is_none() && settings.project(&folder.path).is_some() {
        return Ok(Chosen::Taken(folder.path));
      }
      if folder.kind != FolderKind::Ordinary {
        return Ok(Chosen::Asks(folder));
      }
      take(&desk.known, folder.path, trusted_by).await.map(Chosen::Taken)
    }
  };
  let shows = desk.clone();
  errand.run(desk, choosing, move |chosen| match chosen {
    Chosen::Nothing => {}
    Chosen::Taken(folder) => {
      if let Some(asked) = asked {
        shows.dialogs.close(&asked);
      }
      is_taken(&shows, &folder, trusted_by.as_deref());
    }
    Chosen::Asks(folder) => shows.dialogs.open(Dialog::Folder { folder, trusted_by }),
  });
}

async fn take(known: &Known, folder: String, trusted_by: Option<String>) -> Result<String, Refusal> {
  let change = match trusted_by {
    Some(project) => Change::Trust {
      project,
      folder: folder.clone(),
    },
    None => Change::AddProject(folder.clone()),
  };
  match known.ask(Ask::Change(change)).await? {
    Reply::Changed(Some(taken)) => Ok(taken),
    _ => Ok(folder),
  }
}

fn is_taken(desk: &Desk, folder: &str, trusted_by: Option<&str>) {
  if trusted_by.is_none() {
    fold(desk, folder, false);
    begin_chat(desk, folder);
  }
}

pub(crate) fn fold(desk: &Desk, project: &str, folds: bool) {
  let folded = &desk.known.remembered().folded;
  if folded.with_untracked(|folded| folded.contains(project)) == folds {
    return;
  }
  folded.update(|folded| {
    let folded = Arc::make_mut(folded);
    match folds {
      true => folded.insert(project.to_owned()),
      false => folded.remove(project),
    };
  });
}

pub(crate) fn begin_chat(desk: &Desk, project: &str) {
  let new = Place::NewChat {
    project: Some(project.to_owned()),
  };
  let now = desk.places.now().get_untracked();
  let settings = desk.known.settings().get_untracked();
  let is_first = settings.projects.first().is_none_or(|first| first.folder == project);
  // This page shows the first project already, so there would be a step back to the same.
  if is_first && now == (Place::NewChat { project: None }) {
    desk.places.becomes(&now, &new);
  }
  desk.places.go(new);
  if settings.beginning(project).mode == Mode::Read {
    takes_back_the_mode(desk);
  }
}

/// There is only one new chat, and a mode that was chosen for it goes along to every project.
fn takes_back_the_mode(desk: &Desk) {
  set(&desk.known.shown().get_untracked().chosen_mode, None);
}
