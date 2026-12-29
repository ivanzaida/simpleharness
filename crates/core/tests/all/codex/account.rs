use std::io;
use std::sync::mpsc as std_mpsc;
use std::time::SystemTime;

use base64::Engine;
use base64::prelude::BASE64_URL_SAFE_NO_PAD;
use jiff::civil::DateTime;
use jiff::tz::TimeZone;
use simpleharness_core::agent::{Agent, Browser, Standing, UsedUpModel};

use super::*;
use crate::support::limits::listed;
use crate::support::program::is_running;

const LISTED: &str = include_str!("../recordings/codex-0.180.0-models.json");
const AT_LIMIT: &str = include_str!("../recordings/codex-0.164.0-at-limit.jsonl");
const ONE_MODEL_AT_LIMIT: &str = include_str!("../recordings/codex-0.164.0-one-model-at-limit.jsonl");
const AT_LIMIT_WHILE_SHORTENING: &str = include_str!("../recordings/codex-0.164.0-at-limit-while-shortening.jsonl");
const SIGN_IN: &str = include_str!("../recordings/codex-0.164.0-sign-in-refused.jsonl");

fn auth(claims: Value) -> String {
  let part = |value: Value| BASE64_URL_SAFE_NO_PAD.encode(value.to_string());
  let token = format!("{}.{}.made-up", part(json!({"alg": "none"})), part(claims));
  json!({
    "auth_mode": "chatgpt", "OPENAI_API_KEY": null, "last_refresh": "2026-12-22T17:00:00Z",
    "tokens": {"id_token": token, "access_token": token, "refresh_token": "made-up", "account_id": "made-up"},
  })
  .to_string()
}

fn claims(plan: &str) -> Value {
  json!({"email": "somebody@example.com", "exp": 1, "https://api.openai.com/auth": {"chatgpt_plan_type": plan}})
}

fn standing(name: Option<&str>, plan: Option<&str>) -> Standing {
  Standing {
    name: name.map(str::to_owned),
    plan: plan.map(str::to_owned),
  }
}

fn is_signed_out(error: &AgentError) -> bool {
  matches!(error, AgentError::SignedOut { agent: "Codex", .. })
}

#[tokio::test]
async fn codex_says_which_version_it_is_without_an_account() {
  for (says, expected) in [
    ("codex-cli 0.190.0\n", Some("0.190.0")),
    ("codex-cli 0.191.0-alpha.1\n", Some("0.191.0-alpha.1")),
    ("codex-cli 0.137.0\n", Some("0.137.0")),
    ("something else\n", None),
  ] {
    let fake = Fake::new()
      .with("version.txt", says)
      .with("login.txt", "Not logged in\n");
    let look = fake.agent().look().await;
    assert_eq!(look.version.as_deref(), expected, "{says}");
    assert!(look.standing.is_err(), "{says}");
  }
}

