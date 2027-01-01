mod list;
mod making;
mod sending;
mod stand;
mod waiting;

pub use list::OfList;
pub use sending::{send, stop, try_again, waits, waits_no_more};
pub use stand::OfLook;
use waiting::hold_again;
pub use waiting::{
  change_goal, compact, hold_planned, let_go, let_go_planned, put_back, put_back_all, put_back_changed, remove,
  send_first, send_now, take_out, tell_now,
};

use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use lurq::core::{Effect, Signal};
use serde::{Deserialize, Serialize};
use simpleharness_link::chat::{ChatId, Message};
use simpleharness_link::later::When;
use simpleharness_link::messages::{Ask, Refusal, Reply, Until, With};
use simpleharness_link::server::Switches;
use simpleharness_link::settings::Settings;
use simpleharness_ui::signals::{Truth, set};
use tokio_util::sync::CancellationToken;

use crate::chat::slash::asks_what_is_offered;
use crate::known::changing::Changing;
use crate::known::connection::{self, asking};
use crate::known::{Choosing, Known, OpenChat, Written, accounts, lock, remembered};
use crate::place::Place;
use list::{List, Listing};
use stand::{BrokeOff, Stand, View};

pub struct Open {
  list: OnceLock<Truth<List, Listing>>,
  first: Mutex<Option<OpenChat>>,
  script_open: tokio::sync::Mutex<()>,
  again: Signal<u64>,
  look: AtomicU64,
}

impl Open {
  pub fn new(first: OpenChat) -> Self {
    Self {
      list: OnceLock::new(),
      first: Mutex::new(Some(first)),
      script_open: tokio::sync::Mutex::new(()),
      again: Signal::new(0),
      look: AtomicU64::new(0),
    }
  }
}

#[derive(Default)]
pub struct Keeping {
  stand: Option<Arc<Truth<Stand, View>>>,
  sending: Option<OnItsWay>,
  /// A chat whose message is on its way moves only if the message comes back.
  moves_to: Option<String>,
  waits_on: Option<(Place, With)>,
  pub goes_at: Option<When>,
  steer: bool,
  is_tried_again: bool,
  comes_back: bool,
  stays_begun: bool,
}

struct OnItsWay {
  stop: CancellationToken,
  begins_no_turn: bool,
}

pub fn next_identity() -> u64 {
  static NEXT: AtomicU64 = AtomicU64::new(1);
  NEXT.fetch_add(1, Ordering::Relaxed)
}

fn list(known: &Known) -> &Truth<List, Listing> {
  let open = &known.0.open;
  open.list.get_or_init(|| {
    let first = lock(&open.first).take();
    let first = first.unwrap_or_else(|| known.0.shown.get_untracked());
    let chats = known.0.chats.clone();
    Truth::new(List::new(first), List::says, move |listing| listing.show(&chats))
  })
}

fn stand(chat: &OpenChat) -> Arc<Truth<Stand, View>> {
  let mut keeping = lock(&chat.keeping);
  let stand = keeping.stand.get_or_insert_with(|| {
    let own = Arc::downgrade(&chat.0);
    let show = move |view: View| {
      if let Some(chat) = own.upgrade().map(OpenChat) {
        view.show(&chat);
      }
    };
    Arc::new(Truth::new(Stand::new(chat.opening.get_untracked()), Stand::says, show))
  });
  stand.clone()
}

pub fn show_what_waited(chat: &OpenChat) {
  stand(chat).change(|_| {});
}

