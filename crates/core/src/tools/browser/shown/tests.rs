use std::fs;

use simpleharness_link::approval::{self as asked_for, Decision, Need, Offer};
use simpleharness_link::messages::{Ask, News};
use simpleharness_link::pages::{Happened, Problem, Within};
use simpleharness_link::turn::Image;
use tempfile::TempDir;
use tokio::sync::mpsc;
use tokio_util::task::AbortOnDropHandle;

use super::super::guard::Guard;
use super::super::pages::{IDLE, LIMIT_OF_A_SCRIPT, Pages};
use super::*;
use crate::browser::Browser;
use crate::question::{Asked, Question};
use crate::tools::approval::Mode;
use crate::tools::change::Changes;
use crate::tools::log::ToolLog;
use crate::tools::tool::{Act, Answer, Call, Plan, Shelf, Tool};
use crate::tools::{Desk, Door, Setup, ToolAnswer, ToolCall, ToolDefinition, Toolbox};
use crate::work::pages::played::{Played, soon, there};

const CHAT: ChatId = 7;
const TURN: u64 = 12;
const HOME: &str = "http://localhost:8080/";
const FAR: &str = "https://far.example/berths";
const YES: Decision = Decision::Allow { offer: None };
const NO: Decision = Decision::Deny { why: None };

struct WithoutScript(Arc<Pages>);

type Made = (Option<u64>, String, Vec<Value>);

impl Tool for WithoutScript {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: "browser".into(),
      description: String::new(),
      parameters: json!({}),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let calls: Vec<Made> = serde_json::from_value(call.arguments["calls"].clone()).unwrap();
    let (pages, script) = (self.0.clone(), call.arguments.to_string());
    Ok(Plan {
      needs: Vec::new(),
      act: Act::asking(async move |asks| {
        let mut kept = pages.of(asks.who().helper).await;
        let guard = Guard::new(asks, script, kept.given.clone(), kept.named.clone());
        let mut hands = Hands::new(pages.browser.clone(), &pages.pane, &mut kept, &guard);
        let mut said = Vec::new();
        for (page, name, values) in calls {
          said.push(match hands.call(page, &name, values).await {
            Ok(value) => value.get("value").unwrap_or(&Value::Null).to_string(),
            Err(fault) => format!("! {fault}"),
          });
        }
        said.extend(hands.words_for_pictures.values().cloned());
        said.push(hands.about_shown(10_000));
        Ok(Answer {
          text: said.join("\n---\n"),
          images: hands.album.images,
          ..Answer::default()
        })
      }),
    })
  }
}

struct Chat {
  windows: Arc<Windows>,
  door: Arc<Door>,
  helper: Arc<Door>,
  other_helper: Arc<Door>,
  questions: mpsc::Receiver<Question>,
  _folder: TempDir,
}

impl Chat {
  fn new(mode: Mode) -> Self {
    let folder = tempfile::tempdir().unwrap();
    fs::create_dir(folder.path().join("app")).unwrap();
    let (asks, questions) = Questions::new();
    let desk = Desk::open(Setup {
      workspace: folder.path().join("app"),
      trusted: Vec::new(),
      data: None,
      mode,
      log: ToolLog::open(&folder.path().join("log.jsonl")).unwrap(),
      questions: asks.clone(),
      changes: Changes::new().0,
    });
    let desk = desk.unwrap();
    let windows = Arc::new(Windows::default());
    let pane = Pane::new(windows.clone(), CHAT, |_| Some(TURN), asks);
    let pages = Pages::new(Browser::new(), pane, IDLE, LIMIT_OF_A_SCRIPT, || false);
    let tools: Vec<Arc<dyn Tool>> = vec![Arc::new(WithoutScript(pages))];
    let shelves: Vec<Arc<dyn Shelf>> = vec![Arc::new(tools)];
    Self {
      windows,
      door: Arc::new(Door::new(desk.clone(), shelves.clone())),
      helper: Arc::new(Door::for_helper(desk.clone(), shelves.clone(), 1, "Codex")),
      other_helper: Arc::new(Door::for_helper(desk, shelves, 2, "Codex")),
      questions,
      _folder: folder,
    }
  }

  fn calls_as(door: &Arc<Door>, calls: Value) -> AbortOnDropHandle<ToolAnswer> {
    let door = door.clone();
    let call = ToolCall {
      id: "1".into(),
      tool: "browser".into(),
      arguments: json!({ "calls": calls }),
    };
    AbortOnDropHandle::new(tokio::spawn(async move { door.call("Codex", call).await }))
  }

  fn calls(&self, calls: Value) -> AbortOnDropHandle<ToolAnswer> {
    Self::calls_as(&self.door, calls)
  }

  async fn window(&self) -> Played {
    Played::opens(&self.windows).await
  }

  async fn is_asked_for(&mut self, decision: Decision) -> asked_for::Approval {
    let Some(Question::Approval(asked)) = soon(self.questions.recv()).await else {
      panic!("it is another question")
    };
    let approval = asked.what.shown();
    let decided = asked.what.decided(decision).unwrap();
    asked.answer(decided);
    approval
  }

  fn nobody_is_asked(&mut self) {
    assert!(self.questions.try_recv().is_err());
  }

  async fn with_a_page(mode: Mode) -> (Self, Played) {
    let chat = Self::new(mode);
    let mut window = chat.window().await;
    let shown = chat.calls(json!([[null, "show", [HOME]]]));
    window.opens_page(there(3, HOME)).await;
    said(shown).await;
    (chat, window)
  }
}

async fn said(calls: AbortOnDropHandle<ToolAnswer>) -> Vec<String> {
  let answer = soon(calls).await.unwrap();
  assert!(!answer.failed, "{}", answer.text);
  answer.text.split("\n---\n").map(str::to_owned).collect()
}

fn opened(approval: &asked_for::Approval) -> &str {
  match &approval.needs[..] {
    [Need::Open { url, .. }] => url.as_str(),
    other => panic!("{other:?}"),
  }
}

fn home() -> Option<AllowedPage> {
  Some(AllowedPage {
    number: 3,
    site: "http://localhost:8080".into(),
  })
}

fn url(address: &str) -> Url {
  Url::parse(address).unwrap()
}

fn done(address: &str) -> PageAnswer {
  Ok(Said::Done(there(3, address)))
}

fn elsewhere(address: Url, by_way_of: &[&str]) -> PageAnswer {
  Err(WhyNot::Elsewhere {
    address,
    by_way_of: by_way_of.iter().map(|site| (*site).to_owned()).collect(),
    left: None,
  })
}

fn at(address: &str, text: &str) -> PageAnswer {
  Ok(Said::Text {
    page: there(3, address),
    text: text.into(),
  })
}

async fn lists(window: &mut Played, pages: Vec<PageNow>) {
  let asked = window.is_asked().await;
  assert_eq!((asked.page, asked.does), (None, Does::List));
  window.says(asked.call, Ok(Said::Pages(pages))).await;
}

fn with_secrets(mut page: PageNow, site: &str) -> PageNow {
  page.problems.push(Problem {
    number: 1,
    site: site.into(),
    text: "a secret".into(),
  });
  page.happened.push(Happened {
    site: site.into(),
    what: Refused::Dialog("a secret".into()),
  });
  page
}

const AT_HOME: &str = "The page beside the chat is at http://localhost:8080/\nTitle: Ferry times";
const PERSON_HAD_IT: &str =
  "The user has had it to themselves meanwhile, so it may be otherwise than when you last looked.";

fn at_a_site_that_is_not_allowed(site: &str) -> String {
  format!("The page beside the chat is at {site}, where nothing is done or read before the user allows it")
}

fn was_at(address: &str) -> String {
  format!(
    "The page beside the chat was at {address} before the user had it to themselves. `look()` says how it is now."
  )
}

#[tokio::test]
async fn browser_pane_says_that_no_window_is_open_and_asks_nobody() {
  let mut chat = Chat::new(Mode::Write);
  let calls = json!([[null, "show", [FAR]], [null, "shown", []]]);
  let no_window = format!("! {NO_WINDOW}");
  assert_eq!(said(chat.calls(calls.clone())).await, [&no_window, &no_window, ""]);
  chat.nobody_is_asked();

  let mut window = chat.window().await;
  let calls = chat.calls(calls);
  chat.is_asked_for(YES).await;
  for _ in 0..2 {
    let call = window.is_asked().await.call;
    window.says(call, Err(WhyNot::NoPages)).await;
  }
  let no_pages = format!("! {NO_PAGES}");
  assert_eq!(said(calls).await, [&no_pages, &no_pages, ""]);
}

