mod settings;

use std::time::Duration;

use simpleharness::address::comes_with;
use simpleharness::computers::Computers;
use simpleharness::known::Busy;
use simpleharness::place::Place;
use simpleharness::way::{Computer, Stop};
use simpleharness_link::address::Address;
use simpleharness_link::chat::ChatId;
use simpleharness_link::commands::{Command, Offered, Whose};
use simpleharness_link::devices::{self, Line, Stands, Updating};
use simpleharness_link::folders::Subfolder;
use simpleharness_link::messages::{Ask, News, Reply};
use simpleharness_link::notice::{Notice, ShownNotice};
use simpleharness_link::project::Origin;
use simpleharness_link::settings::{Change, Project};
use simpleharness_link::told;
use simpleharness_link::turn::Ended;
use simpleharness_link::update::{self, Offer};

use crate::support::conversation::Conversation;
use crate::support::keeper::{HERE, LAPTOP, MINI, RELAY, connected, device};
use crate::support::scene::{self, CSV, FERRY_TIMES, Far, PARSER, ROUTES, codex, now};
use crate::support::screen::Screen;
use crate::support::stage::{Reach, Stage};
use crate::support::world::World;

const MINUTE: u64 = 60_000;
const FERRY_THERE: &str = "/home/kim/ferry-times";
const BOT: &str = "/home/kim/timetable-bot";
/// It has the number of a chat on this computer.
const TIDES: ChatId = CSV;
const BOT_CHAT: ChatId = 8;
const WORKS: ChatId = 9;

fn done(id: ChatId, project: &str, title: &str, ago: u64) -> Conversation {
  let mut chat = Conversation::new(id, project, title, 0);
  chat.said("Go on.");
  chat.begins(&codex());
  chat.text(&format!("{title} is done."));
  chat.ends(Ended::Done);
  chat.ends_at(now() - ago);
  chat
}

fn ferry() -> Origin {
  Origin {
    address: "github.com/kim/ferry-times".into(),
    path: String::new(),
  }
}

fn this_pc() -> Stage {
  let mut world = scene::world();
  world.origins.insert(FERRY_TIMES.into(), Some(ferry()));
  let stage = Stage::with(world);
  stage.keeper.change(|stands| {
    *stands = connected();
    stands.devices.retain(|device| device.id == MINI);
  });
  stage
}

fn mini_pc(first: &Stage) -> Stage {
  let mut world = World::first();
  let project = |folder: &str| Project {
    folder: folder.into(),
    ..Project::default()
  };
  world.settings.projects = vec![project(FERRY_THERE), project(BOT)];
  world.origins.insert(FERRY_THERE.into(), Some(ferry()));
  world.chats = vec![
    done(TIDES, FERRY_THERE, "Tides of the harbour", MINUTE),
    done(BOT_CHAT, BOT, "Answer in the chat", 3 * MINUTE),
  ];
  Stage::beside(first, "Mini PC", world)
}

fn folder(name: &str) -> Subfolder {
  Subfolder {
    name: name.into(),
    has_git: name != "timetable-data",
    is_project: name == "ferry-times" || name == "timetable-bot",
    is_link: false,
  }
}

fn with_folders(mini: &Stage) {
  let code = [
    "backup-scripts",
    "ferry-times",
    "home-server",
    "timetable-bot",
    "timetable-data",
  ];
  mini.change(|world| {
    world.disk = vec![
      ("/home/kim".into(), code.map(folder).into()),
      ("/home/kim/timetable-data".into(), vec![folder("tides")]),
    ];
  });
}

fn project(folder: &str) -> String {
  format!("project-{folder}")
}

fn bot() -> String {
  project(&format!("{MINI}:{BOT}"))
}

fn stop(computers: &Computers) -> Stop {
  computers.way().stop().get_untracked()
}

fn chat_on(on: u32, chat: ChatId) -> Stop {
  Stop {
    at: Computer(on),
    place: Place::Chat(chat),
  }
}

fn new_on(on: u32, project: &str) -> Stop {
  Stop {
    at: Computer(on),
    place: Place::NewChat {
      project: Some(project.into()),
    },
  }
}

