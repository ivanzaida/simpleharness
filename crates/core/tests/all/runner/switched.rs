use std::future::pending;
use std::sync::Arc;

use serde_json::json;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Now, Question, Reply as Answer, What};
use simpleharness_link::mail::SuggestedChat;
use simpleharness_link::messages::{Ask, Reply, Until};
use simpleharness_link::scripts::{Allows, ForWindow};
use simpleharness_link::server::{ServerState, Switches};
use simpleharness_link::settings::{Change, ServerForm};
use simpleharness_link::turn::Step;
use tokio_util::sync::CancellationToken;

use super::later::{MORNING, plan};
use super::near::{Near, near, near_in, state, until, web};
use super::screen::{Screen, is_a_sentence};
use super::{means, project, scripts};
use crate::room::office::{CLAUDE, CODEX, Cast, Scene, Stage, scene};
use crate::servers::stand_in::{Script, Web, tool};
use crate::support::project::{refused, succeeds};

const IS_OFF: &str = "is switched off in this chat. Go on without it. Only the user can switch it on";

fn with_cast(test: impl AsyncFnOnce(&Near, &Cast)) {
  let cast = Cast::default();
  near(Arc::new(cast.clone()), async |near| test(near, &cast).await);
}

fn form(name: &str, on: bool, web: &Web) -> ServerForm {
  let mut form = self::web(name, &format!("http://127.0.0.1:{}/mcp", web.port));
  form.server.on = on;
  form
}

struct Set {
  one: Screen,
  project: String,
}

impl Set {
  async fn new(near: &Near) -> Self {
    let one = Screen::following(near).await;
    let project = one.add_project(&project(&near.folder)).await;
    Self { one, project }
  }

  async fn adds(&mut self, name: &str, on: bool, web: &Web) {
    self.one.change(Change::AddServer(form(name, on, web))).await;
    self.is(name, if on { is_ready } else { is_off }).await;
  }

  async fn is(&mut self, name: &str, so: fn(&ServerState) -> bool) {
    self.one.until(|one| state(one, name).is_some_and(so)).await;
  }

  async fn begin(&self) -> ChatId {
    self.one.begin(&self.project, Some(Mode::Autopilot)).await
  }

  async fn begin_with(&self, servers: &[(&str, bool)]) -> ChatId {
    let begin = Ask::Begin {
      project: self.project.clone(),
      mode: Some(Mode::Autopilot),
      servers: switches(servers),
    };
    match self.one.ask(begin).await {
      Ok(Reply::Begun(chat)) => chat,
      other => panic!("{other:?}"),
    }
  }

  async fn switches(&self, chat: ChatId, server: &str, on: bool) {
    self.one.done(switch(chat, server, on)).await;
  }

  async fn page(&self, server: &str, on: bool) {
    let server = server.into();
    self.one.change(Change::SwitchServer { server, on }).await;
  }

  async fn has(&mut self, chat: ChatId, servers: &[(&str, bool)]) {
    until_has(&mut self.one, chat, servers).await;
  }
}

fn switch(chat: ChatId, server: &str, on: bool) -> Ask {
  let server = server.into();
  Ask::SwitchServer { chat, server, on }
}

fn switches(servers: &[(&str, bool)]) -> Switches {
  servers.iter().map(|(server, on)| ((*server).to_owned(), *on)).collect()
}

async fn until_has(screen: &mut Screen, chat: ChatId, servers: &[(&str, bool)]) {
  let servers = switches(servers);
  let has = |screen: &Screen| {
    let shown = screen.chats.as_ref().unwrap().get(&chat);
    shown.is_some_and(|shown| shown.chat.servers == servers)
  };
  screen.until(has).await;
}

fn is_ready(state: &ServerState) -> bool {
  matches!(state, ServerState::Ready { .. })
}

fn is_off(state: &ServerState) -> bool {
  *state == ServerState::Off
}

fn of_servers(stage: &Stage) -> Vec<String> {
  let mut offered = stage.offered();
  offered.retain(|name| name.contains("__"));
  offered
}

async fn has_only(stage: &Stage, on: &str, off: &str) {
  assert_eq!(of_servers(stage), [format!("{on}__look")]);
  assert_eq!(succeeds(stage.uses(&format!("{on}__look"), json!({})).await), "look");
  is_out_of_reach(stage, off).await;
  let listed = succeeds(stage.uses("list_mcp_resources", json!({})).await);
  assert!(!listed.contains(&format!("note://{off}")), "{listed}");
  assert!(listed.contains(&format!("note://{on}")), "{listed}");
  assert!(!stage.turn.instructions.contains(&format!("Words of {off}")));
  assert!(stage.turn.instructions.contains(&format!("Words of {on}")));
}

