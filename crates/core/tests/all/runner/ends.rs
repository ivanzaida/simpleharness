use std::fs::File;
use std::io;
use std::path::Path;
use std::sync::{Arc, Condvar, Mutex};
use std::time::Duration;

use serde_json::json;
use simpleharness_core::browser::Browser;
use simpleharness_core::conversation::Chats;
use simpleharness_core::keys::Keys;
use simpleharness_core::mcp::Servers;
use simpleharness_core::scripts::trust::Trust;
use simpleharness_core::secret::Secret;
use simpleharness_core::settings::SettingsStore;
use simpleharness_core::store::Store;
use simpleharness_core::tasks::Outputs;
use simpleharness_core::tools::computer::Computer;
use simpleharness_core::tools::path::OwnData;
use simpleharness_core::tools::web_search::WebSearch;
use simpleharness_core::work::Means;
use simpleharness_core::work::limits::Limits;
use simpleharness_core::work::room::{OfSettings, Parts, Room};
use simpleharness_core::work::usage::Usage;
use simpleharness_core::worktrees::Worktrees;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Message, What};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::serve::Service;
use simpleharness_link::server::{Field, ServerPlace, Value};
use simpleharness_link::settings::{AgentKind, Change, NewAccount, ServerForm, Typed};
use simpleharness_link::turn::{Ended, Helped, HelperNews, Image};
use tokio::time::sleep;
use tokio_util::sync::CancellationToken;
use url::Url;

use super::near::{Accounts, Asked, Near, PAGE, SigningIn, asks, near, near_in, until, web};
use super::screen::{Opened, Screen, is_a_sentence, say, with};
use super::waiting::{Desk, Seats, Set, set};
use super::{means, means_with, project, waits_for, writes};
use crate::sign_in::World;
use crate::support::clock::Played;
use crate::support::files::log_in_use;
use crate::support::keys::MemoryKeys;
use crate::support::model::{Model, Say};
use crate::support::program::here;

pub const A_MOMENT: Duration = Duration::from_millis(300);

#[derive(Default)]
struct HeldKeys {
  keys: MemoryKeys,
  held: Mutex<Held>,
  changed: Condvar,
}

#[derive(Default)]
struct Held {
  held: bool,
  waiting: usize,
}

impl HeldKeys {
  fn hold(&self, held: bool) {
    self.held.lock().unwrap().held = held;
    self.changed.notify_all();
  }

  async fn is_wanted(&self) {
    until(|| self.held.lock().unwrap().waiting > 0).await;
  }
}

impl Keys for HeldKeys {
  fn read(&self, name: &str) -> io::Result<Option<Secret>> {
    self.keys.read(name)
  }

  fn write(&self, name: &str, secret: &Secret) -> io::Result<()> {
    self.keys.write(name, secret)
  }

  fn remove(&self, name: &str) -> io::Result<()> {
    let mut held = self.held.lock().unwrap();
    held.waiting += 1;
    // A test that has failed does not let go.
    let waited = self
      .changed
      .wait_timeout_while(held, Duration::from_secs(30), |held| held.held);
    waited.unwrap().0.waiting -= 1;
    self.keys.remove(name)
  }
}

#[test]
fn runner_takes_a_message_while_a_change_of_the_settings_lasts() {
  let folder = tempfile::tempdir().unwrap();
  let (keys, desk) = (Arc::new(HeldKeys::default()), Desk::new());
  let means = means_with(Arc::new(Seats(desk.clone())), keys.clone());
  near_in(folder.path(), means, async |near| {
    let Set {
      mut one,
      chat,
      account,
      other_account,
      ..
    } = set(near).await;
    let going = NewAccount {
      name: "Going".into(),
      agent: AgentKind::Api {
        name: "Leaving".into(),
        address: Url::parse("https://api.example").unwrap(),
        images: false,
      },
      key: Some(Typed::new("sk-1")),
      model: None,
      effort: None,
    };
    let going = one.change(Change::AddAccount(going)).await.unwrap();
    keys.hold(true);
    let changing = asks(&one, Ask::Change(Change::RemoveAccount(going)));
    keys.is_wanted().await;
    one.say(chat, &account, "One").await;
    one.say(chat, &other_account, "Two").await;
    assert!(changing.waits());
    keys.hold(false);
    assert!(matches!(changing.reply().await, Ok(Reply::Changed(_))));
    let last = |one: &Screen| Some(one.settings.as_ref()?.general.last.as_ref()?.account.clone());
    one.until(|one| last(one).as_ref() == Some(&other_account)).await;
    desk.ends(2);
    one.until_ended(chat, 2).await;
  });
}