fn offline(stage: &Stage) {
  stage.reach(Reach::NoData(told!("device.offline")));
  stage.cut();
}

#[test]
fn computers_stand_in_one_list_with_each_repository_once() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.settle();
  let rows = screen.ids("project-");
  let of_ferry = rows
    .iter()
    .filter(|id| id.contains("ferry-times") && id.ends_with("-new-chat"));
  assert_eq!(of_ferry.count(), 1, "{rows:?}");
  let y = |screen: &mut Screen, id: &str| screen.bounds(id).y;
  // By the last change, whatever computer they are on.
  let (csv, tides, parser) = (
    y(&mut screen, "chat-7"),
    y(&mut screen, "chat-1-7"),
    y(&mut screen, &format!("chat-{PARSER}")),
  );
  assert!(csv < tides && tides < parser, "{csv} {tides} {parser}");
  assert_eq!(screen.label("chat-1-7-computer"), "Mini PC");
  assert!(!screen.is_there("chat-7-computer"));
  assert!(screen.text(&bot()).contains("Mini PC"), "{}", screen.text(&bot()));
  assert!(!screen.text(&project(FERRY_TIMES)).contains("Mini PC"));
  screen.picture("computers-in-one-list");

  // One of two chats with the same number.
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  assert_eq!(stop(&computers), chat_on(1, TIDES));
  screen.settle();
  screen.picture("computers-chat-of-another");
  screen.click("chat-7");
  screen.awaits("Last CSV row missing");
  assert_eq!(stop(&computers), chat_on(0, CSV));
}

#[test]
fn computers_take_what_is_done_to_a_chat_to_its_own() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.settle();
  screen.right_click("chat-1-7");
  screen.awaits_id("chat-archive");
  screen.settle();
  screen.click("chat-archive");
  screen.until("it is archived", |screen| !screen.is_there("chat-1-7"));
  let puts = |ask: &Ask| matches!(ask, Ask::PutAway { chat: TIDES, .. }).then_some(());
  assert_eq!((mini.asked(puts).len(), stage.asked(puts).len()), (1, 0));
  assert!(screen.is_there("chat-7"));
}

#[test]
fn computers_begin_a_chat_where_the_project_was_used_last() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  // On this computer one works, and that is the last change.
  stage.chat(ROUTES, |chat| chat.ends_at(now()));
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.settle();
  screen.click(&format!("{}-new-chat", bot()));
  screen.until("a new chat is there", |_| stop(&computers) == new_on(1, BOT));
  screen.settle();
  assert!(!screen.is_there("under-box-computer-menu"));

  screen.click(&format!("{}-new-chat", project(FERRY_TIMES)));
  screen.until("a new chat is here", |_| stop(&computers) == new_on(0, FERRY_TIMES));
  screen.settle();
  screen.write("Which ferries run at night?");
  screen.settle();
  screen.click("under-box-computer");
  screen.awaits_id("choose-computer-1");
  screen.settle();
  screen.picture("computers-menu");
  screen.click("choose-computer-1");
  screen.until("it is there", |_| stop(&computers) == new_on(1, FERRY_THERE));
  screen.settle();
  assert!(screen.shows("Which ferries run at night?"));
  screen.picture("computers-new-chat");
  screen.key("Enter");
  let begun = |ask: &Ask| matches!(ask, Ask::Begin { .. } | Ask::BeginInWorktree { .. }).then_some(());
  screen.until("it has begun there", |_| mini.asked(begun).len() == 1);
  assert_eq!(stage.asked(begun).len(), 0);
}

#[test]
fn computers_that_go_offline_keep_what_is_shown_and_hold_up_no_other() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  offline(&mini);
  screen.awaits("Mini PC has been offline since");
  screen.settle();
  assert!(screen.shows("Tides of the harbour is done."));
  assert_eq!(screen.label("chat-1-7-computer"), "Mini PC offline");
  assert!(screen.text(&bot()).contains("Mini PC offline"));
  screen.picture("computers-offline");

  // This computer knows nothing of it.
  screen.click("chat-7");
  screen.awaits("Last CSV row missing");
  assert!(!screen.shows("has been offline"));
  assert_eq!(stop(&computers), chat_on(0, CSV));

  mini.reach(Reach::Works);
  let desk = computers.of_untracked(Computer(1)).unwrap();
  desk.known.try_again();
  screen.until("it is back", |_| desk.known.is_there());
  screen.settle();
  assert_eq!(screen.label("chat-1-7-computer"), "Mini PC");
}