/// Only an effect calls this, so it never runs twice at once. Everybody else asks for it with `show_again`.
pub fn show(known: &Known, place: Place, first_project: Option<String>) {
  known.0.open.again.get();
  let before = known.0.shown.get_untracked();
  let mut stays_in = None;
  let chat = match &place {
    Place::Settings(_) => before.clone(),
    Place::NewChat { project } => {
      let chat = list(known).change(|list| list.new_chat());
      if !chat.sending.get_untracked() {
        let moves_to = lock(&chat.keeping).moves_to.take();
        let wanted = project.clone().or(first_project);
        let goes_to = moves_to.or_else(|| written_in(known, &chat)).or(wanted.clone());
        if let Some(project) = goes_to {
          stays_in = Some(project.clone()).filter(|_| wanted.as_ref() != Some(&project));
          goes_into(&chat, project);
        }
      }
      chat
    }
    Place::Chat(id) => list(known).change(|list| list.chat(*id, known)),
  };
  let number = chat.number.get_untracked();
  known.0.side.turn(before.here(), chat.here());
  if chat != before {
    let left = before.number.get_untracked();
    list(known).change(|list| list.turn(left, number));
    known.0.shown.set(chat.clone());
    if let Some(id) = left {
      leave(known, &before, id);
    }
  }
  match number {
    Some(id) => look(known, &chat, id),
    None => {
      let is_told = |stand: &mut Stand| stand.has_asked_around(chat.project.get_untracked(), connection::number(known));
      if chat != before || !stand(&chat).change(is_told) {
        ask_around(known, &chat);
      }
    }
  }
  if stays_in.is_some() {
    known.0.places.becomes(&place, &Place::NewChat { project: stays_in });
  }
}

/// A mode is chosen for the project it is chosen in, whatever else goes along.
fn goes_into(new: &OpenChat, project: String) {
  if new.project.with_untracked(|now| now.as_ref() != Some(&project)) {
    set(&new.chosen_mode, None);
    set(&new.in_worktree, None);
    new.project.set(Some(project));
  }
}

fn written_in(known: &Known, new: &OpenChat) -> Option<String> {
  let project = new.project.get_untracked().filter(|_| !new.draft.is_empty())?;
  let settings = known.0.settings.get_untracked();
  settings.project(&project).is_some().then_some(project)
}

pub fn project_of_draft(known: &Known) -> Option<String> {
  let chat = list(known).change(|list| list.new_chat());
  written_in(known, &chat)
}

pub fn chat(known: &Known, id: ChatId) -> OpenChat {
  list(known).change(|list| list.beside(id, known))
}

pub fn new_chat(known: &Known) -> OpenChat {
  list(known).change(|list| list.new_chat())
}

pub fn numbers_by_identity(known: &Known) -> Vec<(u64, ChatId)> {
  let open = list(known).change(|list| list.all_open());
  let number = |chat: &OpenChat| Some((chat.identity, chat.number.get_untracked()?));
  open.iter().filter_map(number).collect()
}

pub fn marked(settings: &Settings, switches: Switches) -> Marked {
  let switches = switches
    .into_iter()
    .filter(|(server, _)| settings.server(server).is_some());
  let marked = switches.map(|(server, on)| (settings.mark_of_server(&server).to_owned(), on));
  Marked(marked.collect())
}

fn still_count(settings: &Settings, Marked(marked): &Marked) -> Switches {
  let servers = settings.servers.iter();
  let on = |name: &String| marked.get(settings.mark_of_server(name)).copied();
  let switches = servers.filter_map(|server| Some((server.name.clone(), on(&server.name)?)));
  switches.collect()
}

/// Whoever switches a server for all chats means the one that has not begun as well.
pub fn switched_for_all(known: &Known, chosen: Marked) {
  let chosen = still_count(&known.0.settings.get_untracked(), &chosen);
  set(&new_chat(known).chosen_servers, chosen);
}

fn on_only_in_new(known: &Known) -> Vec<String> {
  let chat = known.0.shown.get();
  let (number, chosen, settings) = (chat.number.get(), chat.chosen_servers.get(), known.0.settings.get());
  let is_off = |server: &str| settings.server(server).is_some_and(|server| !server.on);
  let on = chosen.into_iter().filter(|(server, on)| *on && is_off(server));
  on.filter(|_| number.is_none()).map(|(server, _)| server).collect()
}