async fn is_out_of_reach(stage: &Stage, off: &str) {
  let name = format!("{off}__look");
  let sentence = format!("The server `{off}` {IS_OFF}");
  refused(stage.uses(&name, json!({})).await, &sentence);
  let through = json!({"name": name, "arguments": {}});
  refused(stage.uses("call_tool", through).await, &sentence);
  let found = stage.uses("find_tools", json!({"query": name})).await;
  // A helper has nothing else to find, so it is told of all servers at once.
  let of_all = "Those of a server that the user has switched off cannot be used.";
  let says_so = found.text.contains(&sentence) || found.text.contains(of_all);
  assert!(says_so, "{}", found.text);
  refused(
    stage.uses("list_mcp_resources", json!({"server": off})).await,
    &sentence,
  );
  let document = json!({"server": off, "uri": format!("note://{off}")});
  refused(stage.uses("read_mcp_resource", document).await, &sentence);
}

async fn server(name: &str) -> Web {
  let resources = json!({"resources": [{"uri": format!("note://{name}"), "name": "A note"}]});
  let web = Web::with(Script {
    tools: vec![tool("look")],
    instructions: Some(format!("Words of {name}.")),
    ..Script::default()
  })
  .await;
  web.script().documents.insert(String::new(), resources);
  web
}

fn waits_for_ever(begun: &CancellationToken) -> Scene {
  let begun = begun.clone();
  scene(async move |_: Stage| {
    begun.cancel();
    pending::<()>().await;
  })
}

fn ends_with(end: &CancellationToken, check: impl FnOnce(&Stage) + Send + 'static) -> Scene {
  let end = end.clone();
  scene(async move |stage: Stage| {
    check(&stage);
    end.cancelled().await;
  })
}

#[test]
fn switched_servers_differ_in_two_chats_at_work_side_by_side_and_in_their_helpers() {
  with_cast(async |near, cast| {
    let (north, south) = (server("north").await, server("south").await);
    let mut set = Set::new(near).await;
    set.adds("north", true, &north).await;
    set.adds("south", true, &south).await;
    let chats = [set.begin().await, set.begin().await];
    let mut other = Screen::following(near).await;
    for (chat, off) in chats.into_iter().zip(["south", "north"]) {
      set.one.open(chat).await;
      set.switches(chat, off, false).await;
      set.has(chat, &[(off, false)]).await;
      until_has(&mut other, chat, &[(off, false)]).await;
    }

    let both = Arc::new(tokio::sync::Barrier::new(2));
    for (account, on, off) in [(CLAUDE, "north", "south"), (CODEX, "south", "north")] {
      let (task, both) = (format!("Help with {on}."), both.clone());
      let order = json!({"agent": "Codex", "task": task});
      cast.plays_for(
        account,
        "Begin.",
        scene(async move |stage: Stage| {
          both.wait().await;
          has_only(&stage, on, off).await;
          succeeds(stage.uses("delegate", order).await);
          both.wait().await;
          has_only(&stage, on, off).await;
        }),
      );
      let helps = async move |stage: Stage| {
        has_only(&stage, on, off).await;
        stage.step(Step::Text("Helped.".into())).await;
      };
      cast.plays_for(CODEX, &task, scene(helps));
    }
    for (chat, account) in chats.into_iter().zip([CLAUDE, CODEX]) {
      set.one.say(chat, account, "Begin.").await;
    }
    for chat in chats {
      set.one.until_ended(chat, 1).await;
    }
    assert_eq!(cast.given().len(), 4);
    for web in [north, south] {
      assert_eq!(web.heard("initialize").len(), 1, "it is connected once for all");
      assert_eq!(web.heard("tools/call").len(), 3);
      assert!(web.heard("resources/read").is_empty());
    }
  });
}