#[test]
fn computers_that_go_offline_show_their_work_as_it_was_last_seen() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let mut works = scene::csv(Far::Runs);
  works.listed.id = WORKS;
  works.listed.project = FERRY_THERE.into();
  mini.change(|world| world.chats.push(works));
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-9");
  screen.awaits("Runs the new tests");
  screen.settle();
  assert!(!screen.shows("as of"));
  offline(&mini);
  screen.awaits("as of");
  screen.settle();
  assert!(screen.shows("Runs the new tests"));
  assert!(!screen.shows("broke off"), "its agents go on");
  assert!(screen.ids("at-work").is_empty());
  screen.picture("computers-last-seen");
}

#[test]
fn computers_say_if_the_relay_is_what_does_not_answer() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  stage
    .keeper
    .change(|stands| stands.relay.as_mut().unwrap().line = Line::NotReached);
  mini.reach(Reach::NoData(told!("device.relay_away")));
  mini.cut();
  screen.awaits("relay.kim.dev hasn’t answered since");
}

fn updating(stage: &Stage, now: Updating) {
  stage.keeper.change(|stands| stands.devices[0].updating = now);
}

fn wants(stops_everything: bool, by_itself: bool) -> devices::Ask {
  devices::Ask::Update {
    device: MINI.into(),
    stops_everything,
    by_itself,
  }
}

#[test]
fn computers_have_an_older_one_updated_and_say_what_it_waits_for() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  stage.keeper.asked();
  mini.reach(Reach::Older("0.0.1".into()));
  mini.cut();
  screen.awaits("It is being updated, and its chats open again by themselves.");
  assert!(!screen.is_there("update-that-computer"));
  assert_eq!(screen.label("chat-1-7-computer"), "Mini PC");
  updating(&stage, Updating::Waits);
  screen.awaits("Once nothing does, it is updated by itself.");
  let asked = stage.keeper.asked();
  assert!(
    !asked.is_empty() && asked.iter().all(|ask| *ask == wants(false, true)),
    "{asked:?}"
  );
  screen.settle();
  screen.picture("computers-older");

  screen.click("update-that-computer");
  screen.wait(Duration::from_secs(1));
  screen.settle();
  // It is looked for again every few seconds, and nothing is asked anew for that.
  assert_eq!(stage.keeper.asked(), [wants(true, false)]);
  updating(&stage, Updating::Goes);
  screen.awaits("It is being updated");
  let why = "There is no room on the disk.".into();
  updating(&stage, Updating::Failed { why });
  screen.awaits("It couldn’t be updated. Mini PC says: There is no room on the disk.");
  screen.settle();
  screen.picture("computers-older-failed");
  screen.click("update-that-computer");
  screen.wait(Duration::from_secs(1));
  assert_eq!(stage.keeper.asked(), [wants(false, false)]);

  mini.reach(Reach::Works);
  screen.until("its chats are open again", |screen| {
    screen.wait(Duration::from_secs(1));
    !screen.shows("still has simpleharness")
  });
}

#[test]
fn computers_offer_the_update_of_this_one_if_another_is_newer() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  stage.keeper.asked();
  mini.reach(Reach::Newer("9.0.0".into()));
  mini.cut();
  screen.awaits("Mini PC already has simpleharness 9.0.0, and this window is");
  screen.settle();
  screen.picture("computers-newer");
  screen.click("update-this-computer");
  screen.until("nothing is offered here", |screen| {
    screen.wait(Duration::from_secs(1));
    screen.shows("There is no newer version for this computer now.")
  });
  assert!(!screen.is_there("update"));
  stage.change(|world| {
    world.update.offer = Some(Offer {
      version: "9.0.0".into(),
      notes: String::new(),
    });
  });
  screen.settle();
  screen.click("update-this-computer");
  screen.awaits_id("update");
  assert_eq!(stage.keeper.asked(), []);
}

