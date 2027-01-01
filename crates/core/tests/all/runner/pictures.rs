use std::convert::Infallible;
use std::io::Cursor;
use std::net::{IpAddr, SocketAddr};
use std::path::Path;
use std::sync::Arc;

use axum::body::Body;
use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use futures_util::stream::{self, StreamExt};
use image::{DynamicImage, ImageFormat};
use rusqlite::Connection;
use serde_json::{Value, json};
use simpleharness_core::browser::Net;
use simpleharness_core::work::Means;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::{Decision, Mode};
use simpleharness_link::chat::{ChatId, Message, Reply as Answer, What};
use simpleharness_link::messages::{Ask, Reply, ReplyPicture, Until};
use simpleharness_link::scripts::{Allows, ScriptNews};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::{AgentKind, Change, NewAccount, Typed};
use simpleharness_link::turn::{Ended, Helped, HelperNews, Image, Step};
use tokio_util::sync::CancellationToken;

use super::near::{Near, asks, near, near_in, until};
use super::screen::{Screen, is_a_sentence, say, soon, with};
use super::scripts::{answers, starts, until_ended};
use super::{means, project};
use crate::room::office::{CLAUDE, CODEX, Cast, Stage, says, scene};
use crate::support::model::Say;
use crate::support::project::succeeds;
use crate::support::repository::{commit, git};
use crate::web::{Site, answered, to};

pub fn blank(width: u32, height: u32) -> Image {
  let mut packed = Cursor::new(Vec::new());
  let blank = DynamicImage::new_luma8(width, height);
  blank.write_to(&mut packed, ImageFormat::Png).unwrap();
  Image {
    media_type: "image/png".into(),
    bytes: packed.into_inner().into(),
  }
}

/// So many of them that looking at all takes longer than anything else in a test.
fn many() -> Vec<Image> {
  vec![blank(3000, 3000); 20]
}

fn shows(chat: ChatId, account: &str, text: &str, images: Vec<Image>) -> Ask {
  Ask::Say {
    thinking_since: None,
    chat,
    message: Message {
      text: text.into(),
      images,
      command: None,
      device: None,
    },
    with: with(account),
    place: None,
  }
}

#[test]
fn runner_takes_nothing_of_a_message_with_a_broken_picture() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, model, account, project) = near.set_up([Say::text("Without it, then.")]).await;
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    let none = Image {
      media_type: "image/png".into(),
      bytes: b"this is no picture"[..].into(),
    };
    let images = vec![blank(30, 20), none];
    let refusal = screen.refused(shows(chat, &account, "Look.", images)).await;
    is_a_sentence(&refusal);
    assert!(
      refusal
        .told
        .sentence
        .starts_with("Picture 2 of 2 cannot be sent: it is broken, or neither PNG"),
      "{refusal:?}"
    );

    screen.say(chat, &account, "Never mind.").await;
    screen.until_ended(chat, 1).await;
    let opened = &screen.open[&chat];
    assert_eq!(opened.ends(), [Ended::Done]);
    assert_eq!(opened.entries[0].what, What::Said("Never mind.".into()));
    let [asked] = &model.asked()[..] else {
      panic!("the model was asked for more than the second message")
    };
    let asked = asked.body["messages"].to_string();
    assert!(!asked.contains("image") && !asked.contains("Look."), "{asked}");
  });
}

#[test]
fn runner_takes_a_message_that_nobody_can_see_only_with_a_picture() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, model, account, project) = near.set_up([Say::text("I see it.")]).await;
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    let unseen = ["", " \n", "\u{200b}", "\u{2800}", " \u{202e}\t\u{2800}\r\n"];
    for text in unseen {
      let refusal = screen.refused(say(chat, &account, text)).await;
      is_a_sentence(&refusal);
      assert!(
        refusal.told.sentence.starts_with("There is nothing in this message."),
        "{refusal:?}"
      );
    }
    assert_eq!(screen.open[&chat].entries, []);

    screen
      .done(shows(chat, &account, "\u{200b}", vec![blank(30, 20)]))
      .await;
    screen.until_ended(chat, 1).await;
    let opened = &screen.open[&chat];
    assert_eq!(opened.ends(), [Ended::Done]);
    assert_eq!(opened.entries[0].what, What::Said("\u{200b}".into()));
    assert_eq!(model.asked().len(), 1);
  });
}

