use std::fs;
use std::path::PathBuf;
use std::sync::Arc;

use serde_json::json;
use simpleharness_core::tools::computer;
use simpleharness_core::tools::log::Record;
use simpleharness_core::work::Means;
use simpleharness_core::work::room::OfSettings;
use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;

use super::means;
use super::near::{Near, near_in, until};
use super::screen::{Screen, soon};
use crate::computer::tool::{did, that_acts_after_a_stop};
use crate::support::computer::Drawn;
use crate::support::model::Say;

pub fn log(near: &Near, chat: ChatId) -> PathBuf {
  near.data().join("calls").join(format!("{chat}.jsonl"))
}

fn has_let_go(near: &Near, chat: ChatId) -> bool {
  let text = fs::read_to_string(log(near, chat)).unwrap();
  let Some(line) = text.lines().nth(1) else { return false };
  let record: Record = serde_json::from_str(line).unwrap();
  record.failed && record.actions == [did("press 2"), did("press 3")]
}

#[test]
fn runner_waits_until_the_hands_have_let_go_of_what_they_hold() {
  let folder = tempfile::tempdir().unwrap();
  let (hands, proof, mut asked) = that_acts_after_a_stop();
  let means = Means {
    computer: computer::Means {
      simulated_apps: true,
      hands,
      screen: Drawn::in_folder(folder.path()).start(),
      proof: Some(proof),
      ..computer::Means::default()
    },
    ..means(Arc::new(OfSettings))
  };
  near_in(folder.path(), means, async |near| {
    let script = [(); 4].map(|()| Say::call("computer", json!({"code": "1", "description": "a test"})));
    let (mut one, _model, account, project) = near.set_up(script).await;
    let mut acts = async |one: &mut Screen| {
      let chat = one.begin(&project, None).await;
      one.open(chat).await;
      one.say(chat, &account, "go").await;
      soon(asked.recv()).await.unwrap();
      chat
    };

    let chat = acts(&mut one).await;
    one.done(Ask::Stop(chat)).await;
    until(|| has_let_go(near, chat)).await;

    let chat = acts(&mut one).await;
    one.done(Ask::StopAll).await;
    assert!(has_let_go(near, chat));
    one.done(Ask::KeepWorking).await;

    let chat = acts(&mut one).await;
    one.done(Ask::Delete(chat)).await;
    assert!(!log(near, chat).exists());

    let chat = acts(&mut one).await;
    soon(near.work.close()).await;
    assert!(has_let_go(near, chat));
  });
}
