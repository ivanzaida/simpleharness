use simpleharness_core::agent::{Ran, Source, Steps};
use simpleharness_link::agent::{Amount, ExtraUsage, Quota, UsedLimit};

use super::*;

const USAGE: &str = include_str!("../recordings/claude-2.1.312-usage.jsonl");
const WEEK: u64 = 7 * 24 * 60;

fn signed_in(asked: &str) -> TempDir {
  let before = here(
    "if \"%~3\"==\"auth\" type \"%~dp0status\" & exit /b 0\n\
     echo [%CD%][%GIT_DIR%] %*>>\"%~dp0asked\"\n",
    "[ \"$3\" = auth ] && { cat \"$here/status\"; exit 0; }\n\
     echo \"[${PWD#/private}][$GIT_DIR] $(all \"$@\")\" >>\"$here/asked\"\n",
  );
  let folder = fake(&format!("{before}{asked}"));
  std::fs::write(folder.path().join("status"), SIGNED_IN_STATUS).unwrap();
  folder
}

fn that_says(output: &str) -> TempDir {
  let folder = signed_in(&types("output"));
  std::fs::write(folder.path().join("output"), output).unwrap();
  folder
}

fn changed(line: usize, change: impl Fn(&mut Value)) -> String {
  let mut lines: Vec<Value> = USAGE.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
  change(&mut lines[line]);
  lines.iter().map(|line| format!("{line}\n")).collect()
}

async fn why(agent: ClaudeCode) -> String {
  agent.usage().await.unwrap_err().to_string()
}

#[tokio::test]
async fn claude_code_usage_is_asked_without_tools_servers_settings_and_a_session() {
  let program = that_says(USAGE);
  let agent = agent(&program);
  assert_eq!(agent.source_of_usage(), Source::Program);
  let quota = agent.usage().await.unwrap().unwrap();
  let limit = |minutes, model: Option<&str>, percent, resets| UsedLimit {
    length_in_minutes: Some(minutes),
    model: model.map(Into::into),
    percent,
    resets: Some(resets),
  };
  let monday = 1_798_448_400_000;
  let expected = Quota {
    limits: vec![
      limit(300, None, 46, 1_798_130_400_000),
      limit(WEEK, None, 71, monday),
      limit(WEEK, Some("Fable"), 12, monday),
    ],
    extra: Some(ExtraUsage {
      currency: "USD".into(),
      spent: Amount(3_200_000),
      of: Some(Amount(20_000_000)),
    }),
    ..Quota::default()
  };
  assert_eq!(quota, expected);

  let empty = program.path().join("not-the-project");
  let asked = std::fs::read_to_string(program.path().join("asked")).unwrap();
  let expected = format!(
    "[{0}][{1}] -p /usage --output-format stream-json --verbose --tools \"\" --strict-mcp-config \
     --setting-sources \"\" --no-session-persistence",
    empty.display(),
    empty.join("no-repository").display()
  );
  assert_eq!(asked.trim(), expected);
  assert_eq!(std::fs::read_dir(empty).unwrap().count(), 0);
}

#[tokio::test]
async fn claude_code_that_does_not_know_usage_is_ended_at_its_first_line() {
  let without = changed(0, |init| {
    let commands = init["slash_commands"].as_array_mut().unwrap();
    commands.retain(|command| command != "usage");
  });
  let unsaid = changed(0, |init| init["slash_commands"] = json!(null));
  let another = "{\"type\":\"system\",\"subtype\":\"status\"}\n".to_owned() + USAGE;
  for said in [without, unsaid, another, "Welcome!\n".into()] {
    let first = said.lines().next().unwrap();
    let program = signed_in(&(types("first") + HANGS));
    std::fs::write(program.path().join("first"), format!("{first}\n")).unwrap();
    let ended = timeout(Duration::from_secs(40), why(agent(&program))).await;
    assert_eq!(
      ended.expect("an end at once"),
      "This version of Claude Code is too old to say how much of an account is used. Update it with `claude update`."
    );
    let held = program.path().join("held");
    until(|| !held.exists() || has_let_go(&held)).await;
  }
}