#[test]
fn runner_lets_nobody_sign_in_to_what_is_going() {
  let folder = tempfile::tempdir().unwrap();
  let (keys, shared) = (Arc::new(HeldKeys::default()), SigningIn::with([PAGE; 2]));
  let means = means_with(Arc::new(Accounts(shared.clone())), keys.clone());
  near_in(folder.path(), means, async |near| {
    let world = World::new().await;
    let (one, mut other) = (Screen::following(near).await, Screen::following(near).await);
    let slowly = async |change: Change, sign_in: Ask| {
      keys.hold(true);
      let changing = asks(&one, Ask::Change(change));
      keys.is_wanted().await;
      let refusal = other.refused(sign_in).await;
      is_a_sentence(&refusal);
      assert!(refusal.told.sentence.contains("changed or removed"), "{refusal:?}");
      assert!(changing.waits());
      keys.hold(false);
      assert!(matches!(changing.reply().await, Ok(Reply::Changed(_))));
    };

    let account = NewAccount {
      name: "Main".into(),
      agent: AgentKind::Api {
        name: "Scripted".into(),
        address: Url::parse("https://api.example").unwrap(),
        images: false,
      },
      key: Some(Typed::new("sk-1")),
      model: None,
      effort: None,
    };
    let account = one.change(Change::AddAccount(account)).await.unwrap();
    slowly(Change::RemoveAccount(account.clone()), Ask::SignIn(account.clone())).await;

    let form = |key: &str| {
      let ServerForm { mut server, .. } = web("tickets", &world.server());
      if let ServerPlace::Web { headers, .. } = &mut server.place {
        headers.push(Field {
          name: "X-Key".into(),
          value: Value::Locked("typed".into()),
        });
      }
      let typed = [("typed".to_owned(), Typed::new(key))].into();
      ServerForm { server, typed }
    };
    one.change(Change::AddServer(form("one"))).await;
    let sign_in = || Ask::SignInToServer("tickets".into());
    let changed = Change::ChangeServer {
      server: "tickets".into(),
      form: form("two"),
    };
    slowly(changed, sign_in()).await;
    slowly(Change::RemoveServer("tickets".into()), sign_in()).await;
    let refusal = other.refused(sign_in()).await;
    assert!(!refusal.told.sentence.contains("changed or removed"), "{refusal:?}");
    assert_eq!(keys.keys.names(), Vec::<String>::new());

    let signed_in = asks(&other, Ask::SignIn(account.clone()));
    other.until(|other| !other.pages.is_empty()).await;
    assert_eq!(other.pages, [Url::parse(PAGE).unwrap()]);
    one.done(Ask::CancelSignIn(account)).await;
    signed_in.reply().await.unwrap_err();
  });
}

/// The next ask of a window begins only once the one before it has to wait.
pub async fn begun(screen: &Screen, ask: Ask) -> Asked {
  let asked = asks(screen, ask);
  screen.ask(Ask::Remembered).await.unwrap();
  asked
}

/// Nobody else can open it, so the room of this chat is not ready before this is dropped.
pub fn hold_log(near: &Near, chat: ChatId) -> File {
  let log = near.data().join("calls").join(format!("{chat}.jsonl"));
  log_in_use(&log)
}

#[test]
fn runner_stops_also_what_is_only_about_to_begin() {
  near(Arc::new(OfSettings), async |near| {
    let script = [(); 3].map(|()| waits_for("never", false));
    let (mut one, _model, account, project) = near.set_up(script).await;
    let mut other = Screen::following(near).await;
    let begins = async |one: &mut Screen| {
      let chat = one.begin(&project, Some(Mode::Autopilot)).await;
      one.open(chat).await;
      let log = hold_log(near, chat);
      let said = begun(one, say(chat, &account, "go")).await;
      (chat, log, said)
    };

    let (chat, log, said) = begins(&mut one).await;
    let stopped = begun(&other, Ask::StopAll).await;
    sleep(A_MOMENT).await;
    assert!(said.waits() && stopped.waits(), "it may still begin");
    drop(log);
    assert_eq!(stopped.reply().await, Ok(Reply::Done));
    assert!(!near.work.works());
    assert_eq!(said.reply().await, Ok(Reply::Done));
    one.until_ended(chat, 1).await;
    assert_eq!(one.open[&chat].ends(), [Ended::Stopped]);

    let (chat, log, said) = begins(&mut one).await;
    let deleted = begun(&other, Ask::Delete(chat)).await;
    sleep(A_MOMENT).await;
    assert!(deleted.waits());
    drop(log);
    assert_eq!(deleted.reply().await, Ok(Reply::Done));
    let _ = said.reply().await;
    other
      .until(|other| !other.chats.as_ref().unwrap().contains_key(&chat))
      .await;
    assert!(!near.work.works());
    assert!(!near.data().join("calls").join(format!("{chat}.jsonl")).exists());

    let (chat, log, said) = begins(&mut one).await;
    let work = near.work.clone();
    let closed = tokio::spawn(async move { work.close().await });
    sleep(A_MOMENT).await;
    assert!(!closed.is_finished());
    drop(log);
    closed.await.unwrap();
    assert!(!near.work.works());
    let _ = said.reply().await;
    assert!(!near.work.works(), "{chat} goes on");
  });
}