#[test]
fn computers_do_not_call_one_offline_that_breaks_off_and_try_it_again() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  let there = computers.of_untracked(Computer(1)).unwrap();
  screen.click("chat-1-7");
  let met = || mini.asked(|ask| matches!(ask, Ask::Follow).then_some(())).len();
  for times in 1..=3 {
    screen.until("it is there", |_| met() == times && there.known.is_there());
    mini.cut();
  }
  screen.awaits("Mini PC can be reached, but the connection breaks off each time.");
  screen.settle();
  assert_eq!(screen.label("chat-1-7-computer"), "Mini PC");
  assert!(!screen.shows("offline"));

  screen.wait(Duration::from_secs(50));
  assert!(there.known.is_away(), "it is not asked all the time");
  screen.wait(Duration::from_secs(15));
  screen.until("it is there without a press", |_| there.known.is_there());
}

#[test]
fn computers_let_go_of_one_that_is_updated_and_come_back() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  let version = "9.0.0".into();
  mini.change(|world| world.update.stands = update::Stands::Installing { version });
  screen.awaits("The connection to Mini PC is gone.");
  assert!(!screen.desk.known.is_away());
  mini.change(|world| world.update.stands = update::Stands::AtRest);
  let there = computers.of_untracked(Computer(1)).unwrap();
  screen.wait(Duration::from_secs(10));
  assert!(there.known.is_away());
  screen.until("it is there again", |screen| {
    screen.wait(Duration::from_secs(1));
    there.known.is_there()
  });
}

#[test]
fn computers_take_no_key_from_the_chat_in_front_as_a_page_of_another_closes() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  let there = computers.of_untracked(Computer(1)).unwrap();
  there.show_beside(&"https://tides.example/".parse().unwrap());
  screen.settle();
  screen.click("played-page");
  screen.settle();
  // By a key or a notice, so nothing was pressed beside the page.
  screen.desk.places.go(Place::Chat(CSV));
  screen.awaits("Last CSV row missing");
  screen.settle();
  screen.write("Go on.");
  screen.settle();
  screen.wait(Duration::from_secs(1));
  mini.web().last().closes_by_itself();
  screen.until("it has closed itself", |_| mini.web().pages().is_empty());
  screen.key("Enter");
  let says = |ask: &Ask| matches!(ask, Ask::Say { chat: CSV, .. }).then_some(());
  screen.until("it is sent", |_| !stage.asked(says).is_empty());
}

#[test]
fn computers_offer_another_one_if_no_chat_can_begin_there() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  let there = computers.of_untracked(Computer(1)).unwrap();
  there.places.go(Place::NewChat {
    project: Some(FERRY_THERE.into()),
  });
  screen.settle();
  screen.write("Which ferries run at night?");
  offline(&mini);
  screen.awaits("Mini PC is offline, so no chat can begin there.");
  screen.settle();
  screen.picture("computers-new-chat-offline");
  screen.click("use-another-computer");
  screen.until("it is here", |_| stop(&computers) == new_on(0, FERRY_TIMES));
  screen.settle();
  assert!(screen.shows("Which ferries run at night?"));
}

#[test]
fn computers_find_the_chats_of_all() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.key("Ctrl+K");
  screen.awaits_id("search-chats");
  screen.write("tides mini");
  screen.awaits("ferry-times, Mini PC");
  screen.settle();
  screen.picture("computers-search");
  screen.key("Enter");
  screen.until("it is open", |_| stop(&computers) == chat_on(1, TIDES));
}

#[test]
fn computers_lose_a_project_on_each_that_is_there() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  let removed = |ask: &Ask| match ask {
    Ask::Change(Change::RemoveProject(folder)) => Some(folder.clone()),
    _ => None,
  };
  let ferry = project(FERRY_TIMES);
  screen.settle();
  screen.hover(&ferry);
  screen.click(&format!("{ferry}-more"));
  screen.awaits_id(&format!("{ferry}-remove"));
  screen.settle();
  screen.click(&format!("{ferry}-remove"));
  screen.awaits_id("remove-project");
  screen.settle();
  assert!(
    screen.text("on-which").ends_with("and Mini PC."),
    "{}",
    screen.text("on-which")
  );
  screen.picture("computers-remove-project");
  offline(&mini);
  screen.awaits("It stays in the list of Mini PC");
  screen.settle();
  screen.click("remove");
  screen.until("the question is gone", |screen| !screen.is_there("remove-project"));
  assert_eq!(stage.asked(removed), [FERRY_TIMES]);
  assert_eq!(mini.asked(removed), [""; 0]);
}