#[test]
fn runner_makes_a_large_picture_smaller_before_it_is_in_the_chat() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, model, _, project) = near.set_up([Say::text("I see it.")]).await;
    let seeing = NewAccount {
      name: "Main".into(),
      agent: AgentKind::Api {
        name: "Seeing".into(),
        address: model.url.parse().unwrap(),
        images: true,
      },
      key: None,
      model: Some("scripted".into()),
      effort: None,
    };
    let account = screen.change(Change::AddAccount(seeing)).await.unwrap();
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    screen
      .done(shows(chat, &account, "Look.", vec![blank(5152, 100)]))
      .await;
    screen.until_ended(chat, 1).await;
    assert_eq!(screen.open[&chat].ends(), [Ended::Done]);

    let name = screen.open[&chat].entries[0].pictures[0].name.clone();
    let Ok(Reply::Picture(Some(kept))) = screen.ask(Ask::Picture { chat, name }).await else {
      panic!("it is not kept")
    };
    let picture = image::load_from_memory(&kept.bytes).unwrap();
    assert_eq!((picture.width(), picture.height()), (2576, 50));
    let sent = &model.asked()[0].body["messages"][1]["content"][1]["image_url"]["url"];
    let kept = format!("data:image/png;base64,{}", BASE64_STANDARD.encode(&kept.bytes));
    assert_eq!(sent.as_str(), Some(&*kept));
  });
}

#[test]
fn runner_does_everything_else_while_it_looks_at_pictures() {
  near(Arc::new(OfSettings), async |near| {
    let script = ["In the other chat.", "In this one."].map(Say::text);
    let (mut screen, model, account, project) = near.set_up(script).await;
    let (chat, other) = (screen.begin(&project, None).await, screen.begin(&project, None).await);
    screen.open(chat).await;
    screen.open(other).await;
    let looks = asks(&screen, shows(chat, &account, "Look.", many()));
    until(|| near.work.works()).await;

    screen.done(Ask::Mode { chat, mode: Mode::Read }).await;
    screen.say(other, &account, "Hello.").await;
    screen.until_ended(other, 1).await;
    assert!(looks.waits());
    screen.done(Ask::Stop(chat)).await;
    let refusal = looks.reply().await.unwrap_err();
    is_a_sentence(&refusal);
    assert!(refusal.told.sentence.contains("was stopped before"), "{refusal:?}");
    assert_eq!(screen.open[&chat].entries, []);

    let looks = shows(chat, &account, "Look.", many());
    let (looks, stopped) = tokio::join!(screen.ask(looks), screen.ask(Ask::Stop(chat)));
    assert_eq!((looks.unwrap_err(), stopped), (refusal, Ok(Reply::Done)));

    screen.say(chat, &account, "Go on.").await;
    screen.until_ended(chat, 1).await;
    let opened = &screen.open[&chat];
    assert_eq!(opened.ends(), [Ended::Done]);
    assert_eq!(opened.entries[0].what, What::Said("Go on.".into()));
    assert_eq!(model.asked().len(), 2);
  });
}

#[test]
fn runner_takes_no_message_before_one_whose_pictures_it_looks_at() {
  near(Arc::new(OfSettings), async |near| {
    let go = CancellationToken::new();
    let script = [Say::after(&go, Say::text("I see it.")), Say::text("Yes?")];
    let (mut screen, _model, account, project) = near.set_up(script).await;
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    let first = asks(&screen, shows(chat, &account, "Look.", vec![blank(3000, 3000)]));
    until(|| near.work.works()).await;
    screen.say(chat, &account, "And?").await;
    assert_eq!(first.reply().await, Ok(Reply::Done));
    go.cancel();
    screen.until_ended(chat, 2).await;
    let said = screen.open[&chat].entries.iter().filter_map(|entry| match &entry.what {
      What::Said(text) => Some(&**text),
      _ => None,
    });
    assert_eq!(said.collect::<Vec<_>>(), ["Look.", "And?"]);
  });
}

const NONE: ReplyPicture = ReplyPicture::Failed;

/// Every name is far away but `here.test`, and all of them lead to the test's own server.
struct Web;

impl Net for Web {
  fn asked(&self, _: &str, _: u16, _: bool) {}

  fn find(&self, host: &str) -> Option<Vec<IpAddr>> {
    Some(vec![match host {
      "here.test" => [127, 0, 0, 1].into(),
      _ => [203, 0, 113, 7].into(),
    }])
  }

  fn reach(&self, to: SocketAddr) -> SocketAddr {
    ([127, 0, 0, 1], to.port()).into()
  }
}

fn on_the_web() -> Means {
  let mut means = means(Arc::new(OfSettings));
  means.browser.net = Some(Arc::new(Web));
  means
}

fn at(site: &Site, host: &str, path: &str) -> String {
  format!("http://{host}:{}{path}", site.port)
}