#[test]
fn runner_stops_an_agent_that_has_not_begun_yet() {
  near(Arc::new(OfSettings), async |near| {
    // Whether the first one comes as far as to the model is a matter of time, so both get the same.
    let says = [(); 4].map(|()| Say::text("Done."));
    let (mut one, _model, account, project) = near.set_up(says).await;
    let (chat, elsewhere) = (one.begin(&project, None).await, one.begin(&project, None).await);
    one.open(chat).await;
    one.open(elsewhere).await;
    let log = hold_log(near, chat);
    let said = asks(&one, say(chat, &account, "go"));
    let stopped = begun(&one, Ask::Stop(chat)).await;
    sleep(A_MOMENT).await;
    assert!(said.waits() && stopped.waits(), "it may still begin");
    one.say(elsewhere, &account, "go").await;
    one.until_ended(elsewhere, 1).await;
    assert_eq!(one.open[&elsewhere].ends(), [Ended::Done]);
    let again = asks(&one, say(chat, &account, "go on"));
    drop(log);
    for asked in [said, stopped, again] {
      assert_eq!(asked.reply().await, Ok(Reply::Done));
    }
    one.until_ended(chat, 2).await;
    assert_eq!(one.open[&chat].ends(), [Ended::Stopped, Ended::Done]);
  });
}

#[test]
fn runner_stops_what_was_asked_right_before() {
  const ROUNDS: usize = 200;
  near(Arc::new(OfSettings), async |near| {
    let never = CancellationToken::new();
    let script = (0..ROUNDS).map(|_| Say::after(&never, Say::text("Too late.")));
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, None).await;
    one.open(chat).await;
    for round in 0..ROUNDS {
      let begins = match round % 2 {
        0 => say(chat, &account, "go"),
        _ => Ask::TryAgain {
          chat,
          with: with(&account),
        },
      };
      let replies = tokio::join!(one.ask(begins), one.ask(Ask::Stop(chat)));
      assert_eq!(replies, (Ok(Reply::Done), Ok(Reply::Done)));
      one.until_ended(chat, round + 1).await;
    }
    assert_eq!(one.open[&chat].ends(), vec![Ended::Stopped; ROUNDS]);
  });
}

