use std::fs;
use std::net::{IpAddr, SocketAddr};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use serde_json::{Value, json};
use simpleharness_core::agent::AgentError;
use simpleharness_core::browser::{Browser, Net, Options};
use simpleharness_core::mcp::{ListMcpResources, ReadMcpResource, Server, ServerState, Servers};
use simpleharness_core::question::{Question, Questions};
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::find_tools::Finding;
use simpleharness_core::tools::log::{Decided, Record, ToolLog};
use simpleharness_core::tools::tool::{Shelf, Tool};
use simpleharness_core::tools::web_fetch::WebFetch;
use simpleharness_core::tools::web_search::WebSearch;
use simpleharness_core::tools::{Desk, Door, Setup, ToolAnswer, Toolbox};
use simpleharness_link::approval::{Approval, Decision, Need, Offer, Part};
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio::time::timeout;

use crate::servers::open;
use crate::servers::stand_in::{Script, Web, tool};
use crate::support::keys::MemoryKeys;
use crate::support::no_chat;
use crate::support::project::{call, refused, succeeds};
use crate::support::searchers::{Stage, found};
use crate::web::Site;

const YES: Decision = Decision::Allow { offer: None };
const NO: Decision = Decision::Deny { why: None };
const LONG: Duration = Duration::from_secs(60);

const WEB: &str = "`web_search`, `web_fetch`";
const SERVERS: &str = "tools of your MCP servers, `list_mcp_resources`, `read_mcp_resource`";

pub fn asks(row: &str, mode: Mode) -> bool {
  let page = include_str!("../../../../docs/tools/approval.md");
  let lines = || {
    page
      .lines()
      .map(|line| line.trim_matches('|').split(" | ").map(str::trim))
  };
  let column = match mode {
    Mode::Read => "Workspace read",
    Mode::Write => "Workspace write",
    Mode::Autopilot => "Autopilot",
  };
  let place = lines().find_map(|mut head| head.position(|title| title == column));
  let mut row = lines().find(|line| line.clone().next() == Some(row)).expect(row);
  match row.nth(place.expect(column)) {
    Some("asks") => true,
    Some("runs") => false,
    other => panic!("{other:?}"),
  }
}

#[derive(Default)]
struct Far(Mutex<Vec<String>>);

impl Net for Far {
  fn asked(&self, _: &str, _: u16, _: bool) {}

  fn find(&self, host: &str) -> Option<Vec<IpAddr>> {
    self.0.lock().unwrap().push(host.into());
    Some(vec![[203, 0, 113, 5].into()])
  }

  fn reach(&self, address: SocketAddr) -> SocketAddr {
    address
  }
}

async fn server() -> Web {
  let mut hidden = tool("hidden");
  hidden["inputSchema"]["properties"] = json!({"$filter": {"type": "string"}});
  Web::with(Script {
    tools: vec![tool("a"), tool("b"), hidden],
    documents: [(String::new(), json!({"resources": [{"uri": "doc://x", "name": "x"}]}))].into(),
    contents: [("doc://x".into(), json!([{"uri": "doc://x", "text": "the text"}]))].into(),
    ..Script::default()
  })
  .await
}

fn asked(server: &Web) -> usize {
  let methods = ["tools/call", "resources/list", "resources/read"];
  methods.iter().map(|method| server.heard(method).len()).sum()
}

struct Chat {
  door: Door,
  questions: mpsc::Receiver<Question>,
  folder: TempDir,
  servers: Arc<Servers>,
  searches: Arc<Stage>,
}

impl Chat {
  async fn new(mode: Mode, browser: &Arc<Browser>, servers: Vec<Server>) -> Self {
    let searches = Stage::that_finds("https://docs.rs/tokio");
    Self::that_searches(mode, browser, servers, searches).await
  }

