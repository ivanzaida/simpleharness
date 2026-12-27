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

pub(super) fn join(entries: &mut Vec<Entry>, next: &Entry) {
  let whose = |what: &What| match what {
    What::Helped(helped) => Some(helped.helper),
    _ => None,
  };
  if let Some(last) = entries.last_mut()
    && matches!(last.what, What::Step(Step::Thought(_))) == matches!(next.what, What::Step(Step::Thought(_)))
    && whose(&last.what) == whose(&next.what)
    && let (Some(joined), Some(more)) = (text_mut(&mut last.what), text(&next.what))
  {
    joined.push_str(more);
    last.number = next.number;
    return;
  }
  entries.push(next.clone());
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
      command: None,
    }
  }

  fn said(text: &str) -> What {
    What::Step(Step::Text(text.into()))
  }

  fn helper_said(helper: u32, text: &str) -> What {
    let what = HelperNews::Step(Step::Text(text.into()));
    What::Helped(Helped { helper, what })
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