#[tokio::test]
async fn codex_says_who_is_signed_in_and_on_which_plan() {
  let home = tempfile::tempdir().unwrap();
  let fake = Fake::new();
  let mail = Some("somebody@example.com");
  for (plan, shown) in [
    ("plus", "Plus"),
    ("prolite", "Pro"),
    ("edu_plus", "Edu Plus"),
    ("education", "Edu"),
    ("hc", "Enterprise"),
    ("finserv", "Enterprise"),
    ("enterprise_cbp_automation", "Enterprise (Automation)"),
    ("new_plan", "New Plan"),
  ] {
    std::fs::write(home.path().join("auth.json"), auth(claims(plan))).unwrap();
    let found = fake.agent_of(home.path()).standing().await.unwrap();
    assert_eq!(found, standing(mail, Some(shown)));
  }

  for (file, expected) in [
    (auth(json!({"email": "somebody@example.com"})), standing(mail, None)),
    (
      auth(json!({"https://api.openai.com/profile": {"email": "somebody@example.com"}})),
      standing(mail, None),
    ),
    (
      auth(json!({"https://api.openai.com/profile": {}})),
      standing(None, None),
    ),
    (auth(json!({})), standing(None, None)),
    (
      json!({"tokens": {"id_token": "a.b.c"}}).to_string(),
      standing(None, None),
    ),
    (json!({"tokens": {"id_token": ""}}).to_string(), standing(None, None)),
    (String::new(), standing(None, None)),
  ] {
    std::fs::write(home.path().join("auth.json"), &file).unwrap();
    let found = fake.agent_of(home.path()).standing().await.unwrap();
    assert_eq!(found, expected, "{file}");
  }

  std::fs::write(home.path().join("auth.json"), auth(claims("plus"))).unwrap();
  let key = "API key configured - sk-proj-***67890\nAuthentication is checked when you send a request.\n";
  for (said, expected) in [
    (key, standing(Some("API key sk-proj-***67890"), None)),
    ("Logged in using access token\n", standing(None, None)),
  ] {
    let fake = Fake::new().with("login.txt", said);
    assert_eq!(fake.agent_of(home.path()).standing().await.unwrap(), expected);
  }
  assert_eq!(fake.arguments(), None, "a turn was begun");
}

#[tokio::test]
async fn codex_that_cannot_be_used_says_so_without_a_turn() {
  let nowhere = "Error loading configuration: CODEX_HOME points to \"C:\\\\x\", but that path does not exist\n";
  for said in ["Not logged in\n", nowhere] {
    let fake = Fake::new().with("login.txt", said);
    let error = fake.agent().standing().await.unwrap_err();
    assert!(is_signed_out(&error), "{said}: {error}");
    let error = fake.agent().models().await.unwrap_err();
    assert!(is_signed_out(&error), "{said}: {error}");
  }

  let broken = "echo Error checking login status: the disk is full 1>&2\nexit 1\n";
  let error = Fake::new().with_program("login", broken).agent().standing().await;
  assert_eq!(
    error.unwrap_err().to_string(),
    "Codex did not say whether it is signed in: checking login status: the disk is full"
  );

  let old = Fake::new().with("version.txt", "codex-cli 0.163.9\n");
  let empty = tempfile::tempdir().unwrap();
  let missing = old.agent().with_path(empty.path());
  for (agent, expected) in [(old.agent(), "is too old"), (missing, "codex is not installed")] {
    let agent = agent.with_browser(Browser::new(|_| panic!("the browser was opened")));
    let errors = [
      agent.standing().await.unwrap_err(),
      agent.models().await.unwrap_err(),
      agent.sign_in().await.unwrap_err(),
    ];
    for error in errors {
      assert!(error.to_string().contains(expected), "{error}");
    }
  }
}

#[tokio::test]
async fn codex_lists_the_models_that_it_came_with() {
  let models = Fake::new().with("models.json", LISTED).agent().models().await.unwrap();
  let names = models.iter().map(|model| model.name.as_str());
  let expected = [
    "GPT-6.3-Astra",
    "GPT-6.2-Sol",
    "GPT-6.2-Astra",
    "GPT-6.1 Terra",
    "GPT-6.1-Sol",
    "GPT-6-Astra",
    "GPT-6-Sol",
    "GPT-6-Luna",
    "GPT-5.6-Sol",
    "GPT-5.6-Terra",
    "GPT-5.6-Luna",
    "GPT-5.5",
  ];
  assert_eq!(names.collect::<Vec<_>>(), expected);
  let efforts = ["low", "medium", "high", "xhigh", "max", "persistent"];
  assert_eq!(models[0].efforts, efforts);
  assert_eq!(models[1].efforts, efforts[..5]);
  assert_eq!(
    (models[0].context_window, models[1].context_window),
    (Some(272_000), Some(500_000))
  );
}