#[tokio::test]
async fn browser_pane_asks_the_window_for_each_act_once_and_for_nothing_else() {
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  chat.nobody_is_asked();
  let text = |words: &str| On::Text(words.into());
  let acts = [
    (
      json!([1, "click", [12]]),
      Does::Click {
        on: On::Number(12),
        twice: false,
        within: None,
      },
    ),
    (
      json!([1, "click", ["text=Save", {"clickCount": 2}]]),
      Does::Click {
        on: text("Save"),
        twice: true,
        within: None,
      },
    ),
    (
      json!([1, "fill", ["text=\"Name\"", 7]]),
      Does::Fill {
        on: text("\"Name\""),
        text: "7".into(),
        within: None,
      },
    ),
    (
      json!([1, "press", ["Control+a"]]),
      Does::Press {
        on: None,
        keys: "Control+a".into(),
        within: None,
      },
    ),
    (
      json!([1, "press", [12, "Enter"]]),
      Does::Press {
        on: Some(On::Number(12)),
        keys: "Enter".into(),
        within: None,
      },
    ),
    (
      json!([1, "selectOption", [15, "Blue"]]),
      Does::Choose {
        on: On::Number(15),
        choice: "Blue".into(),
        within: None,
      },
    ),
    (
      json!([1, "click", [12, {"button": "left", "timeout": 15_000}]]),
      Does::Click {
        on: On::Number(12),
        twice: false,
        within: Some(Within::new(15_000)),
      },
    ),
    (
      json!([1, "fill", [12, "Ada", {"timeout": 15_000}]]),
      Does::Fill {
        on: On::Number(12),
        text: "Ada".into(),
        within: Some(Within::new(15_000)),
      },
    ),
    (
      json!([1, "press", ["Enter", {"timeout": 1_500}]]),
      Does::Press {
        on: None,
        keys: "Enter".into(),
        within: Some(Within::new(1_500)),
      },
    ),
    (
      json!([1, "press", [12, "Enter", {"timeout": 90_000}]]),
      Does::Press {
        on: Some(On::Number(12)),
        keys: "Enter".into(),
        within: Some(Within::new(60_000)),
      },
    ),
    (
      json!([1, "selectOption", [15, "Blue", {"timeout": 0}]]),
      Does::Choose {
        on: On::Number(15),
        choice: "Blue".into(),
        within: Some(Within::new(60_000)),
      },
    ),
    (
      json!([1, "press", ["Meta+Shift+r"]]),
      Does::Press {
        on: None,
        keys: "Meta+Shift+r".into(),
        within: None,
      },
    ),
    (
      json!([1, "goBack", [{"timeout": 15_000, "waitUntil": "load"}]]),
      Does::GoBack {
        within: Some(Within::new(15_000)),
      },
    ),
    (json!([1, "goForward", []]), Does::GoForward { within: None }),
    (
      json!([1, "goto", ["/settings?a=b#c"]]),
      Does::GoTo {
        address: "/settings?a=b#c".into(),
        within: None,
      },
    ),
    (
      json!([1, "goto", ["http://localhost:8080/import"]]),
      Does::GoTo {
        address: "http://localhost:8080/import".into(),
        within: None,
      },
    ),
    (
      json!([1, "wheel", [0, 600]]),
      Does::Scroll {
        right: 0.0,
        down: 600.0,
      },
    ),
    (
      json!([1, "waitForSelector", ["text=Saved", {"state": "hidden", "timeout": 1500}]]),
      Does::WaitForText {
        text: "Saved".into(),
        is_there: false,
        within: 1_500,
      },
    ),
    (json!([1, "problems", []]), Does::Problems),
  ];
  let calls = chat.calls(acts.iter().map(|(call, _)| call.clone()).collect());
  for (_, does) in &acts {
    let asked = window.is_asked().await;
    assert_eq!((&asked.does, asked.page, asked.chat), (does, home(), CHAT));
    assert_eq!((&*asked.who.agent, asked.turn), ("Codex", Some(TURN)));
    window.says(asked.call, done(HOME)).await;
  }
  let said = said(calls).await;
  assert_eq!(said[..18], ["null"; 18]);
  assert_eq!(said[18..], ["[]", AT_HOME]);
}

#[tokio::test]
async fn browser_pane_says_what_to_do_instead_of_what_is_only_for_hidden_pages() {
  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let refused = [
    (json!([1, "click", ["#save"]]), ONLY_THESE),
    (json!([1, "look", ["nav a"]]), ONLY_THESE),
    (json!([1, "waitForSelector", ["#done"]]), ONLY_THESE),
    (json!([1, "screenshot", [1, "main"]]), ONLY_THESE),
    (
      json!([1, "click", [1, {"button": "right", "timeout": 100}]]),
      "`{ button: \"right\" }` is only for `page`",
    ),
    (
      json!([1, "click", [1, {"modifiers": ["Control"]}]]),
      "`{ modifiers: [\"Control\"] }` is only for `page`",
    ),
    (
      json!([1, "click", [1, {"clickCount": 3}]]),
      "`{ clickCount: 3 }` is only for `page`",
    ),
    (json!([1, "click", [1, {"force": true}]]), "unknown field `force`"),
    (json!([1, "selectOption", [1, ["Blue", "Red"]]]), "one choice is taken"),
    (json!([1, "selectOption", [1, {"index": 0}]]), "one choice is taken"),
    (json!([1, "press", ["Return"]]), "`Return` is no key"),
    (json!([1, "press", ["Alt+ArrowLeft"]]), "Take `shown.goBack()`."),
    (json!([1, "press", [3, "Alt+ArrowRight"]]), "Take `shown.goForward()`."),
    (json!([1, "press", ["Control+l"]]), "Take `shown.goto` with an address"),
    (json!([1, "press", ["Alt+d"]]), "Take `shown.goto` with an address"),
    (
      json!([1, "press", ["Control+1"]]),
      "`await browser.shown()` has them all.",
    ),
    (
      json!([1, "press", ["Control+t"]]),
      "Take `browser.show` with the address.",
    ),
    (json!([1, "press", ["Control+w"]]), "Take `shown.close()`."),
    (json!([1, "goto", ["http://localhost:9000/"]]), "take `browser.show`"),
    (json!([1, "goto", ["https://localhost:8080/"]]), "take `browser.show`"),
    (json!([1, "goto", ["//far.example/a"]]), "take `browser.show`"),
    (json!([1, "goto", ["javascript:alert(1)"]]), "begin with http://"),
    (json!([1, "goto", []]), "It is called as `shown.goto(\"/settings\")`."),
    (
      json!([1, "fill", [1, "a", {"force": true}]]),
      "unknown field `force`, expected `timeout`",
    ),
    (json!([1, "screenshot", [1, {"path": "a.png"}]]), "no file is written"),
    (json!([1, "evaluate", [{"expression": "1"}]]), "is only for `page`"),
    (json!([1, "setInputFiles", [1, "a.csv"]]), "is only for `page`"),
    (json!([1, "ask", [" "]]), "Say in 1 to 2000 characters"),
    (json!([1, "ask", []]), "It is called as `shown.ask(\"Please sign in."),
    (
      json!([1, "click", []]),
      "It is called as `shown.click(12)` or `shown.click(\"text=Save\")`.",
    ),
    (
      json!([1, "waitForSelector", []]),
      "It is called as `shown.waitForSelector(\"text=Saved\", { state: \"visible\" })`.",
    ),
    (
      json!([1, "selectOption", []]),
      "It is called as `shown.selectOption(15, \"Blue\")`.",
    ),
    (
      json!([null, "show", ["/import"]]),
      "`browser.show(\"http://localhost:3000/\")`",
    ),
    (
      json!([null, "show", ["file:///C:/a.html"]]),
      "Files are not opened as pages",
    ),
    (
      json!([null, "show", ["http://ada:secret@localhost/"]]),
      "no sign-in is sent from here",
    ),
  ];
  let said = said(chat.calls(refused.iter().map(|(call, _)| call.clone()).collect())).await;
  for ((call, because), said) in refused.iter().zip(&said) {
    assert!(said.starts_with("! ") && said.contains(because), "{call}: {said}");
  }
  let calls = chat.calls(json!([[1, "close", []]]));
  assert_eq!(
    window.is_asked().await.does,
    Does::Close,
    "nothing else has reached the window"
  );
  drop(calls);
}