#[tokio::test]
async fn claude_code_usage_can_be_not_known() {
  let not_known = "Claude Code didn’t say how much of this account is used";
  let nothing = |report: Value| changed(1, |line| line["usage_report"] = report.clone());
  for said in [
    nothing(json!(null)),
    nothing(json!({"rate_limits": null})),
    nothing(json!({"rate_limits": {"limits": null, "extra_usage": null}})),
    nothing(json!("somebody@example.com")),
    changed(1, |line| line["message"]["model"] = json!("claude-opus-5-5")),
    USAGE.lines().next().unwrap().to_owned() + "\n{\"type\":\"assist",
    String::new(),
  ] {
    assert_eq!(why(agent(&that_says(&said))).await, not_known, "{said}");
  }
  let ends = signed_in("echo somebody@example.com has no network>&2\nexit 1");
  assert_eq!(why(agent(&ends)).await, not_known);

  let first = USAGE.lines().next().unwrap();
  let hangs = signed_in(&(types("first") + HANGS));
  std::fs::write(hangs.path().join("first"), format!("{first}\n")).unwrap();
  let agent = agent(&hangs).with_usage_wait(Duration::from_secs(2));
  let ended = timeout(Duration::from_secs(40), why(agent)).await;
  assert_eq!(ended.expect("an end in time"), "Claude Code didn’t answer");
  let held = hangs.path().join("held");
  until(|| !held.exists() || has_let_go(&held)).await;
}

#[tokio::test]
async fn claude_code_usage_is_not_asked_for_where_nobody_is_signed_in() {
  let program = that_says(USAGE);
  std::fs::write(program.path().join("status"), SIGNED_OUT_STATUS).unwrap();
  let error = agent(&program).usage().await.unwrap_err();
  assert!(matches!(error, AgentError::SignedOut { .. }), "{error:?}");
  assert!(!program.path().join("asked").exists());

  let missing = agent(&tempfile::tempdir().unwrap()).usage().await.unwrap_err();
  assert!(
    matches!(missing, AgentError::Process(ProcessError::NotFound { .. })),
    "{missing:?}"
  );

  let endpoint = Endpoint {
    url: "http://127.0.0.1:9".into(),
    key: Secret::new("sk-made-up"),
  };
  let with_key = agent(&tempfile::tempdir().unwrap()).with_endpoint(endpoint);
  assert_eq!(with_key.source_of_usage(), Source::Nobody);
  assert_eq!(with_key.usage().await.unwrap(), None);
}

struct Hears {
  agent: ClaudeCode,
  heard: Arc<Mutex<Vec<UsedLimit>>>,
}

impl Agent for Hears {
  fn run(&self, turn: Turn, steps: Steps) -> BoxFuture<'_, Result<Ran, AgentError>> {
    let heard = self.heard.clone();
    let steps = steps.renewing(move |limit| heard.lock().unwrap().push(limit));
    self.agent.run(turn, steps)
  }

  fn standing(&self) -> BoxFuture<'_, Result<Standing, AgentError>> {
    self.agent.standing()
  }
}

#[tokio::test]
async fn claude_code_renews_a_limit_while_a_turn_runs_if_it_names_the_share() {
  let event = |kind: &str, share: Value| {
    let said = json!({
      "status": "allowed_warning", "rateLimitType": kind, "resetsAt": 1_798_130_400, "utilization": share,
    });
    json!({"type": "rate_limit_event", "rate_limit_info": said})
  };
  let events = [
    event("five_hour", json!(0.91)),
    event("seven_day", json!(null)),
    event("overage", json!(0.5)),
    event("seven_day_opus", json!(1.02)),
  ];
  let (first, rest) = TWO_TOOLS.split_once('\n').unwrap();
  let events: String = events.iter().map(|event| format!("{event}\n")).collect();
  let program = replay(&format!("{first}\n{events}{rest}"), 0);
  let heard = Arc::<Mutex<Vec<UsedLimit>>>::default();
  let hears = Hears {
    agent: agent(&program),
    heard: heard.clone(),
  };
  let mut events = start(Arc::new(hears), turn(&program), CancellationToken::new());
  while let Some(event) = next(&mut events).await {
    assert!(!matches!(event, Event::End(End::Failed(_))), "{event:?}");
  }
  let heard = heard.lock().unwrap();
  let heard: Vec<_> = heard
    .iter()
    .map(|limit| {
      (
        limit.length_in_minutes,
        limit.model.as_deref(),
        limit.percent,
        limit.resets,
      )
    })
    .collect();
  let resets = Some(1_798_130_400_000);
  assert_eq!(
    heard,
    [(Some(300), None, 91, resets), (Some(WEEK), Some("Opus"), 100, resets)]
  );
}