/// `/never` begins and goes on for ever.
async fn site() -> Site {
  Site::new(|path| match path {
    "/never.png" => {
      let begins = stream::once(async { Ok::<_, Infallible>(blank(40, 20).bytes[..20].to_vec()) });
      answered(200, "image/png", Body::from_stream(begins.chain(stream::pending())))
    }
    "/page.png" => answered(200, "image/png", "<html>"),
    "/drawn" => answered(200, "image/svg+xml", "<svg xmlns=\"http://www.w3.org/2000/svg\"/>"),
    "/gone.png" => answered(404, "text/plain", ""),
    "/round.png" => to(302, "/round.png"),
    "/signed.png" => to(302, "/a.png?token=1"),
    path if path.starts_with("/to?") => to(302, &path["/to?".len()..]),
    _ => answered(200, "image/png", blank(40, 20).bytes.to_vec()),
  })
  .await
}

async fn asks_for(screen: &Screen, chat: ChatId, entry: u64, address: &str, show: bool) -> ReplyPicture {
  asks_for_one_of(screen, chat, None, entry, address, show).await
}

async fn asks_for_one_of(
  screen: &Screen,
  chat: ChatId,
  helper: Option<u32>,
  entry: u64,
  address: &str,
  show: bool,
) -> ReplyPicture {
  let ask = Ask::ReplyPicture {
    chat,
    entry,
    helper,
    address: address.into(),
    show,
  };
  match screen.ask(ask).await {
    Ok(Reply::ReplyPicture(got)) => got,
    other => panic!("{other:?}"),
  }
}

fn log(near: &Near, chat: ChatId) -> Vec<Value> {
  let name = format!("{chat}.jsonl");
  let mut folders = vec![near.data()];
  while let Some(folder) = folders.pop() {
    for found in std::fs::read_dir(folder).unwrap() {
      let path = found.unwrap().path();
      if path.is_dir() {
        folders.push(path);
      } else if path.ends_with(&name) {
        let text = std::fs::read_to_string(path).unwrap();
        let records = text.lines().map(|line| serde_json::from_str::<Value>(line).unwrap());
        return records.filter(|record| record["tool"] == "reply_picture").collect();
      }
    }
  }
  panic!("there is no {name}")
}

#[test]
fn runner_loads_a_picture_of_the_web_once_and_asks_for_none_of_an_old_chat() {
  let folder = tempfile::tempdir().unwrap();
  let loaded = ReplyPicture::Loaded(blank(40, 20));
  let mut then = None;
  near_in(folder.path(), on_the_web(), async |near| {
    let site = site().await;
    let (mut screen, _model, account, project) = near.set_up([Say::text("Look.")]).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "Show me.").await;
    screen.until_ended(chat, 1).await;
    let entry = screen.open[&chat].last();

    let one = at(&site, "a.test", "/one.png");
    // Whoever has turned to another chat meanwhile sees it as well.
    screen.close(chat).await;
    screen.open(chat).await;
    assert_eq!(asks_for(&screen, chat, entry, &one, false).await, loaded);
    assert_eq!(asks_for(&screen, chat, entry, &one, false).await, loaded);
    assert_eq!(site.asked(), ["/one.png"]);
    let records = log(near, chat);
    let [begun, over] = &records[..] else {
      panic!("{records:?}")
    };
    assert_eq!(
      (&begun["arguments"]["url"], &begun["begun"]),
      (&json!(one), &json!(true))
    );
    assert_eq!((&over["answer"], &over["agent"]), (&json!("saved"), &json!("Scripted")));
    assert_eq!(over["decided"], json!({"mode": "autopilot"}));

    let elsewhere = at(&site, "a.test", &format!("/to?{}", at(&site, "b.test", "/two.png")));
    assert_eq!(asks_for(&screen, chat, entry, &elsewhere, false).await, loaded);
    for (path, got) in [
      ("/page.png".to_owned(), ReplyPicture::Broken),
      ("/drawn".to_owned(), ReplyPicture::Broken),
      ("/gone.png".to_owned(), NONE),
      ("/round.png".to_owned(), NONE),
      (format!("/to?{}", at(&site, "127.0.0.1", "/here.png")), NONE),
      (format!("/to?{}", at(&site, "here.test", "/here.png")), NONE),
    ] {
      let address = at(&site, "a.test", &path);
      assert_eq!(asks_for(&screen, chat, entry, &address, false).await, got, "{path}");
      let again = asks_for(&screen, chat, entry, &address, false).await;
      assert_eq!(again, ReplyPicture::Ask(at(&site, "a.test", "")), "{path}");
    }
    assert_eq!(
      asks_for(&screen, chat, entry, &at(&site, "here.test", "/here.png"), true).await,
      NONE
    );
    let asked = site.asked();
    assert!(!asked.contains(&"/here.png".into()), "{asked:?}");
    assert_eq!(asked.iter().filter(|path| *path == "/round.png").count(), 11);
    assert_eq!(
      asks_for(&screen, chat, entry, "https://a.test/a.svg", true).await,
      ReplyPicture::Link
    );

    let until = Until::ThroughReply(entry);
    let copy = match screen.ask(Ask::BeginFrom { chat, until }).await {
      Ok(Reply::BegunFrom { chat, .. }) => chat.id,
      other => panic!("{other:?}"),
    };
    then = Some((chat, copy, entry, one));
  });
  let (chat, copy, entry, one) = then.unwrap();
  near_in(folder.path(), on_the_web(), async |near| {
    let mut screen = Screen::following(near).await;
    for chat in [chat, copy] {
      screen.open(chat).await;
      assert_eq!(asks_for(&screen, chat, entry, &one, false).await, loaded);
      let other = asks_for(&screen, chat, entry, "https://a.test/other.png", false).await;
      assert_eq!(other, ReplyPicture::Ask("https://a.test".into()));
    }
  });
}