#[tokio::test]
async fn browser_pane_reads_in_parts_and_takes_pictures() {
  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([
    [1, "look", []],
    [1, "look", [4, {"part": 2}]],
    [1, "screenshot", [1]],
    [1, "screenshot", [2, {"fullPage": true}]],
    [1, "screenshot", [3, "text=Save"]],
  ]));
  // As much as fits into a message.
  let long = "[4] button \"Go on\"\n".repeat(3_000_000);
  let png = || {
    let mut packed = std::io::Cursor::new(Vec::new());
    let blank = image::DynamicImage::new_luma8(30, 20);
    blank.write_to(&mut packed, image::ImageFormat::Png).unwrap();
    packed.into_inner()
  };
  let picture = |bytes: Vec<u8>, is_cut| {
    Ok(Said::Picture {
      page: there(3, HOME),
      picture: Image {
        media_type: "image/png".into(),
        bytes: bytes.into(),
      },
      is_cut,
    })
  };
  let text = |text: String| {
    Ok(Said::Text {
      page: there(3, HOME),
      text,
    })
  };
  for (does, answer) in [
    (Does::Look { of: None }, text("[4] button \"Go on\"".into())),
    (
      Does::Look {
        of: Some(On::Number(4)),
      },
      text(long),
    ),
    (Does::Picture(Shot::InSight), picture(png(), false)),
    (Does::Picture(Shot::Whole), picture(png(), true)),
    (
      Does::Picture(Shot::Only(On::Text("Save".into()))),
      picture(vec![0; 40 << 20], false),
    ),
  ] {
    let asked = window.is_asked().await;
    assert_eq!(asked.does, does);
    window.says(asked.call, answer).await;
  }
  let answer = soon(calls).await.unwrap();
  let said: Vec<_> = answer.text.split("\n---\n").collect();
  assert_eq!(said[0], r#""[4] button \"Go on\"""#);
  let part = "`look(4, { part: 3 })` has the next one.]\"";
  assert!(
    said[1].len() < 60_000 && said[1].ends_with(part),
    "{}",
    &said[1][said[1].len() - 100..]
  );
  assert_eq!(said[5], "[Image 1: a PNG image of 30 x 20 pixels]");
  assert_eq!(
    said[6],
    "[Image 2: a PNG image of 30 x 20 pixels]\n[The page is larger than what is in the picture.]"
  );
  assert!(said[7].starts_with("[The screenshot cannot be shown: "), "{}", said[7]);
  assert_eq!(answer.images.len(), 2);
}

#[tokio::test]
async fn browser_pane_asks_before_it_shows_a_site_as_the_mode_says() {
  for (mode, address, asks) in [
    (Mode::Read, HOME, true),
    (Mode::Write, HOME, false),
    (Mode::Write, FAR, true),
    (Mode::Autopilot, FAR, false),
  ] {
    let mut chat = Chat::new(mode);
    let mut window = chat.window().await;
    if asks {
      let calls = chat.calls(json!([[null, "show", [address]]]));
      let approval = chat.is_asked_for(NO).await;
      assert_eq!(opened(&approval), address);
      assert!(matches!(&approval.offers[..], [Offer::Site(_)]), "{approval:?}");
      let said = said(calls).await;
      assert!(
        said[0].starts_with("! The address was not opened. The user said no"),
        "{said:?}"
      );
    }
    let calls = chat.calls(json!([[null, "show", [address]], [1, "click", [2]]]));
    if asks {
      chat.is_asked_for(YES).await;
    }
    let asked = window.opens_page(there(3, address)).await;
    assert_eq!((asked.page, asked.does), (None, Does::Show(url(address))));
    let click = window.is_asked().await.call;
    window.says(click, done(address)).await;
    let said = said(calls).await;
    let expected = json!({"id": 1, "address": address, "title": "Ferry times"});
    assert_eq!(serde_json::from_str::<Value>(&said[0]).unwrap(), expected);
    assert_eq!(said[1], "null");
    chat.nobody_is_asked();
  }
}

#[tokio::test]
async fn browser_pane_asks_again_before_it_does_anything_at_another_site() {
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let look = json!([[1, "look", []]]);
  let calls = chat.calls(json!([[1, "click", [12]], [1, "look", []]]));
  let call = window.is_asked().await.call;
  window.says(call, done(HOME)).await;
  let call = window.is_asked().await.call;
  window.says(call, elsewhere(url(FAR), &[])).await;
  assert_eq!(opened(&chat.is_asked_for(NO).await), FAR);
  let no = said(calls).await;
  assert!(
    no[1].starts_with("! The page has gone on to another site, and nothing was done there. The user said no"),
    "{no:?}"
  );
  assert!(no[1].ends_with("\nIt is at https://far.example"), "{no:?}");
  assert_eq!(no[2], at_a_site_that_is_not_allowed("https://far.example"));

  let calls = chat.calls(look.clone());
  lists(&mut window, vec![there(3, FAR)]).await;
  assert_eq!(opened(&chat.is_asked_for(YES).await), FAR);
  let asked = window.is_asked().await;
  assert_eq!(asked.page.unwrap().site, "https://far.example");
  window.says(asked.call, at(FAR, "[1] heading \"Berths\"")).await;
  assert_eq!(said(calls).await[0], r#""[1] heading \"Berths\"""#);

  // From the web to this computer is asked too, where a page of this computer would not be.
  let calls = chat.calls(look.clone());
  let call = window.is_asked().await.call;
  window.says(call, elsewhere(url(HOME), &[])).await;
  assert_eq!(opened(&chat.is_asked_for(YES).await), HOME);
  let call = window.is_asked().await.call;
  // It goes on while it is read, so the agent gets nothing of it before the next yes.
  window.says(call, at("https://third.example/", "a secret")).await;
  assert_eq!(opened(&chat.is_asked_for(NO).await), "https://third.example/");
  let said = said(calls).await;
  assert!(
    !said.concat().contains("secret") && !said.concat().contains("Ferry times"),
    "{said:?}"
  );
}

#[tokio::test]
async fn browser_pane_goes_on_with_the_time_that_is_left_at_another_site() {
  let gone_on = |to: &str, left: u32| {
    Err(WhyNot::Elsewhere {
      address: url(to),
      by_way_of: Vec::new(),
      left: Some(left),
    })
  };
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([
    [1, "click", [12]],
    [1, "waitForSelector", ["text=Saved", {"timeout": 9_000}]],
  ]));
  let call = window.is_asked().await.call;
  window.says(call, gone_on(FAR, 1_000)).await;
  chat.is_asked_for(YES).await;
  let asked = window.is_asked().await;
  let click = Does::Click {
    on: On::Number(12),
    twice: false,
    within: Some(Within {
      left: 1_000,
      runs: true,
    }),
  };
  assert_eq!(asked.does, click);
  window.says(asked.call, gone_on("https://third.example/", 0)).await;

  let call = window.is_asked().await;
  assert!(
    matches!(call.does, Does::List),
    "nobody was asked for an act without time"
  );
  window.says(call.call, Ok(Said::Pages(vec![there(3, FAR)]))).await;
  let asked = window.is_asked().await;
  assert!(matches!(asked.does, Does::WaitForText { within: 9_000, .. }));
  window.says(asked.call, gone_on(HOME, 0)).await;
  let asked = window.is_asked().await;
  assert!(matches!(asked.does, Does::WaitForText { within: 0, .. }));
  window.says(asked.call, done(HOME)).await;
  let said = said(calls).await;
  assert!(
    said[0].starts_with("! `click` could not be done in time, so nothing was done."),
    "{said:?}"
  );
  assert_eq!(said[1], "null");
}

#[tokio::test]
async fn browser_pane_asks_nobody_for_a_site_where_the_address_does_not_belong() {
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([
    [1, "goto", ["http://localhost:8080/import"]],
    [1, "goto", ["/import"]],
  ]));
  let call = window.is_asked().await.call;
  window.says(call, elsewhere(url(FAR), &[])).await;
  lists(&mut window, vec![there(3, FAR)]).await;
  chat.is_asked_for(YES).await;
  let asked = window.is_asked().await;
  assert_eq!(asked.page.unwrap().site, "https://far.example");
  window.says(asked.call, done("https://far.example/import")).await;
  let said = said(calls).await;
  assert!(said[0].contains("The page is at https://far.example"), "{said:?}");
  assert_eq!(said[1], "null");
  chat.nobody_is_asked();
}

#[tokio::test]
async fn browser_pane_says_nothing_but_the_name_of_a_site_that_a_click_leads_to() {
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "click", [12]], [1, "problems", []]]));
  let call = window.is_asked().await.call;
  let now = with_secrets(there(3, "https://ada:secret@far.example/cb?a=b"), "https://far.example");
  window.says(call, Ok(Said::Done(now.clone()))).await;
  lists(&mut window, vec![now]).await;
  assert_eq!(opened(&chat.is_asked_for(NO).await), "https://far.example/cb?a=b");
  let said = said(calls).await;
  assert_eq!(said[0], "null", "the click was done");
  assert_eq!(said[2], at_a_site_that_is_not_allowed("https://far.example"));
  for hidden in ["secret", "Title", "a=b", "/cb"] {
    assert!(!said.concat().contains(hidden), "{hidden}: {said:?}");
  }

  // From `http` to `https` it is the same site.
  let mut chat = Chat::new(Mode::Write);
  let mut window = chat.window().await;
  let calls = chat.calls(json!([[null, "show", ["http://far.example/"]], [1, "click", [12]]]));
  chat.is_asked_for(YES).await;
  window.opens_page(there(3, FAR)).await;
  let asked = window.is_asked().await;
  assert_eq!(asked.page.unwrap().site, "https://far.example");
  window.says(asked.call, done(FAR)).await;
  assert_eq!(self::said(calls).await[1], "null");
  chat.nobody_is_asked();
}

