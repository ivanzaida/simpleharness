use simpleharness_link::chat::{Entry, What};
use simpleharness_link::turn::{Helped, HelperNews, Step};

fn text(what: &What) -> Option<&String> {
  match what {
    What::Step(Step::Text(text) | Step::Thought(text)) => Some(text),
    What::Helped(Helped {
      what: HelperNews::Step(Step::Text(text)),
      ..
    }) => Some(text),
    _ => None,
  }
}

fn text_mut(what: &mut What) -> Option<&mut String> {
  match what {
    What::Step(Step::Text(text) | Step::Thought(text)) => Some(text),
    What::Helped(Helped {
      what: HelperNews::Step(Step::Text(text)),
      ..
    }) => Some(text),
    _ => None,
  }
}

pub(super) fn is_piece(what: &What) -> bool {
  text(what).is_some()
}

pub(super) fn length(what: &What) -> u64 {
  text(what).map_or(1, |text| text.len() as u64)
}

/// A text has a number for each of its bytes, and a window names it by the first.
pub(super) fn contains(entry: &Entry, number: u64) -> bool {
  number <= entry.number && entry.number - number < length(&entry.what)
}

pub(super) fn join(entries: &mut Vec<Entry>, next: &Entry) {
  if !entries.last_mut().is_some_and(|last| last.join_piece(next)) {
    entries.push(next.clone());
  }
}

pub(super) fn rest(mut entry: Entry, after: u64) -> Entry {
  if let Some(text) = text_mut(&mut entry.what) {
    let new = entry.number.saturating_sub(after) as usize;
    // Whoever asks for the middle of a character has made the number up.
    let known = text.ceil_char_boundary(text.len().saturating_sub(new));
    text.drain(..known);
  }
  entry
}

#[cfg(test)]
mod tests {
  use super::*;

  fn entry(number: u64, what: What) -> Entry {
    Entry {
      thinking_since: None,
      number,
      at: 1,
      what,
      pictures: Vec::new(),
      planned_by: None,
      was_planned: false,
      command: None,
      device: None,
    }
  }

  fn said(text: &str) -> What {
    What::Step(Step::Text(text.into()))
  }

  fn helper_said(helper: u32, text: &str) -> What {
    let what = HelperNews::Step(Step::Text(text.into()));
    What::Helped(Helped { helper, what })
  }

  #[tokio::test]
  async fn thought_boundaries_survive_joining_saving_and_resuming_after_indentation() {
    use simpleharness_link::approval::Mode;
    use simpleharness_link::chat::Begun;

    use crate::conversation::database;
    use crate::store::Store;

    let by = Begun {
      agent: "Codex".into(),
      account: "main".into(),
      model: None,
      effort: None,
    };
    let mut begun = entry(1, What::Begun(by));
    begun.at = 1500;
    begun.thinking_since = Some(1000);
    let mut live = vec![begun];
    for (at, what) in [
      (2000, What::Step(Step::Thought(" ".into()))),
      (2500, What::Step(Step::Thought("Check.".into()))),
      (6900, said("    ")),
      (7100, said("code")),
      (8200, said(".")),
    ] {
      let number = live.last().unwrap().number + length(&what);
      live.push(Entry {
        at,
        ..entry(number, what)
      });
    }
    let mut joined = Vec::new();
    for piece in &live {
      join(&mut joined, piece);
    }
    assert_eq!(joined.len(), 3);
    assert_eq!(joined[1].at, live[1].at);
    assert_eq!(joined[2].what, said("    code."));
    assert_eq!(joined[2].at, live[4].at);

    let folder = tempfile::tempdir().unwrap();
    let file = folder.path().join("chat.db");
    let store = Store::open(&file).unwrap();
    let batch = joined.clone();
    let chat = store
      .write(move |change| {
        let id = database::begin(change, "app", Mode::Read, None, 1000)?;
        for entry in &batch {
          database::insert(change, id, entry)?;
        }
        Ok(id)
      })
      .await
      .unwrap();
    drop(store);
    let reopened = Store::open(&file).unwrap();
    let after = |number| reopened.read(move |look| database::after(look, chat, number));
    let (saved, _) = after(0).await.unwrap();
    assert_eq!(saved, joined);
    let (rest, _) = after(live[3].number).await.unwrap();
    assert_eq!(rest[0].what, said("code."));
    assert_eq!(rest[0].at - saved[0].thinking_since.unwrap(), 6100);
  }

  #[test]
  fn thought_pieces_join_only_each_other_and_resume_by_byte() {
    let thought = |s: &str| What::Step(Step::Thought(s.into()));
    let mut entries = vec![entry(1, said("a"))];
    join(&mut entries, &entry(3, thought("é")));
    join(&mut entries, &entry(4, thought("b")));
    join(&mut entries, &entry(5, said("c")));
    assert_eq!(
      entries,
      [entry(1, said("a")), entry(4, thought("éb")), entry(5, said("c"))]
    );
    assert_eq!(rest(entries[1].clone(), 3).what, thought("b"));
  }

  #[test]
  fn conversation_pieces_of_one_text_are_joined_and_no_others() {
    let mut last = 0;
    let mut joined = Vec::new();
    let session = What::Step(Step::Session("a".into()));
    for what in [
      said("Gr"),
      said("üße"),
      helper_said(1, "a"),
      helper_said(1, "b"),
      helper_said(2, "c"),
      said("d"),
      session.clone(),
      said("e"),
    ] {
      last += length(&what);
      join(&mut joined, &entry(last, what));
    }
    let expected = [
      entry(7, said("Grüße")),
      entry(9, helper_said(1, "ab")),
      entry(10, helper_said(2, "c")),
      entry(11, said("d")),
      entry(12, session),
      entry(13, said("e")),
    ];
    assert_eq!(joined, expected);
  }

  #[test]
  fn conversation_piece_is_cut_where_somebody_stopped_reading() {
    let whole = entry(17, said("Grüße"));
    let rest_after = |after| rest(whole.clone(), after).what;
    assert_eq!(rest_after(0), said("Grüße"));
    assert_eq!(rest_after(10), said("Grüße"));
    assert_eq!(rest_after(12), said("üße"));
    assert_eq!(rest_after(14), said("ße"));
    assert_eq!(rest_after(13), said("ße"));
    assert_eq!(rest_after(17), said(""));
    assert_eq!(rest(entry(17, What::Said("a".into())), 3).what, What::Said("a".into()));
  }
}