#[test]
fn runner_shows_the_whole_address_before_it_loads_what_could_carry_something_away() {
  near_in(tempfile::tempdir().unwrap().path(), on_the_web(), async |near| {
    let site = site().await;
    let (mut screen, _model, account, project) = near.set_up([Say::text("Look.")]).await;
    let account_with_key = NewAccount {
      name: "Keyed".into(),
      agent: AgentKind::Api {
        name: "Keyed".into(),
        address: "https://api.example/".parse().unwrap(),
        images: false,
      },
      key: Some(Typed::new("made/up 0123456789")),
      model: None,
      effort: None,
    };
    screen.change(Change::AddAccount(account_with_key)).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "Show me.").await;
    screen.until_ended(chat, 1).await;
    let entry = screen.open[&chat].last();
    let long = format!("/{}.png", "a".repeat(500));
    for path in [
      &*long,
      "/a.png?access_token=1",
      "/a.png?q=made%2Fup%200123456789",
      "/a.png?q=made%2Fup+0123456789",
      "/sk-0123456789abcdef.png",
    ] {
      let address = at(&site, "a.test", path);
      let waits = asks_for(&screen, chat, entry, &address, false).await;
      assert_eq!(waits, ReplyPicture::Ask(address.clone()));
    }
    let signed_in = at(&site, "me:word@a.test", "/a.png");
    let waits = asks_for(&screen, chat, entry, &signed_in, false).await;
    assert_eq!(waits, ReplyPicture::Ask(signed_in));
    let leads_on = at(&site, "a.test", "/signed.png");
    let leads_to = ReplyPicture::Ask(at(&site, "a.test", "/a.png?token=1"));
    assert_eq!(asks_for(&screen, chat, entry, &leads_on, false).await, leads_to);
    assert_eq!(site.asked(), ["/signed.png"]);

    let token = at(&site, "a.test", "/a.png?access_token=1");
    let shown = asks_for(&screen, chat, entry, &token, true).await;
    assert_eq!(shown, ReplyPicture::Loaded(blank(40, 20)));
    let logged = format!("{:?}", log(near, chat));
    assert!(!logged.contains("access_token"), "{logged}");
  });
}

#[test]
fn runner_loads_pictures_by_itself_only_from_a_site_that_was_allowed_in_the_chat() {
  near_in(tempfile::tempdir().unwrap().path(), on_the_web(), async |near| {
    let site = site().await;
    let reads = Say::call("web_fetch", json!({"url": at(&site, "a.test", "/page.html")}));
    let (mut screen, _model, account, project) = near.set_up([reads, Say::text("Look.")]).await;
    let chat = screen.begin(&project, Some(Mode::Write)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "Read it.").await;
    let question = screen.until_asked(chat).await;
    let one = at(&site, "a.test", "/one.png");
    let entry = question;
    let waits = ReplyPicture::Ask(at(&site, "a.test", ""));
    assert_eq!(asks_for(&screen, chat, entry, &one, false).await, waits);
    let loaded = ReplyPicture::Loaded(blank(40, 20));
    assert_eq!(asks_for(&screen, chat, entry, &one, true).await, loaded);
    let two = at(&site, "a.test", "/two.png");
    assert_eq!(asks_for(&screen, chat, entry, &two, false).await, waits);

    let reply = Answer::Decision(Decision::Allow { offer: Some(0) });
    screen.done(Ask::Answer { chat, question, reply }).await;
    screen.until_ended(chat, 1).await;
    let entry = screen.open[&chat].last();
    assert_eq!(asks_for(&screen, chat, entry, &two, false).await, loaded);
    let other = asks_for(&screen, chat, entry, &at(&site, "b.test", "/two.png"), false).await;
    assert_eq!(other, ReplyPicture::Ask(at(&site, "b.test", "")));
    let leads_on = at(&site, "a.test", &format!("/to?{}", at(&site, "b.test", "/three.png")));
    assert_eq!(asks_for(&screen, chat, entry, &leads_on, false).await, NONE);
    assert!(!site.asked().contains(&"/three.png".into()));
  });
}