pub fn move_new(known: &Known, project: &str) -> bool {
  let chat = list(known).change(|list| list.new_chat());
  let is_free = !chat.sending.get_untracked();
  match is_free {
    true => goes_into(&chat, project.to_owned()),
    false => lock(&chat.keeping).moves_to = Some(project.to_owned()),
  }
  chat.chose(Choosing::Folder, Ok(()));
  is_free
}

pub fn show_again(known: &Known) {
  known.0.open.again.update(|again| *again += 1);
}

fn leave(known: &Known, chat: &OpenChat, id: ChatId) {
  if let Some(look) = stand(chat).change(Stand::leave) {
    let closed = asking(known, Ask::Close { chat: id, look });
    known.spawn(async move { drop(closed.await) });
  }
}

fn look(known: &Known, chat: &OpenChat, id: ChatId) {
  let Some(connection) = connection::number(known) else {
    return;
  };
  // The number is taken while nobody else can look: the higher one is then also the later one.
  let next = || known.0.open.look.fetch_add(1, Ordering::Relaxed) + 1;
  let Some((look, after)) = stand(chat).change(|stand| stand.look(connection, next)) else {
    return;
  };
  let opened = asking(known, Ask::Open { chat: id, after, look });
  hold_again(chat);
  let (window, own) = (Arc::downgrade(&known.0), chat.clone());
  known.spawn(async move {
    let opened = opened.await;
    let has_ended = stand(&own).change(|stand| stand.opened(look, opened));
    if has_ended && let Some(known) = window.upgrade().map(Known) {
      ask_around(&known, &own);
    }
  });
  ask_around(known, chat);
}

fn ask_around(known: &Known, chat: &OpenChat) {
  let (Some(folder), Some(connection)) = (chat.works_in_untracked(), connection::number(known)) else {
    return;
  };
  let number = stand(chat).change(|stand| stand.ask_around(&folder, connection));
  if chat.number.get_untracked().is_none() {
    known.asks_for_worktrees_of(&folder);
  }
  let asked = asking(known, Ask::Surroundings(folder));
  let chat = chat.clone();
  known.spawn(async move {
    if let Ok(Reply::Surroundings(around)) = asked.await {
      stand(&chat).change(|stand| stand.is_around(number, around));
    }
  });
}

/// Only the chat that is shown is open with the runner.
pub fn heard(known: &Known, id: ChatId, look: u64, news: Vec<OfLook>) {
  let chat = known.0.shown.get_untracked();
  if chat.number.get_untracked() != Some(id) {
    return;
  }
  let Some(happened) = stand(&chat).change(|stand| stand.hear(&chat, look, news)) else {
    return;
  };
  if happened.has_ended {
    ask_around(known, &chat);
  }
  for BrokeOff { account, at } in happened.broke_off {
    accounts::broke_off(known, &account, at);
  }
}

pub fn told(known: &Known, news: Vec<OfList>) {
  // The page goes first, or it would show once more a chat that is no longer there.
  let gone = list(known).change(|list| list.gone(&news));
  if !gone.is_empty() {
    let is_gone = |place: &Place| matches!(place, Place::Chat(id) if gone.contains(id));
    known.0.places.forget(is_gone);
  }
  list(known).change(|list| list.take(news));
  if !gone.is_empty() {
    remembered::changed(known);
  }
}