  async fn that_searches(mode: Mode, browser: &Arc<Browser>, servers: Vec<Server>, searches: Arc<Stage>) -> Self {
    let folder = tempfile::tempdir().unwrap();
    let (asks, questions) = Questions::new();
    let desk = Desk::open(Setup {
      workspace: folder.path().into(),
      trusted: Vec::new(),
      data: None,
      mode,
      log: ToolLog::open(&folder.path().join("log.jsonl")).unwrap(),
      questions: asks,
      changes: no_chat(),
    });
    let theirs = Arc::new(Servers::new(Arc::new(MemoryKeys::default())));
    set_up(&theirs, servers).await;
    let ours: Vec<Arc<dyn Tool>> = vec![
      Arc::new(WebSearch::new(searches.clone())),
      Arc::new(WebFetch::new(browser.clone())),
      Arc::new(ListMcpResources::new(theirs.clone())),
      Arc::new(ReadMcpResource::new(theirs.clone())),
    ];
    let mut shelves: Vec<Arc<dyn Shelf>> = vec![Arc::new(ours), theirs.clone()];
    shelves.push(Arc::new(Finding::new(shelves.clone())));
    Self {
      door: Door::new(desk.unwrap(), shelves),
      questions,
      folder,
      servers: theirs,
      searches,
    }
  }

  async fn without_browser(mode: Mode) -> (Self, Arc<Far>, [Web; 2]) {
    let far = Arc::new(Far::default());
    let browser = Browser::with(Options {
      program: Some(tempfile::tempdir().unwrap().path().join("msedge.exe")),
      net: Some(far.clone()),
      ..Options::default()
    });
    let servers = [server().await, server().await];
    let theirs = vec![servers[0].server("web"), servers[1].server("other")];
    let chat = Self::new(mode, &browser, theirs).await;
    (chat, far, servers)
  }

  async fn call(&mut self, tool: &str, arguments: Value, answer: Decision) -> (Vec<Approval>, ToolAnswer) {
    let Self { door, questions, .. } = self;
    let mut work = door.call("Claude Code", call(tool, arguments));
    let mut all = Vec::new();
    let answered = async {
      loop {
        let question = tokio::select! {
          answer = &mut work => return answer,
          question = questions.recv() => question.unwrap(),
        };
        let Question::Approval(asked) = question else {
          panic!("nobody asks for a choice here");
        };
        all.push(asked.what.shown());
        let decision = asked.what.decided(answer.clone()).unwrap();
        asked.answer(decision);
      }
    };
    let answer = timeout(LONG, answered).await.expect("an answer");
    (all, answer)
  }

  async fn asks(&mut self, tool: &str, arguments: Value) -> Approval {
    let (mut asked, answer) = self.call(tool, arguments, NO).await;
    refused(answer, "The user said no to this call.");
    assert_eq!(asked.len(), 1, "{tool}");
    assert_eq!(self.decided(), Some(Decided::Refused), "{tool}");
    asked.remove(0)
  }

  async fn allows(&mut self, tool: &str, arguments: Value, offer: Offer) {
    let offers = self.asks(tool, arguments.clone()).await.offers;
    let place = offers.iter().position(|made| *made == offer);
    let yes = Decision::Allow {
      offer: Some(place.unwrap_or_else(|| panic!("{offer:?} is not in {offers:?}"))),
    };
    let (asked, _) = self.call(tool, arguments, yes).await;
    assert_eq!((asked.len(), self.decided()), (1, Some(Decided::Person)), "{tool}");
  }

  async fn runs(&mut self, tool: &str, arguments: Value) {
    let what = format!("{tool} {arguments}");
    let (asked, _) = self.call(tool, arguments, NO).await;
    assert_eq!((asked, self.decided()), (Vec::new(), Some(Decided::Earlier)), "{what}");
  }

  fn decided(&self) -> Option<Decided> {
    let log = fs::read_to_string(self.folder.path().join("log.jsonl")).unwrap();
    let last: Record = serde_json::from_str(log.lines().last().unwrap()).unwrap();
    last.decided
  }
}

async fn set_up(theirs: &Servers, servers: Vec<Server>) {
  theirs.set(servers);
  let mut states = theirs.states();
  let ready = states.wait_for(|states| {
    let mut states = states.iter();
    states.all(|server| matches!(server.state, ServerState::Ready { .. }))
  });
  timeout(LONG, ready).await.expect("the servers are ready").unwrap();
}