#[test]
fn computers_lose_a_project_on_the_second_try_as_well() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  let removes = |ask: &Ask| matches!(ask, Ask::Change(Change::RemoveProject(_)));
  mini.refuses(removes, "Not now.");
  let ferry = project(FERRY_TIMES);
  screen.settle();
  screen.hover(&ferry);
  screen.click(&format!("{ferry}-more"));
  screen.awaits_id(&format!("{ferry}-remove"));
  screen.settle();
  screen.click(&format!("{ferry}-remove"));
  screen.awaits_id("remove-project");
  screen.settle();
  screen.click("remove");
  screen.awaits("Not now.");
  screen.settle();
  mini.obeys();
  screen.click("remove");
  screen.until("the question is gone", |screen| !screen.is_there("remove-project"));
  let asked = |ask: &Ask| removes(ask).then_some(());
  assert_eq!((stage.asked(asked).len(), mini.asked(asked).len()), (1, 2));
}

#[test]
fn computers_show_the_notices_of_another_here_and_a_press_opens_its_chat() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.settle();
  screen.click("chat-7");
  let used = |ask: &Ask| match ask {
    Ask::IsUsed { is_elsewhere } => Some(*is_elsewhere),
    _ => None,
  };
  screen.until("both know that it is used", |_| {
    (&*mini.asked(used), &*stage.asked(used)) == (&[true], &[false])
  });
  let notice = Notice {
    what: "Codex is done".into(),
    of: "Tides of the harbour \u{b7} ferry-times".into(),
    words: None,
    needs_person: false,
  };
  mini.tells(&News::Notice {
    chat: TIDES,
    notice: Some(notice.clone()),
    mark: 3,
  });
  let shows = |ask: &Ask| match ask {
    Ask::ShowNotice {
      computer,
      name,
      chat: TIDES,
      notice,
      ..
    } if computer == MINI && name == "Mini PC" => Some(notice.clone()),
    _ => None,
  };
  screen.until("the runner here shows it", |_| {
    stage.asked(shows) == [Some(notice.clone())]
  });

  let address = Address::on(MINI, TIDES).unwrap();
  comes_with(&computers, &address.to_string());
  screen.awaits("Tides of the harbour is done.");
  assert_eq!(stop(&computers), chat_on(1, TIDES));
  // Nobody takes it away if it came before the window did.
  screen.until("it goes, for it is seen", |_| stage.asked(shows).last() == Some(&None));
  comes_with(&computers, &Address::on(LAPTOP, TIDES).unwrap().to_string());
  screen.settle();
  assert_eq!(stop(&computers), chat_on(1, TIDES), "no such computer is there");

  offline(&mini);
  let there = computers.of_untracked(Computer(1)).unwrap();
  screen.until("it is gone", |_| there.known.is_away());
  comes_with(&computers, &Address::on(MINI, BOT_CHAT).unwrap().to_string());
  screen.wait(Duration::from_secs(120));
  mini.reach(Reach::Works);
  there.known.try_again();
  screen.until("it is back", |_| there.known.is_there());
  screen.settle();
  assert_eq!(stop(&computers), chat_on(1, TIDES), "by now something else is done");
}

