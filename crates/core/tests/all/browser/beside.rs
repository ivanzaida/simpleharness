use std::time::Duration;

use simpleharness_core::question::Question;
use simpleharness_core::tools::approval::Mode;
use simpleharness_core::tools::{ToolAnswer, Toolbox};
use simpleharness_link::messages::News;
use simpleharness_link::pages::{AllowedPage, Does, On, PageAnswer, Problem, Said, Shot, Within};
use simpleharness_link::turn::Image;
use tokio::time::sleep;

use super::played::{Played, soon, there};
use super::{Chat, call, goto, html, inner, json, serve};
use crate::support::project::{refused, succeeds};

const SOON: Duration = Duration::from_secs(4);

fn text(address: &str, text: &str) -> PageAnswer {
  Ok(Said::Text {
    page: there(3, address),
    text: text.into(),
  })
}

async fn along<T>(chat: &Chat, code: &str, window: impl Future<Output = T>) -> (ToolAnswer, T) {
  let call = chat.door.call("Codex", call("browser", json!({"code": code})));
  soon(async { tokio::join!(call, window) }).await
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_uses_hidden_pages_and_those_beside_the_chat_in_one_script() {
  let site = serve(|_, _| html("<title>Hidden</title><p>out of sight")).await;
  let here = site.url("/");
  let mut chat = Chat::new(Mode::Write);
  let mut window = Played::opens(&chat.windows).await;
  let code = goto(&site, "/")
    + &format!(
      "show(await page.look());
       const shown = await browser.show('{here}');
       show(await shown.look());
       await shown.click('text=Save');
       try {{ await shown.evaluate(() => document.cookie); }} catch (error) {{ show(error.message); }}
       show(await shown.ask('Please sign in.'));
       await shown.screenshot();
       show(await shown.problems());
       show(await browser.shown(), browser.pages().length);"
    );
  let questions = &mut chat.questions;
  let call = chat.door.call("Codex", call("browser", json!({"code": code})));
  let plays = async {
    window.opens_page(there(3, &here)).await;
    let look = window.is_asked().await;
    let page = AllowedPage {
      number: 3,
      site: here.trim_end_matches('/').into(),
    };
    assert_eq!((look.does, look.page), (Does::Look { of: None }, Some(page)));
    window.says(look.call, text(&here, "[1] button \"Save\"")).await;
    let click = window.is_asked().await;
    let save = Does::Click {
      on: On::Text("Save".into()),
      twice: false,
      within: None,
    };
    assert_eq!(click.does, save, "no script has reached the window");
    let mut now = there(3, &here);
    now.problems.push(Problem {
      number: 1,
      site: here.trim_end_matches('/').into(),
      text: "Uncaught: a is null".into(),
    });
    window.says(click.call, Ok(Said::Done(now.clone()))).await;
    let ask = window.is_asked().await.call;
    window.waits(ask, true).await;
    let Some(Question::InPage(asked)) = questions.recv().await else {
      panic!("it is another question")
    };
    assert_eq!(asked.what.call, ask);
    asked.answer(true);
    assert_eq!(window.hears().await, News::LeavePage(ask));
    let picture = window.is_asked().await;
    assert_eq!(picture.does, Does::Picture(Shot::InSight));
    let mut png = std::io::Cursor::new(Vec::new());
    let blank = image::DynamicImage::new_luma8(30, 20);
    blank.write_to(&mut png, image::ImageFormat::Png).unwrap();
    let picture_of = Said::Picture {
      page: there(3, &here),
      picture: Image {
        media_type: "image/png".into(),
        bytes: png.into_inner().into(),
      },
      is_cut: false,
    };
    window.says(picture.call, Ok(picture_of)).await;
    let problems = window.is_asked().await.call;
    window.says(problems, Ok(Said::Done(now.clone()))).await;
    let list = window.is_asked().await;
    assert_eq!(list.does, Does::List);
    window.says(list.call, Ok(Said::Pages(vec![now]))).await;
  };
  let (answer, ()) = soon(async { tokio::join!(call, plays) }).await;
  assert_eq!(answer.images.len(), 1);
  let text = succeeds(answer);
  assert!(
    text.starts_with("What stands between the two lines with "),
    "all of it comes from a page: {text}"
  );
  let expected = format!(
    "out of sight\n\n[1] button \"Save\"\n\nThere is no `shown.evaluate` here. No script of yours runs in a page \
     that the user sees. Open the same address with `page.goto`, and take `page.evaluate`. `shown` has `goto`, \
     `goBack`, `goForward`, `look`, `click`, `fill`, `press`, `selectOption`, `waitForSelector`, `problems`, `ask`, `close`, \
     `waitForURL`, `screenshot`, `mouse`.\n\n\
     true\n\n[Image 1: a PNG image of 30 x 20 pixels]\n\n[\n  \"Uncaught: a is null\"\n]\n\n[\n  {{\n    \"address\": \
     \"{here}\",\n    \"title\": \"Ferry times\"\n  }}\n]\n\n1\n\nThe page is at {here}\nTitle: Hidden\n\nThe page beside \
     the chat is at {here}\nTitle: Ferry times\nThe user has had it to themselves meanwhile, so it may be otherwise than when \
     you last looked."
  );
  assert_eq!(inner(&text), expected);
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_goes_back_and_to_an_address_beside_the_chat() {
  let chat = Chat::new(Mode::Write);
  let mut window = Played::opens(&chat.windows).await;
  let code = "const shown = await browser.show('http://localhost:8080/');
    await shown.goto('/settings');
    await shown.goBack();
    await shown.goForward({ timeout: 20000 });
    try { await shown.press('Alt+ArrowLeft'); } catch (error) { show(error.message); }";
  let (answer, ()) = along(&chat, code, async {
    window.opens_page(there(3, "http://localhost:8080/")).await;
    for (does, leads_to) in [
      (
        Does::GoTo {
          address: "/settings".into(),
          within: None,
        },
        "http://localhost:8080/settings",
      ),
      (Does::GoBack { within: None }, "http://localhost:8080/"),
      (
        Does::GoForward {
          within: Some(Within::new(20_000)),
        },
        "http://localhost:8080/settings",
      ),
    ] {
      let asked = window.is_asked().await;
      assert_eq!(asked.does, does);
      window.says(asked.call, Ok(Said::Done(there(3, leads_to)))).await;
    }
  })
  .await;
  let said = inner(&succeeds(answer));
  assert!(said.contains("Take `shown.goBack()`."), "{said}");
  assert!(said.contains("is at http://localhost:8080/settings"), "{said}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_ends_a_script_whose_window_does_not_answer() {
  let limit = Duration::from_secs(3);
  let chat = Chat::with_limit(Mode::Write, Duration::from_secs(300), limit, |_| {});
  let mut window = Played::opens(&chat.windows).await;
  let code = "const shown = await browser.show('http://localhost:8080/');\nawait shown.click(12);";
  let (answer, call) = along(&chat, code, async {
    window.opens_page(there(3, "http://localhost:8080/")).await;
    window.is_asked().await.call
  })
  .await;
  assert_eq!(window.hears().await, News::LeavePage(call));
  let said = answer.text.clone();
  refused(
    answer,
    "The script was stopped at line 2, `await shown.click(12);`: it has 3 seconds, and they were over.",
  );
  assert!(
    said.ends_with(
      "\n\nThe window had not answered yet while `click` ran. It isn't known whether that was still done, so do not simply \
       repeat it."
    ),
    "{said}"
  );

  let mut chat = chat;
  let questions = &mut chat.questions;
  let code =
    "const [shown] = await browser.shown();\nawait shown.click(12);\nshow(await shown.ask('Please sign in.'));";
  let call = chat.door.call("Codex", call_of(code));
  let plays = async {
    let list = window.is_asked().await.call;
    let page = there(3, "http://localhost:8080/");
    window.says(list, Ok(Said::Pages(vec![page.clone()]))).await;
    let click = window.is_asked().await.call;
    window.waits(click, true).await;
    sleep(SOON).await;
    window.waits(click, false).await;
    window.says(click, Ok(Said::Done(page))).await;
    let ask = window.is_asked().await.call;
    window.waits(ask, true).await;
    let Some(Question::InPage(asked)) = questions.recv().await else {
      panic!("it is another question")
    };
    sleep(SOON).await;
    asked.answer(false);
  };
  let (answer, ()) = soon(async { tokio::join!(call, plays) }).await;
  let said = inner(&succeeds(answer));
  assert_eq!(
    said,
    "false\n\nThe page beside the chat was at http://localhost:8080/ before the user had it to themselves. `look()` says \
     how it is now."
  );
}

fn call_of(code: &str) -> simpleharness_core::tools::ToolCall {
  call("browser", json!({"code": code}))
}
