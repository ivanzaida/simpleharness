use std::fs;
use std::io::Cursor;
use std::sync::Arc;

use image::ImageReader;
use simpleharness_core::tools::approval::Mode;

use super::{Chat, answered, goto, html, inner, serve, shown, succeeds};
use crate::web::Site;

fn sizes(images: &[simpleharness_core::tools::Image]) -> Vec<(u32, u32)> {
  let size = |image: &simpleharness_core::tools::Image| {
    let reader = ImageReader::new(Cursor::new(&image.bytes))
      .with_guessed_format()
      .unwrap();
    reader.into_dimensions().unwrap()
  };
  images.iter().map(size).collect()
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_takes_pictures_into_the_answer_in_their_turn() {
  let page = "<title>Long</title><body style='margin: 0; height: 3000px'>
    <div id=card style='position: absolute; top: 2000px; left: 10px; width: 200px; height: 100px; background: red'></div>";
  let site = Site::of(&[("/", page)]).await;
  let chat = Chat::new(Mode::Write);
  let code = goto(&site, "/")
    + "show('one'); await page.screenshot(); show('two'); await page.screenshot({ fullPage: true });
       await page.screenshot('#card'); await page.setViewportSize({ width: 390, height: 844 });
       await page.screenshot({ fullPage: false }); show(await page.evaluate(() => [innerWidth, innerHeight].join()));";
  let answer = chat.run(&code).await;
  let sizes = sizes(&answer.images);
  assert_eq!(sizes[0], (1280, 900));
  assert_eq!((sizes[2], sizes[3]), ((200, 100), (390, 844)));
  let (width, height) = sizes[1];
  assert!(
    height > 2_000 && height.abs_diff(width * 3000 / 1280) < 5,
    "{width} x {height}"
  );
  let red = image::load_from_memory(&answer.images[2].bytes).unwrap().to_rgb8();
  assert!(
    red.pixels().all(|pixel| pixel.0[0] > 240 && pixel.0[1] < 15),
    "it is not the card"
  );
  let text = inner(&succeeds(answer));
  let turns = [
    "one",
    "[Image 1: ",
    "two",
    "[Image 2: ",
    "[Image 3: ",
    "[Image 4: ",
    "390,844",
  ];
  let places: Vec<_> = turns.iter().map(|turn| text.find(turn).expect(turn)).collect();
  assert!(places.is_sorted(), "{text}");

  let path = chat.fails("await page.screenshot({ path: 'a.png' });").await;
  assert!(
    path.contains("The picture goes into the answer, where you see it, and no file is written."),
    "{path}"
  );
  let many = chat.run("for (let i = 0; i < 22; i++) await page.screenshot();").await;
  assert_eq!(many.images.len(), 20);
  assert!(
    many.text.contains("of one answer 20 images are looked at"),
    "{}",
    many.text
  );
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_tells_each_problem_once() {
  let page = "<title>Broken</title><img src=/gone.png><button onclick='nothing()'>Break</button><script>
    console.log('only a word'); console.error('It said', { a: 1 }, 7);
    Promise.reject(new Error('nobody caught this'));
  </script>";
  let site = Site::of(&[("/", page), ("/good", "<title>Good</title><p>good")]).await;
  let chat = Chat::new(Mode::Write);
  let first = chat
    .shows(&(goto(&site, "/") + "await page.waitForTimeout(300);"))
    .await;
  let (_, problems) = first.split_once("Title: Broken\nNew problems:\n").expect(&first);
  for said in [
    "- It said Object 7",
    "- Uncaught in a promise: Error: nobody caught this (http://127.0.0.1:",
    "- Failed to load resource: the server responded with a status of 404 (Not Found) (http://127.0.0.1:",
  ] {
    assert!(problems.contains(said), "{problems}");
  }
  assert_eq!(problems.lines().count(), 3, "{problems}");
  let second = chat
    .shows("await page.click('text=Break'); await page.click('text=Break'); await page.waitForTimeout(100); show(page.problems(), page.problems());")
    .await;
  assert!(
    second.starts_with("[\n  \"Uncaught: ReferenceError: nothing is not defined (http://127.0.0.1:"),
    "{second}"
  );
  assert!(shown(&second).ends_with("(2 times)\"\n]\n\n[]"), "{second}");
  assert!(!second.contains("New problems"), "{second}");
  let good = chat.shows(&(goto(&site, "/good") + "show(await page.look());")).await;
  assert!(good.ends_with("\nTitle: Good"), "{good}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_answers_dialogs_with_cancel_and_says_so() {
  let page = "<title>Asks</title><button onclick=\"said.textContent = confirm('Sure?')\">Delete</button><p id=said></p>
    <input><script>onbeforeunload = (event) => event.preventDefault();</script>";
  let site = Site::of(&[("/", page), ("/next", "<title>Next</title><p>next")]).await;
  let chat = Chat::new(Mode::Write);
  let code = goto(&site, "/")
    + "await page.fill('input', 'a'); await page.click('text=Delete'); show(await page.look('#said'));";
  let answer = chat.shows(&code).await;
  assert_eq!(shown(&answer), "false");
  assert!(
    answer.contains("The page asked in a dialog, and got \"Cancel\" as an answer: \"Sure?\""),
    "{answer}"
  );
  let left = chat.shows(&(goto(&site, "/next") + "show(await page.look());")).await;
  assert_eq!(shown(&left), "next");
  assert!(
    left.contains("The page asked whether it may be left, and was left."),
    "{left}"
  );
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_says_which_line_failed_and_what_was_shown_before() {
  let site = Site::of(&[("/", "<title>Shop</title><button id=buy>Buy now</button>")]).await;
  let chat = Chat::new(Mode::Write);
  let code = goto(&site, "/")
    + "show('begun');\n\nconst press = (what) =>\n  page.click(what, { timeout: 200 });\nawait press('#buy-now');\nshow('never');";
  let answer = chat.fails(&code).await;
  let port = site.port;
  let (inside, after) = answer
    .split_once(" begins -----\n")
    .unwrap()
    .1
    .split_once("\n----- ")
    .unwrap();
  assert_eq!(
    inside,
    format!(
      "begun\n\nWhat was there instead:\nWhat comes nearest:\n[1 button \"Buy now\"]\n\nThe page is at http://127.0.0.1:{port}/\nTitle: Shop"
    )
  );
  let said = after.split_once("\n\n").unwrap().1;
  assert_eq!(
    said,
    "The script ended at line 5, `page.click(what, { timeout: 200 });`. Nothing in the page fits `#buy-now`."
  );
  let fault = chat.fails("show(1);\nnothing();").await;
  assert!(
    fault.contains("The script ended at line 2, `nothing();`. The script failed."),
    "{fault}"
  );
  assert!(fault.contains("ReferenceError: nothing is not defined"), "{fault}");
  let no_script = chat.fails("```js\nshow(1);\nawait page.click(;\n```").await;
  assert!(
    no_script.starts_with("The script is no JavaScript, so nothing of it was run"),
    "{no_script}"
  );
  assert!(
    no_script.contains("It is in line 3, `await page.click(;`."),
    "{no_script}"
  );
  let fenced = chat.run("```js\nshow(1);\n```").await;
  assert!(succeeds(fenced).contains("begins -----\n1\n\nThe page is at"));
  let long = chat.fails(&"a".repeat(1_000_000)).await;
  assert!(
    long.contains("The `code` has 977 KB, and 64 KB is the most. Nothing was run."),
    "{long}"
  );
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_finds_a_fault_in_a_page_and_that_it_is_gone_after_a_change() {
  let chat = Chat::new(Mode::Write);
  let script = |total: &str| {
    format!(
      "add.onclick = () => {{
         const item = document.createElement('li');
         item.textContent = `${{what.value}}: ${{price.value}}`;
         list.append(item);
         prices.push({total});
         sum.textContent = `Together ${{prices.reduce((a, b) => a + b, 0)}}`;
       }};
       const prices = [];"
    )
  };
  chat.write(
    "index.html",
    "<!doctype html><title>Shopping</title><h1>Shopping</h1>
     <label>What <input id=what></label> <label>Price <input id=price type=number></label>
     <button id=add>Add</button><ul id=list></ul><p id=sum></p><script src=app.js></script>",
  );
  chat.write("app.js", script("price.value"));
  let folder = Arc::new(chat.folder.path().join("app"));
  let site = serve(move |path, _| {
    let (file, kind) = if path == "/" {
      ("index.html", "text/html")
    } else {
      (&path[1..], "text/javascript")
    };
    match fs::read(folder.join(file)) {
      Ok(bytes) => answered(200, kind, bytes),
      Err(_) => html(""),
    }
  })
  .await;
  let first = chat.shows(&(goto(&site, "/") + "show(await page.look());")).await;
  assert_eq!(
    shown(&first),
    "# Shopping\nWhat [1 text field \"What\" empty] Price [2 number field \"Price\" empty] [3 button \"Add\"]"
  );
  let shop = "for (const [what, price] of [['Tea', '3'], ['Milk', '2']]) {
      await page.fill('#what', what); await page.fill('#price', price); await page.click('#add');
    }
    show(await page.look()); await page.screenshot();";
  let wrong = chat.run(shop).await;
  assert_eq!(wrong.images.len(), 1);
  let wrong = inner(&succeeds(wrong));
  assert!(wrong.contains("- Tea: 3\n- Milk: 2\nTogether 032"), "{wrong}");

  chat.write("app.js", script("Number(price.value)"));
  let right = chat.shows(&(goto(&site, "/") + shop)).await;
  assert!(right.contains("- Tea: 3\n- Milk: 2\nTogether 5"), "{right}");
}
