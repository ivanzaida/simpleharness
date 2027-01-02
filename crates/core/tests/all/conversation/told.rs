use std::fs;

use simpleharness_core::agent::{ChatApi, ClaudeCode, ToolAccess};
use simpleharness_core::secret::Secret;

use super::back::{answers, go_back, number, said};
use super::*;
use crate::codex::Fake;
use crate::support::NoCommands;
use crate::support::model::{Model, Say};
use crate::support::program::{here, install, types};

const CLAUDE_CODE: &str = include_str!("../recordings/claude-2.1.312-went-on.jsonl");
const CODEX: &str = include_str!("../recordings/codex-0.164.0-second-turn.jsonl");

struct Claude {
  folder: TempDir,
}

impl Claude {
  fn new() -> Self {
    let folder = tempfile::tempdir().unwrap();
    let script = here(
      "@echo off\r\n\
       echo %*>\"%~dp0arguments.txt\"\r\n\
       powershell -NoProfile -NonInteractive -Command \"[Console]::In.ReadLine()\" \
       >\"%~dp0prompt.txt\"\r\n\
       type \"%~dp0said\"\r\n",
      "all \"$@\" >\"$here/arguments.txt\"\nhead -n 1 >\"$here/prompt.txt\"\ncat \"$here/said\"\n",
    );
    install(folder.path(), "claude", script);
    Self { folder }
  }

  fn agent(&self) -> Arc<dyn Agent> {
    let access = ToolAccess {
      url: "http://127.0.0.1:1/mcp".into(),
      token: Secret::new("the-token"),
    };
    let agent = ClaudeCode::new(None, self.folder.path());
    Arc::new(agent.with_access(access).with_path(self.folder.path()))
  }

  fn read(&self, file: &str) -> String {
    fs::read_to_string(self.folder.path().join(file)).unwrap()
  }
}

struct Asked {
  goes_on: bool,
  words: String,
  pictures: Vec<String>,
}

impl Asked {
  #[track_caller]
  fn knows_only(&self, expected: &str, pictures: &[&str], goes_on: bool) {
    let all = "One? 1st. Two? 2nd. Three? 3rd. Four? 4th. Five? 5th. Six? 6th. Seven? 7th. Eight? 8th.";
    let known = all.split(' ').filter(|word| self.words.contains(word));
    assert_eq!(known.collect::<Vec<_>>().join(" "), expected, "{}", self.words);
    assert_eq!(self.pictures, pictures);
    assert_eq!(self.goes_on, goes_on);
  }
}

struct Agents {
  claude: Claude,
  codex: Fake,
  model: Model,
  api: Arc<ChatApi>,
}

impl Agents {
  async fn new(store: &Arc<Store>) -> Self {
    let model = Model::start(["3rd.", "4th."].map(Say::text)).await;
    let api = ChatApi::new("DeepSeek", &model.url, Secret::new("a-key"));
    let codex = Fake::new();
    let pictures = here(
      "del \"%~dp0pictures.txt\" 2>nul\r\n\
       for /r . %%f in (*.png) do (type \"%%f\" & echo.) >>\"%~dp0pictures.txt\"\r\n",
      "find . -name '*.png' | sort | while read -r file; do cat \"$file\"; echo; done >\"$here/pictures.txt\"\n",
    );
    codex.script(&(pictures.to_owned() + &types("said")), 0);
    Self {
      claude: Claude::new(),
      codex,
      api: Arc::new(api.with_sessions(store.clone()).with_sight(true)),
      model,
    }
  }

  async fn claude(&self, window: &mut Window, message: Message, answer: &str) -> Asked {
    let said = CLAUDE_CODE.replace("Second.", answer);
    fs::write(self.claude.folder.path().join("said"), said).unwrap();
    ends_well(window, message, as_("Claude Code", self.claude.agent())).await;
    let content: serde_json::Value = serde_json::from_str(&self.claude.read("prompt.txt")).unwrap();
    let content = &content["message"]["content"];
    let pictures = content.as_array().unwrap().iter().skip(1);
    Asked {
      goes_on: self.claude.read("arguments.txt").contains(" --resume "),
      words: content[0]["text"].as_str().unwrap().into(),
      pictures: pictures.map(|picture| words(&picture["source"]["data"])).collect(),
    }
  }

