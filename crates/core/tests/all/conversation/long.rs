use std::cell::Cell;
use std::future::Future;
use std::sync::Arc;
use std::time::Instant;

use simpleharness_link::messages::Until;
use tokio::task::spawn_blocking;

use super::back::go_back;
use super::*;

const ENTRIES: u64 = 20_000;
const OF_A_TURN: u64 = 40;

fn put_entries(runner: &Runner, chat: ChatId) {
  let what = |place: u64| {
    let helped = |what| {
      let helper = (place / OF_A_TURN) as u32 + 1;
      What::Helped(Helped { helper, what })
    };
    match place % OF_A_TURN {
      0 => What::Said(format!("What about row {place}?")),
      1 => begun("Codex"),
      2 => What::Step(session("a")),
      3 => helped(begins("Codex", "Look at it.")),
      4 => helped(HelperNews::Ended(Ended::Done)),
      39 => What::Ended(Ended::Done),
      even if even % 2 == 0 => What::Step(call(&place.to_string(), "read_file", "src/import/csv.rs")),
      _ => What::Step(result(
        &(place - 1).to_string(),
        ToolAnswer::ok("let row = line.trim();\n".repeat(40)),
      )),
    }
  };
  let mut look = runner.look();
  let change = look.transaction().unwrap();
  for place in 0..ENTRIES {
    let number = place + 1;
    let entry = Entry {
      thinking_since: None,
      number,
      at: 1_700_000_000_000 + place,
      what: what(place),
      pictures: Vec::new(),
      planned_by: None,
      was_planned: false,
      command: None,
      device: None,
    };
    let entry = serde_json::to_string(&entry).unwrap();
    let mut insert = change
      .prepare_cached("INSERT INTO chat_entries VALUES (?, ?, ?)")
      .unwrap();
    insert.execute((chat as i64, number as i64, entry)).unwrap();
  }
  change.commit().unwrap();
}

struct Measured<T> {
  done: T,
  took: Duration,
  others_read: u32,
}

/// What opening a room cost before it looked only at what tells of a helper: reading every entry.
async fn reading_every_entry(entries: Arc<Vec<String>>) {
  let reading = spawn_blocking(move || {
    for entry in entries.iter() {
      let _: Entry = serde_json::from_str(entry).unwrap();
    }
  });
  reading.await.unwrap();
}

fn entries_of(runner: &Runner, chat: ChatId) -> Vec<String> {
  let look = runner.look();
  let mut find = look
    .prepare("SELECT entry FROM chat_entries WHERE chat = ? ORDER BY number")
    .unwrap();
  let rows = find.query_map([chat as i64], |row| row.get(0)).unwrap();
  rows.collect::<Result<_, _>>().unwrap()
}

async fn beside<T>(runner: &Runner, other: ChatId, work: impl Future<Output = T>) -> Measured<T> {
  let others_read = Cell::new(0);
  let others = async {
    loop {
      runner.chats.listed(other).await.unwrap();
      others_read.set(others_read.get() + 1);
    }
  };
  let begun = Instant::now();
  let done = tokio::select! {
    done = in_time(work) => done,
    () = others => unreachable!(),
  };
  Measured {
    done,
    took: begun.elapsed(),
    others_read: others_read.get(),
  }
}

#[tokio::test]
async fn conversation_of_twenty_thousand_entries_is_copied_and_gone_back_in_at_once() {
  let runner = Runner::new().await;
  let id = runner.chat().await.id();
  let other = runner.chat().await.id();
  let runner = runner.restart().await;
  put_entries(&runner, id);
  let entries = Arc::new(entries_of(&runner, id));

  // Writing the copied rows to SQLite can take more than twice the in-memory read on a busy machine.
  let readings_allowed = [3.0, 1.0, 1.0, 1.0];
  let mut best = [f64::MAX; 4];
  let mut others_read = [0; 4];
  // Other tests run beside this one, and take their time from it.
  for _ in 0..10 {
    // A computer can become slower from one round to the next, so each has its own readings, beside the same others.
    let before = beside(&runner, other, reading_every_entry(entries.clone())).await;
    let copying = runner.chats.begin_from(id, Until::ThroughReply(ENTRIES));
    let copied = beside(&runner, other, copying).await;
    let new = copied.done.unwrap().chat.id;
    let opening = async {
      let chat = runner.chats.chat(new).await.unwrap();
      let past = chat.past_helpers(|count: &mut u64, _| *count += 1).await;
      assert_eq!(past.unwrap(), ENTRIES / OF_A_TURN * 2);
      chat
    };
    let opened = beside(&runner, other, opening).await;
    let chat = opened.done;
    let half = beside(&runner, other, go_back(&chat, ENTRIES / 2 + 1)).await;
    assert_eq!(half.done.unwrap().text, "What about row 10000?");
    assert_eq!(chat.newest(), ENTRIES / 2);
    let whole = beside(&runner, other, go_back(&chat, 1)).await;
    assert_eq!(whole.done.unwrap().text, "What about row 0?");
    assert_eq!(chat.newest(), 0);

    let after = beside(&runner, other, reading_every_entry(entries.clone())).await;
    let reading = before.took.min(after.took);
    let took = [copied.took, opened.took, half.took, whole.took];
    best = std::array::from_fn(|work| took[work].div_duration_f64(reading).min(best[work]));
    let read = [
      copied.others_read,
      opened.others_read,
      half.others_read,
      whole.others_read,
    ];
    others_read = std::array::from_fn(|work| read[work].max(others_read[work]));
    if best.iter().zip(readings_allowed).all(|(took, allowed)| *took < allowed)
      && others_read.iter().all(|read| *read > 2)
    {
      return;
    }
  }
  panic!(
    "it took {best:?} readings of all entries with {readings_allowed:?} allowed; others read {others_read:?} times"
  );
}