#[test]
fn runner_stops_a_picture_that_never_ends_and_waits_for_none() {
  near_in(tempfile::tempdir().unwrap().path(), on_the_web(), async |near| {
    let site = site().await;
    let (mut screen, _model, account, project) = near.set_up([Say::text("One."), Say::text("Two.")]).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.say(chat, &account, "Show me.").await;
    screen.until_ended(chat, 1).await;
    let entry = screen.open[&chat].last();
    let second = Screen::following(near).await;
    let never = at(&site, "a.test", "/never.png");
    let goes_on = async {
      until(|| site.asked().contains(&"/never.png".into())).await;
      let one = asks_for(&screen, chat, entry, &at(&site, "a.test", "/one.png"), false).await;
      assert_eq!(one, ReplyPicture::Loaded(blank(40, 20)));
      screen.say(chat, &account, "And now?").await;
      screen.until_ended(chat, 2).await;
      screen.done(Ask::Stop(chat)).await;
    };
    let (got, ()) = soon(async { tokio::join!(asks_for(&second, chat, entry, &never, false), goes_on) }).await;
    assert_eq!(got, NONE);
    let records = log(near, chat);
    assert!(
      records.iter().any(|record| record["answer"] == "stopped"),
      "{records:?}"
    );
  });
}

#[test]
fn runner_shows_only_the_files_of_the_workspace_in_a_reply() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, _model, _, project) = near.set_up([]).await;
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    let folder = Path::new(&project).join("two words");
    std::fs::create_dir(&folder).unwrap();
    for file in [
      folder.join("a.png"),
      folder.join(".env.png"),
      near.folder.join("outside.png"),
    ] {
      std::fs::write(file, &blank(40, 20).bytes).unwrap();
    }
    std::fs::write(folder.join("a.svg"), "<svg/>").unwrap();
    let whole = folder.join("a.png").display().to_string();
    let address = format!(
      "file:///{}",
      whole.trim_start_matches('/').replace('\\', "/").replace(' ', "%20")
    );
    let mut same = vec![
      "two words/a.png",
      "two%20words/a.png",
      r"two words\a.png",
      &*whole,
      &*address,
    ];
    let small = whole.to_lowercase();
    if cfg!(windows) {
      same.push(&small);
    }
    for path in same {
      let ReplyPicture::Local { image, folder } = asks_for(&screen, chat, 1, path, false).await else {
        panic!("{path} is not shown")
      };
      assert_eq!(image, blank(40, 20));
      assert!(folder.ends_with("two words"), "{folder}");
    }
    let outside = near.folder.join("outside.png").display().to_string();
    for path in ["../outside.png", &outside, "two words/a.svg", "two words/none.svg"] {
      assert_eq!(
        asks_for(&screen, chat, 1, path, true).await,
        ReplyPicture::Link,
        "{path}"
      );
    }
    let later = asks_for(&screen, chat, 1, "later.png", false).await;
    assert_eq!(later, ReplyPicture::Missing);
    std::fs::write(Path::new(&project).join("later.png"), &blank(40, 20).bytes).unwrap();
    let later = asks_for(&screen, chat, 1, "later.png", false).await;
    assert!(matches!(later, ReplyPicture::Local { .. }));
  });
}

/// The window names a text by it.
fn first_byte(screen: &Screen, chat: ChatId, of: Option<u32>) -> Option<u64> {
  screen.open[&chat].entries.iter().find_map(|entry| {
    let text = match (&entry.what, of) {
      (What::Step(Step::Text(text)), None) => text,
      (
        What::Helped(Helped {
          helper,
          what: HelperNews::Step(Step::Text(text)),
        }),
        Some(of),
      ) if *helper == of => text,
      _ => return None,
    };
    Some(entry.number + 1 - text.len() as u64)
  })
}