#[tokio::test]
async fn browser_pane_tells_no_address_of_a_site_before_the_yes() {
  const BACK: &str = "https://login.example/cb?code=SECRET";
  let tells_nothing = |said: &[String]| {
    let all = said.concat();
    assert!(all.contains("https://login.example"), "{said:?}");
    assert!(!all.contains("SECRET") && !all.contains("/cb"), "{said:?}");
  };
  let mut chat = Chat::new(Mode::Write);
  let mut window = chat.window().await;
  let calls = chat.calls(json!([[null, "show", [HOME]], [null, "shown", []]]));
  window.opens_page(there(3, BACK)).await;
  let call = window.is_asked().await.call;
  window.says(call, Ok(Said::Pages(vec![there(3, BACK)]))).await;
  tells_nothing(&said(calls).await);
  chat.nobody_is_asked();

  let waits = json!([[1, "waitForURL", ["**/cb*", {}, null]]]);
  for (decision, is_told) in [(NO, false), (YES, true)] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let calls = chat.calls(waits.clone());
    let call = window.is_asked().await.call;
    window.says(call, done(BACK)).await;
    assert_eq!(opened(&chat.is_asked_for(decision).await), BACK);
    let said = said(calls).await;
    match is_told {
      true => assert!(said[0].contains(&format!("\"address\":\"{BACK}\"")), "{said:?}"),
      false => tells_nothing(&said),
    }
  }

  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(waits);
  let call = window.is_asked().await.call;
  window.says(call, elsewhere(url(BACK), &[])).await;
  chat.is_asked_for(YES).await;
  let call = window.is_asked().await.call;
  window.says(call, Err(WhyNot::TooLate)).await;
  assert!(
    said(calls).await[0].ends_with(&format!("\nIt is at {BACK} still.")),
    "it is not where it was before"
  );

  let mut chat = Chat::new(Mode::Write);
  let mut window = chat.window().await;
  let calls = chat.calls(json!([[null, "show", [HOME]]]));
  window.opens_page(there(3, "data:text/html,SECRET")).await;
  assert!(said(calls).await[0].contains(r#""address":"data:...""#));
  chat.nobody_is_asked();
}

#[tokio::test]
async fn browser_pane_tells_nothing_of_a_site_from_which_the_page_is_back() {
  const LOGIN: &str = "https://login.example";
  let is_back = || {
    let mut now = with_secrets(there(3, HOME), LOGIN);
    now.problems.push(Problem {
      number: 2,
      site: "http://localhost:8080".into(),
      text: "a is null".into(),
    });
    now.happened.push(Happened {
      site: "http://localhost:8080".into(),
      what: Refused::Dialog("Saved".into()),
    });
    Ok(Said::Done(now))
  };
  let click = json!([1, "click", [12]]);
  let problems = json!([1, "problems", []]);

  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([click]));
  let call = window.is_asked().await.call;
  window.says(call, is_back()).await;
  let about = &said(calls).await[1];
  assert!(
    about.contains("\"Saved\"") && about.contains("New problems:\n- a is null"),
    "{about}"
  );
  assert!(!about.contains("secret"), "{about}");
  chat.nobody_is_asked();

  for (is_refused, then, still_answers) in [(true, "! The page has gone on", 1), (false, "null", 2)] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let calls = chat.calls(json!([click, click, problems]));
    let call = window.is_asked().await.call;
    let there_now = with_secrets(there(3, LOGIN), LOGIN);
    window.says(call, Ok(Said::Done(there_now.clone()))).await;
    if is_refused {
      lists(&mut window, vec![there_now]).await;
      chat.is_asked_for(NO).await;
    }
    lists(&mut window, vec![there(3, HOME)]).await;
    for _ in 0..still_answers {
      let call = window.is_asked().await.call;
      window.says(call, is_back()).await;
    }
    let said = said(calls).await;
    assert!(said[1].starts_with(then), "{said:?}");
    assert_eq!(said[2], "[\"a is null\"]");
    assert!(!said.concat().contains("secret"), "{said:?}");
    chat.nobody_is_asked();
  }
}

#[tokio::test]
async fn browser_pane_asks_about_no_site_that_the_page_has_left() {
  const LOGIN: &str = "https://login.example/?state=SECRET";
  let clicks_and_looks = json!([[1, "click", [12]], [1, "look", []]]);
  for (address, asks) in [(HOME, false), (FAR, true)] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let calls = chat.calls(clicks_and_looks.clone());
    let call = window.is_asked().await.call;
    window.says(call, done(LOGIN)).await;
    lists(&mut window, vec![there(3, address)]).await;
    if asks {
      assert_eq!(opened(&chat.is_asked_for(YES).await), address);
    }
    let asked = window.is_asked().await;
    assert_eq!(asked.does, Does::Look { of: None });
    window.says(asked.call, at(address, "berths")).await;
    assert_eq!(said(calls).await[1], "\"berths\"");
    chat.nobody_is_asked();
  }

  // It goes on while the person is asked: back to where the agent was allowed from the start, or as far as this yes goes.
  for (address, site) in [(HOME, "http://localhost:8080"), (FAR, "https://far.example")] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let calls = chat.calls(json!([[1, "look", []]]));
    let call = window.is_asked().await.call;
    let on_its_way = url("http://far.example/");
    window.says(call, elsewhere(on_its_way.clone(), &[])).await;
    assert_eq!(opened(&chat.is_asked_for(YES).await), on_its_way.as_str());
    let asked = window.is_asked().await;
    assert_eq!(asked.page.unwrap().site, "http://far.example");
    window.says(asked.call, elsewhere(url(address), &[])).await;
    let asked = window.is_asked().await;
    assert_eq!(asked.page.unwrap().site, site);
    window.says(asked.call, at(address, "berths")).await;
    assert_eq!(said(calls).await[0], "\"berths\"");
    chat.nobody_is_asked();
  }
}

#[tokio::test]
async fn browser_pane_asks_when_the_web_leads_to_another_server_of_this_computer() {
  const LOGIN: &str = "https://login.example/";
  const OTHER: &str = "http://localhost:9000/admin";
  const THIRD: &str = "http://localhost:7000/";
  let look = json!([1, "look", []]);
  let shown = json!([null, "shown", []]);
  for (way, asks) in [
    (&[LOGIN, OTHER][..], true),
    (&[LOGIN, THIRD, OTHER], true),
    (&[LOGIN, "about:blank", OTHER], true),
    (&[LOGIN, HOME, OTHER], false),
    (&["about:blank", OTHER], false),
    (&[OTHER], false),
  ] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let mut calls = vec![shown.clone(); way.len() + 1];
    calls[0] = json!([1, "click", [12]]);
    calls[way.len()] = look.clone();
    let calls = chat.calls(calls.into());
    let call = window.is_asked().await.call;
    window.says(call, done(way[0])).await;
    for address in way.iter().skip(1).chain([&OTHER]) {
      lists(&mut window, vec![there(3, address)]).await;
    }
    if asks {
      assert_eq!(opened(&chat.is_asked_for(YES).await), OTHER, "{way:?}");
    }
    let asked = window.is_asked().await;
    assert_eq!(asked.page.unwrap().site, "http://localhost:9000");
    window.says(asked.call, at(OTHER, "berths")).await;
    assert_eq!(said(calls).await[way.len()], "\"berths\"");
    chat.nobody_is_asked();
  }

  // Once the person has said yes to it, the next one is reached from a page of this computer.
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([look]));
  for (address, asks) in [(LOGIN, true), (OTHER, true), (THIRD, false)] {
    let call = window.is_asked().await.call;
    window.says(call, elsewhere(url(address), &[])).await;
    if asks {
      assert_eq!(opened(&chat.is_asked_for(YES).await), address);
    }
  }
  let call = window.is_asked().await.call;
  window.says(call, at(THIRD, "berths")).await;
  assert_eq!(said(calls).await[0], "\"berths\"");
  chat.nobody_is_asked();

  // One of the person, at whose site no agent has been.
  let mut chat = Chat::new(Mode::Write);
  let mut window = chat.window().await;
  let calls = chat.calls(json!([shown, look]));
  lists(&mut window, vec![there(3, LOGIN)]).await;
  lists(&mut window, vec![there(3, OTHER)]).await;
  assert_eq!(opened(&chat.is_asked_for(NO).await), OTHER);
  assert!(said(calls).await[1].starts_with("! Nothing was done in this page. The user said no"));
}