#[test]
fn switched_off_a_server_stops_the_calls_of_this_chat_alone() {
  with_cast(async |near, cast| {
    let web = Web::start(&["look", "wait"]).await;
    let mut set = Set::new(near).await;
    set.adds("north", true, &web).await;
    let chats = [set.begin().await, set.begin().await];
    let stopped = async |stage: Stage| {
      let waits = stage.uses("north__wait", json!({})).await;
      refused(waits, "was changed or switched off by the user. Go on without it.");
      is_out_of_reach(&stage, "north").await;
    };
    let goes_on = async |stage: Stage| {
      assert_eq!(succeeds(stage.uses("north__wait", json!({})).await), "waited");
    };
    cast.plays(CLAUDE, scene(stopped));
    cast.plays(CODEX, scene(goes_on));
    for (chat, account) in chats.into_iter().zip([CLAUDE, CODEX]) {
      set.one.open(chat).await;
      set.one.say(chat, account, "Begin.").await;
    }
    web.hears("tools/call", 2).await;
    set.switches(chats[0], "north", false).await;
    set.one.until_ended(chats[0], 1).await;
    // The list of chats is told on its own way and can be behind.
    set.one.until(|one| one.now(chats[1]) == Some(Now::Working)).await;
    assert_eq!(set.one.open[&chats[1]].ends(), []);
    // The one that was stopped may still be waiting there.
    web.let_go();
    web.let_go();
    set.one.until_ended(chats[1], 1).await;
    assert_eq!(web.heard("initialize").len(), 1);
  });
}

#[test]
fn switched_off_while_the_person_is_asked_a_server_is_not_called() {
  with_cast(async |near, cast| {
    let web = Web::start(&["look"]).await;
    let mut set = Set::new(near).await;
    set.adds("north", true, &web).await;
    let chat = set.one.begin(&set.project, Some(Mode::Write)).await;
    set.one.open(chat).await;
    let asks = async |stage: Stage| {
      refused(stage.uses("north__look", json!({})).await, IS_OFF);
    };
    cast.plays(CLAUDE, scene(asks));
    set.one.say(chat, CLAUDE, "Begin.").await;
    let question = set.one.until_asked(chat).await;
    set.switches(chat, "north", false).await;
    set.one.allow(chat, question).await;
    set.one.until_ended(chat, 1).await;
    assert!(web.heard("tools/call").is_empty());
  });
}

#[test]
fn switched_on_in_one_chat_a_server_is_there_for_it_alone_and_as_long_as_it_needs_it() {
  with_cast(async |near, cast| {
    let web = server("north").await;
    let mut set = Set::new(near).await;
    set.adds("north", false, &web).await;
    let (own, elsewhere) = (set.begin().await, set.begin().await);
    set.switches(own, "north", true).await;
    set.has(own, &[("north", true)]).await;
    set.one.open(elsewhere).await;
    assert!(
      web.heard("initialize").is_empty(),
      "the chat is neither open nor at work"
    );

    set.one.open(own).await;
    set.is("north", is_ready).await;
    let end = CancellationToken::new();
    cast.plays(
      CLAUDE,
      ends_with(&end, |stage| assert_eq!(of_servers(stage), ["north__look"])),
    );
    let without = async |stage: Stage| {
      assert!(of_servers(&stage).is_empty());
      is_out_of_reach(&stage, "north").await;
    };
    cast.plays(CODEX, scene(without));
    set.one.say(own, CLAUDE, "Begin.").await;
    set.one.say(elsewhere, CODEX, "Begin.").await;
    set.one.until_ended(elsewhere, 1).await;

    let mut other = Screen::following(near).await;
    other.open(own).await;
    set.one.close(own).await;
    set.one.close(elsewhere).await;
    end.cancel();
    other.until_ended(own, 1).await;
    assert!(state(&set.one, "north").is_some_and(is_ready), "a window shows it");
    other.close(own).await;
    set.is("north", is_off).await;

    let begun = CancellationToken::new();
    cast.plays(CLAUDE, waits_for_ever(&begun));
    set.one.say(own, CLAUDE, "Go on.").await;
    begun.cancelled().await;
    set.is("north", is_ready).await;
    set.one.done(Ask::Stop(own)).await;
    set.is("north", is_off).await;
    assert_eq!(web.heard("initialize").len(), 2);
  });
}

