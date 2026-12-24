use std::time::Duration;

use crate::support::{handbook, turn_to};

const REST: Duration = Duration::from_secs(1);

#[test]
fn handbook_says_where_a_long_link_leads() {
  let mut screen = handbook((1200, 900));
  turn_to(&mut screen, "replies");
  screen.hover("reply-long");
  let reply = screen.bounds("reply-long");
  let before = screen.texts();
  screen.hover_at(reply.x + 200.0, reply.y + 10.0);
  screen.wait(REST);
  let after = screen.texts();
  let same = before
    .bytes()
    .zip(after.bytes())
    .take_while(|(one, other)| one == other);
  let begin = after.floor_char_boundary(same.count());
  let hint = after[begin..after.len() - (before.len() - begin)].trim();
  let lines: Vec<&str> = hint.split('\n').collect();
  assert!((3..=8).contains(&lines.len()), "{lines:#?}");
  assert!(lines[0].starts_with("https://example.com/") && lines[1..].concat().ends_with("passengers=2"));
  assert!(before.contains(&lines.concat()), "{hint} is not what the page shows");
  screen.picture("handbook-link-hint");
}