#[tokio::test]
async fn browser_pane_asks_for_each_site_that_the_way_went_over() {
  const LOGIN: &str = "https://login.example";
  const OTHER: &str = "http://localhost:9000/admin";
  let click_and_look = json!([[1, "click", [12]], [1, "look", []]]);
  let by_way_of = |address: &str, sites: &[&str]| PageNow {
    by_way_of: sites.iter().map(|site| (*site).to_owned()).collect(),
    ..there(3, address)
  };
  let site = |approval: &asked_for::Approval| opened(approval).to_owned();

  for (way, asks_for) in [
    (&[LOGIN][..], &["https://login.example/", OTHER][..]),
    (&["http://localhost:7000", LOGIN], &["https://login.example/", OTHER]),
    (
      &[LOGIN, "http://localhost:7000"],
      &["https://login.example/", "http://localhost:7000/", OTHER],
    ),
    (&["http://localhost:7000"], &[]),
    (&[LOGIN, "http://localhost:8080"], &["https://login.example/"]),
  ] {
    for says_so_at_once in [true, false] {
      let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
      let calls = chat.calls(click_and_look.clone());
      let call = window.is_asked().await.call;
      match says_so_at_once {
        true => {
          window.says(call, Ok(Said::Done(by_way_of(OTHER, way)))).await;
          lists(&mut window, vec![there(3, OTHER)]).await;
        }
        false => {
          window.says(call, done(HOME)).await;
          let call = window.is_asked().await.call;
          window.says(call, elsewhere(url(OTHER), way)).await;
        }
      }
      for address in asks_for {
        assert_eq!(site(&chat.is_asked_for(YES).await), *address, "{way:?}");
      }
      let asked = window.is_asked().await;
      assert_eq!(asked.page.unwrap().site, "http://localhost:9000");
      window.says(asked.call, at(OTHER, "berths")).await;
      assert_eq!(said(calls).await[1], "\"berths\"");
      chat.nobody_is_asked();
    }
  }

  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(click_and_look.clone());
  let call = window.is_asked().await.call;
  window.says(call, Ok(Said::Done(by_way_of(OTHER, &[LOGIN])))).await;
  lists(&mut window, vec![there(3, OTHER)]).await;
  assert_eq!(site(&chat.is_asked_for(NO).await), "https://login.example/");
  let no = said(calls).await;
  assert!(
    no[1].starts_with("! The page has gone on by way of another site, and nothing was done there. The user said no"),
    "{no:?}"
  );
  assert!(no[1].ends_with("\nIt came by way of https://login.example\nIt is at http://localhost:9000"));
  chat.nobody_is_asked();

  // Back where the agent was allowed there is nothing to ask, wherever the way went.
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(click_and_look);
  let call = window.is_asked().await.call;
  window.says(call, Ok(Said::Done(by_way_of(HOME, &[LOGIN])))).await;
  let call = window.is_asked().await.call;
  window.says(call, at(HOME, "berths")).await;
  assert_eq!(said(calls).await[1], "\"berths\"");
  chat.nobody_is_asked();
}

#[tokio::test]
async fn browser_pane_waits_for_the_person_who_has_the_page_in_hand_at_another_site() {
  const LOGIN: &str = "https://login.example/?state=SECRET";
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "click", [12]], [null, "shown", []], [1, "look", []]]));
  let call = window.is_asked().await.call;
  window.says(call, done(LOGIN)).await;
  let in_hand = || PageNow {
    title: String::new(),
    ..there(3, LOGIN)
  };
  for _ in 0..2 {
    lists(&mut window, vec![in_hand()]).await;
  }
  chat.is_asked_for(YES).await;
  let call = window.is_asked().await.call;
  window.waits(call, true).await;
  window.waits(call, false).await;
  window.says(call, elsewhere(url(HOME), &[])).await;
  let asked = window.is_asked().await;
  assert_eq!((asked.page, asked.does), (home(), Does::Look { of: None }));
  window.says(asked.call, at(HOME, "berths")).await;
  let said = said(calls).await;
  assert_eq!(said[1], r#"[{"id":1,"address":"https://login.example"}]"#);
  assert_eq!(said[2..], ["\"berths\"", &format!("{AT_HOME}\n{PERSON_HAD_IT}")]);
  chat.nobody_is_asked();
}

#[tokio::test]
async fn browser_pane_asks_nobody_while_it_is_not_known_where_the_page_is() {
  for (answer, is_there, expected) in [
    (Some(Err(WhyNot::NoPages)), true, NO_PAGES),
    (Some(Ok(Said::Pages(Vec::new()))), true, "This page is closed"),
    (None, true, NO_ANSWER),
    (
      None,
      false,
      "The window with this page has been closed, and nothing was done.",
    ),
  ] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let calls = chat.calls(json!([[1, "click", [12]], [1, "look", []]]));
    let call = window.is_asked().await.call;
    window.says(call, done(FAR)).await;
    let asked = window.is_asked().await;
    assert_eq!(asked.does, Does::List);
    if let Some(answer) = answer {
      window.says(asked.call, answer).await;
    }
    let _window = is_there.then_some(window);
    let said = said(calls).await;
    assert!(said[1].starts_with(&format!("! {expected}")), "{said:?}");
    chat.nobody_is_asked();
  }
}

#[tokio::test]
async fn browser_pane_uses_a_page_of_the_person_as_they_have_allowed() {
  let shown = json!([[null, "shown", []]]);
  let look = |id: u64| json!([[id, "look", []]]);
  let text = |page: PageNow| {
    Ok(Said::Text {
      page,
      text: "berths".into(),
    })
  };
  let mut chat = Chat::new(Mode::Write);
  let mut window = chat.window().await;
  let calls = chat.calls(shown.clone());
  let asked = window.is_asked().await;
  assert_eq!((asked.page, asked.does), (None, Does::List));
  let let_in = PageNow {
    let_in: true,
    ..there(4, FAR)
  };
  let all = || vec![there(3, HOME), let_in.clone(), there(5, "https://other.example/")];
  window.says(asked.call, Ok(Said::Pages(all()))).await;
  let list: Value = serde_json::from_str(&said(calls).await[0]).unwrap();
  assert_eq!(
    list,
    json!([
      {"id": 1, "address": "http://localhost:8080"},
      {"id": 2, "address": FAR, "title": "Ferry times"},
      {"id": 3, "address": "https://other.example"},
    ])
  );

  for (id, page) in [(1, there(3, HOME)), (2, let_in.clone())] {
    let calls = chat.calls(look(id));
    if !page.let_in {
      lists(&mut window, all()).await;
    }
    let call = window.is_asked().await.call;
    window.says(call, text(page)).await;
    assert_eq!(said(calls).await[0], "\"berths\"");
  }
  chat.nobody_is_asked();
  let calls = chat.calls(look(3));
  lists(&mut window, all()).await;
  assert_eq!(opened(&chat.is_asked_for(NO).await), "https://other.example/");
  assert!(said(calls).await[0].starts_with("! Nothing was done in this page. The user said no"));

  // What the window does not name any more is not asked for either.
  let calls = chat.calls(shown);
  let call = window.is_asked().await.call;
  window.says(call, Ok(Said::Pages(Vec::new()))).await;
  assert_eq!(said(calls).await[0], "[]");
  let closed = &said(chat.calls(look(2))).await[0];
  assert!(
    closed.starts_with("! This page is closed, or only the user's now."),
    "{closed}"
  );
}

#[tokio::test]
async fn browser_pane_says_that_the_window_went_while_an_act_ran() {
  let click = json!([[1, "click", [12]], [1, "click", [12]]]);
  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let mut other = chat.window().await;
  let calls = chat.calls(click);
  window.is_asked().await;
  drop(window);
  let gone = "The page is gone, with what was typed and signed in to.";
  assert_eq!(
    said(calls).await,
    [
      format!(
        "! The window with this page was closed while `click` ran. It isn't known whether that was still done, so do not \
         simply repeat it. {gone}"
      ),
      format!("! The window with this page has been closed, and nothing was done. {gone}"),
      String::new(),
    ]
  );
  let calls = chat.calls(json!([[null, "show", [HOME]]]));
  assert_eq!(other.is_asked().await.does, Does::Show(url(HOME)));
  drop(other);
  assert_eq!(
    said(calls).await[0],
    "! The window was closed before the page was open."
  );

  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "look", []]]));
  window.is_asked().await;
  drop(window);
  let look = format!("! The window with this page was closed while `look` ran. {gone}");
  assert_eq!(said(calls).await[0], look);
}