fn refuses(near: &Near, words: &str) -> Connection {
  let database = Connection::open(near.data().join("simpleharness.db")).unwrap();
  let full = format!(
    "CREATE TRIGGER full BEFORE INSERT ON chat_entries WHEN instr(NEW.entry, '{words}') > 0
     BEGIN SELECT RAISE(ABORT, 'the disk is full'); END"
  );
  database.execute_batch(&full).unwrap();
  database
}

#[test]
fn runner_shows_the_pictures_of_a_helper_from_its_own_folder_and_logs_who_wrote_them() {
  let cast = Cast::default();
  let mut means = on_the_web();
  means.agents = Arc::new(cast.clone());
  near_in(tempfile::tempdir().unwrap().path(), means, async |near| {
    let site = site().await;
    let folder = project(&near.folder);
    git(&folder, &["init", "--quiet", "--initial-branch=main"]);
    commit(&folder, &[("a.txt", "one\n")]);
    std::fs::write(folder.join("a.png"), &blank(40, 20).bytes).unwrap();
    let mut screen = Screen::following(near).await;
    let project = screen.add_project(&folder).await;
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    cast.plays_for(CODEX, "own", says("h1", "![A](a.png)"));
    cast.plays_for(CODEX, "same", says("h2", "![A](a.png)"));
    let hands_out = scene(async move |stage: Stage| {
      for (name, worktree) in [("own", true), ("same", false)] {
        let order = json!({"agent": "Codex", "name": name, "task": name, "worktree": worktree});
        succeeds(stage.uses("delegate", order).await);
      }
      stage.step(Step::Text("![A](a.png)".into())).await;
    });
    cast.plays(CLAUDE, hands_out);
    screen.say(chat, CLAUDE, "Go.").await;
    screen.until_ended(chat, 1).await;

    let wrote = |of| first_byte(&screen, chat, of).unwrap();
    let (own, same, main) = (wrote(Some(1)), wrote(Some(2)), wrote(None));
    let Ok(Reply::WorktreesOfChat(all)) = screen.ask(Ask::WorktreesOfChat(chat)).await else {
      panic!("they are not told")
    };
    let worktree = Path::new(&all[0].look.worktree.folder);
    let of = |image: Image, folder: &Path| ReplyPicture::Local {
      image,
      folder: folder.display().to_string(),
    };
    let in_project = of(blank(40, 20), Path::new(&project));
    let gone = asks_for_one_of(&screen, chat, Some(1), own, "a.png", false).await;
    assert_eq!(gone, ReplyPicture::Missing, "it is only in the project");
    std::fs::write(worktree.join("a.png"), &blank(30, 30).bytes).unwrap();
    let shown = asks_for_one_of(&screen, chat, Some(1), own, "a.png", false).await;
    assert_eq!(shown, of(blank(30, 30), worktree));
    let shown = asks_for_one_of(&screen, chat, Some(2), same, "a.png", false).await;
    assert_eq!(shown, in_project);
    assert_eq!(asks_for(&screen, chat, main, "a.png", false).await, in_project);

    for (helper, entry, path) in [(Some(1), own, "/own.png"), (None, main, "/main.png")] {
      let address = at(&site, "a.test", path);
      let loaded = asks_for_one_of(&screen, chat, helper, entry, &address, false).await;
      assert_eq!(loaded, ReplyPicture::Loaded(blank(40, 20)));
    }
    let records = log(near, chat);
    let who = |record: &Value| (record["agent"].clone(), record["helper_of"].clone());
    let helped = (json!("Codex"), json!("Claude Code"));
    let alone = (json!("Claude Code"), Value::Null);
    let logged: Vec<_> = records.iter().map(who).collect();
    assert_eq!(logged, [helped.clone(), helped, alone.clone(), alone]);

    std::fs::remove_file(worktree.join(".git")).unwrap();
    let lost = asks_for_one_of(&screen, chat, Some(1), own, "a.png", false).await;
    assert_eq!(lost, ReplyPicture::Missing, "another one may lie there now");

    let database = refuses(near, "![Unsaved]");
    cast.plays(CLAUDE, says("c2", "![Unsaved](a.png)"));
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    screen.say(chat, CLAUDE, "Go.").await;
    screen.until(|screen| first_byte(screen, chat, None).is_some()).await;
    let entry = first_byte(&screen, chat, None).unwrap();
    let loaded = asks_for(&screen, chat, entry, &at(&site, "a.test", "/unsaved.png"), false).await;
    assert_eq!(loaded, ReplyPicture::Loaded(blank(40, 20)));
    database.execute_batch("DROP TRIGGER full").unwrap();
  });
}

