use simpleharness_core::agent::{Agent, Source};
use simpleharness_link::agent::{Amount, Credits, Quota, UsedLimit};

use super::*;

const USAGE: &str = include_str!("../recordings/codex-0.164.0-usage.jsonl");
const SOMEBODY: &str = "somebody@example.com";

/// It writes down all that it is asked, also what would come behind the request that it answers.
const APP_SERVER: &str = r#"
$PID | Set-Content "$PSScriptRoot\process.txt"
$in = [IO.StreamReader]::new([Console]::OpenStandardInput())
$more = $in.ReadLineAsync()
do {
  $line = $more.Result
  $line | Add-Content "$PSScriptRoot\asked.txt"
  $more = $in.ReadLineAsync()
} until ($line -match '"account/' -and -not $more.Wait(300))
Get-Content "$PSScriptRoot\answers.txt" | % { [Console]::Out.WriteLine($_) }
[void]$more.Wait(60000)
"#;

fn app_server(answers: &str) -> Fake {
  Fake::new()
    .with(
      "app-server.cmd",
      "@echo %*>\"%~dp0app-server-arguments.txt\"\r\n\
       @powershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0app-server.ps1\"\r\n",
    )
    .with("app-server.ps1", APP_SERVER)
    .with("answers.txt", answers)
}

fn answering(answer: Value) -> Fake {
  let greeting = USAGE.lines().next().unwrap();
  app_server(&format!("{greeting}\n{answer}\n"))
}

fn asked(fake: &Fake) -> Vec<Value> {
  let asked = std::fs::read_to_string(fake.file("asked.txt")).unwrap();
  asked.lines().map(|line| serde_json::from_str(line).unwrap()).collect()
}

fn is_only_asked_what_is_used(fake: &Fake) {
  let asked = asked(fake);
  let methods: Vec<_> = asked.iter().map(|asked| &asked["method"]).collect();
  assert_eq!(methods, ["initialize", "initialized", "account/rateLimits/read"]);
  assert_eq!(asked[2]["params"], json!({"excludeResetCreditDetails": true}));
}

/// It can have been ended before it was there.
async fn is_ended(fake: &Fake) {
  let Ok(process) = std::fs::read_to_string(fake.file("process.txt")) else {
    return;
  };
  let deadline = Instant::now() + Duration::from_secs(10);
  while is_running(process.trim()) {
    assert!(Instant::now() < deadline, "it is still running");
    sleep(Duration::from_millis(50)).await;
  }
}

#[tokio::test]
async fn codex_usage_is_read_and_no_reset_is_ever_taken() {
  let fake = app_server(USAGE);
  let agent = fake.agent();
  assert_eq!(agent.source_of_usage(), Source::Program);
  let limit = |percent| UsedLimit {
    minutes: Some(7 * 24 * 60),
    model: None,
    percent,
    resets: Some(1_798_378_200_000),
  };
  let expected = Quota {
    limits: vec![limit(61)],
    credits: Some(Credits::Left(Amount(587_041_235))),
    ..Quota::default()
  };
  assert_eq!(agent.usage().await.unwrap(), Some(expected));
  is_only_asked_what_is_used(&fake);
  let arguments = std::fs::read_to_string(fake.file("app-server-arguments.txt")).unwrap();
  for expected in [
    "cli_auth_credentials_store='file'",
    "analytics.enabled=false",
    "--disable plugins ",
  ] {
    assert!(arguments.contains(expected), "{expected}: {arguments}");
  }
  is_ended(&fake).await;

  // Here a person would take the one that is on offer.
  let fake = app_server(&USAGE.replace("\"usedPercent\":61", "\"usedPercent\":100"));
  assert_eq!(fake.agent().usage().await.unwrap().unwrap().limits, [limit(100)]);
  is_only_asked_what_is_used(&fake);
}

#[tokio::test]
async fn codex_usage_is_not_taken_from_what_the_app_server_asks_us() {
  let (before, answer) = USAGE.trim_end().rsplit_once('\n').unwrap();
  let asks = json!({
    "id": 2, "method": "account/chatgptAuthTokens/refresh", "params": {"previousAccountId": "made-up"},
  });
  let fake = app_server(&format!("{before}\nnot JSON\n5\n{asks}\n{answer}\n"));
  assert_eq!(fake.agent().usage().await.unwrap().unwrap().limits[0].percent, 61);
  is_only_asked_what_is_used(&fake);

  let fake = app_server(&format!("{before}\n{asks}\n"));
  let agent = fake.agent().with_usage_wait(Duration::from_secs(5));
  let error = timeout(Duration::from_secs(60), agent.usage())
    .await
    .unwrap()
    .unwrap_err();
  assert_eq!(error.to_string(), "Codex didn’t answer");
  is_ended(&fake).await;
}

#[tokio::test]
async fn codex_says_why_its_usage_is_not_known_without_naming_the_account() {
  let refused = |message: String| json!({"id": 2, "error": {"code": -32600, "message": message}});
  for answer in [
    refused(format!("{SOMEBODY} has no such limits")),
    json!({"id": 2, "result": {"rateLimits": SOMEBODY, "accountId": SOMEBODY}}),
    json!({"id": 2, "result": null}),
    json!({"id": 2}),
  ] {
    let error = answering(answer.clone()).agent().usage().await.unwrap_err();
    assert_eq!(
      error.to_string(),
      "Codex didn’t say how much of this account is used",
      "{answer}"
    );
  }
  let ends = Fake::new().with("app-server.cmd", &format!("@echo {SOMEBODY} 1>&2\r\n@exit /b 1\r\n"));
  let error = ends.agent().usage().await.unwrap_err();
  assert_eq!(error.to_string(), "Codex didn’t say how much of this account is used");

  let expired = refused("Your access token could not be refreshed. Please sign in again.".into());
  let signed_out = [answering(expired), Fake::new().with("login.txt", "Not logged in\n")];
  for fake in signed_out {
    let error = fake.agent().usage().await.unwrap_err();
    assert!(matches!(error, AgentError::SignedOut { agent: "Codex", .. }), "{error}");
  }
  let old = Fake::new().with("version.txt", "codex-cli 0.163.9\n");
  let error = old.agent().usage().await.unwrap_err().to_string();
  assert!(error.contains("0.163.9 is too old"), "{error}");
}

#[tokio::test]
async fn codex_with_a_key_does_not_say_what_is_used() {
  let key = "API key configured - sk-proj-***67890\n";
  let fake = app_server(USAGE).with("login.txt", key);
  assert_eq!(fake.agent().usage().await.unwrap(), None);
  let endpoint = Endpoint {
    url: "http://127.0.0.1:9".into(),
    key: Secret::new("sk-made-up"),
  };
  let agent = fake.agent().with_endpoint(endpoint);
  assert_eq!(agent.source_of_usage(), Source::Nobody);
  assert_eq!(agent.usage().await.unwrap(), None);
  assert!(!fake.file("app-server-arguments.txt").exists());
}