fn documents(server: &str, uri: Option<&str>) -> Need {
  Need::ServerResource {
    server: server.into(),
    uri: uri.map(str::to_owned),
  }
}

fn of_server(tool: &str, arguments: &Value) -> Need {
  Need::ServerTool {
    server: "web".into(),
    tool: tool.into(),
    arguments: Part::Whole(arguments.clone()),
  }
}

#[tokio::test]
async fn outside_the_tools_ask_as_the_table_says() {
  const NO_BROWSER: &str = "install Microsoft Edge or Google Chrome";
  for mode in [Mode::Read, Mode::Write, Mode::Autopilot] {
    let (mut chat, far, servers) = Chat::without_browser(mode).await;
    let searches = chat.searches.clone();
    let went_out = || far.0.lock().unwrap().len() + searches.did().len() + servers.iter().map(asked).sum::<usize>();
    let all_of_web = Offer::Server("web".into());
    let tool_of_web = |tool: &str| Offer::ServerTool {
      server: "web".into(),
      tool: tool.into(),
    };
    let word = json!({"word": "one"});
    let filter = json!({"$filter": "a eq 1"});
    let rows = [
      (
        WEB,
        ("web_search", json!({"query": "named  pipe", "sites": ["docs.rs"]})),
        vec![Need::Search {
          query: "named pipe site:docs.rs".into(),
          with: Some("Claude Code, Work".into()),
        }],
        vec![Offer::Tool("web_search".into())],
        Ok("https://docs.rs/tokio"),
      ),
      (
        WEB,
        ("web_fetch", json!({"url": "https://docs.example/a?b=c"})),
        vec![Need::Page {
          url: "https://docs.example/a?b=c".parse().unwrap(),
        }],
        vec![Offer::Site("docs.example".into())],
        Err(NO_BROWSER),
      ),
      (
        SERVERS,
        ("web__a", word.clone()),
        vec![of_server("a", &word)],
        vec![tool_of_web("a"), all_of_web.clone()],
        Ok("a"),
      ),
      (
        SERVERS,
        ("call_tool", json!({"name": "web__hidden", "arguments": filter})),
        vec![of_server("hidden", &filter)],
        vec![tool_of_web("hidden"), all_of_web.clone()],
        Ok("hidden"),
      ),
      (
        SERVERS,
        ("list_mcp_resources", json!({"server": "web"})),
        vec![documents("web", None)],
        vec![all_of_web.clone()],
        Ok("- `doc://x` x"),
      ),
      (
        SERVERS,
        ("list_mcp_resources", json!({})),
        vec![documents("web", None), documents("other", None)],
        Vec::new(),
        Ok("## other"),
      ),
      (
        SERVERS,
        ("read_mcp_resource", json!({"server": "web", "uri": "doc://x"})),
        vec![documents("web", Some("doc://x"))],
        vec![all_of_web.clone()],
        Ok("the text"),
      ),
    ];
    for (row, (tool, arguments), needs, offers, gives) in rows {
      let what = format!("{tool} {arguments} in {mode:?}");
      let asks = asks(row, mode);
      let before = went_out();
      if asks {
        let asked = chat.asks(tool, arguments.clone()).await;
        assert_eq!((asked.needs, asked.offers), (needs, offers), "{what}");
        assert_eq!(went_out(), before, "{what} went out without a yes");
      }
      let (asked, answer) = chat.call(tool, arguments, YES).await;
      assert_eq!(asked.len(), usize::from(asks), "{what}: {asked:?}");
      let decided = if asks { Decided::Person } else { Decided::Mode(mode) };
      assert_eq!(chat.decided(), Some(decided), "{what}");
      assert!(went_out() > before, "{what} did nothing");
      match gives {
        Ok(text) => assert!(succeeds(answer).contains(text), "{what}"),
        Err(why) => refused(answer, why),
      }
    }

    let (asked, answer) = chat.call("find_tools", json!({"query": "hidden"}), NO).await;
    assert_eq!((asked, chat.decided()), (Vec::new(), Some(Decided::Mode(mode))));
    assert!(succeeds(answer).contains("## web__hidden"));
  }
}

