//! What is run. All of it is written down here: nothing that somebody types gets into a command, and none of them does more
//! than print and wait.

use serde_json::json;

use crate::scene::Scene;

const PASSING: &str = "'   Compiling ferry-times v0.4.0'; Start-Sleep 1; '    Finished `test` profile in 1.02s'; \
                       '     Running tests\\csv_rows.rs'; ''; 'running 3 tests'; Start-Sleep 1; \
                       'test keeps_header_only_file_empty ... ok'; 'test keeps_last_row_with_newline ... ok'; \
                       'test keeps_last_row_without_newline ... ok'; ''; \
                       'test result: ok. 3 passed; 0 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.01s'";

/// It ends like `cargo test` does, whose exit code is 101 then.
const FAILING: &str = "'running 3 tests'; Start-Sleep 1; 'test keeps_header_only_file_empty ... ok'; \
                       'test keeps_last_row_with_newline ... ok'; 'test keeps_last_row_without_newline ... FAILED'; ''; \
                       'failures:'; ''; '---- keeps_last_row_without_newline stdout ----'; \
                       'assertion `left == right` failed'; '  left: 0'; ' right: 1'; ''; \
                       'test result: FAILED. 2 passed; 1 failed; 0 ignored; 0 measured; 0 filtered out; finished in 1.01s'; \
                       cmd /c 'exit 101'";

const SERVING: &str = "'Listening on http://localhost:8080'; foreach ($second in 1..300) { Start-Sleep 1; \
                       \"GET  /routes  200  $($second % 9 + 3) ms\" }";

/// Thirty lines.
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

/// What is said once they have run, and only then: whoever gave the task goes by it.
pub const ALL_PASS: &str = "All three tests pass.";

pub async fn passing(scene: &mut Scene<'_>) {
  scene.say("I run the tests for CSV files.").await;
  let run = json!({"command": PASSING, "description": "Run the tests for CSV files"});
  if scene.try_to("run_command", run).await.is_some() {
    scene.say(ALL_PASS).await;
  }
}

pub async fn long(scene: &mut Scene<'_>) {
  scene.say("I count the departures of a week.").await;
  let run = json!({"command": LONG, "description": "Count the departures of a week"});
  if scene.try_to("run_command", run).await.is_some() {
    scene.say("That is all of them, without the day of the storm.").await;
  }
}

pub async fn failing(scene: &mut Scene<'_>) {
  scene.say("I run the tests once more.").await;
  let run = json!({"command": FAILING, "description": "Run the tests for CSV files"});
  let answer = scene.call("run_command", run).await;
  // It counts as failed either way, with its exit code or because nobody allowed it.
  if !answer.text.contains("test result: FAILED") {
    return scene.say_why(&answer).await;
  }
  scene
    .say("One test fails: `keeps_last_row_without_newline` finds no row where there is one.")
    .await;
}

pub async fn background(scene: &mut Scene<'_>) {
  scene.say("I start the server, and leave it running.").await;
  let run = json!({"command": SERVING, "description": "Start the server", "run_in_background": true});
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
