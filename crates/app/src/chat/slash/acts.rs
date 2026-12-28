use std::sync::Arc;

use simpleharness_link::messages::Refusal;
use simpleharness_link::told;
use simpleharness_link::turn::FailureKind;
use simpleharness_ui::signals::until;

use super::ours::Ours;
use crate::chat::attached::Attaching;
use crate::chat::attached::queue::{Queue, ToRead, change};
use crate::chat::message_box::just_put::is_put;
use crate::chat::{agent_menu, under_box};
use crate::desk::Desk;
use crate::frame::shortcuts;
use crate::known::{Attached, Editing, OpenChat};
use crate::place::{Page, Pane, Place};

pub fn acts(desk: &Desk, chat: &OpenChat, ours: Ours) {
  if matches!(ours, Ours::Plan | Ours::Goal | Ours::Review) {
    return;
  }
  // The second Enter of a double press was meant for this as well, and not for what stands in the box after it.
  is_put(&desk.clock, chat);
  match ours {
    Ours::Plan | Ours::Goal | Ours::Review | Ours::Init => {}
    Ours::New => goes_into_a_new_chat(desk, chat),
    // The runner says the same of one that was written.
    Ours::Compact if edits_an_earlier_one(chat) => {
      let refusal = Refusal {
        kind: FailureKind::Other,
        told: told!("compact.not_instead"),
      };
      chat.refused.set(Some(refusal.into()));
    }
    Ours::Compact => {
      if let Some(with) = chat.sends_with() {
        chat.compact("", with);
      }
    }
    Ours::Model => agent_menu::open(chat),
    Ours::Mode => under_box::open_modes(chat),
    Ours::Usage => under_box::open_accounts(chat),
    Ours::Changes => desk.side.open(Pane::Changes { file: None }),
    Ours::Browser => {
      desk.pages.show(chat);
      desk.side.open(Pane::Browser);
    }
    Ours::Search => shortcuts::search(desk),
    Ours::Servers => desk.places.go(Place::Settings(Page::Servers)),
  }
}

fn edits_an_earlier_one(chat: &OpenChat) -> bool {
  let earlier = |editing: &Arc<Editing>| editing.earlier();
  chat
    .editing
    .with_untracked(|editing| editing.as_ref().and_then(earlier).is_some())
}

fn goes_into_a_new_chat(desk: &Desk, chat: &OpenChat) {
  let draft = chat.in_box_untracked();
  let is_empty = draft.is_empty() && Queue::of(chat).with_untracked(|queue| queue.awaited(&draft)) == 0;
  if is_empty {
    return desk.new_chat();
  }
  if chat.number.get_untracked().is_none() {
    return;
  }
  let (pictures, still_read) = change(&Queue::of(chat), |queue| {
    (draft.pictures.get_untracked(), queue.gives_away(&draft))
  });
  let along = Along {
    desk: desk.clone(),
    from: chat.clone(),
    text: draft.text.get_untracked().trim().to_owned(),
    pictures,
    still_read,
  };
  draft.is_emptied();
  let new = desk.known.new_chat();
  if !new.sending.get_untracked() {
    return along.goes_into(&new);
  }
  // Its box is emptied once the runner has its message, and after that there is another new chat.
  desk.spawn(async move {
    until(&new.sending, |is_sending| !is_sending).await;
    let new = along.desk.known.new_chat();
    along.goes_into(&new);
  });
}

struct Along {
  desk: Desk,
  from: OpenChat,
  text: String,
  pictures: Arc<[Attached]>,
  still_read: Vec<ToRead>,
}

impl Along {
  /// There is only one new chat, and it can have words of its own already: then these stand before them.
  fn goes_into(self, new: &OpenChat) {
    let Self {
      desk,
      from,
      text,
      pictures,
      still_read,
    } = self;
    let settings = desk.known.settings().get_untracked();
    let project = from.project.get_untracked();
    // The words can name files of the project that this chat is in, unless it was removed.
    let project = project.filter(|folder| settings.project(folder).is_some());
    if let Some(project) = &project {
      desk.known.move_new(project);
    }
    new.draft.begins_with(&text, &pictures);
    let attaching = Attaching {
      desk: desk.clone(),
      chat: new.clone(),
    };
    still_read.into_iter().for_each(|what| attaching.goes_on_with(what));
    is_put(&desk.clock, new);
    match project {
      Some(_) => desk.places.go(Place::NewChat { project }),
      None => desk.new_chat(),
    }
    desk.known.has_unsent();
  }
}