#[tokio::test]
async fn outside_an_offer_allows_what_it_says_and_no_more() {
  let (mut chat, _far, _servers) = Chat::without_browser(Mode::Write).await;
  let page = |url: &str| ("web_fetch", json!({"url": url}));
  let list = |server: &str| ("list_mcp_resources", json!({"server": server}));
  let read = |server: &str| ("read_mcp_resource", json!({"server": server, "uri": "doc://x"}));

  let search = |words: &str| json!({"query": words});
  chat
    .allows("web_search", search("one"), Offer::Tool("web_search".into()))
    .await;
  chat.runs("web_search", search("two")).await;

  let (tool, arguments) = page("https://docs.example/a");
  chat.allows(tool, arguments, Offer::Site("docs.example".into())).await;
  let (tool, arguments) = page("https://docs.example/b?c");
  chat.runs(tool, arguments).await;
  for elsewhere in [
    "http://docs.example/a",
    "https://docs.example:8443/a",
    "https://more.docs.example/a",
    "https://docs.example.org/a",
  ] {
    let (tool, arguments) = page(elsewhere);
    chat.asks(tool, arguments).await;
  }

  let a = Offer::ServerTool {
    server: "web".into(),
    tool: "a".into(),
  };
  chat.allows("web__a", json!({"word": "one"}), a).await;
  chat.runs("web__a", json!({"word": "two"})).await;
  chat.runs("call_tool", json!({"name": "web__a", "arguments": {}})).await;
  for (tool, arguments) in [("web__b", json!({})), ("other__a", json!({})), list("web"), read("web")] {
    chat.asks(tool, arguments).await;
  }

  chat.allows("web__b", json!({}), Offer::Server("web".into())).await;
  let hidden = json!({"name": "web__hidden", "arguments": {}});
  for (tool, arguments) in [("web__b", json!({})), ("call_tool", hidden), list("web"), read("web")] {
    chat.runs(tool, arguments).await;
  }
  for (tool, arguments) in [("other__a", json!({})), list("other"), read("other")] {
    chat.asks(tool, arguments).await;
  }
  let both = chat.asks("list_mcp_resources", json!({})).await;
  assert_eq!(both.needs, [documents("web", None), documents("other", None)]);
  assert_eq!(both.offers, [Offer::Server("other".into())]);
}

#[tokio::test]
async fn outside_what_is_allowed_for_a_server_ends_when_it_is_set_up_otherwise() {
  let (mut chat, _, [one, two]) = Chat::without_browser(Mode::Write).await;
  let a = || ("web__a", json!({"word": "one"}));
  let read = || ("read_mcp_resource", json!({"server": "web", "uri": "doc://x"}));
  let tool = Offer::ServerTool {
    server: "web".into(),
    tool: "a".into(),
  };
  let with_key = one.with_headers("web", vec![open("X-Key", "1")]);
  for (offer, call) in [
    (tool, a()),
    (Offer::Server("web".into()), a()),
    (Offer::Server("web".into()), read()),
  ] {
    let servers = chat.servers.clone();
    set_up(&servers, vec![one.server("web")]).await;
    chat.allows(call.0, call.1.clone(), offer).await;
    chat.runs(call.0, call.1.clone()).await;

    let heard = asked(&two);
    for otherwise in [two.server("web"), with_key.clone()] {
      set_up(&servers, vec![otherwise]).await;
      for (tool, arguments) in [a(), read()] {
        chat.asks(tool, arguments).await;
      }
    }
    servers.set(Vec::new());
    set_up(&servers, vec![two.server("web")]).await;
    chat.asks(call.0, call.1.clone()).await;
    assert_eq!(asked(&two), heard, "it was asked without a yes");
    let patient = Server {
      timeout: LONG,
      ..one.server("web")
    };
    set_up(&servers, vec![patient]).await;
    chat.runs(call.0, call.1).await;
    chat = Chat::new(Mode::Write, &Browser::with(Options::default()), vec![one.server("web")]).await;
  }
}

