//! Nothing that somebody types gets into a command, and but for the one that commits none of them does more than print and wait.

use serde_json::json;

use super::files::{glance, take_notes};
use crate::scene::Scene;

/// As PowerShell has them, or zsh.
const SLEEP: &str = if cfg!(windows) { "Start-Sleep" } else { "sleep" };
const SAY: &str = if cfg!(windows) { "" } else { "echo " };

#[cfg(not(windows))]
const PASSING: &str = "echo '   Compiling ferry-times v0.4.0'; sleep 1; echo '    Finished `test` profile in 1.02s'; \
                       echo '     Running tests/csv_rows.rs'; echo; echo 'running 3 tests'; sleep 1; \
                       echo 'test keeps_header_only_file_empty ... ok'; \
                       echo 'test keeps_last_row_with_newline ... ok'; \
                       echo 'test keeps_last_row_without_newline ... ok'; echo; \
                       echo 'test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.01s'";

#[cfg(windows)]
const PASSING: &str = "'   Compiling ferry-times v0.4.0'; Start-Sleep 1; '    Finished `test` profile in 1.02s'; \
                       '     Running tests\\csv_rows.rs'; ''; 'running 3 tests'; Start-Sleep 1; \
                       'test keeps_header_only_file_empty ... ok'; 'test keeps_last_row_with_newline ... ok'; \
                       'test keeps_last_row_without_newline ... ok'; ''; \
                       'test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.01s'";

/// The person may sign what they commit, and nobody has to for this.
const COMMIT: &str = "git add --all; git -c user.name=Practice -c user.email=practice@example.com -c commit.gpgSign=false \
                      commit --quiet --message 'A step of practice'; git log -1 --oneline";

/// It ends like `cargo test` does, whose exit code is 101 then.
#[cfg(not(windows))]
pub const FAILING: &str = "echo 'running 3 tests'; sleep 1; echo 'test keeps_header_only_file_empty ... ok'; \
                       echo 'test keeps_last_row_with_newline ... ok'; \
                       echo 'test keeps_last_row_without_newline ... FAILED'; echo; echo 'failures:'; echo; \
                       echo '---- keeps_last_row_without_newline stdout ----'; \
                       echo 'assertion `left == right` failed'; echo '  left: 0'; echo ' right: 1'; echo; \
                       echo 'test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.01s'; \
                       exit 101";

#[cfg(windows)]
pub const FAILING: &str = "'running 3 tests'; Start-Sleep 1; 'test keeps_header_only_file_empty ... ok'; \
                       'test keeps_last_row_with_newline ... ok'; 'test keeps_last_row_without_newline ... FAILED'; ''; \
                       'failures:'; ''; '---- keeps_last_row_without_newline stdout ----'; \
                       'assertion `left == right` failed'; '  left: 0'; ' right: 1'; ''; \
                       'test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.01s'; \
                       cmd /c 'exit 101'";

#[cfg(not(windows))]
const SERVING: &str = "echo 'Listening on http://localhost:8080'; for second in {1..300}; do sleep 1; \
                       echo \"GET  /routes  200  $((second % 9 + 3)) ms\"; done";

#[cfg(windows)]
const SERVING: &str = "'Listening on http://localhost:8080'; foreach ($second in 1..300) { Start-Sleep 1; \
                       \"GET  /routes  200  $($second % 9 + 3) ms\" }";

#[cfg(not(windows))]
const SERVING_LATER: &str = "echo 'Compiling'; sleep 3; echo 'Listening on http://localhost:8080'; sleep 60";

#[cfg(windows)]
const SERVING_LATER: &str = "'Compiling'; Start-Sleep 3; 'Listening on http://localhost:8080'; Start-Sleep 60";

#[cfg(not(windows))]
const LONG: &str = r#"# Counts the departures of a winter week, route by route.
routes=(
  'A1 Harbour    6 4'
  'A2 Island     6 4'
  'A3 Harbour    3 2'
  'B1 Lighthouse 2 5'
)

# A storm keeps the boats in the harbour for a day.
storm='Tuesday'
weekdays=(Monday Tuesday Wednesday Thursday Friday)
weekend=(Saturday Sunday)