pub fn rules(known: &Known) -> Vec<Effect> {
  let sees = {
    let known = Arc::downgrade(&known.0);
    Effect::new(move || {
      let Some(known) = known.upgrade().map(Known) else {
        return;
      };
      let (place, is_in_front) = (known.0.places.now().get(), known.0.places.in_front().get());
      let listed = known.0.shown.get().listed.get();
      if let (Place::Chat(id), true, Some(listed)) = (place, is_in_front, listed)
        && listed.chat.id == id
      {
        remembered::sees(&known, &listed.chat);
      }
    })
  };
  let looks_around = {
    let was_in_front = AtomicBool::new(known.0.places.in_front().get_untracked());
    let known = Arc::downgrade(&known.0);
    Effect::new(move || {
      let Some(known) = known.upgrade().map(Known) else {
        return;
      };
      let is_in_front = known.0.places.in_front().get();
      if is_in_front && !was_in_front.swap(is_in_front, Ordering::Relaxed) {
        ask_around(&known, &known.0.shown.get_untracked());
      } else {
        was_in_front.store(is_in_front, Ordering::Relaxed);
      }
    })
  };
  let breaks_off = {
    let known = Arc::downgrade(&known.0);
    Effect::new(move || {
      let Some(known) = known.upgrade().map(Known) else {
        return;
      };
      let (chat, lost_at) = (known.0.shown.get(), connection::lost_at(&known));
      if let Some(at) = lost_at {
        stand(&chat).change(|stand| stand.breaks_off(at));
      }
    })
  };
  let is_read = {
    let known = Arc::downgrade(&known.0);
    Effect::new(move || {
      let Some(known) = known.upgrade().map(Known) else {
        return;
      };
      let (chat, all) = (known.0.shown.get(), known.0.not_read.get());
      let own = chat.number.get();
      let own = all.iter().filter(|mail| Some(mail.from) == own).cloned().collect();
      stand(&chat).change(|stand| stand.is_not_read_there(own));
    })
  };
  let moves = {
    let known = Arc::downgrade(&known.0);
    Effect::new(move || {
      let Some(known) = known.upgrade().map(Known) else {
        return;
      };
      let chat = known.0.shown.get();
      // Its worktree is there now.
      if let Some(folder) = chat.works_in()
        && stand(&chat).change(|stand| stand.has_asked_elsewhere(&folder))
      {
        ask_around(&known, &chat);
      }
    })
  };
  let connects = {
    let known = Arc::downgrade(&known.0);
    let told = Mutex::new((None, Vec::new()));
    Effect::new(move || {
      let Some(known) = known.upgrade().map(Known) else {
        return;
      };
      let servers = on_only_in_new(&known);
      known.connection().with(|_| ());
      let Some(connection) = connection::number(&known) else {
        return;
      };
      let mut told = lock(&told);
      // Each runner begins without any.
      let before = if told.0 == Some(connection) { &*told.1 } else { &[] };
      if *before != *servers {
        let asked = asking(&known, Ask::ServersOfNewChat(servers.clone()));
        known.spawn(async move { drop(asked.await) });
      }
      *told = (Some(connection), servers);
    })
  };
  vec![
    sees,
    looks_around,
    breaks_off,
    is_read,
    moves,
    connects,
    making::brings_back_what_waited(known),
  ]
}

pub async fn begin_from(known: &Known, from: ChatId, until: Until) -> Result<(OpenChat, Option<Message>), Refusal> {
  let (chat, left_out) = match connection::ask(known, Ask::BeginFrom { chat: from, until }).await? {
    Reply::BegunFrom { chat, left_out } => (chat, left_out),
    other => unreachable!("the runner answers what it is asked and not {other:?}"),
  };
  Ok((list(known).change(|list| list.has_begun_from(chat, known)), left_out))
}

pub fn taken_back(known: &Known) -> BTreeSet<ChatId> {
  list(known).change(|list| list.taken_back())
}

pub fn were_taken_back(known: &Known, chats: BTreeSet<ChatId>) {
  if !chats.is_empty() {
    list(known).change(|list| list.were_taken_back(chats));
  }
}

pub fn delete_the_taken_back(known: &Known) {
  delete(known, list(known).change(List::still_to_delete));
}

fn delete(known: &Known, chats: impl IntoIterator<Item = ChatId>) {
  for chat in chats {
    // The list hears it from the runner.
    connection::surely(known, Ask::Delete(chat), |_| {});
  }
}

/// By the marks of the servers.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Marked(BTreeMap<String, bool>);

pub struct Unsent {
  pub in_new: Written,
  pub project_of_new: Option<String>,
  pub servers_of_new: Marked,
  pub in_begun: BTreeMap<ChatId, Written>,
  pub changing: BTreeMap<ChatId, Vec<Changing>>,
}