#[tokio::test]
async fn codex_lists_the_models_of_the_account() {
  let mut models = models();
  let of = |name: &str, change: Value| {
    let mut model = models["models"][1].clone();
    model["slug"] = name.into();
    for (field, value) in change.as_object().unwrap() {
      model[field] = value.clone();
    }
    model
  };
  let more = [
    of("hidden", json!({"visibility": "hide", "priority": 0})),
    of(
      "plan-only",
      json!({
        "supported_in_api": false, "priority": 0, "context_window": null, "input_modalities": ["text", "image"],
      }),
    ),
  ];
  models["models"].as_array_mut().unwrap().splice(1..1, more);
  let list = models.to_string();
  let signed_in = |login: &str| Fake::new().with("models.json", &list).with("login.txt", login);

  let plan = signed_in("Logged in using ChatGPT\n");
  let found = plan.agent().models().await.unwrap();
  let ids: Vec<_> = found.iter().map(|model| model.id.as_str()).collect();
  assert_eq!(ids, ["plan-only", "one", "two"]);
  assert_eq!((found[0].name.as_str(), found[0].context_window), ("plan-only", None));
  assert_eq!(found[0].sees_pictures, Some(true));
  assert_eq!(
    (found[1].name.as_str(), found[1].context_window),
    ("Model One", Some(1000))
  );
  assert_eq!(found[1].efforts, ["low", "high"]);
  assert_eq!(found[2].efforts, [""; 0]);
  assert_eq!((found[1].sees_pictures, found[2].sees_pictures), (None, Some(false)));

  let key = signed_in("API key configured - ***\n");
  let found = key.agent().models().await.unwrap();
  let ids: Vec<_> = found.iter().map(|model| model.id.as_str()).collect();
  assert_eq!(ids, ["one", "two"]);

  // Codex would otherwise look where the person's own settings say, which can be the Windows keyring.
  let asked = std::fs::read_to_string(key.file("debug-arguments.txt")).unwrap();
  assert!(asked.contains("cli_auth_credentials_store='file'"), "{asked}");

  for (fake, default) in [(plan, "plan-only"), (key, "one")] {
    let fake = fake.says(&[TWO_CALLS.as_bytes()], 0);
    assert!(matches!(played(&fake).await.1, End::Done));
    let arguments = fake.arguments().unwrap();
    assert!(arguments.contains(&format!(" -m {default} ")), "{arguments}");
  }
}

#[tokio::test]
async fn codex_says_until_when_it_is_at_its_limit() {
  let fake = Fake::new().says(&[AT_LIMIT.as_bytes()], 1);
  let End::Failed(AgentError::AtLimit { agent, model, until }) = played(&fake).await.1 else {
    panic!("it is not at its limit")
  };
  assert_eq!((agent.as_str(), model), ("Codex", None));
  assert_eq!(until, Some(on_the_wall("2026-12-25T18:54:00")));

  let fake = Fake::new().says(&[ONE_MODEL_AT_LIMIT.as_bytes()], 1);
  let End::Failed(error @ AgentError::AtLimit { until: Some(_), .. }) = played(&fake).await.1 else {
    panic!("it is not at its limit")
  };
  assert_eq!(error.to_string(), "Codex (GPT-Other) is at its limit");
  let AgentError::AtLimit { agent, model, .. } = error else {
    unreachable!()
  };
  let other = UsedUpModel {
    name: "GPT-Other".into(),
    ran_as: Some("one".into()),
  };
  assert_eq!((agent.as_str(), model), ("Codex", Some(other)));
}

