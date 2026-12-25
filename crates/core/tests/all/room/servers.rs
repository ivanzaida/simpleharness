use std::fs;
use std::sync::Arc;

use futures_util::future::BoxFuture;
use serde_json::json;
use simpleharness_core::agent::{Agent, Browser};
use simpleharness_core::event::Step;
use simpleharness_core::mcp::ServerState;
use simpleharness_core::settings::{AgentKind, Change, NewAccount, SettingsError, SettingsStore, Typed};
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::work::room::{Agents, OfSettings};
use simpleharness_link::chat::What;
use tokio_util::sync::CancellationToken;

use super::office::{CLAUDE, CODEX, Cast, Office, Screen, Stage, in_time, message, says, scene, with};
use crate::claude_code::Held;
use crate::codex::Fake;
use crate::servers::stand_in::{Script, Web, tool};
use crate::support::model::{Model, Say};
use crate::support::project::succeeds;

const WORDS: &str = "Open the drawer first.\n\nThen `take` a note.";

fn told(in_front: &str) -> String {
  format!(
    "\n\n## `My notes`\n\nThe names of its tools begin with `{in_front}My_notes__`.\n\n\
     > Open the drawer first.\n> \n> Then `take` a note."
  )
}

async fn talks() -> Web {
  Web::with(Script {
    tools: vec![tool("take")],
    instructions: Some(WORDS.into()),
    ..Script::default()
  })
  .await
}

#[tokio::test]
async fn room_tells_what_a_server_says_with_the_next_turn() {
  let office = Office::new(&[]).await;
  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  office.cast.plays(CODEX, says("codex", "Not yet."));
  screen.say(&room, "Is it there?", CODEX).await;
  let web = talks().await;
  office.connects(web.server("My notes")).await;
  office.cast.plays(CLAUDE, says("helper", "Yes."));
  let gives = async |stage: Stage| {
    let task = json!({"agent": "Claude Code", "task": "Is it there?"});
    succeeds(stage.uses("delegate", task).await);
  };
  office.cast.plays(CODEX, scene(gives));
  screen.say(&room, "And now?", CODEX).await;
  office.cast.plays(CODEX, says("codex", "Still."));
  screen.say(&room, "And now?", CODEX).await;

  let given = office.cast.given();
  let [before, codex, helper, again] = [0, 1, 2, 3].map(|at| &given[at].instructions);
  assert!(!before.contains("MCP servers say"), "{before}");
  assert!(codex.contains(&told("")), "{codex}");
  assert!(helper.contains(&told("mcp__harness__")), "{helper}");
  assert_eq!(codex, again);
}

struct Three {
  claude: Arc<Held>,
  codex: Arc<Fake>,
}

impl Agents for Three {
  fn agent<'a>(
    &'a self,
    settings: &'a SettingsStore,
    account: &'a str,
    browser: Browser,
  ) -> BoxFuture<'a, Result<Arc<dyn Agent>, SettingsError>> {
    let agent: Arc<dyn Agent> = match account {
      CLAUDE => Arc::new(self.claude.agent()),
      CODEX => Arc::new(self.codex.agent()),
      _ => return OfSettings.agent(settings, account, browser),
    };
    Box::pin(async { Ok(agent) })
  }
}

#[tokio::test]
async fn room_tells_every_agent_what_a_server_says() {
  let said = "{\"type\":\"item.completed\",\"item\":{\"type\":\"agent_message\",\"text\":\"a\"}}\n";
  let (claude, codex) = (Arc::new(Held::new()), Arc::new(Fake::new().hangs_after(said)));
  let three = Three {
    claude: claude.clone(),
    codex: codex.clone(),
  };
  let office = Office::with(Arc::new(three), Cast::default(), &[]).await;
  let model = Model::start([Say::text("Yes.")]).await;
  let local = NewAccount {
    name: "Main".into(),
    agent: AgentKind::Api {
      name: "Local".into(),
      address: model.url.parse().unwrap(),
      images: false,
    },
    key: Some(Typed::new("a-key")),
    model: Some("small".into()),
    effort: None,
  };
  let local = office.parts.settings.change(Change::AddAccount(local)).await;
  let local = local.unwrap().unwrap();
  let (web, silent) = (talks().await, Web::start(&["a"]).await);
  let servers = vec![silent.server("silent"), web.server("My notes")];
  office.parts.servers.set(servers);
  let mut states = office.parts.servers.states();
  let ready = |state: &ServerState| matches!(state, ServerState::Ready { .. });
  let all = states.wait_for(|states| states.iter().all(|server| ready(&server.state)));
  in_time(all).await.unwrap();

  let room = office.room(Mode::Autopilot).await;
  let mut screen = Screen::of(&room);
  let say = |account: String| {
    let room = room.clone();
    async move {
      let never = CancellationToken::new();
      room
        .say(message("Is it there?"), &with(&account), None, &never)
        .await
        .unwrap();
    }
  };
  say(CLAUDE.into()).await;
  let (to_claude, _client) = claude.given().await;
  claude.goes_on();
  screen.done().await;
  say(CODEX.into()).await;
  screen.until(|what| matches!(what, What::Step(Step::Text(_)))).await;
  let to_codex = fs::read_to_string(codex.given("model_instructions_file")).unwrap();
  room.stop_all().await;
  screen.until(|what| matches!(what, What::Ended(_))).await;
  say(local).await;
  screen.done().await;
  let to_local = model.asked()[0].body["messages"][0]["content"]
    .as_str()
    .unwrap()
    .to_owned();

  for (instructions, in_front) in [(to_claude, "mcp__harness__"), (to_codex, ""), (to_local, "")] {
    assert!(instructions.contains(&told(in_front)), "{instructions}");
    assert!(!instructions.contains("`silent`"), "{instructions}");
  }
}
