use std::io::Cursor;
use std::sync::Arc;

use base64::Engine;
use base64::prelude::BASE64_STANDARD;
use image::{DynamicImage, ImageFormat};
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::Mode;
use simpleharness_link::chat::{ChatId, Message, What};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::serve::Service;
use simpleharness_link::settings::{AgentKind, Change, NewAccount};
use simpleharness_link::turn::{Ended, Image};
use tokio_util::sync::CancellationToken;

use super::near::{asks, near, until};
use super::screen::{is_a_sentence, say, with};
use crate::support::model::Say;

fn blank(width: u32, height: u32) -> Image {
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

#[test]
fn runner_reply_picture_waits_for_show_and_survives_restart() {
  use super::{means, near::near_in};
  use simpleharness_link::messages::ReplyPicture;
  use std::net::{IpAddr, SocketAddr};
  use tokio::io::{AsyncReadExt, AsyncWriteExt};

  struct Web;
  impl simpleharness_core::browser::Net for Web {
    fn asked(&self, _: &str, _: u16, _: bool) {}
    fn find(&self, _: &str) -> Option<Vec<IpAddr>> {
      Some(vec![[203, 0, 113, 7].into()])
    }
    fn reach(&self, to: SocketAddr) -> SocketAddr {
      ([127, 0, 0, 1], to.port()).into()
    }
  }
  let folder = tempfile::tempdir().unwrap();
  let mut setup = means(Arc::new(OfSettings));
  setup.browser.net = Some(Arc::new(Web));
  let mut kept = None;
  near_in(folder.path(), setup, async |near| {
    let (mut screen, _model, _, project) = near.set_up([]).await;
    let chat = screen.begin(&project, None).await;
    screen.open(chat).await;
    let socket = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = format!("http://images.test:{}/image", socket.local_addr().unwrap().port());
    let ask = |show| Ask::ReplyPicture {
      chat,
      entry: 1,
      address: address.clone(),
      show,
    };
    assert!(matches!(
      screen.ask(ask(false)).await,
      Ok(Reply::ReplyPicture(ReplyPicture::Ask(_)))
    ));
    let image = blank(40, 20);
    let server = async {
      let (mut conn, _) = socket.accept().await.unwrap();
      let mut request = [0; 4096];
      conn.read_exact(&mut request[..4]).await.unwrap();
      let n = conn.read(&mut request[4..]).await.unwrap();
      assert!(n > 0);
      let header = format!(
        "HTTP/1.1 200 OK\r\nConnection: close\r\nContent-Length: {}\r\n\r\n",
        image.bytes.len()
      );
      conn.write_all(header.as_bytes()).await.unwrap();
      conn.write_all(&image.bytes).await.unwrap();
    };
    let ((), result) = super::screen::soon(async { tokio::join!(server, screen.ask(ask(true))) }).await;
    let got = Reply::ReplyPicture(ReplyPicture::Loaded(image));
    assert_eq!(result.unwrap(), got);
    assert_eq!(screen.ask(ask(false)).await.unwrap(), got);
    kept = Some((chat, ask(false), got));
  });
  let (chat, ask, got) = kept.unwrap();
  let mut setup = means(Arc::new(OfSettings));
  setup.browser.net = Some(Arc::new(Web));
  near_in(folder.path(), setup, async |near| {
    let mut screen = super::screen::Screen::following(near).await;
    screen.open(chat).await;
    assert_eq!(screen.ask(ask).await.unwrap(), got);
  });
}