total=0
for line in $routes; do
  read -r route from on_weekday on_weekend <<< "$line"
  count=0
  for day in $weekdays; do
    [[ $day == $storm ]] || (( count += on_weekday ))
  done
  for day in $weekend; do
    (( count += on_weekend ))
  done
  (( total += count ))
  echo "$route from $from: $count departures"
done
echo
echo "All routes together: $total departures"
echo "Days without ferries: $storm"
echo 'Nothing was changed.'"#;

#[cfg(windows)]
const LONG: &str = r#"# Counts the departures of a winter week, route by route.
$routes = @(
  [pscustomobject]@{ Route = 'A1'; From = 'Harbour';    Weekday = 6; Weekend = 4 }
  [pscustomobject]@{ Route = 'A2'; From = 'Island';     Weekday = 6; Weekend = 4 }
  [pscustomobject]@{ Route = 'A3'; From = 'Harbour';    Weekday = 3; Weekend = 2 }
  [pscustomobject]@{ Route = 'B1'; From = 'Lighthouse'; Weekday = 2; Weekend = 5 }
)

# A storm keeps the boats in the harbour for a day.
$storm = 'Tuesday'
$weekdays = 'Monday', 'Tuesday', 'Wednesday', 'Thursday', 'Friday'
$weekend = 'Saturday', 'Sunday'

$total = 0
foreach ($route in $routes) {
  $count = 0
  foreach ($day in $weekdays) {
    if ($day -ne $storm) { $count += $route.Weekday }
  }
  foreach ($day in $weekend) {
    $count += $route.Weekend
  }
  $total += $count
  '{0} from {1}: {2} departures' -f $route.Route, $route.From, $count
}

''
"All routes together: $total departures"
"Days without ferries: $storm"
'Nothing was changed.'"#;

#[cfg(not(windows))]
const TELLS: &str = "echo \"The key is $FERRY_API_KEY\"";

#[cfg(windows)]
const TELLS: &str = "\"The key is $env:FERRY_API_KEY\"";

/// It takes long enough for somebody to take over meanwhile.
const TYPED: [&str; 3] = [
  "echo 'Typed by an agent'",
  "git status --short",
  "echo 'And this was the last'",
];

/// Said only once they have run, for whoever gave the task goes by it.
pub const ALL_PASS: &str = "All three tests pass.";

pub async fn passing(scene: &mut Scene<'_>) {
  scene.say("I run the tests for CSV files.").await;
  let run = json!({"command": PASSING, "description": "Runs the tests for CSV files"});
  if let Some(answer) = scene.try_to("run_command", run).await {
    let said = match answer.starts_with("It is still running") {
      true => "The tests go on, and I am told how they went.",
      false => ALL_PASS,
    };
    scene.say(said).await;
  }
}

pub async fn commit(scene: &mut Scene<'_>) {
  take_notes(scene, super::files::NOTES).await;
  let run = json!({"command": COMMIT, "description": "Commits all that is changed"});
  if scene.try_to("run_command", run).await.is_some() {
    scene.say("It is committed.").await;
  }
}

pub async fn long(scene: &mut Scene<'_>) {
  scene.say("I count the departures of a week.").await;
  let run = json!({"command": LONG, "description": "Counts the departures of a week"});
  if scene.try_to("run_command", run).await.is_some() {
    scene.say("That is all of them, without the day of the storm.").await;
  }
}

pub async fn secret(scene: &mut Scene<'_>) {
  scene.say("I use your secret, and try to read it.").await;
  let run = json!({"command": TELLS, "description": "Prints the secret", "secrets": ["FERRY_API_KEY"]});
  if let Some(answer) = scene.try_to("run_command", run).await {
    let line = answer.lines().last().unwrap_or_default().to_owned();
    scene.say(&format!("The command had it, and I read only: {line}")).await;
  }
}

pub fn pause(seconds: u32, says: &str) -> String {
  format!("{SLEEP} {seconds}; {SAY}'{says}: done'")
}

