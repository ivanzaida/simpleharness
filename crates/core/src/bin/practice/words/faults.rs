use std::time::{Duration, SystemTime};

use serde_json::json;
use simpleharness_core::agent::AgentError;
use simpleharness_link::told::Told;

use super::files::glance;
use crate::scene::Scene;

/// Long enough to look at it, and short enough to see that it is over.
const LIMIT: Duration = Duration::from_secs(5 * 60);
/// In seconds, before each new try.
const WAITS: [u64; 9] = [1, 2, 4, 8, 15, 20, 20, 25, 25];
const SUMS_UP: Duration = Duration::from_secs(4);
/// Each brings two entries, and most of them a text as well.
const ROUNDS: usize = 1_000;

/// Something is done before it goes wrong, for that has to be there afterwards.
async fn begin(scene: &mut Scene<'_>) {
  scene.say("I begin with a look at the project.").await;
  glance(scene, 0).await;
}

pub async fn broken(scene: &mut Scene<'_>) -> Result<(), AgentError> {
  begin(scene).await;
  gives_up(scene)
}

pub fn gives_up(scene: &Scene<'_>) -> Result<(), AgentError> {
  let why = format!("{} gave up: API Error: Repeated 529 Overloaded errors.", scene.name);
  Err(AgentError::Failed(Told::said(why)))
}

pub async fn limit(scene: &mut Scene<'_>) -> Result<(), AgentError> {
  begin(scene).await;
  is_at_limit(scene)
}

pub fn is_at_limit(scene: &Scene<'_>) -> Result<(), AgentError> {
  Err(AgentError::AtLimit {
    agent: scene.name.into(),
    model: None,
    until: Some(SystemTime::now() + LIMIT),
  })
}

pub async fn silent(scene: &mut Scene<'_>) -> Result<(), AgentError> {
  begin(scene).await;
  let of = WAITS.len() as u32 + 1;
  for (attempt, seconds) in (2..).zip(WAITS) {
    scene.wait_for_answer(attempt, of, Duration::from_secs(seconds)).await;
  }
  let why = format!("{} gave up: its model has not answered {of} times.", scene.name);
  Err(AgentError::Failed(Told::said(why)))
}

pub async fn slow(scene: &mut Scene<'_>) {
  scene.say_slowly(STORY, 1, Duration::from_millis(100)).await;
}

pub async fn full(scene: &mut Scene<'_>) {
  begin(scene).await;
  scene.sum_up(SUMS_UP).await;
  scene
    .say("There is room again, and you still see all of the chat.")
    .await;
}

pub async fn fill(scene: &mut Scene<'_>, goes_on: bool) {
  if !goes_on {
    begin(scene).await;
    scene.is_nearly_full();
    glance(scene, 1).await;
  }
  scene.say("Now I do the rest of it.").await;
  glance(scene, 1).await;
  scene.say("That was all of it.").await;
}

pub async fn much(scene: &mut Scene<'_>) {
  scene.say(&format!("I look at the project {ROUNDS} times.")).await;
  for round in 1..=ROUNDS {
    let _ = match round % 3 {
      0 => scene.call("list_files", json!({})).await,
      1 => {
        scene
          .call("search", json!({"pattern": format!("ferry {round}|row")}))
          .await
      }
      _ => scene.call("list_files", json!({"pattern": "*.rs"})).await,
    };
    if round % 3 != 0 {
      scene
        .say_slowly(
          &format!("Round {round} of {ROUNDS}: nothing has changed."),
          usize::MAX,
          Duration::ZERO,
        )
        .await;
    }
  }
  scene.say("That was all of it.").await;
}

const STORY: &str = r#"## How a timetable gets into the app

A timetable begins as a spreadsheet in the harbour office. Somebody exports it, and what comes out is a **CSV file** with one departure in each line. The import reads that file from its beginning to its end and makes a row of every line.

1. The first line has to be the header, `route,leaves`. If it is not, the import stops at once and says what it has found instead.
2. Every other line is cut at the comma. In front of it stands the route, behind it the time.
3. The time is read as hours and minutes. Seconds are not allowed, for no ferry has ever left on the second.

```rust
while input.read_line(&mut line)? > 0 {
    rows.push(parse_row(line.trim_end())?);
    line.clear();
}
```

The loop ends when nothing more comes. It does not matter whether the last line has a line end, and that is the point: some programs write one and others do not.

| Route | From | Leaves |
|---|---|---|
| A1 | Harbour | 07:40 |
| A2 | Island | 08:15 |
| B1 | Lighthouse | 10:30 |

What is left to do is small. The README should say what a file has to look like, and somebody should ask the office whether the times in summer are meant to be local. *I would do that before the season begins*, since afterwards nobody has the time.

That was a slow answer, and this is its end."#;