#[test]
fn computers_compare_their_notices_each_time_that_they_come_together() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let notice = |chat, mark| ShownNotice { chat, mark };
  stage.answers(move |ask| match ask {
    Ask::NoticesOf(computer) if computer == MINI => Some(Ok(Reply::Notices(vec![notice(TIDES, 3), notice(8, 4)]))),
    _ => None,
  });
  mini.answers(move |ask| match ask {
    Ask::NoticesOver(shown) if *shown == [notice(TIDES, 3), notice(8, 4)] => {
      Some(Ok(Reply::Notices(vec![notice(TIDES, 3)])))
    }
    _ => None,
  });
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  let goes = |ask: &Ask| match ask {
    Ask::ShowNotice {
      computer,
      chat,
      notice: None,
      mark,
      ..
    } if computer == MINI => Some((*chat, *mark)),
    _ => None,
  };
  screen.until("they have compared", |_| stage.asked(goes) == [(TIDES, 3)]);
  mini.cut();
  screen.until("the other one is back", |_| stage.asked(goes) == [(TIDES, 3); 2]);
  stage.crash();
  screen.until("this one is back", |_| stage.asked(goes) == [(TIDES, 3); 3]);
}

#[test]
fn computers_say_at_the_other_one_from_where_a_message_came() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  screen.settle();
  screen.write("And tomorrow?");
  screen.key("Enter");
  let from = |ask: &Ask| match ask {
    Ask::Say { message, .. } => Some(message.device.clone()),
    _ => None,
  };
  screen.until("it is sent", |_| mini.asked(from) == [Some(HERE.to_owned())]);
  screen.settle();
  assert!(!screen.shows(&format!("from {HERE}")));
}

#[test]
fn computers_that_are_removed_go_with_their_chats() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  stage.keeper.change(|stands| stands.devices.clear());
  screen.until("its chats are gone", |screen| !screen.is_there("chat-1-7"));
  screen.settle();
  assert!(!screen.is_there(&bot()));
  assert_eq!(stop(&computers).at, Computer::THIS);
  let forgets = |ask: &Ask| match ask {
    Ask::RememberWith { computer, value: None } => Some(computer.clone()),
    _ => None,
  };
  screen.until("nothing is kept of it", |_| stage.asked(forgets) == [MINI]);
}

#[test]
fn computers_say_that_this_one_was_removed_until_the_person_goes_on() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  let is_removed = |stands: &mut Stands| {
    *stands = Stands {
      name: HERE.into(),
      removed_from: Some(RELAY.into()),
      ..Stands::default()
    };
  };
  screen.click("chat-1-7");
  screen.awaits("Tides of the harbour is done.");
  stage.keeper.change(is_removed);
  screen.awaits_id("this-was-removed");
  screen.settle();
  assert!(!screen.is_there("chat-1-7") && screen.is_there("chat-7"));
  screen.picture("computers-this-was-removed");
  screen.click("connect-again");
  screen.awaits_id("connect-to-relay");
  screen.key("Escape");
  screen.settle();
  screen.click("chat-7");
  screen.awaits("Last CSV row missing");
  screen.until("it is read", |screen| !screen.is_there("this-was-removed"));
}

#[test]
fn computers_that_were_never_reached_are_named_with_their_projects() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut first, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  first.settle();
  stage.block_on(computers.leave());
  drop((first, computers));
  offline(&mini);
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.until("it is offline", |screen| {
    screen.is_there(&bot()) && screen.text(&bot()).contains("Mini PC offline")
  });
}

#[test]
fn computers_that_were_never_reached_take_nothing_that_is_written() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut first, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  first.settle();
  first.click(&format!("{}-new-chat", bot()));
  first.until("a new chat is there", |_| stop(&computers) == new_on(1, BOT));
  first.settle();
  first.write("Written there before");
  first.settle();
  stage.block_on(computers.leave());
  drop((first, computers));

  offline(&mini);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.awaits_id(&bot());
  screen.click(&format!("{}-new-chat", project(FERRY_TIMES)));
  screen.until("a new chat is here", |_| stop(&computers) == new_on(0, FERRY_TIMES));
  screen.settle();
  screen.write("Written here");
  screen.settle();
  screen.click("under-box-computer");
  screen.awaits_id("choose-computer-1");
  screen.settle();
  screen.click("choose-computer-1");
  screen.settle();
  assert_eq!(stop(&computers), new_on(0, FERRY_TIMES));
  screen.key("Escape");
  screen.settle();

  screen.click(&format!("{}-new-chat", bot()));
  screen.until("its page is there", |_| stop(&computers) == new_on(1, BOT));
  screen.settle();
  screen.click("sidebar-new-chat");
  screen.until("it is here", |_| stop(&computers) == new_on(0, FERRY_TIMES));
  screen.settle();
  assert!(screen.shows("Written here"));

  mini.reach(Reach::Works);
  let there = computers.of_untracked(Computer(1)).unwrap();
  there.known.try_again();
  screen.until("it is there", |_| there.known.is_there());
  screen.click(&format!("{}-new-chat", bot()));
  screen.awaits("Written there before");
}