#[tokio::test]
async fn runner_keeps_the_output_of_all_chats_within_one_limit() {
  let folder = tempfile::tempdir().unwrap();
  let store = Arc::new(Store::open(&folder.path().join("test.db")).unwrap());
  let Means {
    keys,
    home,
    agents,
    browser,
    searchers,
    usage_not_twice_within,
    notifier: _,
    clock: _,
    git,
    computer,
    updates: _,
    storage: _,
    others: _,
    reports: _,
    shell: _,
  } = means(Arc::new(OfSettings));
  let settings = SettingsStore::open(store.clone(), keys.clone(), folder.path());
  let settings = Arc::new(settings.await.unwrap());
  let limits = Arc::new(Limits::open(store.clone(), settings.clone()).await.unwrap());
  let usage = Usage::open(
    store.clone(),
    settings.clone(),
    agents.clone(),
    limits.clone(),
    usage_not_twice_within,
  );
  let chats = Arc::new(Chats::open(store.clone()).await.unwrap());
  let parts = Arc::new(Parts {
    computer: Computer::new(computer, chats.clone(), settings.clone()).0,
    limits,
    usage: Arc::new(usage.await.unwrap()),
    worktrees: Arc::new(Worktrees::new(store.clone(), folder.path().join("data"), git)),
    chats,
    trust: Arc::new(Trust::new(store)),
    settings,
    agents,
    servers: Arc::new(Servers::new(keys)),
    browser: Browser::with(browser),
    pages: Arc::default(),
    search: Arc::new(WebSearch::new(searchers.unwrap())),
    data: OwnData::new(folder.path().join("data"), Vec::new()),
    logs: folder.path().join("calls"),
    home,
    outputs: Outputs::with_room(150),
    lists: Default::default(),
    models: Default::default(),
    clock: Played::anywhere(),
    rooms: Default::default(),
  });
  let prints = || {
    Say::call(
      "run_command",
      json!({"command": here("'x' * 100", "printf 'x%.0s' {1..100}")}),
    )
  };
  let model = Model::start([prints(), Say::text("One."), prints(), Say::text("Two.")]).await;
  let project = project(folder.path()).to_str().unwrap().to_owned();
  parts
    .settings
    .change(Change::AddProject(project.clone()))
    .await
    .unwrap();
  let account = NewAccount {
    name: "Main".into(),
    agent: AgentKind::Api {
      name: "Scripted".into(),
      address: Url::parse(&model.url).unwrap(),
      images: false,
    },
    key: None,
    model: Some("scripted".into()),
    effort: None,
  };
  let account = parts
    .settings
    .change(Change::AddAccount(account))
    .await
    .unwrap()
    .unwrap();
  let runs = async || {
    let chat = parts.chats.begin(&project, Mode::Autopilot).await.unwrap();
    let room = Room::open(parts.clone(), chat.id(), &CancellationToken::new())
      .await
      .unwrap();
    let message = Message {
      text: "go".into(),
      images: Vec::new(),
      command: None,
      device: None,
    };
    room
      .say(message, &with(&account), None, &CancellationToken::new())
      .await
      .unwrap();
    until(|| !room.works()).await;
    room
  };
  let kept = |room: &Room| room.tasks().watch().borrow().len();
  let one = runs().await;
  assert_eq!(kept(&one), 1);
  let other = runs().await;
  assert_eq!((kept(&one), kept(&other)), (0, 1));
}

pub fn ends_of_helpers(open: &Opened) -> Vec<Ended> {
  let ends = open.entries.iter().filter_map(|entry| match &entry.what {
    What::Helped(Helped {
      what: HelperNews::Ended(ended),
      ..
    }) => Some(ended.clone()),
    _ => None,
  });
  ends.collect()
}

pub fn running(screen: &Screen, chat: ChatId) -> usize {
  let tasks = screen.open[&chat].tasks.iter().flatten();
  tasks.filter(|task| !task.state.is_over()).count()
}

#[test]
fn runner_stops_what_works_and_nothing_else() {
  near(Arc::new(OfSettings), async |near| {
    let delegates = json!({"agent": "Scripted", "task": "look"});
    let script = [
      waits_for("never", true),
      waits_for("never", false),
      Say::call("delegate", delegates),
      waits_for("never", false),
      Say::text("Alone, then."),
      waits_for("never", false),
      writes("notes.txt", "x"),
    ];
    let (mut screen, _model, account, project) = near.set_up(script).await;
    let begins = async |screen: &mut Screen, mode| {
      let chat = screen.begin(&project, Some(mode)).await;
      screen.open(chat).await;
      screen.say(chat, &account, "go").await;
      chat
    };

    let first = begins(&mut screen, Mode::Autopilot).await;
    screen.until(|screen| running(screen, first) == 2).await;
    screen.done(Ask::Stop(first)).await;
    screen.until_ended(first, 1).await;
    assert_eq!(screen.open[&first].ends(), [Ended::Stopped]);
    screen.until(|screen| running(screen, first) == 1).await;
    screen.until(|screen| screen.commands(first) == Some(1)).await;
    assert!(near.work.works());

    let second = begins(&mut screen, Mode::Autopilot).await;
    screen.until(|screen| running(screen, second) == 1).await;
    let stop = |helper| Ask::StopHelper { chat: second, helper };
    screen.done(stop(2)).await;
    assert_eq!(running(&screen, second), 1);
    screen.done(stop(1)).await;
    screen.until_ended(second, 1).await;
    assert_eq!(ends_of_helpers(&screen.open[&second]), [Ended::Stopped]);
    assert_eq!(screen.open[&second].ends(), [Ended::Done]);
    assert_eq!(screen.open[&second].text(), "Alone, then.");

    let third = begins(&mut screen, Mode::Autopilot).await;
    screen.until(|screen| running(screen, third) == 1).await;
    let fourth = begins(&mut screen, Mode::Read).await;
    screen.until_asked(fourth).await;
    assert_eq!(running(&screen, first), 1);
    screen.done(Ask::StopAll).await;
    assert!(!near.work.works());
    for chat in [third, fourth] {
      screen.until_ended(chat, 1).await;
      assert_eq!(screen.open[&chat].ends(), [Ended::Stopped]);
    }
    for chat in [first, second, third, fourth] {
      screen.until(|screen| running(screen, chat) == 0).await;
      screen.until(|screen| screen.commands(chat) == Some(0)).await;
    }
    assert!(screen.open[&fourth].asked().is_empty());
  });
}