#[tokio::test]
async fn outside_a_yes_to_a_search_is_also_for_the_account_that_takes_over() {
  const FIRST: &str = "Claude Code, Work";
  let is_signed_out = Arc::new(AtomicBool::new(false));
  let stage = Stage::new(&[FIRST, "Codex, Main"], async |_, _| {
    Ok(found(&["https://docs.rs/tokio"]))
  });
  let stage = stage.not_ready({
    let is_signed_out = is_signed_out.clone();
    move |name| {
      let is_gone = name == FIRST && is_signed_out.load(Ordering::SeqCst);
      is_gone.then_some(AgentError::SignedOut {
        agent: "Claude Code",
        command: "claude auth login",
      })
    }
  });
  let browser = Browser::with(Options::default());
  let mut chat = Chat::that_searches(Mode::Write, &browser, Vec::new(), Arc::new(stage)).await;
  let Chat { door, questions, .. } = &mut chat;
  let mut work = door.call("DeepSeek", call("web_search", json!({"query": "pipes"})));
  let question = tokio::select! {
    answer = &mut work => panic!("{answer:?}"),
    question = questions.recv() => question,
  };
  let Some(Question::Approval(asked)) = question else {
    panic!("no approval but {question:?}")
  };
  let shown = Need::Search {
    query: "pipes".into(),
    with: Some(FIRST.into()),
  };
  assert_eq!(asked.what.shown().needs, [shown]);
  is_signed_out.store(true, Ordering::SeqCst);
  let yes = asked.what.decided(YES).unwrap();
  asked.answer(yes);
  let answer = succeeds(timeout(LONG, work).await.expect("an answer"));
  assert!(answer.contains("comes from Codex, Main and"), "{answer}");
  assert_eq!(chat.decided(), Some(Decided::Person));
}

#[tokio::test]
async fn outside_a_yes_is_for_the_server_that_was_asked_about() {
  let (mut chat, _, [one, two]) = Chat::without_browser(Mode::Write).await;
  for (tool, arguments) in [
    ("web__a", json!({"word": "one"})),
    ("read_mcp_resource", json!({"server": "web", "uri": "doc://x"})),
    ("list_mcp_resources", json!({"server": "web"})),
  ] {
    set_up(&chat.servers, vec![one.server("web")]).await;
    let before = asked(&one) + asked(&two);
    let mut work = chat.door.call("Claude Code", call(tool, arguments));
    let question = tokio::select! {
      answer = &mut work => panic!("{answer:?}"),
      question = chat.questions.recv() => question.unwrap(),
    };
    set_up(&chat.servers, vec![two.server("web")]).await;
    let Question::Approval(question) = question else {
      panic!()
    };
    let yes = question.what.decided(YES).unwrap();
    question.answer(yes);
    let answer = timeout(LONG, work).await.unwrap();
    assert!(
      answer.failed && answer.text.contains("changed"),
      "{tool}: {}",
      answer.text
    );
    assert_eq!(asked(&one) + asked(&two), before, "{tool} went out");
  }
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_web_is_asked_only_after_a_yes() {
  let site = Site::of(&[("/page", "<p>The page itself.</p>")]).await;
  let profiles = tempfile::tempdir().unwrap();
  let browser = Browser::with(Options {
    profiles: profiles.path().into(),
    ..Options::default()
  });
  for mode in [Mode::Read, Mode::Write, Mode::Autopilot] {
    let mut chat = Chat::new(mode, &browser, Vec::new()).await;
    let page = json!({"url": site.url("/page")});
    let asks = asks(WEB, mode);
    let before = site.asked().len();
    if asks {
      chat.asks("web_fetch", page.clone()).await;
      assert_eq!(site.asked().len(), before, "{mode:?} went out without a yes");
    }
    let (asked, answer) = chat.call("web_fetch", page, YES).await;
    assert_eq!(asked.len(), usize::from(asks), "{mode:?}");
    assert!(succeeds(answer).contains("The page itself."));
    assert!(site.asked().len() > before);
  }
}