#[test]
fn runner_shows_no_picture_from_the_folder_of_a_chat_that_has_lost_its_worktree() {
  near(Arc::new(OfSettings), async |near| {
    let folder = project(&near.folder);
    git(&folder, &["init", "--quiet", "--initial-branch=main"]);
    commit(&folder, &[("a.txt", "one\n")]);
    let (mut screen, _model, account, project) = near.set_up([Say::text("Look.")]).await;
    let ask = Ask::BeginInWorktree {
      project,
      mode: Some(Mode::Autopilot),
      from: None,
      servers: Default::default(),
    };
    let Ok(Reply::Begun(chat)) = screen.ask(ask).await else {
      panic!("it does not begin")
    };
    screen.open(chat).await;
    screen.say(chat, &account, "Show me.").await;
    screen.until_ended(chat, 1).await;
    let entry = screen.open[&chat].last();
    let folder = screen.shown(chat).chat.worktree.clone().unwrap().folder;
    let folder = Path::new(&folder);
    std::fs::write(folder.join("a.png"), &blank(40, 20).bytes).unwrap();
    let shown = asks_for(&screen, chat, entry, "a.png", false).await;
    assert!(matches!(shown, ReplyPicture::Local { .. }), "{shown:?}");
    std::fs::remove_file(folder.join(".git")).unwrap();
    let lost = asks_for(&screen, chat, entry, "a.png", false).await;
    assert_eq!(lost, ReplyPicture::Missing);
  });
}

fn markdown(screen: &Screen, chat: ChatId) -> u64 {
  let is_markdown = |what: &What| {
    matches!(
      what,
      What::OfScript {
        what: ScriptNews::ShowsMarkdown { .. },
        ..
      }
    )
  };
  let mut entries = screen.open[&chat].entries.iter().rev();
  entries.find(|entry| is_markdown(&entry.what)).unwrap().number
}