#[tokio::test]
async fn browser_pane_takes_the_no_of_a_window_for_a_no() {
  for (name, why, words) in [
    ("look", WhyNot::Closed, CLOSED.to_owned()),
    (
      "click",
      WhyNot::Closed,
      format!("{CLOSED} It isn't known whether `click` was still done."),
    ),
    ("look", WhyNot::OnlyTheirs, ONLY_THEIRS.to_owned()),
    (
      "click",
      WhyNot::OnlyTheirs,
      format!("{ONLY_THEIRS} It isn't known whether `click` was still done."),
    ),
    (
      "click",
      WhyNot::Unclear,
      "The user came into the page while `click` ran. It isn't known whether that was still done, so look at the page \
       before you do it again."
        .to_owned(),
    ),
    ("close", WhyNot::OnlyTheyClose, ONLY_THEY_CLOSE.to_owned()),
    (
      "click",
      WhyNot::TooLate,
      "`click` could not be done in time, so nothing was done.".to_owned(),
    ),
    (
      "click",
      WhyNot::Failed("There is no 12.\n[13] button \"Save\"".into()),
      "`click` did not work.\nThere is no 12.\n[13] button \"Save\"".to_owned(),
    ),
  ] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let given = if name == "click" { json!([12]) } else { json!([]) };
    let calls = chat.calls(json!([[1, name, given]]));
    let call = window.is_asked().await.call;
    window.says(call, Err(why.clone())).await;
    assert_eq!(said(calls).await[0], format!("! {words}"), "{name}: {why:?}");
    chat.nobody_is_asked();
  }

  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([
    [1, "waitForSelector", ["text=Saved", {"timeout": 1500}]],
    [1, "waitForURL", ["**/done", {"timeout": 1500}]],
  ]));
  for _ in 0..2 {
    let call = window.is_asked().await.call;
    window.says(call, Err(WhyNot::TooLate)).await;
  }
  let said = said(calls).await;
  assert_eq!(
    said[0],
    "! `text=Saved` did not come within 1.5 seconds. `look()` says what the page shows."
  );
  assert_eq!(
    said[1],
    "! The page did not get to `**/done` in time.\nIt is at http://localhost:8080/ still."
  );
}

#[tokio::test]
async fn browser_pane_gives_a_call_up_that_nobody_waits_for() {
  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "click", [12]]]));
  let call = window.is_asked().await.call;
  drop(calls);
  assert_eq!(window.hears().await, News::LeavePage(call));
  window.says(call, done(HOME)).await;
  let calls = chat.calls(json!([[1, "click", [13]]]));
  let next = window.is_asked().await.call;
  window.says(call, Err(WhyNot::Closed)).await;
  window.says(next, done(HOME)).await;
  window.says(next, Err(WhyNot::Closed)).await;
  assert_eq!(said(calls).await, ["null", AT_HOME]);
}

#[tokio::test]
async fn browser_pane_asks_the_person_once_the_window_shows_the_words() {
  let ask = json!([[1, "ask", ["Please sign in.\u{202e}"]], [1, "problems", []]]);
  for (answer, heard) in [(Some(true), "true"), (Some(false), "false"), (None, "false")] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let calls = chat.calls(ask.clone());
    let asked = window.is_asked().await;
    assert_eq!(
      (asked.page, asked.does),
      (home(), Does::Ask(r"Please sign in.\u{202E}".into()))
    );
    chat.nobody_is_asked();
    window.waits(asked.call, true).await;
    let question = question_in_a_page(&mut chat).await;
    let expected = AskedInPage {
      call: asked.call,
      site: "http://localhost:8080".into(),
      words: r"Please sign in.\u{202E}".into(),
    };
    assert_eq!((&question.what, &*question.who.agent), (&expected, "Codex"));
    match answer {
      Some(done) => question.answer(done),
      None => drop(question),
    }
    assert_eq!(window.hears().await, News::LeavePage(asked.call));
    window.says(asked.call, Err(WhyNot::Closed)).await;
    let next = window.is_asked().await;
    assert_eq!(next.does, Does::Problems);
    window.says(next.call, done(HOME)).await;
    let told = said(calls).await;
    assert_eq!(told, [heard, "[]", &format!("{AT_HOME}\n{PERSON_HAD_IT}")]);
  }
}

async fn question_in_a_page(chat: &mut Chat) -> Asked<AskedInPage, bool> {
  match soon(chat.questions.recv()).await {
    Some(Question::InPage(question)) => question,
    other => panic!("it is another question: {other:?}"),
  }
}

#[tokio::test]
async fn browser_pane_asks_in_the_chat_as_long_as_a_page_waits_for_the_person() {
  let answer = "The page has a question for you. Codex goes on once you have answered it.";
  let leave = "You are still in the page. Codex goes on once you click somewhere else, such as into the chat.";
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "click", [12]], [1, "problems", []]]));
  let call = window.is_asked().await.call;
  window.waits(call, true).await;
  window.waits(call, false).await;
  chat.nobody_is_asked();

  window.waits_until(call, PersonHas::LeftThePage).await;
  let mut left = question_in_a_page(&mut chat).await;
  window.waits_until(call, PersonHas::AnsweredThePage).await;
  let answered = question_in_a_page(&mut chat).await;
  soon(left.withdrawn()).await;
  for (asked, words) in [(&left, leave), (&answered, answer)] {
    let expected = AskedInPage {
      call,
      site: "http://localhost:8080".into(),
      words: words.into(),
    };
    assert_eq!((&asked.what, &*asked.who.agent), (&expected, "Codex"));
  }
  // It is still the page that has to be answered.
  answered.answer(true);
  window.waits_until(call, PersonHas::AnsweredThePage).await;
  let mut answered = question_in_a_page(&mut chat).await;
  // They have taken the page over meanwhile.
  window.waits(call, true).await;
  soon(answered.withdrawn()).await;
  chat.nobody_is_asked();
  window.waits_until(call, PersonHas::LeftThePage).await;
  let mut left = question_in_a_page(&mut chat).await;
  window.waits(call, false).await;
  soon(left.withdrawn()).await;
  window.says(call, done(HOME)).await;
  let call = window.is_asked().await.call;
  window.waits_until(call, PersonHas::AnsweredThePage).await;
  let mut answered = question_in_a_page(&mut chat).await;
  window.says(call, done(HOME)).await;
  soon(answered.withdrawn()).await;
  assert_eq!(
    said(calls).await,
    ["null", "[]", &format!("{AT_HOME}\n{PERSON_HAD_IT}")]
  );
}

#[tokio::test]
async fn browser_pane_asks_in_the_chat_when_a_page_that_has_just_come_waits_for_the_person() {
  let mut chat = Chat::new(Mode::Write);
  let mut window = chat.window().await;
  let calls = chat.calls(json!([[null, "show", [HOME]]]));
  let call = window.is_asked().await.call;
  window.waits_until(call, PersonHas::AnsweredThePage).await;
  let mut asked = question_in_a_page(&mut chat).await;
  assert_eq!(asked.what.site, "http://localhost:8080");
  drop(calls);
  soon(asked.withdrawn()).await;
  assert_eq!(window.hears().await, News::LeavePage(call));
}

#[tokio::test]
async fn browser_pane_asks_the_person_for_one_agent_after_the_other() {
  let (mut chat, mut window, call, question, first) = asks_the_person().await;
  let ask = json!([[null, "shown", []], [1, "ask", ["And the other one?"]]]);
  let second = Chat::calls_as(&chat.helper, ask);
  lists(&mut window, vec![there(3, HOME)]).await;
  chat.nobody_is_asked();
  question.answer(true);
  assert_eq!(said(first).await[0], "true");
  assert_eq!(window.hears().await, News::LeavePage(call));
  let asked = window.is_asked().await;
  assert_eq!(
    (&asked.does, asked.page),
    (&Does::Ask("And the other one?".into()), home())
  );
  window.waits(asked.call, true).await;
  let question = question_in_a_page(&mut chat).await;
  assert_eq!((question.who.helper, question.what.call), (Some(1), asked.call));
  question.answer(false);
  assert_eq!(said(second).await[1], "false");
}

#[tokio::test]
async fn browser_pane_does_not_say_that_a_page_is_still_where_the_person_got_it() {
  for (done, answer) in [(true, "true"), (false, "false")] {
    let (_chat, _window, _, question, calls) = asks_the_person().await;
    question.answer(done);
    assert_eq!(said(calls).await, [answer, &was_at(HOME)]);
  }

  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "click", [12]]]));
  let call = window.is_asked().await.call;
  window.waits(call, true).await;
  window.waits(call, false).await;
  window.says(call, Err(WhyNot::Failed("There is no 12.".into()))).await;
  assert_eq!(said(calls).await[1], was_at(HOME));

  let calls = chat.calls(json!([[1, "click", [13]]]));
  let call = window.is_asked().await.call;
  window.says(call, self::done(HOME)).await;
  assert_eq!(said(calls).await[1], AT_HOME);
}