#[test]
fn switched_on_in_a_chat_nobody_looks_at_a_server_is_connected_before_its_turn_begins() {
  with_cast(async |near, cast| {
    let web = server("north").await;
    let mut set = Set::new(near).await;
    set.adds("north", false, &web).await;
    let chat = set.begin().await;
    set.switches(chat, "north", true).await;
    let (end, begun) = (CancellationToken::new(), CancellationToken::new());
    let is_begun = begun.clone();
    cast.plays(
      CLAUDE,
      ends_with(&end, move |stage| {
        assert_eq!(of_servers(stage), ["north__look"]);
        assert!(stage.turn.instructions.contains("Words of north"));
        is_begun.cancel();
      }),
    );
    set.one.say(chat, CLAUDE, "Begin.").await;
    begun.cancelled().await;
    end.cancel();
    set.is("north", is_off).await;
  });
}

#[test]
fn switched_on_in_a_chat_with_a_planned_message_a_server_stays_connected() {
  with_cast(async |near, _| {
    let web = server("north").await;
    let mut set = Set::new(near).await;
    set.adds("north", false, &web).await;
    let chat = set.begin().await;
    set.switches(chat, "north", true).await;
    set.one.done(plan(chat, CLAUDE, "Look", MORNING, None)).await;
    set.is("north", is_ready).await;
    set.one.open(chat).await;
    set.one.until(|one| !one.open[&chat].planned.is_empty()).await;
    let waiting = set.one.open[&chat].planned[0].number;
    set.one.close(chat).await;
    let taken = set.one.ask(Ask::TakeOut { chat, waiting }).await;
    assert!(matches!(taken, Ok(Reply::TookOut(Some(_)))), "{taken:?}");
    set.is("north", is_off).await;
    assert_eq!(web.heard("initialize").len(), 1);
  });
}

#[test]
fn switched_in_a_chat_that_has_not_begun_a_server_is_there_until_its_window_goes() {
  with_cast(async |near, _| {
    let web = server("north").await;
    let mut set = Set::new(near).await;
    set.adds("north", false, &web).await;
    let other = Screen::following(near).await;
    let chosen = |names: &[&str]| Ask::ServersOfNewChat(names.iter().map(|name| (*name).into()).collect());
    other.done(chosen(&["north"])).await;
    set.is("north", is_ready).await;
    other.done(chosen(&[])).await;
    set.is("north", is_off).await;
    other.done(chosen(&["north", "unknown"])).await;
    set.is("north", is_ready).await;

    let chat = set.begin_with(&[("north", true)]).await;
    set.one.open(chat).await;
    set.has(chat, &[("north", true)]).await;
    drop(other);
    let third = Screen::following(near).await;
    third.done(chosen(&["north"])).await;
    set.one.done(Ask::Delete(chat)).await;
    assert!(state(&set.one, "north").is_some_and(is_ready));
    drop(third);
    set.is("north", is_off).await;
    assert_eq!(web.heard("initialize").len(), 2, "it stayed as the chat began");
  });
}

#[test]
fn switched_on_the_page_a_server_is_so_in_all_chats() {
  with_cast(async |near, _| {
    let web = server("north").await;
    let mut set = Set::new(near).await;
    set.adds("north", true, &web).await;
    set.adds("south", true, &web).await;
    let (first, second) = (set.begin().await, set.begin().await);
    set.switches(first, "north", false).await;
    set.switches(first, "south", false).await;
    set.switches(second, "north", true).await;
    set.has(second, &[("north", true)]).await;

    set.page("north", false).await;
    set.has(first, &[("south", false)]).await;
    set.has(second, &[]).await;
    set.switches(second, "north", true).await;
    set.has(second, &[("north", true)]).await;
    set.page("north", false).await;
    set.has(second, &[]).await;

    let rename = Change::ChangeServer {
      server: "south".into(),
      form: form("harbour", true, &web),
    };
    set.one.change(rename).await;
    set.has(first, &[("harbour", false)]).await;
    set.one.change(Change::RemoveServer("harbour".into())).await;
    set.has(first, &[]).await;
    set.adds("harbour", true, &web).await;
    set.has(first, &[]).await;
    let gone = set.one.refused(switch(first, "south", true)).await;
    is_a_sentence(&gone);
  });
}

