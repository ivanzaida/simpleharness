pub mod all;
mod begins;
mod choose_folder;
mod question;
mod remove;
mod where_to_add;

use std::collections::BTreeSet;
use std::sync::Arc;

use lurq::core::Signal;
use simpleharness_link::messages::{Ask, Refusal, Reply};
use simpleharness_link::project::{Folder, FolderKind};
use simpleharness_link::settings::{Change, Settings};
use simpleharness_link::told;
use simpleharness_link::turn::FailureKind;

use self::all::id_in_list;
pub(crate) use self::begins::{begin_chat, begin_chat_in, new_chat};
pub use self::choose_folder::{ChooseFolder, ChooseFolderProps};
pub use self::question::{FolderQuestion, FolderQuestionProps};
pub use self::remove::{RemoveProject, RemoveProjectProps};
pub(crate) use self::where_to_add::{WhereToAdd, folders_on};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Known;
use crate::place::{Dialog, Opened};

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
  if desk.known.elsewhere().is_some() {
    return desk.dialogs.open(Dialog::ChooseFolder {
      trusted_by: wanted.trusted_by,
      takes_draft: wanted.takes_draft,
    });
  }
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
      checked(&desk.known, folder, trusted_by).await
    }
  };
  let shows = desk.clone();
  errand.run(desk, choosing, move |chosen| is_chosen(&shows, chosen, wanted, asked));
}

async fn checked(known: &Known, folder: Folder, trusted_by: Option<String>) -> Result<Chosen, Refusal> {
  let settings = known.settings().get_untracked();
  match &trusted_by {
    None if settings.project(&folder.path).is_some() => return Ok(Chosen::Taken(folder.path)),
    Some(project) if trusts(&settings, project, &folder.path) => {
      return Err(Refusal {
        kind: FailureKind::Other,
        told: told!("project.is_trusted", folder = folder.path),
      });
    }
    _ => {}
  }
  if folder.kind != FolderKind::Ordinary {
    return Ok(Chosen::Asks(folder));
  }
  take(known, folder.path, trusted_by).await.map(Chosen::Taken)
}

fn is_chosen(desk: &Desk, chosen: Chosen, wanted: Wanted, asked: Option<Opened>) {
  match chosen {
    Chosen::Nothing => {}
    Chosen::Taken(folder) => {
      if let Some(asked) = asked {
        desk.dialogs.close(&asked);
      }
      is_taken(desk, &folder, &wanted);
    }
    Chosen::Asks(folder) => desk.dialogs.open(Dialog::Folder {
      folder,
      trusted_by: wanted.trusted_by,
      takes_draft: wanted.takes_draft,
    }),
  }
}

fn trusts(settings: &Settings, project: &str, folder: &str) -> bool {
  let project = settings.project(project);
  project.is_some_and(|project| project.trusted.iter().any(|trusted| trusted == folder))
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
  if wanted.takes_draft || desk.known.project_of_draft().is_none() {
    begin_chat(desk, folder);
  }
}

/// The list is that of the window, and is folded with this computer.
pub(crate) fn fold(desk: &Desk, folder: &str, folds: bool) {
  let id = id_in_list(desk, folder);
  fold_in(&desk.all()[0].known.remembered().folded, &id, folds);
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
