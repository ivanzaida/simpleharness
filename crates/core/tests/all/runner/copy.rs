use std::fs;
use std::path::Path;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::approval::Mode;
use simpleharness_link::changes::How;
use simpleharness_link::chat::{ChatId, Listed, Message, Now, What};
use simpleharness_link::messages::{Ask, Reply, Until};
use simpleharness_link::settings::Change;
use tokio_util::sync::CancellationToken;

use super::back::{is_quiet, late, message, said};
use super::changes::{change, compared, files};
use super::near::{near, near_in};
use super::screen::{Opened, Screen, is_a_sentence};
use super::{means, waits_for, writes};
use crate::support::model::Say;

async fn copy(screen: &Screen, chat: ChatId, until: Until) -> (Listed, Option<Message>) {
  match screen.ask(Ask::BeginFrom { chat, until }).await {
    Ok(Reply::BegunFrom { chat, left_out }) => (chat, left_out),
    other => panic!("{other:?}"),
  }
}

fn from(opened: &Opened) -> Option<(ChatId, &str)> {
  match &opened.entries.last()?.what {
    What::GoesOnFrom { chat, title } => Some((*chat, title)),
    _ => None,
  }
}

#[test]
fn runner_begins_a_chat_from_another_one_with_the_files_that_it_tells_of() {
  let folder = tempfile::tempdir().unwrap();
  let mut kept = 0;
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let moves = "*** Begin Patch\n*** Update File: A.txt\n*** Move to: c.txt\n@@\n-one\n+1\n*** End Patch";
    let script = [
      writes("A.txt", "one\n"),
      Say::call("read_file", json!({"path": "b.txt"})),
      writes("b.txt", "new\n"),
      Say::text("First."),
      Say::call("apply_patch", json!({"patch": moves})),
      writes("d.txt", "four\n"),
      waits_for("never", true),
      Say::text("Second."),
      Say::text("Of the copy."),
      Say::text("Of the old one."),
    ];
    let (mut one, model, account, project) = near.set_up(script).await;
    fs::write(Path::new(&project).join("b.txt"), "old\n").unwrap();
    let mut other = Screen::following(near).await;
    let chat = one.begin(&project, Some(Mode::Autopilot)).await;
    one.open(chat).await;
    for (turn, text) in ["Write two files.", "Move it."].into_iter().enumerate() {
      one.say(chat, &account, text).await;
      one.until_ended(chat, turn + 1).await;
      is_quiet(&mut one, chat).await;
    }
    let old = one.open[&chat].told();
    let messages = said(&one.open[&chat]);
    let of_first = messages[1] - 1;

    let (new, nothing) = copy(&one, chat, Until::ThroughReply(of_first)).await;
    assert_eq!(
      (nothing, new.title.as_str(), new.mode),
      (None, "Write two files. 2", Mode::Autopilot)
    );
    kept = new.id;
    // The answer says all that a window needs, whether or not the list has come before it.
    let last = one.open(new.id).await;
    for screen in [&mut one, &mut other] {
      screen
        .until(|screen| screen.chats.as_ref().unwrap().contains_key(&new.id))
        .await;
      assert_eq!(screen.shown(new.id).chat, new);
      assert_eq!(screen.commands(new.id), Some(0));
    }
    one
      .until(|one| one.open[&new.id].last() == last && one.open[&new.id].files.is_some())
      .await;
    let opened = &one.open[&new.id];
    assert_eq!(from(opened), Some((chat, "Write two files.")));
    assert_eq!(
      (opened.text().as_str(), opened.tasks.as_ref().map(Vec::len)),
      ("First.", Some(0))
    );
    let expected = [("c.txt", How::New), ("b.txt", How::Changed)];
    let short = files(&one, new.id).unwrap();
    assert_eq!(
      short.iter().map(|(path, how, _)| (*path, *how)).collect::<Vec<_>>(),
      expected
    );

    let (before, first) = copy(&one, chat, Until::BeforeMessage(messages[0])).await;
    assert_eq!(first, Some(message("Write two files.")));
    one.open(before.id).await;
    one.until(|one| one.open[&before.id].files.is_some()).await;
    assert_eq!(files(&one, before.id), Some(vec![]));

    one.say(new.id, &account, "And now?").await;
    one.until_ended(new.id, 2).await;
    let asked = model.asked().pop().unwrap().body["messages"].to_string();
    assert!(asked.contains("First.") && !asked.contains("Second."), "{asked}");
    assert_eq!(one.open[&chat].told(), old);
    // Deleting its copies must not take the old one's session.
    is_quiet(&mut one, new.id).await;
    one.done(Ask::Delete(before.id)).await;
    let (third, _) = copy(&one, new.id, Until::ThroughReply(of_first)).await;
    one.done(Ask::Delete(third.id)).await;
    one.say(chat, &account, "And here?").await;
    one.until_ended(chat, 3).await;
    let asked = model.asked().pop().unwrap().body["messages"].clone();
    let answers = asked
      .as_array()
      .unwrap()
      .iter()
      .filter(|message| message["role"] == "assistant");
    assert!(answers.count() > 5, "{asked}");
    assert!(
      !asked.to_string().contains("This chat went on before you came"),
      "{asked}"
    );
    is_quiet(&mut one, chat).await;
    one.done(Ask::Delete(chat)).await;
  });
  near_in(folder.path(), means(Arc::new(OfSettings)), async |near| {
    let mut one = late(near, kept).await;
    assert_eq!(one.open[&kept].text(), "First.Of the copy.");
    one.until(|one| one.open[&kept].files.is_some()).await;
    assert_eq!(compared(&one, kept, "c.txt").await, change("c.txt", None, Some("1\n")));
    assert_eq!(
      compared(&one, kept, "b.txt").await,
      change("b.txt", Some("old\n"), Some("new\n"))
    );
    assert_eq!(compared(&one, kept, "d.txt").await, None);
  });
}

