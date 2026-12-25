use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};
use std::process::Command;
use std::time::{Duration, Instant};

use axum::body::Body;
use futures_util::stream;
use simpleharness_core::tools::approval::Mode;
use tokio::net::TcpListener;
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_SUSPEND_RESUME};

use super::{Chat, answered, call, goto, html, json, serve, shown};
use crate::support::project::{refused, succeeds};
use crate::web::Site;

fn after(milliseconds: u64, text: &'static str) -> Body {
  Body::from_stream(stream::once(async move {
    tokio::time::sleep(Duration::from_millis(milliseconds)).await;
    Ok::<_, std::io::Error>(text)
  }))
}

async fn harmful() -> Site {
  serve(|path, _| {
    let silent = || Body::from_stream(stream::pending::<Result<String, std::io::Error>>());
    let used = |more: &str| {
      html(format!(
        "<title>Used</title><button onclick='n.textContent++'>More</button><p id=n>0</p><input>
         <button onclick=\"fetch('/late').then((late) => late.text()).then((late) => got.textContent = late)\">Load</button>
         <p id=got></p>{more}"
      ))
    };
    match path {
      "/used" => used(""),
      "/restless" => used("<img src='/picture'>"),
      "/polls" => used("<script>(async () => { for (;;) await (await fetch('/news')).text(); })()</script>"),
      "/news" => answered(200, "text/plain", after(1_000, "news")),
      "/late" => answered(200, "text/plain", after(700, "late")),
      "/leaves" => html("<title>Leaves</title><script>setTimeout(() => (location = '/built'), 1500)</script>"),
      "/built" => html("<title>Built</title><main></main><script src='/slow.js'></script>"),
      "/slow.js" => answered(
        200,
        "text/javascript",
        after(1_000, "document.querySelector('main').textContent = 'built at last';"),
      ),
      "/silent" => answered(200, "text/html", silent()),
      "/picture" => answered(200, "image/png", silent()),
      "/slow" => html("<title>Slow</title><p>words<img src=/picture>"),
      "/loop" => html("<title>Loop</title><p>words<script>setTimeout(() => { for (;;); }, 200)</script>"),
      "/waits" => html(
        "<title>Waits</title><button onclick=\"const asks = new XMLHttpRequest(); asks.open('GET', '/silent', false);
         asks.send()\">Ask</button>",
      ),
      "/click" => html("<title>Click</title><button onclick='for (;;);'>Loop</button>"),
      "/windows" => html(
        "<title>Windows</title><button onclick='setInterval(() => window.open(\"/\"), 5)'>Many</button><p id=n>0</p>
         <script>setInterval(() => n.textContent++, 100)</script>",
      ),
      "/memory" => html(
        "<title>Memory</title><button onclick='const all = []; for (;;) all.push(Array(1e6).fill(1.5));'>Eat</button>",
      ),
      "/dialogs" => html("<title>Dialogs</title><button onclick='for (let i = 0; i < 40; i++) alert(1)'>Say</button>"),
      _ => html("<title>Good</title><p>good"),
    }
  })
  .await
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_a_page_that_never_ends_ends_with_a_sentence() {
  let site = harmful().await;
  let chat = Chat::new(Mode::Write);
  let deaf = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let good = goto(&site, "/") + "show(await page.look());";
  for (code, said) in [
    (
      format!(
        "await page.goto('http://127.0.0.1:{}', {{ timeout: 1500 }});",
        deaf.local_addr().unwrap().port()
      ),
      "`127.0.0.1` took more than 1.5 seconds to answer.",
    ),
    (
      goto(&site, "/loop") + "await page.waitForTimeout(400); show(await page.look());",
      "A script of the page works without end, so the page answers nothing.",
    ),
    (
      goto(&site, "/click") + "await page.click('text=Loop'); show(await page.look());",
      "A script of the page works without end",
    ),
    (
      goto(&site, "/waits") + "await page.click('text=Ask'); show(await page.look());",
      "The page has not answered for 25 seconds, so what it was doing was stopped.",
    ),
    (
      goto(&site, "/") + "await page.evaluate(() => { for (;;); });",
      "The function did not end within 10 seconds, so it was stopped.",
    ),
    (
      goto(&site, "/memory") + "await page.click('text=Eat'); await page.look();",
      "The page broke: it needed more memory than a page may have here",
    ),
  ] {
    let began = Instant::now();
    let answer = chat.fails(&code).await;
    assert!(answer.contains(said), "{code}\n{answer}");
    let took = began.elapsed();
    assert!(took < Duration::from_secs(50), "{code} took {took:?}");
    assert_eq!(shown(&chat.shows(&good).await), "good", "after {code}");
  }
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_goes_on_with_a_page_that_loads_long_or_asks_much() {
  let site = harmful().await;
  let chat = Chat::new(Mode::Write);
  let slow = chat.shows(&(goto(&site, "/slow") + "show(await page.look());")).await;
  assert_eq!(shown(&slow), "words");
  assert!(slow.contains("/slow, and is still loading\n"), "{slow}");
  let silent = chat.shows(&(goto(&site, "/silent") + "show(await page.look());")).await;
  assert!(silent.contains("/silent, and is still loading"), "{silent}");
  let deaf = TcpListener::bind("127.0.0.1:0").await.unwrap();
  let deaf = format!("http://{}/", deaf.local_addr().unwrap());
  let leaves = format!("await page.evaluate(to => {{ location.href = to; }}, '{deaf}'); show('went');");
  let leaves = chat.shows(&(goto(&site, "/") + &leaves)).await;
  let there = format!(
    "The page is at {}, and on its way to {deaf}, where nothing has answered yet",
    site.url("/")
  );
  assert!(leaves.contains(&there), "{leaves}");
  let looks = chat.fails("show(await page.look());").await;
  assert!(
    looks.contains("The page is on its way to another address, where nothing has answered yet."),
    "{looks}"
  );
  let windows = goto(&site, "/windows")
    + "await page.click('text=Many'); await page.waitForTimeout(1500); await page.click('text=Many');
       show(Number(await page.evaluate(() => n.textContent)) > 3);";
  let windows = chat.shows(&windows).await;
  assert_eq!(shown(&windows), "true");
  assert!(
    windows.contains("The page wanted a new window for \"http://127.0.0.1:"),
    "{windows}"
  );
  assert!(windows.contains(" times)"), "{windows}");
  let dialogs = chat
    .shows(&(goto(&site, "/dialogs") + "await page.click('text=Say'); show(1);"))
    .await;
  assert!(dialogs.contains("The page said in a dialog: \"1\" ("), "{dialogs}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_waits_only_once_for_what_never_ends() {
  let site = harmful().await;
  // Ten seconds for each would be more than the script has.
  let press = "for (let time = 0; time < 4; time++) await page.click('text=More');
    await page.fill('input', 'Ada'); await page.click('text=Load');
    show(await page.evaluate(() => [n.textContent, got.textContent].join()));";
  for path in ["/restless", "/polls"] {
    let chat = Chat::new(Mode::Write);
    let answer = chat.shows(&(goto(&site, path) + press)).await;
    assert_eq!(shown(&answer), "4,late", "{path}");
  }
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_waits_for_an_address_until_the_page_there_is_loaded() {
  let site = harmful().await;
  let chat = Chat::new(Mode::Write);
  let code = goto(&site, "/leaves") + "show(1); await page.waitForURL('**/built'); show(await page.look());";
  assert_eq!(shown(&chat.shows(&code).await), "1\n\nbuilt at last");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_stops_a_script_after_its_time() {
  let site = harmful().await;
  let waits = goto(&site, "/") + "show('before');\nawait new Promise(() => {});";
  let loops = goto(&site, "/") + "show('before');\nfor (;;);";
  let busy = goto(&site, "/") + "show('before');\nawait page.waitForTimeout(600000);";
  let began = Instant::now();
  let run = async |code: &str| {
    let chat = Chat::new(Mode::Write);
    let answer = chat.fails(code).await;
    let on = chat.shows("show(await page.look());").await;
    assert_eq!(shown(&on), "good");
    answer
  };
  let (waits, loops, busy) = tokio::join!(run(&waits), run(&loops), run(&busy));
  let took = began.elapsed();
  assert!(
    took > Duration::from_secs(59) && took < Duration::from_secs(120),
    "{took:?}"
  );
  for answer in [&waits, &loops, &busy] {
    assert!(answer.contains(": it has 60 seconds, and they were over."), "{answer}");
    assert!(answer.contains(" begins -----\nbefore\n\nThe page is at "), "{answer}");
  }
  assert!(
    busy.contains("The script was stopped at line 3, `await page.waitForTimeout(600000);`"),
    "{busy}"
  );
  let began = Instant::now();
  let closes = Chat::new(Mode::Write).fails("}); for (;;) {} (() => {").await;
  assert!(
    closes.starts_with("The script is no JavaScript, so nothing of it was run"),
    "{closes}"
  );
  assert!(began.elapsed() < Duration::from_secs(30));
}

/// `does` is for PowerShell, and gets each process of the browser of this chat as `$_`.
async fn with_each_process(chat: &Chat, does: &str) -> String {
  let folder = chat.profiles.path().to_owned();
  let each = format!(
    "Get-CimInstance Win32_Process -Filter \"Name='msedge.exe' or Name='chrome.exe'\" | \
     ? {{ $_.CommandLine -and $_.CommandLine.Contains($env:FOLDER) }} | % {{ {does} }}"
  );
  let done = tokio::task::spawn_blocking(move || {
    let mut shell = Command::new("powershell");
    shell
      .args(["-NoProfile", "-NonInteractive", "-Command", &each])
      .env("FOLDER", folder)
      .output()
  });
  String::from_utf8(done.await.unwrap().unwrap().stdout).unwrap()
}

async fn until_asked(site: &Site, path: &str) {
  while !site.asked().iter().any(|asked| asked == path) {
    tokio::time::sleep(Duration::from_millis(50)).await;
  }
}

#[link(name = "ntdll")]
unsafe extern "system" {
  fn NtSuspendProcess(process: HANDLE) -> i32;
  fn NtResumeProcess(process: HANDLE) -> i32;
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_a_computer_that_is_slow_is_not_taken_for_a_page_without_end() {
  const LONGER_THAN_A_LOOP_MAY_WORK: Duration = Duration::from_secs(12);
  let site = harmful().await;
  let chat = Chat::new(Mode::Write);
  let presses = goto(&site, "/used")
    + "const until = Date.now() + 18000; let times = 0;
       while (Date.now() < until) { await page.click('text=More'); times++; }
       show(times > 1 && times === Number(await page.evaluate(() => n.textContent)));";
  let gets_no_time = async {
    until_asked(&site, "/used").await;
    let processes = with_each_process(&chat, "$_.ProcessId").await;
    let processes: Vec<_> = processes
      .lines()
      .map(|id| {
        // SAFETY: without a borrow of anything. The handle is checked and closed when it is dropped.
        let process = unsafe { OpenProcess(PROCESS_SUSPEND_RESUME, 0, id.trim().parse().unwrap()) };
        assert!(!process.is_null(), "{id}");
        unsafe { OwnedHandle::from_raw_handle(process) }
      })
      .collect();
    assert!(processes.len() > 2, "the browser has several: {processes:?}");
    // SAFETY: the handles are open until the end of this.
    processes
      .iter()
      .for_each(|process| assert!(unsafe { NtSuspendProcess(process.as_raw_handle()) } >= 0));
    tokio::time::sleep(LONGER_THAN_A_LOOP_MAY_WORK).await;
    processes
      .iter()
      .for_each(|process| assert!(unsafe { NtResumeProcess(process.as_raw_handle()) } >= 0));
  };
  let (answer, ()) = tokio::join!(chat.shows(&presses), gets_no_time);
  assert_eq!(shown(&answer), "true", "{answer}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_that_is_ended_from_outside_is_told_and_starts_again() {
  let site = harmful().await;
  let chat = Chat::new(Mode::Write);
  let code = goto(&site, "/") + "show('before'); for (;;) await page.look();";
  let ends = async {
    until_asked(&site, "/").await;
    with_each_process(&chat, "Stop-Process -Id $_.ProcessId -Force").await
  };
  let (answer, _) = tokio::join!(chat.run(&code), ends);
  refused(answer, "The browser ended");
  let again = chat.run(&(goto(&site, "/") + "show(await page.look());")).await;
  let again = succeeds(again);
  assert!(again.contains("begins -----\ngood\n\nThe page is at "), "{again}");
  assert!(
    again.contains("What was open before is gone, for the browser itself has ended since."),
    "{again}"
  );
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_stop_ends_a_script_at_once() {
  use simpleharness_core::tools::Toolbox;
  let site = harmful().await;
  let chat = Chat::new(Mode::Write);
  for code in [
    goto(&site, "/") + "for (;;);",
    goto(&site, "/loop") + "for (;;) await page.look().catch(() => {});",
    format!("await page.goto('{}');", site.url("/silent")),
  ] {
    let before = site.asked().len();
    let mut work = chat.door.call("Codex", call("browser", json!({"code": code})));
    let reached = async {
      while site.asked().len() == before {
        tokio::time::sleep(Duration::from_millis(50)).await;
      }
      tokio::time::sleep(Duration::from_millis(500)).await;
    };
    tokio::select! {
      answer = &mut work => panic!("{}", answer.text),
      () = reached => {}
    }
    drop(work);
    let began = Instant::now();
    let next = chat.shows(&(goto(&site, "/") + "show(await page.look());")).await;
    assert_eq!(shown(&next), "good");
    let took = began.elapsed();
    // On a busy computer the browser alone can take ten seconds. Without the stop the script would have sixty.
    assert!(took < Duration::from_secs(40), "{code}: {took:?}");
  }
}