  async fn codex(&self, window: &mut Window, message: Message, answer: &str) -> Asked {
    self.codex.put("said", &CODEX.replace("Two.", answer));
    ends_well(window, message, as_("Codex", Arc::new(self.codex.agent()))).await;
    let read = |file: &str| fs::read_to_string(self.codex.file(file));
    let pictures = read("pictures.txt").unwrap_or_default();
    Asked {
      goes_on: self.codex.arguments().unwrap().contains(" resume "),
      words: read("prompt.txt").unwrap(),
      pictures: pictures.lines().map(Into::into).collect(),
    }
  }

  async fn deep_seek(&self, window: &mut Window, message: Message) -> Asked {
    ends_well(window, message, as_("DeepSeek", self.api.clone())).await;
    let asked = self.model.asked().pop().unwrap();
    let messages = asked.body["messages"].as_array().unwrap().clone();
    let parts = messages
      .iter()
      .filter_map(|message| message["content"].as_array())
      .flatten();
    let pictures = parts.filter_map(|part| {
      let url = part["image_url"]["url"].as_str()?;
      Some(words(&url.split_once(',').unwrap().1.into()))
    });
    Asked {
      goes_on: messages.iter().any(|message| message["role"] == "assistant"),
      pictures: pictures.collect(),
      words: json!(messages).to_string(),
    }
  }
}

fn words(base64: &serde_json::Value) -> String {
  let known = [("b25l", "one"), ("dHdv", "two"), ("dGhyZWU=", "three")];
  let known = known.iter().find(|(coded, _)| base64 == coded);
  known.unwrap_or_else(|| panic!("{base64}")).1.into()
}

fn as_(name: &str, agent: Arc<dyn Agent>) -> Answerer {
  Answerer {
    agent,
    name: name.into(),
    account: "main".into(),
    model: (name == "DeepSeek").then(|| "a-model".into()),
    effort: None,
    instructions: "Be kind.".into(),
    workspace: std::env::temp_dir(),
    tools: Arc::new(NoTools),
    commands: Arc::new(NoCommands),
    around: Arc::new(()),
  }
}

async fn ends_well(window: &mut Window, message: Message, by: Answerer) {
  window.chat.say(message, by).await.unwrap();
  let entries = up_to(&mut window.watch, |what| matches!(what, What::Ended(_))).await;
  assert_eq!(entries.last().unwrap().what, What::Ended(Ended::Done));
}

fn with(text: &str, picture: &str) -> Message {
  Message {
    text: text.into(),
    images: vec![image(picture.as_bytes())],
    command: None,
    device: None,
  }
}

fn conversations(runner: &Runner) -> u32 {
  let look = runner.look();
  let count = "SELECT count(*) FROM api_session";
  look.query_row(count, [], |row| row.get(0)).unwrap()
}