/// When the person changes to a model of another kind, the old one has to shorten the conversation, and can be used up.
#[tokio::test]
async fn codex_can_be_at_its_limit_while_it_shortens_the_conversation() {
  let fake = Fake::new().says(&[AT_LIMIT_WHILE_SHORTENING.as_bytes()], 1);
  let (steps, end) = played(&fake).await;
  let [
    Step::Retry {
      attempt: 3,
      of: Some(3),
      ..
    },
    named,
  ] = &steps[..]
  else {
    panic!("{steps:?}")
  };
  assert_eq!(*named, session());
  let End::Failed(AgentError::AtLimit { agent, model, until }) = end else {
    panic!("{end:?}")
  };
  // Codex does not say which model this was, and it need not be the one that the turn asked for.
  let other = UsedUpModel {
    name: "GPT-Other".into(),
    ran_as: None,
  };
  assert_eq!((agent.as_str(), model), ("Codex", Some(other)));
  assert_eq!(until, Some(on_the_wall("2026-12-25T19:30:00")));

  let sentence = r#"{"error": {"message": "Try again.", "type": "server_error"}}"#;
  let message = format!("Error running remote compact task: {sentence}");
  let line = json!({"type": "turn.failed", "error": {"message": message}}).to_string();
  let (_, end) = played(&Fake::new().says(&[line.as_bytes()], 1)).await;
  assert_eq!(failure(end), "Codex did not finish: Try again.");
}

#[test]
fn codex_takes_the_limit_of_a_model_back_by_the_one_that_ran() {
  listed(async |listed| {
    let after = async |said: &str, code: i32, asked: Option<&str>| {
      let fake = Fake::new().says(&[said.as_bytes()], code);
      let turn = Turn {
        model: asked.map(Into::into),
        ..turn(fake.folder.path())
      };
      listed.after("codex", fake.agent(), turn).await.1
    };
    let at_limit = ONE_MODEL_AT_LIMIT.replace("at 8:54 PM", "at Dec 25th, 2099 8:54 PM");
    let used_up = [Some("GPT-Other".to_owned())];
    for (first, then) in [(None, Some("one")), (Some("one"), None)] {
      assert_eq!(after(&at_limit, 1, first).await, used_up);
      assert_eq!(after(TWO_CALLS, 0, Some("two")).await, used_up);
      assert_eq!(after(TWO_CALLS, 0, then).await, []);

      assert_eq!(after(&at_limit, 1, first).await, used_up);
      assert_eq!(after(&at_limit, 1, then).await, used_up);
      assert_eq!(after(TWO_CALLS, 0, first).await, []);
    }

    let shortening = AT_LIMIT_WHILE_SHORTENING
      .replace("GPT-Other", "TWO")
      .replace("2026", "2099");
    let used_up = [Some("TWO".to_owned())];
    assert_eq!(after(&shortening, 1, None).await, used_up);
    assert_eq!(after(TWO_CALLS, 0, None).await, used_up);
    assert_eq!(after(TWO_CALLS, 0, Some("two")).await, []);
  });
}

fn on_the_wall(time: &str) -> SystemTime {
  let time: DateTime = time.parse().unwrap();
  let time = time.to_zoned_datetime(TimeZone::system()).unwrap();
  time.timestamp().try_into().unwrap()
}

#[tokio::test]
async fn codex_tells_a_limit_from_another_failure() {
  for (sentence, is_limit) in [
    (
      "You\u{2019}ve hit your usage limit. To get more access now, send a request to your admin or try again later.",
      true,
    ),
    ("Your workspace is out of credits. Add credits to continue.", true),
    (
      "You hit your spend cap set in your workspace. Increase your spend cap to continue.",
      true,
    ),
    ("Quota exceeded. Check your plan and billing details.", true),
    ("Your API project has reached its spend limit.", true),
    (
      "To use Codex with your ChatGPT plan, upgrade to Plus: https://chatgpt.com/explore/plus.",
      false,
    ),
    ("exceeded retry limit, last status: 429 Too Many Requests", false),
  ] {
    let line = json!({"type": "turn.failed", "error": {"message": sentence}}).to_string();
    let (_, end) = played(&Fake::new().says(&[line.as_bytes()], 1)).await;
    match end {
      End::Failed(AgentError::AtLimit {
        model: None,
        until: None,
        ..
      }) if is_limit => {}
      End::Failed(AgentError::Failed(told)) if !is_limit => assert!(told.sentence.ends_with(sentence), "{told}"),
      end => panic!("{sentence}: {end:?}"),
    }
  }
}