#[test]
fn runner_leaves_an_agent_at_work_whose_account_is_removed() {
  near(Arc::new(OfSettings), async |near| {
    let script = [
      waits_for("go", false),
      writes("notes.txt", "x"),
      Say::text("Done."),
      Say::text("Here I am."),
    ];
    let (mut screen, model, account, project) = near.set_up(script).await;
    let other = screen.add_account("Work", &model.url).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "go").await;
    screen.until(|screen| running(screen, chat) == 1).await;

    screen.change(Change::RemoveAccount(account.clone())).await;
    let knows = |screen: &Screen| {
      let settings = screen.settings.as_ref().unwrap();
      settings.accounts.iter().any(|known| known.id == account)
    };
    screen.until(|screen| !knows(screen)).await;
    assert_eq!((running(&screen, chat), near.work.works()), (1, true));
    File::create(Path::new(&project).join("go")).unwrap();
    screen.until_ended(chat, 1).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Done]);
    assert_eq!(screen.open[&chat].text(), "Done.");
    assert!(Path::new(&project).join("notes.txt").exists());

    is_a_sentence(&screen.refused(say(chat, &account, "And now?")).await);
    screen.say(chat, &other, "And now?").await;
    screen.until_ended(chat, 2).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Done, Ended::Done]);
    let words = model.asked()[3].body["messages"].to_string();
    assert!(words.contains("notes.txt") && words.contains("And now?"), "{words}");
  });
}

const PICTURE: &[u8] = &[
  0x89, 0x50, 0x4e, 0x47, 0x0d, 0x0a, 0x1a, 0x0a, 0, 0, 0, 0x0d, 0x49, 0x48, 0x44, 0x52, 0, 0, 0, 1, 0, 0, 0, 1, 8, 6,
  0, 0, 0, 0x1f, 0x15, 0xc4, 0x89, 0, 0, 0, 0x0d, 0x49, 0x44, 0x41, 0x54, 0x78, 0xda, 0x63, 0x64, 0xf8, 0xcf, 0x50,
  0x0f, 0, 3, 0x86, 1, 0x80, 0x5a, 0x34, 0x7d, 0x6b, 0, 0, 0, 0, 0x49, 0x45, 0x4e, 0x44, 0xae, 0x42, 0x60, 0x82,
];

#[test]
fn runner_takes_a_picture_and_gives_it_back() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, _model, account, project) = near.set_up([Say::text("I see.")]).await;
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    let sent = |text: &str, images: Vec<Image>| Ask::Say {
      thinking_since: None,
      chat,
      message: Message {
        text: text.into(),
        images,
        command: None,
        device: None,
      },
      with: with(&account),
      place: None,
    };
    for nothing in ["", " \n\t "] {
      is_a_sentence(&screen.refused(sent(nothing, Vec::new())).await);
    }
    let picture = Image {
      media_type: "image/png".into(),
      bytes: PICTURE.into(),
    };
    screen.done(sent("", vec![picture.clone()])).await;
    screen.until_ended(chat, 1).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Done]);
    let first = &screen.open[&chat].entries[0];
    assert_eq!(first.what, What::Said(String::new()));
    let [shown] = &first.pictures[..] else {
      panic!("{first:?}")
    };
    assert_eq!(shown.media_type, "image/png");
    let of = |name: &str| Ask::Picture {
      chat,
      name: name.into(),
    };
    assert_eq!(screen.ask(of(&shown.name)).await, Ok(Reply::Picture(Some(picture))));
    assert_eq!(screen.ask(of("another")).await, Ok(Reply::Picture(None)));
  });
}
