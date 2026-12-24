mod question;
mod remove;

use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::settings::Change;

pub use self::question::{FolderQuestion, FolderQuestionProps};
pub use self::remove::{RemoveProject, RemoveProjectProps};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Known;
use crate::place::{Dialog, Opened, Place};

pub fn add(desk: &Desk, errand: &Errand) {
  choose(desk, errand, Wanted::default(), None);
}

pub(crate) fn add_for_draft(desk: &Desk, errand: &Errand) {
  let wanted = Wanted {
    takes_draft: true,
    ..Wanted::default()
  };
  choose(desk, errand, wanted, None);
}

pub fn trust(desk: &Desk, project: &str, errand: &Errand) {
  let wanted = Wanted {
    trusted_by: Some(project.to_owned()),
    ..Wanted::default()
  };
  choose(desk, errand, wanted, None);
}

/// By default the folder becomes a project, and what is written in the new chat stays where it is.
#[derive(Clone, Default)]
struct Wanted {
  trusted_by: Option<String>,
  takes_draft: bool,
}

enum Chosen {
  Nothing,
  Taken(String),
  Asks(Folder),
}

fn choose(desk: &Desk, errand: &Errand, wanted: Wanted, asked: Option<Opened>) {
  let choosing = {
    let (desk, trusted_by) = (desk.clone(), wanted.trusted_by.clone());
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
      is_taken(&shows, &folder, &wanted);
    }
    Chosen::Asks(folder) => shows.dialogs.open(Dialog::Folder {
      folder,
      trusted_by: wanted.trusted_by,
      takes_draft: wanted.takes_draft,
    }),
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

fn is_taken(desk: &Desk, folder: &str, wanted: &Wanted) {
  if wanted.trusted_by.is_some() {
    return;
  }
  fold(desk, folder, false);
  if wanted.takes_draft || desk.known.new_written_in().is_none() {
    begin_chat(desk, folder);
  }
}

pub(crate) fn fold(desk: &Desk, project: &str, folds: bool) {
  fold_in(&desk.known.remembered().folded, project, folds);
}

pub(crate) fn fold_in(folded: &Signal<Arc<BTreeSet<String>>>, project: &str, folds: bool) {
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

/// What is written in the new chat goes along.
pub(crate) fn begin_chat(desk: &Desk, project: &str) {
  let new = Place::NewChat {
    project: Some(project.to_owned()),
  };
  let has_moved = desk.known.move_new(project);
  let now = desk.places.now().get_untracked();
  // There is only one new chat, so a step back would lead to the same.
  if has_moved && matches!(now, Place::NewChat { .. }) {
    desk.places.becomes(&now, &new);
  }
  desk.places.go(new);
}