/// Like the real app server it ends when nobody can write to it any more.
const APP_SERVER: &str = r#"
$PID | Set-Content "$PSScriptRoot\process.txt"
$in = [IO.StreamReader]::new([Console]::OpenStandardInput())
1..3 | % { $in.ReadLine() } | Set-Content "$PSScriptRoot\asked.txt"
Get-Content "$PSScriptRoot\begins.txt" | % { [Console]::Out.WriteLine($_) }
$more = $in.ReadLineAsync()
while (-not (Test-Path "$PSScriptRoot\browser.txt")) {
  if ($more.IsCompleted) { exit 7 }
  Start-Sleep -Milliseconds 20
}
Get-Content "$PSScriptRoot\ends.txt" | % { [Console]::Out.WriteLine($_) }
[void]$more.Wait(60000)
"#;

const IN_SH: &str = r#"
all "$@" >"$here/app-server-arguments.txt"
echo $$ >"$here/process.txt"
for one in 1 2 3; do read -r line; printf '%s\n' "$line"; done >"$here/asked.txt"
cat "$here/begins.txt"
echo
exec 3<&0
{ cat <&3 >"$here/more.txt"; echo >"$here/over.txt"; } &
until [ -e "$here/browser.txt" ]; do
  [ -e "$here/over.txt" ] && exit 7
  sleep 0.02
done
cat "$here/ends.txt"
echo
wait
"#;

fn app_server(begins: &str, ends: &str) -> Fake {
  Fake::new()
    .with_program(
      "app-server",
      here(
        "@echo %*>\"%~dp0app-server-arguments.txt\"\r\n\
         @powershell -NoProfile -ExecutionPolicy Bypass -File \"%~dp0app-server.ps1\"\r\n",
        IN_SH,
      ),
    )
    .with("app-server.ps1", APP_SERVER)
    .with("begins.txt", begins)
    .with("ends.txt", ends)
}

fn recorded() -> (String, &'static str) {
  let lines: Vec<_> = SIGN_IN.lines().collect();
  let [begins @ .., refused] = &lines[..] else {
    panic!("nothing was recorded")
  };
  (begins.join("\n"), refused)
}

fn browser(fake: &Fake, fault: Option<&'static str>) -> (Browser, std_mpsc::Receiver<String>) {
  let (seen, addresses) = std_mpsc::channel();
  let file = fake.file("browser.txt");
  let browser = Browser::new(move |address| {
    seen.send(address.to_owned()).unwrap();
    std::fs::write(&file, "")?;
    fault.map_or(Ok(()), |fault| Err(io::Error::other(fault)))
  });
  (browser, addresses)
}

#[tokio::test]
async fn codex_signs_in_with_the_address_it_gives() {
  let (begins, refused) = recorded();
  let done = refused.replace("\"success\":false", "\"success\":true");
  let done = done.replace("\"Login server error: Sign-in failed: no thanks\"", "null");
  assert!(done.contains("\"success\":true,\"error\":null"), "{done}");
  let fake = app_server(&begins, &done);
  // Codex does not make this folder by itself.
  let home = fake.file("accounts/new");
  let (browser, addresses) = browser(&fake, None);
  let agent = fake.agent_of(&home).with_browser(browser);
  timeout(Duration::from_secs(60), agent.sign_in())
    .await
    .unwrap()
    .unwrap();
  assert!(home.is_dir());

  let seen: Vec<_> = addresses.try_iter().collect();
  assert_eq!(seen.len(), 1);
  assert!(
    seen[0].starts_with("https://auth.openai.com/oauth/authorize?") && seen[0].ends_with("&originator=harness"),
    "{seen:?}"
  );
  let asked = std::fs::read_to_string(fake.file("asked.txt")).unwrap();
  let asked: Vec<Value> = asked.lines().map(|line| serde_json::from_str(line).unwrap()).collect();
  let methods: Vec<_> = asked.iter().map(|asked| &asked["method"]).collect();
  assert_eq!(methods, ["initialize", "initialized", "account/login/start"]);
  assert_eq!(asked[2]["params"], json!({"type": "chatgpt"}));
  let arguments = std::fs::read_to_string(fake.file("app-server-arguments.txt")).unwrap();
  for expected in [
    "cli_auth_credentials_store='file'",
    "analytics.enabled=false",
    "--disable plugins ",
  ] {
    assert!(arguments.contains(expected), "{expected}: {arguments}");
  }
  ends(&fake).await;
}