#[test]
fn computers_lose_nothing_that_was_kept_if_the_runner_here_comes_late() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut first, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  first.click("chat-1-7");
  first.awaits("Tides of the harbour is done.");
  first.settle();
  first.write("Not sent yet");
  first.settle();
  stage.block_on(computers.leave());
  drop((first, computers));

  let held = stage.holds(|ask| matches!(ask, Ask::RememberedWith(_)));
  offline(&mini);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  mini.reach(Reach::Works);
  screen.wait(Duration::from_secs(5));
  let there = computers.of_untracked(Computer(1)).unwrap();
  screen.until("it is there", |_| there.known.is_there());
  screen.click("chat-1-8");
  screen.awaits("Answer in the chat is done.");
  screen.settle();
  screen.write("Nor is this");
  screen.settle();
  drop(held);
  screen.wait(Duration::from_secs(5));
  screen.settle();
  stage.block_on(computers.leave());
  drop((screen, computers));

  let (mut screen, _computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  for (chat, text) in [("chat-1-7", "Not sent yet"), ("chat-1-8", "Nor is this")] {
    screen.click(chat);
    screen.awaits(text);
  }
}

#[test]
fn computers_take_a_picked_skill_along_only_with_the_file_that_it_has_there() {
  let release = |folder: &str| Offered {
    name: "release".into(),
    description: "Makes a release".into(),
    file: format!("{folder}/.claude/skills/release/SKILL.md"),
    whose: Whose::Project,
    has_commands: false,
    is_script: false,
    input: String::new(),
    why_not: None,
  };
  let stage = this_pc();
  let mini = mini_pc(&stage);
  stage.change(|world| world.offered = vec![release(FERRY_TIMES)]);
  mini.change(|world| world.offered = vec![release(FERRY_THERE)]);
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.settle();
  screen.click(&format!("{}-new-chat", project(FERRY_TIMES)));
  screen.until("a new chat is here", |_| stop(&computers) == new_on(0, FERRY_TIMES));
  screen.settle();
  screen.write("/rel");
  screen.awaits("Makes a release");
  screen.settle();
  screen.key("Enter");
  screen.settle();
  screen.write("v2");
  screen.click("under-box-computer");
  screen.awaits_id("choose-computer-1");
  screen.settle();
  screen.click("choose-computer-1");
  screen.until("it is there", |_| stop(&computers) == new_on(1, FERRY_THERE));
  screen.settle();
  screen.key("Enter");
  let says = |ask: &Ask| match ask {
    Ask::Say { message, .. } => message.command.clone(),
    _ => None,
  };
  screen.until("it is sent", |_| !mini.asked(says).is_empty());
  let Offered { name, file, .. } = release(FERRY_THERE);
  assert_eq!(mini.asked(says), [Command::Skill { name, file }]);
}

#[test]
fn computers_show_a_project_twice_once_one_has_no_origin_any_more() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut first, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  first.settle();
  stage.block_on(computers.leave());
  drop((first, computers));
  // This one remembers what the one before has heard.
  let (mut screen, _) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.settle();
  let there = project(&format!("{MINI}:{FERRY_THERE}"));
  assert!(!screen.is_there(&there));
  mini.change(|world| world.origins.insert(FERRY_THERE.into(), None));
  screen.awaits_id(&there);
  assert!(screen.is_there(&project(FERRY_TIMES)));
}

#[test]
fn computers_let_go_of_one_that_is_about_to_be_updated_as_they_come() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let version = "9.0.0".into();
  mini.change(|world| world.update.stands = update::Stands::Installing { version });
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  let there = computers.of_untracked(Computer(1)).unwrap();
  screen.until("it is let go of", |_| there.known.is_away());
}