#[test]
fn switched_servers_stay_with_their_chat_and_go_on_to_what_begins_from_it() {
  let folder = tempfile::tempdir().unwrap();
  let cast = Cast::default();
  let mut kept = 0;
  let runtime = tokio::runtime::Runtime::new().unwrap();
  let web = &runtime.block_on(server("north"));
  near_in(folder.path(), means(Arc::new(cast.clone())), async |near| {
    let mut set = Set::new(near).await;
    set.adds("north", true, web).await;
    kept = set.begin().await;
    set.switches(kept, "north", false).await;
    set.has(kept, &[("north", false)]).await;
  });
  near_in(folder.path(), means(Arc::new(cast.clone())), async |near| {
    let one = Screen::following(near).await;
    let project = one.settings.as_ref().unwrap().projects[0].folder.clone();
    let mut set = Set { one, project };
    set.is("north", is_ready).await;
    set.has(kept, &[("north", false)]).await;
    set.one.open(kept).await;
    let suggest = async |stage: Stage| {
      is_out_of_reach(&stage, "north").await;
      let new = json!({"name": "Beside", "brief": "Look there."});
      succeeds(stage.uses("start_chat", new).await);
    };
    cast.plays_for(CLAUDE, "Suggest it.", scene(suggest));
    let beside = async |stage: Stage| is_out_of_reach(&stage, "north").await;
    cast.plays_for(CLAUDE, "Look there.", scene(beside));
    set.one.say(kept, CLAUDE, "Suggest it.").await;
    let question = |one: &Screen| {
      let mut entries = one.open[&kept].entries.iter();
      entries.find_map(|entry| match &entry.what {
        What::Asked {
          question: Question::NewChat(SuggestedChat { .. }),
          ..
        } => Some(entry.number),
        _ => None,
      })
    };
    set.one.until(|one| question(one).is_some()).await;
    let answer = Ask::Answer {
      chat: kept,
      question: question(&set.one).unwrap(),
      reply: Answer::NewChat(None),
    };
    set.one.done(answer).await;
    set.one.until_ended(kept, 1).await;
    let chats = |one: &Screen| one.chats.as_ref().unwrap().keys().copied().collect::<Vec<_>>();
    set.one.until(|one| chats(one).len() == 2).await;
    let new = chats(&set.one).into_iter().find(|chat| *chat != kept).unwrap();
    set.one.open(new).await;
    set.one.until_ended(new, 1).await;
    set.has(new, &[("north", false)]).await;

    let last = set.one.open[&kept].last();
    let begins = Ask::BeginFrom {
      chat: kept,
      until: Until::ThroughReply(last),
    };
    let copy = match set.one.ask(begins).await {
      Ok(Reply::BegunFrom { chat, .. }) => chat,
      other => panic!("{other:?}"),
    };
    assert_eq!(copy.servers, switches(&[("north", false)]));
    set.switches(copy.id, "north", true).await;
    set.has(copy.id, &[("north", true)]).await;
    set.has(kept, &[("north", false)]).await;
  });
}

#[test]
fn switched_servers_hold_for_what_a_command_in_javascript_sends() {
  with_cast(async |near, cast| {
    let web = server("north").await;
    let mut set = Set::new(near).await;
    set.adds("north", true, &web).await;
    let chat = set.begin().await;
    set.one.open(chat).await;
    set.one.done(Ask::LooksAt(Some(chat))).await;
    set.switches(chat, "north", false).await;
    let text = "import { chat, chats } from 'app';
      export const manifest = { api: 1, uses: { chat: 'send', chats: 'open' } };
      export default async () => { await chats.open('Beside.'); await chat.send('Look.'); };";
    let folder = std::path::Path::new(&set.project).join(".simpleharness/commands");
    std::fs::create_dir_all(&folder).unwrap();
    std::fs::write(folder.join("look.js"), text).unwrap();
    let looks = async |stage: Stage| is_out_of_reach(&stage, "north").await;
    cast.plays(CLAUDE, scene(looks));
    let of = (chat, CLAUDE.to_owned(), set.project.clone());
    scripts::starts(&set.one, &of, "/look").await;
    scripts::answers(&mut set.one, chat, Answer::ToRun(Allows::Once)).await;
    set.one.until_ended(chat, 1).await;
    assert_eq!(cast.given().len(), 1);
    set.one.until(|one| !one.from_scripts.is_empty()).await;
    let (_, _, opened) = &set.one.from_scripts[0];
    let ForWindow::OpenChat { servers, .. } = opened else {
      panic!("{opened:?}")
    };
    assert_eq!(*servers, switches(&[("north", false)]));
  });
}