async fn ends(fake: &Fake) {
  let process = std::fs::read_to_string(fake.file("process.txt")).unwrap();
  let deadline = Instant::now() + Duration::from_secs(10);
  while is_running(process.trim()) {
    assert!(Instant::now() < deadline, "it is still running");
    sleep(Duration::from_millis(50)).await;
  }
}

#[tokio::test]
async fn codex_says_why_it_could_not_sign_in() {
  let (begins, refused) = recorded();
  let sign_in = async |begins: &str, refused: &str, fault: Option<&'static str>| {
    let fake = app_server(begins, refused);
    let (browser, addresses) = browser(&fake, fault);
    let agent = fake.agent_of(fake.folder.path()).with_browser(browser);
    let error = timeout(Duration::from_secs(60), agent.sign_in())
      .await
      .unwrap()
      .unwrap_err();
    ends(&fake).await;
    (error.to_string(), addresses.try_iter().count())
  };
  let (said, _) = sign_in(&begins, refused, None).await;
  assert_eq!(
    said,
    "Codex could not sign in: Login server error: Sign-in failed: no thanks"
  );
  let without_a_reason = refused.replace("no thanks", "access_denied");
  let (said, _) = sign_in(&begins, &without_a_reason, None).await;
  assert_eq!(said, "You refused the sign-in to Codex.");
  let (said, _) = sign_in(&begins, refused, Some("there is none")).await;
  assert_eq!(
    said,
    "Codex could not sign in: the browser did not open (there is none)."
  );

  let other = begins.replace("https://auth.openai.com/", "file://somewhere/");
  assert_ne!(other, begins);
  let (said, shown) = sign_in(&other, refused, None).await;
  assert_eq!(
    (said.as_str(), shown),
    (
      "Codex could not sign in: the browser did not open (only addresses that begin with `https://` are opened).",
      0
    )
  );
  let busy = r#"{"id":2,"error":{"code":-32603,"message":"the port is taken"}}"#;
  let (said, shown) = sign_in(busy, refused, None).await;
  assert_eq!(
    (said.as_str(), shown),
    ("Codex could not sign in: the port is taken", 0)
  );

  let fake = Fake::new().with_program("app-server", "echo Error: no such command 1>&2\nexit 2\n");
  let agent = fake
    .agent_of(fake.folder.path())
    .with_browser(Browser::new(|_| panic!("there is no address")));
  let said = agent.sign_in().await.unwrap_err().to_string();
  assert_eq!(said, "Codex could not sign in: no such command");
}

#[tokio::test]
async fn codex_signs_nobody_in_without_a_browser() {
  let (begins, refused) = recorded();
  let fake = app_server(&begins, refused);
  let ended = timeout(Duration::from_secs(60), fake.agent_of(fake.folder.path()).sign_in()).await;
  assert_eq!(
    ended.unwrap().unwrap_err().to_string(),
    "Codex could not sign in: the browser did not open (there is no window to show the page in)."
  );
  ends(&fake).await;
}

#[tokio::test]
async fn codex_ends_when_signing_in_is_given_up() {
  let (begins, refused) = recorded();
  let fake = app_server(&begins, refused);
  let (seen, mut addresses) = mpsc::unbounded_channel();
  let agent = fake
    .agent_of(fake.folder.path())
    .with_browser(Browser::new(move |address| {
      seen.send(address.to_owned()).unwrap();
      Ok(())
    }));
  tokio::select! {
    done = agent.sign_in() => panic!("it did not wait: {done:?}"),
    address = timeout(Duration::from_secs(60), addresses.recv()) => assert!(address.unwrap().is_some()),
  }
  ends(&fake).await;
}