#[tokio::test]
async fn browser_pane_is_not_told_by_a_helper_where_a_page_is_that_the_person_has() {
  const LOGIN: &str = "http://localhost:8080/login";
  let shown = json!([[null, "shown", []]]);
  for done in [true, false] {
    let (chat, mut window, _, question, calls) = asks_the_person().await;
    let helper = Chat::calls_as(&chat.helper, shown.clone());
    lists(&mut window, vec![there(3, HOME)]).await;
    said(helper).await;
    question.answer(done);
    assert_eq!(said(calls).await, [&*done.to_string(), &was_at(HOME)]);
  }

  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "click", [12]]]));
  let call = window.is_asked().await.call;
  window.waits(call, true).await;
  let helper = Chat::calls_as(&chat.helper, shown);
  lists(&mut window, vec![there(3, LOGIN)]).await;
  said(helper).await;
  window.waits(call, false).await;
  window.says(call, Err(WhyNot::Failed("There is no 12.".into()))).await;
  assert_eq!(said(calls).await[1], was_at(LOGIN));

  // Where it is said together with the no, it is no longer what the person has left behind.
  let calls = chat.calls(json!([[1, "click", [12]]]));
  let call = window.is_asked().await.call;
  window.waits(call, true).await;
  window
    .says(call, elsewhere(url("http://localhost:8080/fares"), &[]))
    .await;
  let call = window.is_asked().await.call;
  window.says(call, Err(WhyNot::TooLate)).await;
  let about = &said(calls).await[1];
  assert!(
    about.starts_with("The page beside the chat is at http://localhost:8080/fares\n"),
    "{about}"
  );
}

#[tokio::test]
async fn browser_pane_asks_the_person_to_sign_in_at_a_site_where_the_agent_may_not_be() {
  const LOGIN: &str = "https://login.example/?state=SECRET";
  for (then, asks_for) in [(HOME, None), (FAR, Some(FAR))] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let calls = chat.calls(json!([
      [1, "click", [12]],
      [1, "ask", ["Please sign in."]],
      [1, "problems", []],
    ]));
    let call = window.is_asked().await.call;
    window.says(call, done(LOGIN)).await;
    lists(&mut window, vec![there(3, LOGIN)]).await;
    let asked = window.is_asked().await;
    assert_eq!(asked.does, Does::Ask("Please sign in.".into()));
    assert_eq!(asked.page.unwrap().site, "https://login.example");
    // It has gone on by itself, and the chat asks for the site where the person sees it.
    window.says(asked.call, elsewhere(url(FAR), &[])).await;
    let asked = window.is_asked().await;
    window.waits(asked.call, true).await;
    let question = question_in_a_page(&mut chat).await;
    assert_eq!(question.what.site, "https://far.example");
    question.answer(true);
    assert_eq!(window.hears().await, News::LeavePage(asked.call));

    lists(&mut window, vec![there(3, then)]).await;
    if let Some(address) = asks_for {
      assert_eq!(opened(&chat.is_asked_for(YES).await), address);
    }
    let asked = window.is_asked().await;
    assert_eq!(asked.does, Does::Problems);
    window.says(asked.call, done(then)).await;
    let said = said(calls).await;
    assert_eq!(said[..3], ["null", "true", "[]"]);
    assert!(!said.concat().contains("SECRET"), "{said:?}");
    chat.nobody_is_asked();
  }

  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "click", [12]], [1, "ask", ["Please sign in."]]]));
  let call = window.is_asked().await.call;
  window.says(call, done("about:blank")).await;
  lists(&mut window, vec![there(3, "about:blank")]).await;
  assert!(said(calls).await[1].starts_with("! The page shows nothing from the web at the moment"));
  chat.nobody_is_asked();
}

#[tokio::test]
async fn browser_pane_closes_a_page_at_any_site_without_a_question() {
  for address in [FAR, "about:blank"] {
    let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
    let calls = chat.calls(json!([[1, "click", [12]], [1, "close", []], [1, "look", []]]));
    let call = window.is_asked().await.call;
    window.says(call, done(address)).await;
    let asked = window.is_asked().await;
    assert_eq!((asked.does, asked.page.unwrap().number), (Does::Close, 3));
    window.says(asked.call, Ok(Said::Closed)).await;
    let said = said(calls).await;
    assert_eq!(said[..2], ["null", "null"], "{address}");
    assert!(said[2].starts_with("! That page is closed."), "{said:?}");
    chat.nobody_is_asked();
  }
}

async fn asks_the_person() -> (
  Chat,
  Played,
  u64,
  Asked<AskedInPage, bool>,
  AbortOnDropHandle<ToolAnswer>,
) {
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "ask", ["Please sign in."]]]));
  let call = window.is_asked().await.call;
  window.waits(call, true).await;
  let question = question_in_a_page(&mut chat).await;
  (chat, window, call, question, calls)
}

#[tokio::test]
async fn browser_pane_withdraws_its_question_with_the_page_the_window_and_the_turn() {
  let (_chat, window, _, mut question, calls) = asks_the_person().await;
  drop(window);
  soon(question.withdrawn()).await;
  question.answer(true);
  let gone = "! The window with this page was closed while `ask` ran. The page is gone";
  assert!(said(calls).await[0].starts_with(gone));

  let (_chat, mut window, call, mut question, calls) = asks_the_person().await;
  drop(calls);
  soon(question.withdrawn()).await;
  assert_eq!(window.hears().await, News::LeavePage(call));

  let (_chat, window, call, mut question, calls) = asks_the_person().await;
  window.says(call, Err(WhyNot::Closed)).await;
  soon(question.withdrawn()).await;
  assert_eq!(said(calls).await[0], format!("! {CLOSED}"));

  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "ask", ["Please sign in."]]]));
  let call = window.is_asked().await.call;
  window.says(call, Err(WhyNot::OnlyTheirs)).await;
  assert_eq!(said(calls).await[0], format!("! {ONLY_THEIRS}"));
  chat.nobody_is_asked();
}

#[tokio::test]
async fn browser_pane_opens_five_pages_and_counts_those_that_the_person_has_closed() {
  let chat = Chat::new(Mode::Write);
  let mut window = chat.window().await;
  let show = || json!([null, "show", [HOME]]);
  let calls = chat.calls((0..20).map(|_| show()).collect());
  for number in 1..=5 {
    window.opens_page(there(number, HOME)).await;
  }
  let all = |numbers: &[u64]| Ok(Said::Pages(numbers.iter().map(|number| there(*number, HOME)).collect()));
  for _ in 5..20 {
    let asked = window.is_asked().await;
    assert_eq!(asked.does, Does::List);
    window.says(asked.call, all(&[1, 2, 3, 4, 5])).await;
  }
  let answers = said(calls).await;
  for answer in &answers[5..20] {
    assert!(
      answer.starts_with("! Agents of this chat have opened 5 pages"),
      "{answer}"
    );
  }

  let calls = Chat::calls_as(&chat.helper, json!([show()]));
  let asked = window.is_asked().await;
  assert_eq!((asked.does, asked.who.helper), (Does::List, Some(1)));
  window.says(asked.call, all(&[1, 2, 4, 5])).await;
  window.opens_page(there(6, HOME)).await;
  assert!(said(calls).await[0].contains(HOME));
}

#[tokio::test]
async fn browser_pane_keeps_to_five_pages_when_agents_open_some_at_the_same_time() {
  let mut chat = Chat::new(Mode::Write);
  let mut window = chat.window().await;
  let calls = chat.calls((0..4).map(|_| json!([null, "show", [HOME]])).collect());
  for number in 1..=4 {
    window.opens_page(there(number, HOME)).await;
  }
  said(calls).await;
  let four = || Ok(Said::Pages((1..=4).map(|number| there(number, HOME)).collect()));
  let show = json!([[null, "show", [FAR]]]);

  let first = chat.calls(show.clone());
  let Some(Question::Approval(asked)) = soon(chat.questions.recv()).await else {
    panic!("it is another question")
  };
  let others = [&chat.helper, &chat.other_helper].map(|door| Chat::calls_as(door, show.clone()));
  for _ in &others {
    let asked = window.is_asked().await;
    assert_eq!(asked.does, Does::List);
    window.says(asked.call, four()).await;
  }
  for calls in others {
    let said = said(calls).await;
    assert!(
      said[0].starts_with("! Agents of this chat have opened 5 pages"),
      "{said:?}"
    );
  }
  chat.nobody_is_asked();

  // What does not open leaves its place to the next one, whoever or whatever has said no.
  let no = asked.what.decided(NO).unwrap();
  asked.answer(no);
  assert!(said(first).await[0].contains("The user said no"));
  let calls = Chat::calls_as(&chat.helper, show.clone());
  chat.is_asked_for(YES).await;
  let call = window.is_asked().await.call;
  window.says(call, Err(WhyNot::TooLate)).await;
  assert!(said(calls).await[0].contains("could not be opened in time"));
  let given_up = Chat::calls_as(&chat.helper, show.clone());
  chat.is_asked_for(YES).await;
  let call = window.is_asked().await.call;
  drop(given_up);
  assert_eq!(window.hears().await, News::LeavePage(call));
  let calls = Chat::calls_as(&chat.other_helper, show);
  chat.is_asked_for(YES).await;
  window.opens_page(there(5, FAR)).await;
  assert!(said(calls).await[0].contains(FAR));
}

