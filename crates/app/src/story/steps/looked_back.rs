use simpleharness_link::turn::ToolAnswer;

use crate::story::Outcome;

/// By the first words with which `chat_history` answers a search.
pub fn places(answer: &ToolAnswer) -> Option<Outcome> {
  let (count, rest) = answer.text.split_once(" place")?;
  let count = count.parse().ok().filter(|_| !answer.failed)?;
  Some(match rest.starts_with("s or more ") {
    true => Outcome::PlacesOrMore(count),
    false => Outcome::Places(count),
  })
}

pub fn messages(answer: &ToolAnswer) -> Option<(u64, u64)> {
  let (which, _) = answer.text.split_once(" of ").filter(|_| !answer.failed)?;
  if let Some(one) = which.strip_prefix("Message ") {
    let one = one.parse().ok()?;
    return Some((one, one));
  }
  let (from, to) = which.strip_prefix("Messages ")?.split_once(" to ")?;
  Some((from.parse().ok()?, to.parse().ok()?))
}