#[tokio::test]
async fn conversation_tells_the_next_agent_only_what_is_still_there() {
  let runner = Runner::new().await;
  let agents = Agents::new(&runner.store).await;
  let mut window = Window::new(runner.chat().await, 0);
  let chat = window.chat.clone();
  let goes_back = async |window: &mut Window, text: &str| {
    runner.is_quiet().await;
    let entries = up_to(&mut chat.watch(0), |what| *what == What::Said(text.into())).await;
    let before = number(&entries, |what| *what == What::Said(text.into()));
    go_back(&chat, before).await.unwrap();
    *window = Window::new(chat.clone(), chat.newest());
  };

  let asked = agents.claude(&mut window, with("One?", "one"), "1st.").await;
  asked.knows_only("One?", &["one"], false);
  let asked = agents.codex(&mut window, with("Two?", "two"), "2nd.").await;
  asked.knows_only("One? 1st. Two?", &["one", "two"], false);
  let asked = agents.deep_seek(&mut window, with("Three?", "three")).await;
  asked.knows_only("One? 1st. Two? 2nd. Three?", &["one", "two", "three"], false);
  assert_eq!(conversations(&runner), 1);

  // Only DeepSeek has worked behind this.
  goes_back(&mut window, "Three?").await;
  assert_eq!(conversations(&runner), 0);
  let asked = agents.deep_seek(&mut window, message("Four?")).await;
  asked.knows_only("One? 1st. Two? 2nd. Four?", &["one", "two"], false);
  let asked = agents.codex(&mut window, message("Five?"), "5th.").await;
  asked.knows_only("Four? 4th. Five?", &[], true);

  goes_back(&mut window, "Five?").await;
  let asked = agents.claude(&mut window, message("Six?"), "6th.").await;
  asked.knows_only("Two? 2nd. Four? 4th. Six?", &["two"], true);
  let asked = agents.codex(&mut window, message("Seven?"), "7th.").await;
  asked.knows_only(
    "One? 1st. Two? 2nd. Four? 4th. Six? 6th. Seven?",
    &["one", "two"],
    false,
  );

  goes_back(&mut window, "Two?").await;
  let asked = agents.claude(&mut window, message("Eight?"), "8th.").await;
  asked.knows_only("One? 1st. Eight?", &["one"], false);
}

#[tokio::test]
async fn conversation_keeps_the_session_of_whom_nothing_of_is_gone() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let (chat, id) = (window.chat.clone(), window.chat.id());
  let knows = |name: &'static str| does(vec![session(name), text("Well.")]);
  let never_heard = fails(vec![], AgentError::Failed(Told::said("No.")));
  let codex = Script::new([knows("a"), knows("b"), knows("c"), knows("d")]);
  let claude = Script::new([knows("a"), never_heard, knows("b")]);
  let at = |account: &str, agent: &Arc<Script>| Answerer {
    account: account.into(),
    ..by("Codex", agent)
  };
  window.ask("1", at("mine", &codex)).await;
  window.ask("2", at("yours", &codex)).await;
  window.ask("3", by("Claude Code", &claude)).await;
  let gone = window.ask("4", at("yours", &codex)).await;
  // It has gone on with its session, and nobody knows whether its program has kept the message.
  window.ask("5", by("Claude Code", &claude)).await;
  runner.is_quiet().await;
  go_back(&chat, said(&gone)).await.unwrap();

  drop((window, chat));
  let runner = runner.restart().await;
  let mut window = Window::new(runner.chats.chat(id).await.unwrap(), 0);
  window.see().await;
  window.ask("6", at("mine", &codex)).await;
  window.ask("7", by("Claude Code", &claude)).await;
  assert_eq!(codex.sessions()[3], Some("a".into()));
  assert_eq!(claude.sessions()[1..], [Some("a".into()), None]);
  let told = codex.prompts()[3].clone() + &claude.prompts()[2];
  assert!(!told.contains("[User]\n4") && !told.contains("[User]\n5"), "{told}");
  assert!(claude.prompts()[2].contains("[User]\n1"), "{told}");
}

#[tokio::test]
async fn conversation_goes_back_behind_a_try_of_the_same_message() {
  let runner = Runner::new().await;
  let mut window = Window::new(runner.chat().await, 0);
  let failed = || {
    fails(
      vec![session("a"), text("I begin.")],
      AgentError::Failed(Told::said("No.")),
    )
  };
  let agent = Script::new([failed(), failed(), answers("Done.")]);
  let first = window.ask("Fix it.", by("Codex", &agent)).await;
  let more = window.ask("Now.", by("Codex", &agent)).await;
  runner.is_quiet().await;
  go_back(&window.chat, said(&more)).await.unwrap();
  let mut window = Window::new(window.chat.clone(), first.last().unwrap().number);
  // The last turn is again one that failed, so it can be tried again.
  window.again(by("Codex", &agent)).await;
  let told = agent.turns().pop().unwrap();
  assert_eq!(told.session, None);
  assert!(
    told.prompt.contains("Fix it.") && told.prompt.contains("I begin."),
    "{}",
    told.prompt
  );
  assert!(!told.prompt.contains("Now."), "{}", told.prompt);
}