#[test]
fn switched_off_on_the_page_a_server_is_not_called_although_the_switches_cannot_be_read() {
  with_cast(async |near, cast| {
    let web = server("north").await;
    let mut set = Set::new(near).await;
    set.adds("north", true, &web).await;
    let (chat, unreadable) = (set.begin().await, set.begin().await);
    set.one.open(chat).await;
    let (begun, off) = (CancellationToken::new(), CancellationToken::new());
    let (is_begun, is_off_now) = (begun.clone(), off.clone());
    let remembers = async move |stage: Stage| {
      assert_eq!(of_servers(&stage), ["north__look"]);
      is_begun.cancel();
      is_off_now.cancelled().await;
      let sentence = "could not read which servers the user has switched on";
      refused(stage.uses("north__look", json!({})).await, sentence);
      let document = json!({"server": "north", "uri": "note://north"});
      refused(stage.uses("read_mcp_resource", document).await, sentence);
    };
    cast.plays(CLAUDE, scene(remembers));
    set.one.say(chat, CLAUDE, "Begin.").await;
    begun.cancelled().await;

    let database = rusqlite::Connection::open(near.data().join("simpleharness.db")).unwrap();
    let no_text = "INSERT INTO chat_servers VALUES (?, CAST(x'ff' AS TEXT), 1)";
    database.execute(no_text, [unreadable as i64]).unwrap();
    set.page("north", false).await;
    let tasks = || tokio::runtime::Handle::current().metrics().num_alive_tasks();
    let at_first = tasks();
    for _ in 0..50 {
      set.page("north", false).await;
    }
    until(|| tasks() < at_first + 25).await;
    off.cancel();
    set.one.until_ended(chat, 1).await;
    assert!(web.heard("tools/call").is_empty());

    let mend = "DELETE FROM chat_servers WHERE chat = ?";
    database.execute(mend, [unreadable as i64]).unwrap();
    set.is("north", is_off).await;
    let told = async |stage: Stage| is_out_of_reach(&stage, "north").await;
    cast.plays(CLAUDE, scene(told));
    set.one.say(chat, CLAUDE, "Again.").await;
    set.one.until_ended(chat, 2).await;
  });
}

#[test]
fn switched_off_a_server_is_named_also_if_it_is_called_as_the_protocol() {
  with_cast(async |near, cast| {
    let web = server("MCP").await;
    let mut set = Set::new(near).await;
    set.adds("MCP", true, &web).await;
    let chat = set.begin().await;
    set.one.open(chat).await;
    set.switches(chat, "MCP", false).await;
    let remembers = async |stage: Stage| {
      is_out_of_reach(&stage, "MCP").await;
      let refusal = stage.uses("mcp__MCP__look", json!({})).await;
      refused(refusal, "The server `MCP` is switched off in this chat.");
    };
    cast.plays(CLAUDE, scene(remembers));
    set.one.say(chat, CLAUDE, "Begin.").await;
    set.one.until_ended(chat, 1).await;
  });
}

#[test]
fn switched_on_the_page_a_server_has_another_mark_and_keeps_it_under_another_name() {
  let folder = tempfile::tempdir().unwrap();
  let mark = |screen: &Screen, name: &str| {
    let settings = screen.settings.as_ref().unwrap();
    settings.server(name).map(|_| settings.mark_of_server(name).to_owned())
  };
  let mut kept = None;
  near_in(folder.path(), means(Arc::new(Cast::default())), async |near| {
    let web = server("north").await;
    let mut set = Set::new(near).await;
    set.adds("north", false, &web).await;
    let mut seen = vec![mark(&set.one, "north")];
    for on in [true, false, false] {
      set.page("north", on).await;
      set.one.until(|one| mark(one, "north") != *seen.last().unwrap()).await;
      seen.push(mark(&set.one, "north"));
    }
    let last = seen.last().unwrap().clone();
    let rename = Change::ChangeServer {
      server: "north".into(),
      form: form("harbour", false, &web),
    };
    set.one.change(rename).await;
    set.one.until(|one| mark(one, "harbour").is_some()).await;
    assert_eq!(mark(&set.one, "harbour"), last);
    set.adds("north", false, &web).await;
    set.one.until(|one| mark(one, "north").is_some()).await;
    seen.push(mark(&set.one, "north"));
    let all: std::collections::BTreeSet<_> = seen.iter().collect();
    assert_eq!(all.len(), seen.len(), "{seen:?}");
    kept = last;
  });
  near_in(folder.path(), means(Arc::new(Cast::default())), async |near| {
    let screen = Screen::following(near).await;
    assert_eq!(mark(&screen, "harbour"), kept);
  });
}