#[test]
fn runner_begins_no_chat_from_what_goes_on_or_is_not_there() {
  near(Arc::new(OfSettings), async |near| {
    let never = CancellationToken::new();
    let script = [Say::text("One."), Say::after(&never, Say::text("Too late."))];
    let (mut one, _model, account, project) = near.set_up(script).await;
    let chat = one.begin(&project, None).await;
    one.open(chat).await;
    one.say(chat, &account, "One?").await;
    one.until_ended(chat, 1).await;
    one.say(chat, &account, "Two?").await;
    one
      .until(|one| said(&one.open[&chat]).len() == 2 && one.now(chat) == Some(Now::Working))
      .await;
    let messages = said(&one.open[&chat]);
    let (new, second) = copy(&one, chat, Until::BeforeMessage(messages[1])).await;
    assert_eq!(second, Some(message("Two?")));

    let refusals = [
      (chat, Until::ThroughReply(messages[1] + 1), "This reply still goes on."),
      (
        chat,
        Until::ThroughReply(messages[1]),
        "This reply is no longer in the chat.",
      ),
      (
        chat,
        Until::BeforeMessage(messages[0] + 1),
        "This message is no longer in the chat.",
      ),
      (77, Until::ThroughReply(1), "This chat is no longer there."),
    ];
    for (chat, until, begins) in refusals {
      let refusal = one.refused(Ask::BeginFrom { chat, until }).await;
      is_a_sentence(&refusal);
      assert!(refusal.told.sentence.starts_with(begins), "{refusal:?}");
    }
    let listed = late(near, chat).await.chats.unwrap();
    assert_eq!(listed.into_keys().collect::<Vec<_>>(), [chat, new.id]);
    one.done(Ask::Stop(chat)).await;

    // Nobody would see it.
    one.change(Change::RemoveProject(project)).await;
    let until = Until::ThroughReply(messages[1] - 1);
    let refusal = one.refused(Ask::BeginFrom { chat: new.id, until }).await;
    is_a_sentence(&refusal);
  });
}
