use std::sync::atomic::Ordering;
use std::time::{Duration, Instant};

use axum::http::HeaderValue;
use simpleharness_core::tools::Toolbox;
use simpleharness_core::tools::approval::Mode;
use tokio::time::sleep;

use super::{Chat, call, goto, html, inner, json, serve, shown, succeeds};
use crate::web::Site;

async fn with_sign_in() -> Site {
  serve(|path, _| {
    let who = "document.cookie || 'nobody'";
    let mut page = html(format!(
      "<title>Shop</title><body style='height: 5000px'><p id=who></p><input id=note>
       <script>who.textContent = 'Here is ' + ({who}) + ', ' + (localStorage.note ?? 'no note');</script>"
    ));
    if path == "/sign-in" {
      let cookie = HeaderValue::from_static("name=ada; Path=/");
      page.headers_mut().insert("set-cookie", cookie);
    }
    page
  })
  .await
}

const LOOK: &str = "show(await page.look());";

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_keeps_a_page_for_whoever_opened_it_and_for_nobody_else() {
  let site = with_sign_in().await;
  let chat = Chat::new(Mode::Write);
  let start = goto(&site, "/sign-in")
    + "await page.fill('#note', 'half a word'); await page.mouse.wheel(0, 700);
       await page.evaluate(() => { localStorage.note = 'a note'; });";
  chat.run(&start).await;
  let on = chat
    .shows(&format!(
      "{LOOK} show(await page.evaluate(() => [scrollY, note.value, document.cookie]));"
    ))
    .await;
  assert!(on.contains("= \"half a word\""), "{on}");
  assert_eq!(
    shown(&on).rsplit_once("\n\n").unwrap().1,
    "[\n  700,\n  \"half a word\",\n  \"name=ada\"\n]"
  );
  let again = chat.shows(&(goto(&site, "/") + LOOK)).await;
  assert!(again.starts_with("Here is name=ada, a note\n"), "{again}");

  let own = format!(
    "const other = await browser.newPage(); await other.goto('{}'); show(await other.look());",
    site.url("/")
  );
  let other_page = chat.shows(&own).await;
  assert!(other_page.starts_with("Here is nobody, no note\n"), "{other_page}");
  assert!(
    other_page.contains("\n\nPage 1 is at ") && other_page.contains("\n\nPage 2 is at "),
    "{other_page}"
  );

  let helper = |code: String| chat.helper.call("Codex", call("browser", json!({"code": code})));
  let empty = helper(LOOK.into()).await;
  assert!(
    empty.failed && empty.text.contains("The page is empty still."),
    "{}",
    empty.text
  );
  let its = inner(&succeeds(helper(goto(&site, "/") + LOOK).await));
  assert!(its.starts_with("Here is nobody, no note\n"), "{its}");
  let another = Chat::new(Mode::Write);
  let its = another.shows(&(goto(&site, "/") + LOOK)).await;
  assert!(its.starts_with("Here is nobody, no note\n"), "{its}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_closes_what_nobody_uses_once_the_chat_rests_and_says_so() {
  let site = with_sign_in().await;
  let idle = Duration::from_secs(2);
  let chat = Chat::with(Mode::Write, idle, |_| {});
  chat.works.store(true, Ordering::Relaxed);
  chat.run(&goto(&site, "/sign-in")).await;
  let began = Instant::now();
  while began.elapsed() < idle * 2 {
    sleep(idle / 10).await;
  }
  let still = chat.shows(LOOK).await;
  assert!(still.starts_with("Here is "), "the chat works: {still}");

  chat.works.store(false, Ordering::Relaxed);
  let mut gone = None;
  for _ in 0..10 {
    sleep(idle * 3 / 2).await;
    let answer = chat.run(LOOK).await;
    if answer.failed {
      gone = Some(answer.text);
      break;
    }
  }
  let gone = gone.expect("it is closed at last");
  let why =
    "What was open before is gone, for nobody had used it for some minutes. The script began with an empty page.";
  assert!(gone.contains(why), "{gone}");
  let anew = chat.shows(&(goto(&site, "/") + LOOK)).await;
  assert!(anew.starts_with("Here is nobody, no note\n"), "{anew}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_is_used_by_two_agents_of_a_chat_at_once() {
  let site = with_sign_in().await;
  let chat = Chat::new(Mode::Write);
  let count = |name: &str| {
    goto(&site, "/")
      + &format!(
        "for (let time = 0; time < 5; time++) {{
           await page.fill('#note', '{name}' + time);
           const now = await page.evaluate(() => note.value);
           if (now !== '{name}' + time) throw new Error(now);
         }}
         show(await page.evaluate(() => note.value));"
      )
  };
  let (one, two) = (count("one"), count("two"));
  let helper = chat.helper.call("Codex", call("browser", json!({"code": two})));
  let (first, second, third) = tokio::join!(chat.run(&one), chat.run(&one), helper);
  for (answer, last) in [(first, "one4"), (second, "one4"), (third, "two4")] {
    assert_eq!(shown(&inner(&succeeds(answer))), last);
  }
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_has_a_few_pages_at_a_time() {
  let site = with_sign_in().await;
  let chat = Chat::new(Mode::Write);
  let many = chat.fails("for (;;) await browser.newPage();").await;
  assert!(many.contains("There are 5 pages already"), "{many}");
  let closed = chat
    .shows(&format!(
      "for (const one of browser.pages().slice(1)) await one.close(); show(browser.pages().length);
       {} const kept = page; await page.close();
       try {{ await kept.look(); }} catch (error) {{ show(error.message); }}
       show(browser.pages().length);",
      goto(&site, "/")
    ))
    .await;
  assert_eq!(
    closed,
    "1\n\nThat page is closed. `browser.pages()` and `browser.shown()` have those that are open.\n\n0"
  );
  let anew = chat.shows(&(goto(&site, "/") + LOOK)).await;
  assert!(anew.starts_with("Here is nobody"), "{anew}");
}