pub async fn failing(scene: &mut Scene<'_>) {
  scene.say("I run the tests once more.").await;
  let run = json!({"command": FAILING, "description": "Runs the tests for CSV files"});
  let answer = scene.call("run_command", run).await;
  // It counts as failed either way, with its exit code or because nobody allowed it.
  if !answer.text.contains("test result: FAILED") {
    return scene.say_why(&answer).await;
  }
  scene
    .say("One test fails: `keeps_last_row_without_newline` finds no row where there is one.")
    .await;
}

pub async fn tests(scene: &mut Scene<'_>) {
  scene.say("I run all tests in the background.").await;
  let run = json!({
    "command": format!("{SLEEP} 3; {FAILING}"),
    "description": "Runs all tests",
    "run_in_background": true,
  });
  if scene.try_to("run_command", run).await.is_some() {
    scene.say("They take a moment. I go on as soon as they are over.").await;
  }
}

pub async fn tests_are_over(scene: &mut Scene<'_>, by_app: &str) {
  if !by_app.contains("test result: FAILED") {
    return scene.say("I do not see in it how the tests went.").await;
  }
  glance(scene, 0).await;
  scene
    .say("One of three tests fails: `keeps_last_row_without_newline`. The loop only keeps a row with a line end behind it.")
    .await;
}

pub async fn serve(scene: &mut Scene<'_>) {
  scene.say("I start the server.").await;
  let run = json!({
    "command": SERVING_LATER,
    "description": "Starts the server",
    "run_in_background": true,
    "wake": "^Listening on",
  });
  if scene.try_to("run_command", run).await.is_some() {
    scene.say("I go on as soon as it listens.").await;
  }
}

pub async fn week(scene: &mut Scene<'_>, week: u32) {
  let run = json!({
    "command": format!("{SLEEP} 1; {SAY}'Nothing changes in week {week}.'"),
    "description": format!("Compares week {week}"),
    "run_in_background": true,
  });
  if scene.try_to("run_command", run).await.is_some() {
    scene.say(&format!("Week {week} is under way.")).await;
  }
}

pub async fn next_week(scene: &mut Scene<'_>, by_app: &str) {
  let printed = by_app.rsplit("Nothing changes in week ").next().unwrap_or_default();
  let digits: String = printed.chars().take_while(char::is_ascii_digit).collect();
  match digits.parse::<u32>() {
    Ok(last) => week(scene, last.saturating_add(1)).await,
    Err(_) => scene.say("I do not see in it which week that was.").await,
  }
}

pub async fn background(scene: &mut Scene<'_>) {
  scene.say("I start the server, and leave it running.").await;
  let run = json!({"command": SERVING, "description": "Starts the server", "run_in_background": true});
  let Some(answer) = scene.try_to("run_command", run).await else {
    return;
  };
  let task = answer
    .split("as task ")
    .nth(1)
    .map(|text| text.chars().take_while(char::is_ascii_digit));
  let task: Option<u32> = task.and_then(|digits| digits.collect::<String>().parse().ok());
  if let Some(task) = task {
    let read = json!({"task": task, "wait_for": "output", "timeout": 20_000});
    let _ = scene.call("task_output", read).await;
    scene
      .say(&format!("The server runs as task {task}, and goes on when I am done."))
      .await;
  }
}

pub async fn wait(scene: &mut Scene<'_>) {
  scene.say("I build it, and wait until it is over.").await;
  let command = format!("{SAY}'Compiling'; {SLEEP} 600; {SAY}'Finished'");
  let run = json!({"command": command, "description": "Build the project", "timeout": 900_000});
  if let Some(answer) = scene.try_to("run_command", run).await {
    let said = match answer.starts_with("It is still running") {
      true => "The build goes on, and I am told when it is over.",
      false => "It is built.",
    };
    scene.say(said).await;
  }
}

pub async fn in_terminal(scene: &mut Scene<'_>) {
  scene.say("I look at your terminal.").await;
  if scene.try_to("terminal_output", json!({})).await.is_none() {
    return;
  }
  for line in TYPED {
    if scene.try_to("send_to_terminal", json!({"text": line})).await.is_none() {
      return;
    }
  }
  scene
    .say("I have typed three commands there, and read what they say.")
    .await;
}