pub fn unsent(known: &Known) -> Unsent {
  let chosen = new_chat(known).chosen_servers.get_untracked();
  Unsent {
    servers_of_new: marked(&known.0.settings.get_untracked(), chosen),
    ..list(known).change(|list| list.unsent())
  }
}

/// Until it is known what is offered, more is hidden than has to be.
pub fn ask_what_may_be_started(known: &Known) {
  let open = list(known).change(|list| list.all_open());
  let all = open.into_iter().chain([new_chat(known)]);
  all
    .filter(OpenChat::may_start_a_script)
    .for_each(|chat| asks_what_is_offered(known, &known.0.runtime, &chat));
}

pub fn write_unsent(known: &Known, unsent: Unsent) {
  let chat = list(known).change(|list| list.put_unsent(unsent.in_begun, unsent.changing));
  let settings = known.0.settings.get_untracked();
  if chat.chosen_servers.with_untracked(Switches::is_empty) {
    set(&chat.chosen_servers, still_count(&settings, &unsent.servers_of_new));
  }
  if chat.draft.text.with_untracked(String::is_empty) {
    set(&chat.draft.text, unsent.in_new.text);
    let project = unsent.project_of_new;
    if let Some(project) = project.filter(|project| settings.project(project).is_some()) {
      goes_into(&chat, project);
    }
  }
}

pub fn from_script(known: &Known, id: ChatId, what: simpleharness_link::scripts::ForWindow) {
  use simpleharness_link::scripts::ForWindow;
  let known = known.clone();
  known.clone().spawn(async move {
    match what {
      ForWindow::Fill(text) => {
        let chat = list(&known).change(|list| list.chat(id, &known));
        simpleharness_ui::signals::until(&chat.sending, |sending| !*sending).await;
        fill(&known, &chat, &text);
      }
      ForWindow::OpenChat { project, text, servers } => {
        // What is switched on the page while this waits counts.
        let servers = marked(&known.0.settings.get_untracked(), servers);
        let _opening = known.0.open.script_open.lock().await;
        let (chat, place) = match for_script(&known, project, &servers).await {
          Ok(pair) => pair,
          Err(why) => {
            list(&known)
              .change(|list| list.chat(id, &known))
              .chose(Choosing::Folder, Err(why));
            return;
          }
        };
        fill(&known, &chat, &text);
        known.0.places.go(place);
      }
    }
  });
}

fn fill(known: &Known, chat: &OpenChat, text: &str) {
  crate::chat::message_box::just_put::is_put(&known.0.clock, chat);
  chat.draft.begins_with(text, &[]);
  known.has_unsent();
}

async fn for_script(known: &Known, project: String, servers: &Marked) -> Result<(OpenChat, Place), Refusal> {
  use crate::chat::attached::queue::Queue;
  let switches = || still_count(&known.0.settings.get_untracked(), servers);
  loop {
    let chat = new_chat(known);
    if chat.sending.get_untracked() {
      simpleharness_ui::signals::until(&chat.sending, |sending| !*sending).await;
      continue;
    }
    if chat.draft.is_empty() && !Queue::of(&chat).with_untracked(|queue| queue.has_any(&chat.draft)) {
      goes_into(&chat, project.clone());
      set(&chat.chosen_servers, switches());
      return Ok((chat, Place::NewChat { project: Some(project) }));
    }
    // Only one unnumbered chat exists. Leave its draft and its pictures in their original project.
    let ask = Ask::BeginDraft {
      in_worktree: known.defaults_to_worktree(&project),
      project: project.clone(),
      servers: switches(),
    };
    let Reply::Begun(id) = known.ask(ask).await? else {
      unreachable!("the runner returns the new chat")
    };
    let separate = list(known).change(|list| list.chat(id, known));
    goes_into(&separate, project);
    return Ok((separate, Place::Chat(id)));
  }
}
