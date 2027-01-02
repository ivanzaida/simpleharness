use simpleharness_core::tools::approval::Mode;

use super::{Chat, goto, html, serve, shown};
use crate::web::Site;

const FORM: &str = r##"<!doctype html><title>The form</title><body style="height: 3000px">
<h1>Who are you?</h1>
<form id=form><label>Name <input name=name value=before></label>
<label>Notes <textarea name=notes></textarea></label>
<label>Colour <select name=colour><option>Red<option value=b>Blue<option disabled>Green</select></label>
<label>Sizes <select name=sizes multiple><option>S<option>M<option>L</select></label>
<label>Born <input type=date name=born></label>
<label>At <input type=time name=at></label>
<label>How much <input type=range name=much min=0 max=10></label>
<label><input type=checkbox name=yes> I agree</label>
<label>File <input type=file name=file></label>
<button id=save>Save</button></form>
<nav><b>Menu</b><p id=under hidden>Below the menu</p></nav>
<p id=done></p><div contenteditable id=rich>old words</div>
<script>
  const log = [];
  for (const type of ["keydown", "input", "change", "click", "mousedown", "pointerdown", "focusin", "submit", "wheel"]) {
    addEventListener(type, (event) => log.push([event.isTrusted, type, event.target.name || event.target.id || ""]), true);
  }
  document.querySelector("nav").onmouseenter = () => (under.hidden = false);
  form.onsubmit = (event) => {
    event.preventDefault();
    const data = new FormData(form);
    setTimeout(() => {
      done.textContent = [...data].map(([name, value]) => `${name}=${value.name ?? value}`).join("; ") + "; Saved";
    }, 300);
  };