#[tokio::test]
async fn codex_at_another_address_has_a_key_and_no_sign_in() {
  let endpoint = Endpoint {
    url: "http://127.0.0.1:1".into(),
    key: Secret::new("made-up"),
  };
  let fake = Fake::new().with("login.txt", "Not logged in\n");
  let agent = fake
    .agent()
    .with_endpoint(endpoint)
    .with_browser(Browser::new(|_| panic!("it opened the browser")));
  assert_eq!(agent.standing().await.unwrap(), standing(None, None));
  assert_eq!(agent.models().await.unwrap().len(), 2);
  assert!(agent.sign_in().await.unwrap_err().to_string().contains("no sign-in"));
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_says_who_is_signed_in() {
  let folder = tempfile::tempdir().unwrap();
  let agent = Codex::new(Some(folder.path().into()), folder.path());
  std::fs::write(
    folder.path().join("config.toml"),
    "cli_auth_credentials_store = 'keyring'",
  )
  .unwrap();
  let error = agent.standing().await.unwrap_err();
  assert!(is_signed_out(&error), "{error}");

  let file = folder.path().join("auth.json");
  std::fs::write(&file, auth(claims("plus"))).unwrap();
  let look = agent.look().await;
  let version = look.version.unwrap();
  assert!(version.starts_with(|first: char| first.is_ascii_digit()), "{version}");
  let found = look.standing.unwrap();
  assert_eq!(found, standing(Some("somebody@example.com"), Some("Plus")));

  let key = json!({"auth_mode": "apikey", "OPENAI_API_KEY": "sk-proj-madeup1234567890"});
  std::fs::write(&file, key.to_string()).unwrap();
  let found = agent.standing().await.unwrap();
  assert_eq!(found, standing(Some("API key sk-proj-***67890"), None));

  let agent = Codex::new(Some(folder.path().join("not-there")), folder.path());
  let error = agent.standing().await.unwrap_err();
  assert!(is_signed_out(&error), "{error}");
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_lists_its_models() {
  let live = Live::new([Say::text("Done.")], []).await;
  let models = live.agent().models().await.unwrap();
  let listed = listed_models();
  for model in &models {
    let said = listed.iter().find(|said| said["slug"] == *model.id).unwrap();
    assert_eq!(said["visibility"], "list", "{model:?}");
    assert_eq!(said["display_name"], *model.name);
    assert!(model.context_window > Some(100_000), "{model:?}");
    assert!(model.efforts.iter().any(|effort| effort == "medium"), "{model:?}");
    assert!(!model.efforts.iter().any(|effort| effort == "ultra"), "{model:?}");
  }
  assert!(models.len() > 1, "{models:?}");
  // This Codex runs without our settings. Nobody listens at the proxy, so nothing leaves this computer.
  let ran = tokio::process::Command::new(find("codex").unwrap())
    .args([
      "exec",
      "--ephemeral",
      "--ignore-user-config",
      "--ignore-rules",
      "--skip-git-repo-check",
      "-C",
    ])
    .arg(live.project())
    .args(OFF.split_whitespace().flat_map(|feature| ["--disable", feature]))
    .args(["-c", "analytics.enabled=false", "-c", "model_provider='x'", "-c"])
    .arg(format!(
      "model_providers.x={{name='x',base_url='{}/v1',wire_api='responses'}}",
      live.model.url
    ))
    .arg("Hello")
    .env("CODEX_HOME", live.home())
    .env("HTTPS_PROXY", "http://127.0.0.1:9")
    .env("HTTP_PROXY", "http://127.0.0.1:9")
    .env("NO_PROXY", "127.0.0.1")
    .stdin(std::process::Stdio::null())
    .kill_on_drop(true)
    .output();
  let ran = timeout(Duration::from_secs(60), ran).await.unwrap().unwrap();
  assert!(ran.status.success(), "{}", String::from_utf8_lossy(&ran.stderr));
  assert_eq!(live.model.asked()[0].body["model"], *models[0].id);
}

#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_is_at_its_limit() {
  let refusal = |error: Value| Say::Raw {
    status: 429,
    headers: vec![("content-type", "application/json".into())],
    pieces: vec![json!({"error": error}).to_string().into_bytes()],
  };
  // Once on another day, which Codex says in another way than a time of today.
  let now = SystemTime::now()
    .duration_since(SystemTime::UNIX_EPOCH)
    .unwrap()
    .as_secs();
  for ahead in [90, 3 * 24 * 60 * 60] {
    let again = now + ahead;
    let used_up = json!({"type": "usage_limit_reached", "plan_type": "plus", "resets_at": again});
    let live = Live::new([refusal(used_up)], []).await;
    let (_, end) = run(live.agent(), turn(&live.project())).await;
    let End::Failed(AgentError::AtLimit { until: Some(until), .. }) = end else {
      panic!("{end:?}")
    };
    // Codex leaves out the seconds.
    let until = until.duration_since(SystemTime::UNIX_EPOCH).unwrap().as_secs();
    assert!((again - 59..=again).contains(&until), "{until} instead of {again}");
  }
  let live = Live::new([refusal(json!({"type": "insufficient_quota"}))], []).await;
  let (_, end) = run(live.agent(), turn(&live.project())).await;
  assert!(
    matches!(end, End::Failed(AgentError::AtLimit { until: None, .. })),
    "{end:?}"
  );
}

/// In one test, because Codex waits for the browser on a port that is always the same. The browser is this test, and
/// it refuses, so that nobody at OpenAI is asked.
#[tokio::test]
#[ignore = "runs the installed Codex"]
async fn live_codex_waits_for_the_browser_and_can_be_given_up() {
  let home = tempfile::tempdir().unwrap();
  let refuse = |address: &str| {
    let address = url::Url::parse(address).unwrap();
    let find = |name| {
      address
        .query_pairs()
        .find(|(found, _)| found == name)
        .unwrap()
        .1
        .into_owned()
    };
    let back = url::Url::parse(&find("redirect_uri")).unwrap();
    let mut stream = std::net::TcpStream::connect(("127.0.0.1", back.port().unwrap()))?;
    let query = format!(
      "error=access_denied&error_description=no-thanks&state={}",
      find("state")
    );
    io::Write::write_all(
      &mut stream,
      format!(
        "GET {}?{query} HTTP/1.1\r\nHost: localhost\r\nConnection: close\r\n\r\n",
        back.path()
      )
      .as_bytes(),
    )?;
    io::Read::read_to_end(&mut stream, &mut Vec::new()).map(drop)
  };
  let agent = Codex::new(Some(home.path().into()), home.path()).with_browser(Browser::new(refuse));
  let error = timeout(Duration::from_secs(60), agent.sign_in())
    .await
    .unwrap()
    .unwrap_err();
  assert!(error.to_string().ends_with("Sign-in failed: no-thanks"), "{error}");
  assert!(!home.path().join("auth.json").exists());

  let (seen, mut ports) = mpsc::unbounded_channel();
  let agent = Codex::new(Some(home.path().into()), home.path()).with_browser(Browser::new(move |address| {
    let address = url::Url::parse(address).unwrap();
    let back = address
      .query_pairs()
      .find(|(name, _)| name == "redirect_uri")
      .unwrap()
      .1;
    seen.send(url::Url::parse(&back).unwrap().port().unwrap()).unwrap();
    Ok(())
  }));
  let port = tokio::select! {
    done = agent.sign_in() => panic!("it did not wait: {done:?}"),
    port = timeout(Duration::from_secs(60), ports.recv()) => port.unwrap().unwrap(),
  };
  let deadline = Instant::now() + Duration::from_secs(10);
  while tokio::net::TcpStream::connect(("127.0.0.1", port)).await.is_ok() {
    assert!(Instant::now() < deadline, "it still waits for the browser");
    sleep(Duration::from_millis(50)).await;
  }
}