#[tokio::test]
async fn browser_pane_keeps_a_page_that_was_opened_while_another_agent_lists_them() {
  let mut chat = Chat::new(Mode::Write);
  let mut hangs = chat.window().await;
  let mut window = chat.window().await;
  let lists = Chat::calls_as(&chat.helper, json!([[null, "shown", []]]));
  hangs.is_asked().await;
  let list = window.is_asked().await.call;
  let calls = chat.calls(json!([[null, "show", [HOME]]]));
  window.opens_page(there(7, HOME)).await;
  said(calls).await;
  window.says(list, Ok(Said::Pages(Vec::new()))).await;
  drop(hangs);
  assert_eq!(said(lists).await[0], "[]");
  let calls = chat.calls(json!([[1, "click", [12]]]));
  let asked = window.is_asked().await;
  assert_eq!((asked.page.unwrap().number), 7);
  window.says(asked.call, Ok(Said::Done(there(7, HOME)))).await;
  assert_eq!(said(calls).await[0], "null");
  chat.nobody_is_asked();
}

#[tokio::test]
async fn browser_pane_shares_a_page_and_its_yes_with_the_helpers_of_the_chat() {
  let mut chat = Chat::new(Mode::Write);
  let mut window = chat.window().await;
  let calls = Chat::calls_as(&chat.helper, json!([[null, "show", [FAR]]]));
  chat.is_asked_for(YES).await;
  let asked = window.opens_page(there(3, FAR)).await;
  assert_eq!(asked.who.helper_of.as_deref(), Some("Codex"));
  said(calls).await;

  let calls = chat.calls(json!([[null, "shown", []], [1, "click", [12]]]));
  let call = window.is_asked().await.call;
  window.says(call, Ok(Said::Pages(vec![there(3, FAR)]))).await;
  let call = window.is_asked().await.call;
  window.says(call, done(FAR)).await;
  assert_eq!(said(calls).await[1], "null");
  chat.nobody_is_asked();
}

#[tokio::test]
async fn browser_pane_lists_the_pages_of_all_windows_and_waits_for_none_that_hangs() {
  let chat = Chat::new(Mode::Write);
  let (mut one, mut other) = (chat.window().await, chat.window().await);
  let mut hangs = chat.window().await;
  let calls = chat.calls(json!([[null, "shown", []]]));
  for window in [&mut one, &mut other] {
    let call = window.is_asked().await.call;
    window.says(call, Ok(Said::Pages(vec![there(3, HOME)]))).await;
  }
  let call = hangs.is_asked().await.call;
  let list: Value = serde_json::from_str(&said(calls).await[0]).unwrap();
  let site = "http://localhost:8080";
  assert_eq!(list, json!([{"id": 1, "address": site}, {"id": 2, "address": site}]));
  assert_eq!(hangs.hears().await, News::LeavePage(call));
  let calls = chat.calls(json!([[2, "click", [12]]]));
  lists(&mut other, vec![there(3, HOME)]).await;
  assert_eq!(other.is_asked().await.page, home());
  drop(calls);

  drop((one, other));
  let calls = chat.calls(json!([[null, "shown", []]]));
  hangs.is_asked().await;
  assert_eq!(said(calls).await[0], format!("! {NO_ANSWER}"));
  hangs.tells(Ask::LooksAt(None)).await;
}

#[tokio::test]
async fn browser_pane_tells_once_what_a_page_complains_of_and_what_happened_there() {
  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let with = |numbers: &[u64], happened: &[Refused]| {
    let mut now = there(3, HOME);
    now.title = "t".repeat(1_000);
    now.problems = numbers
      .iter()
      .map(|number| Problem {
        number: *number,
        site: "http://localhost:8080".into(),
        text: format!("{number} {}", "a".repeat(600)),
      })
      .collect();
    now.happened = happened
      .iter()
      .map(|what| Happened {
        site: "http://localhost:8080".into(),
        what: what.clone(),
      })
      .collect();
    Ok(Said::Done(now))
  };
  let calls = chat.calls(json!([[1, "problems", []], [1, "click", [12]]]));
  let call = window.is_asked().await.call;
  window.says(call, with(&(1..=60).collect::<Vec<_>>(), &[])).await;
  let call = window.is_asked().await.call;
  window.waits(call, true).await;
  window.waits(call, false).await;
  let happened = [
    Refused::Dialog("Really?".into()),
    Refused::Dialog("Really?".into()),
    Refused::File,
    Refused::Program(url("mailto:a@b.example")),
    Refused::Site(Some("https://far.example".into())),
    Refused::Site(None),
  ];
  window.says(call, with(&[59, 60, 61], &happened)).await;
  let first = said(calls).await;
  let problems: Vec<String> = serde_json::from_str(&first[0]).unwrap();
  assert_eq!(problems.len(), MOST_PROBLEMS);
  assert!(
    problems[0].starts_with("11 a") && problems[0].len() < 510,
    "{}",
    problems[0]
  );
  let about = &first[2];
  assert!(
    about.contains(&format!("\nTitle: {}...\n{PERSON_HAD_IT}", "t".repeat(200))),
    "{about}"
  );
  assert_eq!(about.matches("in a dialog: \"Really?\"").count(), 1, "{about}");
  assert!(
    about.contains("wanted a file") && about.contains("\"mailto:a@b.example\""),
    "{about}"
  );
  assert!(
    about.contains("go on to another site, \"https://far.example\". This page is the user's own")
      && about.contains("did not go all the way: this page is the user's own"),
    "{about}"
  );
  assert!(
    about.contains("New problems:\n- 61 a") && !about.contains("- 60 a"),
    "{about}"
  );

  let calls = chat.calls(json!([[1, "click", [12]]]));
  let call = window.is_asked().await.call;
  window.says(call, with(&[60, 61], &[])).await;
  assert!(!said(calls).await[1].contains("New problems"));
}

#[tokio::test]
async fn browser_pane_waits_for_an_address_from_one_to_the_next() {
  let (chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let next = format!("{HOME}done");
  let calls = chat.calls(json!([
    [1, "waitForURL", ["**/done", {}, null]],
    [1, "waitForURL", ["**/done", {}, {"address": HOME, "shown": 0, "until": 3600}]],
    [1, "waitForURL", ["**/done", {}, {"address": next, "shown": 0, "until": 3600, "fits": true}]],
  ]));
  let asked = window.is_asked().await;
  let at_once = Does::WaitForAddress {
    other_than: None,
    within: 10_000,
  };
  assert_eq!(asked.does, at_once);
  window.says(asked.call, done(HOME)).await;
  let asked = window.is_asked().await;
  let Does::WaitForAddress { other_than, within } = asked.does else {
    panic!("{asked:?}")
  };
  assert_eq!(other_than, Some(url(HOME)));
  assert!((3_000_000..=3_600_000).contains(&within), "{within}");
  window.says(asked.call, done(&next)).await;
  let said = said(calls).await;
  assert!(said[0].contains(&format!("\"address\":\"{HOME}\"")), "{said:?}");
  assert!(said[1].contains(&format!("\"address\":\"{next}\"")), "{said:?}");
  assert_eq!(said[2], "null");
}

#[tokio::test]
async fn browser_pane_goes_round_in_circles_only_so_often() {
  let (mut chat, mut window) = Chat::with_a_page(Mode::Write).await;
  let calls = chat.calls(json!([[1, "click", [12]]]));
  let first = window.is_asked().await.call;
  window.says(first, elsewhere(url(FAR), &[])).await;
  chat.is_asked_for(YES).await;
  let second = window.is_asked().await.call;
  window.says(second, elsewhere(url(HOME), &[])).await;
  for to in [FAR, HOME, FAR] {
    let call = window.is_asked().await.call;
    window.says(call, elsewhere(url(to), &[])).await;
  }
  let said = said(calls).await;
  assert!(
    said[0].starts_with("! The page goes on from one site to the next without end"),
    "{said:?}"
  );
  chat.nobody_is_asked();
}