</script>"##;

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_uses_a_page_so_that_it_cannot_tell_it_from_a_person() {
  let site = Site::of(&[("/", FORM)]).await;
  let chat = Chat::new(Mode::Write);
  chat.write("ada.csv", "a;b");
  let code = goto(&site, "/")
    + r##"
await page.fill("[name=name]", "Ada Lovelace? \"Ёж\"");
await page.fill("[name=notes]", "one\ntwo");
await page.selectOption("[name=colour]", "Blue");
await page.selectOption("[name=sizes]", ["S", "L"]);
await page.fill("[name=born]", "1815-12-10");
await page.fill("[name=at]", "18:30");
await page.fill("[name=much]", 7);
await page.click("text=I agree");
await page.setInputFiles("[type=file]", "ada.csv");
await page.fill("#rich", "new words");
await page.press("#rich", "Control+a");
await page.press("Backspace");
show(await page.evaluate(() => under.hidden));
await page.hover("nav b");
show(await page.evaluate(() => under.hidden));
await page.click("#save");
await page.waitForSelector("text=Saved");
show(await page.evaluate(() => done.textContent));
show(await page.evaluate(() => rich.textContent.trim().length));
await page.mouse.wheel(0, 600);
show(await page.evaluate(() => scrollY));
show(await page.evaluate(() => log.filter(([trusted]) => !trusted)));
show(await page.evaluate((name) => log.filter(([, , of]) => of === name).map(([, type]) => type).join(" "), "colour"));
"##;
  let answer = chat.shows(&code).await;
  assert_eq!(
    shown(&answer),
    "true\n\nfalse\n\nname=Ada Lovelace? \"Ёж\"; notes=one\ntwo; colour=b; sizes=S; sizes=L; born=1815-12-10; \
     at=18:30; much=7; yes=on; file=ada.csv; Saved\n\n0\n\n600\n\n[]\n\nfocusin keydown input change"
  );
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_presses_what_stands_in_elements_without_a_box() {
  let site = Site::of(&[("/", include_str!("boxless.html"))]).await;
  let chat = Chat::new(Mode::Write);
  chat.shows(&(goto(&site, "/") + "show(1);")).await;
  for words in [
    "Edit",
    "Save it",
    "Deeper",
    "Slotted",
    "Whole card",
    "Far below",
    "In a box",
  ] {
    let code = format!("await page.click('text={words}'); show(await page.evaluate(() => said.textContent));");
    assert_eq!(shown(&chat.shows(&code).await), format!("Pressed {words}"));
  }
  for hidden in 1..=14 {
    let why = chat
      .fails(&format!("await page.click('text=Gone {hidden}', {{ timeout: 300 }});"))
      .await;
    assert!(why.contains("It is there but hidden"), "{hidden}: {why}");
  }
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_says_why_a_control_cannot_be_used_and_what_is_there() {
  let page = r##"<title>Traps</title><style>#over { position: fixed; inset: 0; background: #fff8 }
    #moves { position: absolute; animation: go 1s infinite linear } @keyframes go { to { transform: translateX(400px) } }</style>
    <button id=save-form>Save</button><button disabled>Send</button><button hidden id=hid>Hid</button>
    <p><button>Edit</button><button>Edit</button><button>Edit</button><input readonly value=fixed aria-label=Fixed>
    <select aria-label=Colour><option>Red<option disabled>Green</select><input type=number aria-label=Count>
    <input type=date aria-label=Day><input type=email aria-label=Mail maxlength=3></p>
    <button id=moves>Moves</button>
    <button id=dialog onclick="over.hidden = false">Open</button>
    <div id=over hidden><div role=dialog><p>We value your privacy</p><button onclick="over.remove()">Refuse</button></div></div>"##;
  let site = Site::of(&[("/", page)]).await;
  let chat = Chat::new(Mode::Write);
  chat.shows(&(goto(&site, "/") + "show(1);")).await;
  let quick = "{ timeout: 300 }";
  for (call, says) in [
    (
      "page.click('#safe-form', QUICK)",
      &[
        "Nothing in the page fits `#safe-form`.",
        "What comes nearest:\n[1 button \"Save\"]",
      ][..],
    ),
    ("page.click(99, QUICK)", &["No control had the number 99"]),
    (
      "page.click('text=Edit', QUICK)",
      &["3 elements fit `text=Edit`.", "button \"Edit\"]\n[", "Take the number"],
    ),
    (
      "page.click('text=Send', QUICK)",
      &["It is disabled", "button \"Send\" disabled"],
    ),
    ("page.click('#hid', QUICK)", &["It is there but hidden"]),
    ("page.click('#moves', QUICK)", &["It does not stop moving"]),
    ("page.click('p >', QUICK)", &["is no selector that is known here"]),
    (
      "page.fill('text=Save', 'a', QUICK)",
      &["That is no field to write into."],
    ),
    (
      "page.fill('[aria-label=Fixed]', 'a', QUICK)",
      &["The field cannot be changed.", "cannot be changed"],
    ),
    (
      "page.fill('[aria-label=Day]', '24.12.2026', QUICK)",
      &["takes a value like `2026-12-24`, and not `24.12.2026`"],
    ),
    (
      "page.fill('[aria-label=Mail]', 'a\\nb', QUICK)",
      &["The field takes one line"],
    ),
    (
      "page.selectOption('select', 'Pink', QUICK)",
      &["no option `Pink`", "It has:\n\"Red\"\n\"Green\", disabled"],
    ),
    (
      "page.selectOption('select', 'Green', QUICK)",
      &["That option is disabled."],
    ),
    (
      "page.selectOption('#moves', 'Green', QUICK)",
      &["That is no list to choose from."],
    ),
    ("page.press('Entr')", &["Entr"]),
    ("page.press('Control+v')", &["Control+v"]),
    (
      "page.press('Alt+ArrowLeft')",
      &["`page.evaluate(() => history.back())`"],
    ),
    (
      "page.waitForSelector('text=Saved', QUICK)",
      &["Nothing in the page fits `text=Saved`. It was waited for 0.3 seconds."],
    ),
    (
      "page.waitForSelector('#moves', { state: 'hidden', timeout: 300 })",
      &["`#moves` is still there."],
    ),
    (
      "page.waitForURL('**/done', QUICK)",
      &[
        "The page did not get to `**/done` in time.",
        "It is at http://127.0.0.1",
      ],
    ),
    (
      "page.getByText('Save')",
      &["There is no `page.getByText` here.", "page.click(\"text=Save\")"],
    ),
    (
      "page.evaluate(() => nothing.there)",
      &[
        "The function failed in the page.",
        "ReferenceError: nothing is not defined",
      ],
    ),
    (
      "page.evaluate(() => document.body)",
      &["The function gives an element of the page"],
    ),
    (
      "page.click('#dialog'); await page.click('#save-form', QUICK)",
      &[
        "Something else lies over it and would take the press.",
        "lies under <div> \"We value your privacy Refuse\"",
        "button \"Refuse\"]",
      ],
    ),
  ] {
    let answer = chat.fails(&format!("await {};", call.replace("QUICK", quick))).await;
    for said in says {
      assert!(answer.contains(said), "{call}: {said}\n{answer}");
    }
    assert!(
      answer.contains("The script ended at line 1, `await "),
      "{call}: {answer}"
    );
  }
  let mail = chat
    .shows("await page.click('text=Refuse'); await page.fill('[aria-label=Mail]', 'ada@b.example');")
    .await;
  assert!(
    mail.contains("The page has made something else of what was written into the field"),
    "{mail}"
  );
  assert!(mail.contains("It holds \"ada\" now."), "{mail}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_presses_only_what_was_meant() {
  let page = r##"<title>Moving</title><style>button { position: absolute; width: 120px; height: 30px }</style>
    <button id=save style="left: 10px; top: 10px" onclick="log.push('save')">Save</button>
    <button id=other style="left: 10px; top: 100px" onclick="log.push('delete')">Delete</button>
    <button id=goes style="left: 10px; top: 200px" onclick="log.push('goes')">Goes</button>
    <script>
      const log = [];
      let times = 0;
      save.onpointerenter = () => {
        if (times++) return;
        [save.style.top, other.style.top] = [other.style.top, save.style.top];
      };
      goes.onpointerenter = () => goes.remove();
    </script>"##;
  let site = Site::of(&[("/", page)]).await;
  let chat = Chat::new(Mode::Write);
  let code = goto(&site, "/")
    + "await page.click('#save'); show(await page.evaluate(() => log.join()));
       await page.click('#goes', { timeout: 3000 }).catch((error) => show(error.message));
       show(await page.evaluate(() => log.join()));";
  let answer = chat.shows(&code).await;
  let shown = shown(&answer);
  assert!(
    shown.starts_with("save\n\nNothing in the page fits `#goes`."),
    "{shown}"
  );
  assert!(shown.ends_with("\n\nsave"), "{shown}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_presses_once_into_a_frame() {
  let site = serve(|path, port| {
    let size = "style='width: 200px; height: 100px'";
    let far = format!("http://localhost:{port}/inner");
    html(match path {
      "/inner" => "<body onclick=\"fetch('/pressed?' + performance.now())\"><p style='height: 90vh'>Pay".into(),
      "/same" => format!("<iframe src='/inner' {size}></iframe>"),
      "/far" => format!("<iframe src='{far}' {size}></iframe>"),
      "/card" => format!("<div id=card {size}><iframe src='{far}' {size}></iframe></div>"),
      "/object" => format!("<object type='text/html' data='{far}' {size}></object>"),
      "/slides" => format!(
        "<style>[hidden] {{ display: none }} #over {{ position: absolute; inset: 0; width: 100% }}</style>
         <button onpointerenter='over.hidden = false'>Save</button><iframe id=over src='{far}' hidden></iframe>"
      ),
      _ => String::new(),
    })
  })
  .await;
  let pressed = || site.asked().iter().filter(|path| path.starts_with("/pressed")).count();
  let chat = Chat::new(Mode::Write);
  for (path, target, is_seen) in [
    ("/same", "iframe", true),
    ("/far", "iframe", false),
    ("/card", "#card", false),
    ("/object", "object", false),
  ] {
    let before = pressed();
    let answer = chat
      .shows(&(goto(&site, path) + &format!("await page.click('{target}'); await page.waitForTimeout(500);")))
      .await;
    assert_eq!(pressed() - before, 1, "{path}: {answer}");
    let told = answer.contains("The press went into a frame that cannot be looked into.");
    assert_eq!(told, !is_seen, "{path}: {answer}");
  }
  let before = pressed();
  let slides = goto(&site, "/slides") + "await page.click('text=Save', { timeout: 1000 });";
  let slides = chat.fails(&slides).await;
  assert!(slides.contains("Something else lies over it"), "{slides}");
  chat.shows("await page.waitForTimeout(500);").await;
  assert_eq!(pressed(), before);
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_goes_on_after_a_press_that_opens_something_of_the_browser_itself() {
  let page = "<title>Lists</title><select id=list><option>Red<option>Blue</select><input type=color id=colour>
    <input type=file id=file><button onclick='print()'>Print</button>
    <button onclick=\"said.textContent = 'pressed'\">Go</button><p id=said></p>";
  let site = Site::of(&[("/", page)]).await;
  let chat = Chat::new(Mode::Write);
  for opens in ["#list", "#colour", "#file", "text=Print"] {
    let code = goto(&site, "/")
      + &format!("await page.click('{opens}'); await page.click('text=Go'); show(await page.look('#said'));");
    let answer = chat.shows(&code).await;
    assert_eq!(shown(&answer), "pressed", "{opens}");
    let told = answer.contains("The page wanted to have a file chosen in a dialog.");
    assert_eq!(told, opens == "#file", "{opens}: {answer}");
  }
  let option = chat.fails("await page.click('text=Blue');").await;
  assert!(option.contains("is chosen with `page.selectOption`."), "{option}");
  assert!(
    option.contains("select called \"list\" = \"Red\", of \"Red\", \"Blue\""),
    "{option}"
  );
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_finds_its_controls_again_in_a_page_that_builds_itself_anew() {
  let page = r##"<title>Counter</title><main></main><script>
    let count = 0;
    const draw = () => {
      document.querySelector("main").innerHTML =
        `<p>Count ${count}<button>Less</button><button>More</button>` + (count > 1 ? "" : "<button>Forget</button>");
      const [less, more] = document.querySelectorAll("button");
      less.onclick = () => (count--, draw());
      more.onclick = () => (count++, draw());
    };
    draw();
  </script>"##;
  let site = Site::of(&[("/", page)]).await;
  let chat = Chat::new(Mode::Write);
  let first = chat.shows(&(goto(&site, "/") + "show(await page.look());")).await;
  assert_eq!(
    shown(&first),
    "Count 0 [1 button \"Less\"] [2 button \"More\"] [3 button \"Forget\"]"
  );
  let more = chat.shows(
    "await page.click(2); await page.click(2); await page.click(2); await page.click(1); show(await page.look());",
  );
  let more = more.await;
  assert_eq!(shown(&more), "Count 2 [1 button \"Less\"] [2 button \"More\"]");
  let gone = chat.fails("await page.click(3, { timeout: 300 });").await;
  assert!(
    gone.contains("What had the number 3 is no longer in the page"),
    "{gone}"
  );
  assert!(gone.contains("3 was button \"Forget\"."), "{gone}");
  let other = chat.fails(&(goto(&site, "/none") + "await page.click(2);")).await;
  assert!(
    other.contains("The number 2 is from another page than the one that is open now."),
    "{other}"
  );
  assert!(other.contains("2 was button \"More\"."), "{other}");
}

#[tokio::test]
#[ignore = "needs a browser"]
async fn live_browser_knows_a_number_from_an_error_after_the_page_has_changed() {
  let page = "<title>Two</title><button>Edit</button><button>Edit</button>";
  let site = Site::of(&[("/", page), ("/next", "<title>Next</title><button>Save</button>")]).await;
  let chat = Chat::new(Mode::Write);
  let several = chat
    .fails(&(goto(&site, "/") + "await page.click('text=Edit', { timeout: 300 });"))
    .await;
  assert!(several.contains("[1 button \"Edit\"]"), "{several}");
  let other = chat
    .fails(&(goto(&site, "/next") + "await page.look(); await page.click(1);"))
    .await;
  assert!(other.contains("The number 1 is from another page"), "{other}");
  assert!(other.contains("1 was button \"Edit\"."), "{other}");
}