#[test]
fn computers_ask_for_origins_only_if_there_are_several() {
  let asks = |ask: &Ask| matches!(ask, Ask::FollowOrigins).then_some(());
  let alone = Stage::drawn();
  Screen::on(&alone).settle();
  assert_eq!(alone.asked(asks), []);
  let stage = this_pc();
  let mini = mini_pc(&stage);
  let (mut screen, _computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.until("both are asked", |_| {
    [&stage, &mini].iter().all(|stage| stage.asked(asks).len() == 1)
  });
}

#[test]
fn computers_come_one_after_the_other() {
  let stage = this_pc();
  let (mini, laptop) = (mini_pc(&stage), {
    let mut world = World::first();
    world.chats = Vec::new();
    Stage::beside(&stage, "Laptop", world)
  });
  let (mut screen, computers) = Screen::with_others(&stage, &[(MINI, &mini), (LAPTOP, &laptop)]);
  let busy = |screen: &Screen| {
    let chats = screen.desk.known.chats().get_untracked();
    chats.iter().filter_map(|shown| Busy::of(shown)).count()
  };
  let before = busy(&screen);
  assert!(before > 0);
  stage
    .keeper
    .change(|stands| stands.devices.push(device(LAPTOP, "Laptop", true)));
  screen.until("it is there as well", |_| computers.all().len() == 3);
  assert_eq!(busy(&screen), before);
}

#[test]
fn computers_add_a_project_from_the_folders_of_another_one() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  with_folders(&mini);
  let (mut screen, _computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.settle();
  screen.click("sidebar-add");
  screen.settle();
  screen.picture("computers-add-project");
  screen.click("folder-on-1");
  screen.awaits("Choose a folder on Mini PC");
  screen.settle();
  assert!(screen.shows("added, Git"));
  screen.click("choose-folder-in-home-server");
  assert_eq!(screen.label("choose-folder-take"), "Add home-server");
  screen.settle();
  screen.picture("computers-choose-folder");

  screen.double_click("choose-folder-in-timetable-data");
  screen.awaits("tides");
  assert_eq!(screen.label("choose-folder-take"), "Add timetable-data");
  screen.double_click("choose-folder-in-tides");
  screen.awaits("Nobody can open /home/kim/timetable-data/tides.");
  for id in ["choose-folder-new-folder", "choose-folder-take"] {
    assert!(screen.is_dimmed(id), "{id}");
  }
  screen.picture("computers-folder-not-opened");

  // Whoever goes up sees where they were.
  screen.click("choose-folder-up");
  screen.awaits("tides");
  screen.settle();
  assert_eq!(screen.label("choose-folder-take"), "Add tides");

  screen.click("choose-folder-new-folder");
  screen.settle();
  screen.write("tides");
  screen.key("Enter");
  screen.awaits("It is there already.");
  screen.key("Ctrl+A");
  screen.write("tide-alerts");
  screen.settle();
  assert_eq!(screen.label("choose-folder-take"), "Add tide-alerts");
  screen.picture("computers-new-folder");
  screen.key("Enter");
  let added = "/home/kim/timetable-data/tide-alerts";
  screen.awaits_id(&project(&format!("{MINI}:{added}")));
  screen.settle();
  assert!(!screen.desk.dialogs.is_open());
  let adds = |ask: &Ask| match ask {
    Ask::Change(Change::AddProject(folder)) => Some(folder.clone()),
    _ => None,
  };
  assert_eq!((stage.asked(adds), mini.asked(adds)), (vec![], vec![added.to_owned()]));
}

#[test]
fn computers_choose_no_folder_on_one_that_is_offline() {
  let stage = this_pc();
  let mini = mini_pc(&stage);
  with_folders(&mini);
  let (mut screen, _computers) = Screen::with_others(&stage, &[(MINI, &mini)]);
  screen.settle();
  offline(&mini);
  screen.click("sidebar-add");
  screen.until("its line is dimmed", |screen| {
    screen.said("folder-on-1", "a11y_disabled").as_deref() == Some("true")
  });
  assert_ne!(screen.said("folder-on-0", "a11y_disabled").as_deref(), Some("true"));
}