#[test]
fn runner_shows_in_the_markdown_of_a_command_only_what_it_may_read_and_what_the_person_allows() {
  let folder = tempfile::tempdir().unwrap();
  let mut then = None;
  near_in(folder.path(), on_the_web(), async |near| {
    let site = site().await;
    let reads = Say::call("web_fetch", json!({"url": at(&site, "b.test", "/page.html")}));
    let (mut screen, _model, account, project) = near.set_up([reads, Say::text("Look.")]).await;
    let files = Path::new(&project);
    for name in ["out", "mine", ".simpleharness/commands"] {
      std::fs::create_dir_all(files.join(name)).unwrap();
    }
    for name in ["out/boat.png", "mine/boat.png"] {
      std::fs::write(files.join(name), &blank(40, 20).bytes).unwrap();
    }
    let command = "import { show } from 'app';
export const manifest = { api: 1, uses: { project: { read: ['out/*'] } } };
export default () => show({ markdown: '![Boat](out/boat.png)' });";
    std::fs::write(files.join(".simpleharness/commands/report.js"), command).unwrap();
    let chat = screen.begin(&project, Some(Mode::Autopilot)).await;
    screen.open(chat).await;
    starts(&screen, &(chat, account.clone(), project.clone()), "/report").await;
    answers(&mut screen, chat, Answer::ToRun(Allows::Once)).await;
    until_ended(&mut screen, chat, 1).await;
    let entry = markdown(&screen, chat);
    let got = asks_for(&screen, chat, entry, "out/boat.png", false).await;
    assert!(matches!(got, ReplyPicture::Local { .. }), "{got:?}");
    let whole = files.join("out/boat.png").display().to_string();
    let got = asks_for(&screen, chat, entry, &whole, false).await;
    assert!(matches!(got, ReplyPicture::Local { .. }), "{got:?}");
    let got = asks_for(&screen, chat, entry, "out/gone.png", false).await;
    assert_eq!(got, ReplyPicture::Missing);
    for path in ["mine/boat.png", "mine/gone.png", "out/../mine/boat.png"] {
      assert_eq!(
        asks_for(&screen, chat, entry, path, true).await,
        ReplyPicture::Link,
        "{path}"
      );
    }

    let one = at(&site, "a.test", "/one.png?read=what-it-has-read");
    let waits = ReplyPicture::Ask(one.clone());
    let loaded = ReplyPicture::Loaded(blank(40, 20));
    for helper in [None, Some(1)] {
      let got = asks_for_one_of(&screen, chat, helper, entry, &one, false).await;
      assert_eq!(got, waits, "{helper:?}");
    }
    assert!(site.asked().is_empty(), "{:?}", site.asked());
    assert_eq!(asks_for(&screen, chat, entry, &one, true).await, loaded);
    assert_eq!(asks_for(&screen, chat, entry, &one, false).await, loaded);
    assert_eq!(site.asked().len(), 1);
    let other = at(&site, "a.test", "/other.png");
    assert_eq!(
      asks_for(&screen, chat, entry, &other, false).await,
      ReplyPicture::Ask(other)
    );

    let mode = |mode| Ask::Mode { chat, mode };
    screen.done(mode(Mode::Write)).await;
    screen.say(chat, &account, "And you?").await;
    let question = screen.until_asked(chat).await;
    let reply = Answer::Decision(Decision::Allow { offer: Some(0) });
    screen.done(Ask::Answer { chat, question, reply }).await;
    screen.until_ended(chat, 1).await;
    screen.done(mode(Mode::Autopilot)).await;
    let allowed = at(&site, "b.test", "/two.png");
    assert_eq!(asks_for(&screen, chat, entry, &allowed, false).await, loaded);
    let records = log(near, chat);
    let last = records.last().unwrap();
    assert_eq!(last["agent"], json!("/report"));
    let leads_on = at(&site, "b.test", &format!("/to?{}", at(&site, "a.test", "/three.png")));
    assert_eq!(asks_for(&screen, chat, entry, &leads_on, false).await, NONE);
    assert!(!site.asked().contains(&"/three.png".into()));

    let reply = screen.open[&chat].last();
    let of_the_agent = at(&site, "a.test", "/four.png");
    assert_eq!(asks_for(&screen, chat, reply, &of_the_agent, false).await, loaded);
    let got = asks_for(&screen, chat, reply, "mine/boat.png", false).await;
    assert!(matches!(got, ReplyPicture::Local { .. }), "{got:?}");
    let until = Until::ThroughReply(reply);
    let copy = match screen.ask(Ask::BeginFrom { chat, until }).await {
      Ok(Reply::BegunFrom { chat, .. }) => chat.id,
      other => panic!("{other:?}"),
    };
    let nobody = reply + 1000;
    let waits = asks_for(&screen, chat, nobody, &at(&site, "a.test", "/five.png"), false).await;
    assert_eq!(waits, ReplyPicture::Ask(at(&site, "a.test", "/five.png")));

    let database = refuses(near, "shows_markdown");
    starts(&screen, &(chat, account.clone(), project.clone()), "/report").await;
    answers(&mut screen, chat, Answer::ToRun(Allows::Once)).await;
    until_ended(&mut screen, chat, 2).await;
    let unsaved = markdown(&screen, chat);
    assert!(unsaved > entry);
    let six = at(&site, "a.test", "/six.png");
    let waits = asks_for(&screen, chat, unsaved, &six, false).await;
    assert_eq!(waits, ReplyPicture::Ask(six));
    let got = asks_for(&screen, chat, unsaved, "mine/boat.png", false).await;
    assert_eq!(got, ReplyPicture::Link);
    let asked = site.asked();
    assert!(
      !asked.iter().any(|path| ["/five.png", "/six.png"].contains(&&**path)),
      "{asked:?}"
    );
    database.execute_batch("DROP TRIGGER full").unwrap();
    then = Some((chat, copy, entry));
  });
  let (chat, copy, entry) = then.unwrap();
  near_in(folder.path(), on_the_web(), async |near| {
    let mut screen = Screen::following(near).await;
    for chat in [chat, copy] {
      screen.open(chat).await;
      let got = asks_for(&screen, chat, entry, "out/boat.png", false).await;
      assert!(matches!(got, ReplyPicture::Local { .. }), "{got:?}");
      let got = asks_for(&screen, chat, entry, "mine/boat.png", false).await;
      assert_eq!(got, ReplyPicture::Link);
    }
  });
}

#[test]
fn runner_takes_no_message_with_more_pictures_than_a_turn_can_have() {
  near(Arc::new(OfSettings), async |near| {
    let (mut screen, model, account, project) = near.set_up([]).await;
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    let mut many = say(chat, &account, "Look.");
    if let Ask::Say { message, .. } = &mut many {
      let image = Image {
        media_type: "image/png".into(),
        bytes: b"not looked at".as_slice().into(),
      };
      message.images = vec![image; 21];
    }
    let refused = screen.refused(many).await;
    assert_eq!(refused.told.key, "chat.too_many_pictures");
    assert!(refused.told.sentence.contains("20 pictures"), "{refused:?}");
    assert!(screen.open[&chat].entries.is_empty() && model.asked().is_empty());
  });
}
