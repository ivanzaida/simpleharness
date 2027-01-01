use std::cell::Cell;
use std::mem;
use std::panic::{AssertUnwindSafe, catch_unwind};

use simpleharness_core::hands::{Action, Button, CameOut, Mark, Offer, Point, Target, Window, Wish};
use simpleharness_link::on_screen::Act;

use super::*;
use crate::hands::engine::NAMES;
use crate::support::windows::{LONGEST_VALUE, control};

fn without_marks(action: Action) -> Action {
  let seen = Mark(0);
  let plain = |target| match target {
    Target::Point { at, .. } => Target::Point { at, seen },
    other => other,
  };
  match action {
    Action::Press(target) => Action::Press(plain(target)),
    Action::Set { target, value } => Action::Set {
      target: plain(target),
      value,
    },
    Action::Click {
      target,
      button,
      times,
      keys,
    } => Action::Click {
      target: plain(target),
      button,
      times,
      keys,
    },
    Action::Scroll { target, down, right } => Action::Scroll {
      target: plain(target),
      down,
      right,
    },
    Action::Drag { from, to } => Action::Drag {
      from: plain(from),
      to: plain(to),
    },
    other => other,
  }
}

fn at(x: i32, y: i32) -> Target {
  Target::Point {
    at: Point { x, y },
    seen: Mark(0),
  }
}

pub fn all_actions() -> Vec<Action> {
  let click = |target, button, times, keys: &str| Action::Click {
    target,
    button,
    times,
    keys: keys.into(),
  };
  let scroll = |target, down, right| Action::Scroll { target, down, right };
  vec![
    Action::Press(Target::Control(3)),
    Action::Set {
      target: Target::Control(2),
      value: "report.txt".into(),
    },
    click(Target::Control(3), Button::Left, 1, ""),
    click(at(50, 30), Button::Right, 2, "ctrl"),
    Action::Type(" and more".into()),
    Action::Key("ctrl+s".into()),
    scroll(at(50, 30), 5, 0),
    scroll(Target::Control(3), -2, -1),
    Action::Drag {
      from: at(50, 30),
      to: Target::Control(3),
    },
  ]
}

pub fn done(world: &MadeUp) -> Vec<Action> {
  world.done().into_iter().map(without_marks).collect()
}

#[test]
fn computer_does_what_a_script_says_with_and_without_await() {
  let code = "
    const app = computer.open('Notes');
    const win = app.window();
    show(win.look({ inside: 2 }));
    win.press(3);
    win.set(2, 'report.txt');
    win.click('3');
    win.click([50.4, 29.6], { button: 'right', times: 2, keys: 'ctrl' });
    win.type(' and more');
    win.key('ctrl+s');
    win.scroll([50, 30], { down: 5 });
    win.scroll(3, { up: 2, left: 1 });
    win.drag([50, 30], 3);
    win.waitFor({ text: 'AND MORE' });
    win.waitFor({ gone: 'Saving' }, 0.5);
    show(win.waitFor({ control: 'save' }, 10));
    show({ apps: computer.apps(), windows: app.windows().map(one => one.title) });
    return [1, 2];";
  let waiting = code
    .replace("computer.", "await computer.")
    .replace("win.", "await win.");
  for code in [code, &waiting] {
    let (world, app) = notes();
    let mut hands = Hands::seeing(&world);
    hands.says(&format!("{WINDOW} show(win.look({{ picture: true }}))"));
    let end = hands.run(code);
    assert_eq!(
      end.text,
      format!(
        "{NOTES}\n3\n{{\"apps\":[\"Notes\"],\"windows\":[\"a.txt\"]}}\n[1,2]\n\n\
         Changed in \"a.txt\" of Notes:\nWith the same number as before: field \"Name\" = \"report.txt and more\"\n\n\
         [Picture 1: \"a.txt\" of Notes, 400 x 300]"
      )
    );
    assert_eq!((end.failed, end.pictures.len()), (false, 1));
    assert_eq!(done(&world), all_actions());
    assert_eq!(world.hands_given_back(), 1);
    assert_eq!(
      *hands.listening.asked.borrow(),
      [Wish::App(app.clone()), Wish::App(app)]
    );
  }
}

#[test]
fn computer_says_what_is_wrong_with_an_argument() {
  let (world, _) = notes();
  let mut hands = Hands::seeing(&world);
  hands.says(&format!("{WINDOW} show(win.look({{ picture: true }}))"));
  for (code, wrong) in [
    (
      "win.press()",
      "`press` takes the number of a control, as a look shows it, not nothing.",
    ),
    (
      "win.press('Save')",
      "`press` takes the number of a control, as a look shows it, not a string.",
    ),
    ("win.press(3, 4)", "`press` takes one argument, not 2."),
    (
      "win.press(1.5)",
      "`press` takes the number of a control, as a look shows it, not 1.5.",
    ),
    (
      "win.press(99)",
      "There is no control 99 in what you have seen of this window. Look at all of it.",
    ),
    (
      "win.look({ inside: 99 })",
      "There is no control 99 in what you have seen",
    ),
    (
      "win.look({ depth: 3 })",
      "`look` knows no `depth`. It takes `inside`, `picture` and `full`.",
    ),
    (
      "win.look(12)",
      "`look` takes an object with `inside`, `picture` or `full`, not 12.",
    ),
    ("win.look({ full: 1 })", "`look` takes `full` as true or false, not 1."),
    (
      "win.look({ picture: 1 })",
      "`look` takes `picture` as true, false or [x, y, width, height], not 1.",
    ),
    (
      "win.look({ picture: [0, 2, 0, 5] })",
      "`picture` takes [x, y, width, height]",
    ),
    (
      "win.look({ picture: [0, 2.1, 4, 5] })",
      "`picture` takes [x, y, width, height]",
    ),
    ("win.look({ picture: [399, 2, 2, 5] })", "The detail must fit"),
    (
      "win.look({ picture: [0, -1, 4, 5] })",
      "`picture` takes [x, y, width, height]",
    ),
    (
      "win.set(2, {})",
      "`set` takes the number of a control and then its new value, a string, not an object.",
    ),
    (
      "win.click([1])",
      "`click` takes the number of a control, such as 12, or a point in the picture, such as [640, 360], not a list.",
    ),
    (
      "win.click(3, { button: 'red' })",
      "`click` takes `button` as \"left\", \"right\" or \"middle\".",
    ),
    (
      "win.click(3, { times: 9 })",
      "`click` takes `times` as a whole number from 1 to 3.",
    ),
    (
      "win.click([400, 10])",
      "The point [400, 10] is outside the picture that you have seen last, which has 400 x 300 pixels.",
    ),
    ("win.click([-1, 10])", "The point [-1, 10] is outside"),
    ("win.type()", "`type` takes the text to type, a string, not nothing."),
    (
      "win.key('')",
      "`key` takes a key as a string, such as \"enter\" or \"ctrl+s\", not an empty string.",
    ),
    (
      "win.scroll(3)",
      "`scroll` takes how far as well, in notches of the wheel",
    ),
    (
      "win.scroll(3, { down: 0.5 })",
      "`scroll` takes `down` as a whole number from 1 to 100.",
    ),
    (
      "win.drag(3)",
      "`drag` takes the number of a control, such as 12, or a point",
    ),
    (
      "win.waitFor('Saved')",
      "`waitFor` takes an object with `text`, `control` or `gone`, not a string.",
    ),
    (
      "win.waitFor({ text: 'a', gone: 'b' })",
      "`waitFor` takes one of `text`, `control` and `gone`",
    ),
    (
      "win.waitFor({ text: 'a' }, 'b')",
      "`waitFor` takes the seconds as a number above 0",
    ),
    (
      "win.waitFor({ text: 'Never' }, 0.2)",
      "There was no \"Never\" in the window within 0.2 seconds. Look at it.",
    ),
    (
      "win.waitFor({ control: 'Sav' }, 0.2)",
      "There was no control named \"Sav\" in sight within 0.2 seconds. Look at it.",
    ),
    (
      "win.waitFor({ gone: 'Save' }, 0.2)",
      "\"Save\" was still in the window after 0.2 seconds.",
    ),
    (
      "computer.open()",
      "`open` takes the name of an app, a string, not nothing.",
    ),
    ("computer.open('Nope')", "There is no app `Nope`."),
    ("computer.apps(1)", "`apps` takes no arguments, not 1."),
    ("show()", "`show` takes what is to be in the answer."),
    ("win.jump(3)", "TypeError: not a function."),
    (
      "setTimeout(() => {}, 10)",
      "setTimeout is not defined. The script has `computer`, `show`",
    ),
    ("throw new Error('Mine!')", "Mine!"),
    ("throw 'mine'", "mine."),
  ] {
    let said = hands.fails(&format!("{WINDOW}\n{code}"));
    let place = if code == "throw 'mine'" {
      "Failed: "
    } else {
      "Failed in line 2: "
    };
    assert!(said.starts_with(&format!("{place}{wrong}")), "{code}: {said}");
  }
  let said = hands.fails("const x = 1;\nconst y = ;");
  assert!(said.starts_with("Failed in line 2: SyntaxError: "), "{said}");
  assert_eq!(world.done().len(), 0);
}

#[test]
fn computer_repeats_nothing_that_was_to_be_typed() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  for code in [
    "win.look(); win.set(4, 'secret')",
    "win.look(); win.set(['secret'], 'secret')",
    "win.type({ text: 'secret' })",
    "win.type('secret', 'secret')",
    "win.key(['secret'])",
    "win.type('secret'); win.press(99)",
  ] {
    let said = hands.fails(&format!("{WINDOW} {code}"));
    let said = said.split("\n\n").next().unwrap();
    assert!(!said.contains("secret"), "{said}");
  }
}

#[test]
fn computer_has_nothing_but_the_language_and_its_functions() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  let mut names: Vec<_> = NAMES.split_whitespace().chain(["computer", "memory", "show"]).collect();
  names.sort_unstable();
  let names = names.join(" ");
  for whole in ["globalThis", "Function('return this')()", "(0, eval)('this')"] {
    let own = format!("return Object.getOwnPropertyNames({whole}).sort().join(' ')");
    assert_eq!(hands.says(&own), names, "{whole}");
  }
  let own = "const app = computer.open('Notes');
             return [computer, app, app.window()].map(one => Object.getOwnPropertyNames(one).join(' ')).join('\\n')";
  assert_eq!(
    hands.says(own),
    "apps open\nname window windows\ntitle look press set click type key scroll drag waitFor"
  );
  for module in ["fs", "node:fs", "std", "os", "./a.js"] {
    hands.fails(&format!("return await import('{module}')"));
  }
}

#[test]
fn computer_ends_a_script_that_would_never_end() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  let deep = "The functions of the script call each other too deeply.";
  let memory = "its 64 MB of memory.";
  for (code, why) in [
    (
      "let text = 'x'; while (true) text += text",
      "InternalError: string too long.",
    ),
    ("const all = []; while (true) all.push(new Array(1000).fill(0))", memory),
    ("const deeper = () => deeper() + 1; return deeper()", deep),
    ("return JSON.parse('['.repeat(1000000))", deep),
    (
      "await new Promise(() => {})",
      "The script waits for a promise that nothing keeps.",
    ),
  ] {
    let said = hands.fails(code);
    assert!(said.contains(why), "{code}: {said}");
    assert_eq!(hands.says("return 1 + 1"), "2");
  }
  for code in [
    "while (true) {}",
    "for (;;) await 1",
    "try { while (true) {} } catch { return 'caught' } finally { while (true) {} }",
    "(async () => { for (;;) await 1 })()",
    "computer.open('Notes').window().waitFor({ text: 'Never' }, 60)",
    "try { computer.open('Notes').window().waitFor({ text: 'Never' }, 60) } catch { return 'caught' }",
  ] {
    hands.limit = Duration::from_millis(200);
    let said = hands.fails(code);
    let why = "The time for this call was over before it was done. Do less in one call, or give it a longer `timeout`.";
    assert!(said.contains(why), "{code}: {said}");
    hands.limit = MINUTE;
    assert_eq!(hands.says("return 1 + 1"), "2");
  }
}

#[test]
fn computer_hears_a_function_that_nobody_waits_for() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  let main = |does: &str| format!("async function main() {{\n  await 1;\n  {does}\n}}\nmain();");
  assert_eq!(hands.says(&main("show('done')")), "done");
  let said = hands.fails(&main("computer.open('Nope')"));
  assert!(said.starts_with("Failed in line 3: There is no app `Nope`."), "{said}");
  let caught = main("throw new Error('no')").replace("main();", "await main().catch(error => show(error.message));");
  assert_eq!(hands.says(&caught), "no");
}

#[test]
fn computer_stands_values_that_run_the_script_when_they_are_read() {
  let (world, _) = notes();
  let mut hands = Hands::seeing(&world);
  for code in [
    "throw Object.defineProperty(new Error('x'), 'name', { get() { throw 1 } })",
    "Promise.reject(Object.defineProperty(new Error('x'), 'message', { get() { throw 1 } }))",
    "Error.prepareStackTrace = () => { throw 1 }; win.press(99)",
    "Error.prepareStackTrace = () => { win.look(); return 5 }; win.press(99)",
    "throw new Proxy({}, { get() { throw 1 } })",
    "throw Symbol('x')",
    "show({ toJSON() { throw 1 } })",
    "win.press({ toJSON() { win.press(99); return 3 } })",
    "win.press(10n)",
    "const all = []; all.push(all); win.press(all)",
  ] {
    hands.fails(&format!("{WINDOW} {code}"));
    assert_eq!(hands.says("return 1 + 1"), "2");
  }
  hands.says(&format!(
    "{WINDOW} win.look(); win.press({{ toJSON() {{ win.look(); return 3 }} }})"
  ));
  hands.says(&format!("{WINDOW} memory.toJSON = () => {{ win.look(); return {{}} }}"));
  hands.says("Function.prototype.call = Array.prototype.map = JSON.stringify = null; show([1])");
  assert_eq!(world.done().len(), 1);
}

#[test]
fn computer_asks_for_an_app_when_the_script_comes_to_it() {
  let (world, app) = notes();
  let other = world.app("Mail");
  world.window(&other, "Inbox", [button("Send")]);
  let mut hands = Hands::new(&world);
  hands.listening.refuses.borrow_mut().push(Wish::App(other.clone()));
  let said = hands.fails("computer.open('Notes'); show('one'); computer.open('Mail'); show('two')");
  assert!(said.starts_with("Failed in line 1: The user has said no. Nothing was done before that.\n\none"));
  assert!(!said.contains("two") && !said.contains("Inbox"), "{said}");
  assert_eq!(*hands.listening.asked.borrow(), [Wish::App(app), Wish::App(other)]);
  let went_on = hands.says("try { computer.open('Mail') } catch (error) { return error.message }");
  assert_eq!(went_on, "The user has said no.");
}

#[test]
fn computer_waits_for_the_screen_between_looks_at_an_open_window() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  let listening = hands.listening.clone();
  let seen = Rc::new(Cell::new(false));
  let again = seen.clone();
  world.once_looked_at(move |world| {
    let hidden = Rc::new(Cell::new(true));
    let loses = hidden.clone();
    *listening.is_unseen.borrow_mut() = Some(Box::new(move || loses.replace(false)));
    let again = again.clone();
    world.once_looked_at(move |_| {
      assert!(!hidden.get());
      again.set(true);
    });
  });
  hands.says(&format!("{WINDOW} win.look(); show(win.look())"));
  assert!(seen.get());
}

#[test]
fn computer_starts_an_app_that_does_not_run() {
  let world = MadeUp::new();
  let app = world.app("Notes");
  world.when_started(&app, {
    let app = app.clone();
    move |world| drop(world.window(&app, "new", [button("Save")]))
  });
  let mut hands = Hands::new(&world);
  let said = hands.fails(&format!("{WINDOW}\nshow(win.title);\nwin.press(99)"));
  assert!(
    said.starts_with("Failed in line 3: There is no control 99 in what you have seen")
      && said.contains("line 1 start Notes."),
    "{said}"
  );
  assert_eq!(hands.says(&format!("{WINDOW} return win.title")), "new");
  let did = hands.listening.did.borrow();
  assert_eq!(did.iter().map(|did| &*did.what).collect::<Vec<_>>(), ["start"]);
}

#[test]
fn computer_starts_an_app_once_however_long_it_takes() {
  const SHORT: Duration = Duration::from_millis(200);
  let world = MadeUp::new();
  let app = world.app("Notes");
  let mut hands = Hands::new(&world);
  hands.limit = SHORT;
  let said = hands.fails(WINDOW);
  assert!(said.contains("The time for this call was over") && said.contains("Done before that: line 1 start Notes."));
  hands.who = who("another");
  let said = hands.fails(WINDOW);
  assert!(said.contains("Nothing was done before that."), "{said}");
  assert_eq!(hands.listening.did.borrow().len(), 1);

  let window = world.window(&app, "new", [button("Save")]);
  hands.limit = MINUTE;
  assert_eq!(hands.says(&format!("{WINDOW} return win.title")), "new");
  world.closes(&window);
  hands.limit = SHORT;
  hands.fails(WINDOW);
  assert_eq!(hands.listening.did.borrow().len(), 2);
}

#[test]
fn computer_lets_no_agent_click_by_what_another_has_seen() {
  let (world, _) = notes();
  let mut hands = Hands::seeing(&world);
  let look = format!("{WINDOW} show(win.look({{ picture: true }}))");
  hands.says(&look);
  hands.says(&format!("{WINDOW} win.press(3); win.click([10, 10])"));
  let helper = Who {
    helper_of: Some("tester".into()),
    helper: Some(1),
    ..who("tester")
  };
  for other in [helper, who("another")] {
    hands.who = other;
    let said = hands.fails(&format!("{WINDOW} win.press(3)"));
    assert!(said.contains("There is no control 3 in what you have seen"), "{said}");
    let said = hands.fails(&format!("{WINDOW} win.click([10, 10])"));
    assert!(said.contains("You have seen no picture of this window yet"), "{said}");
    let save = last_number(&hands.says(&look), "Save");
    assert_ne!(save, 3);
    let said = hands.fails(&format!("{WINDOW} win.press(3)"));
    assert!(said.contains("There is no control 3 in what you have seen"), "{said}");
    hands.says(&format!("{WINDOW} win.press({save}); win.click([10, 10])"));
  }
}

#[test]
fn computer_counts_a_point_in_the_last_picture_that_was_in_an_answer() {
  let (world, _) = notes();
  let mut hands = Hands::seeing(&world);
  let detail = format!("{WINDOW} show(win.look({{ picture: [2, 3, 30, 20] }}))");
  assert!(hands.fails(&detail).contains("Show a picture of this window first"));
  // The model has not seen it when it writes the click.
  let said = hands.fails(&format!(
    "{WINDOW} show(win.look({{ picture: true }})); win.click([10, 10])"
  ));
  assert!(said.contains("You have seen no picture of this window yet"), "{said}");
  assert!(hands.says(&detail).contains("30 x 20"));
  assert!(
    hands
      .fails(&format!("{WINDOW} win.click([30, 10])"))
      .contains("outside")
  );
  hands.says(&format!("{WINDOW} win.click([10, 10])"));

  for action in ["win.click([10, 10])", "win.drag([10, 10], [12, 12])"] {
    hands.says(&format!("{WINDOW} show(win.look({{ picture: true }}))"));
    assert!(hands.says(&detail).contains("30 x 20"));
    hands.view_context += 1;
    let count = world.done().len();
    let why = hands.fails(&format!("{WINDOW} {action}"));
    assert!(why.contains("You have seen no picture"), "{why}");
    assert_eq!(world.done().len(), count);
  }

  let mut hands = Hands::seeing(&world);
  assert!(
    hands
      .run(&format!("{WINDOW} win.look({{ picture: true }})"))
      .pictures
      .is_empty()
  );
  hands.fails(&format!("{WINDOW} win.click([10, 10])"));

  let mut blind = Hands::new(&world);
  for code in [
    "win.click([10, 10])",
    "win.click('Save')",
    "win.look({ picture: true })",
    "win.look({ picture: [1, 2, 3, 4] })",
    "win.look({ deep: 1 })",
  ] {
    let said = blind.fails(&format!("{WINDOW} {code}"));
    assert!(!said.contains("[640") && !said.contains("`picture`"), "{said}");
  }
  let end = blind.run(&format!("{WINDOW} win.look(); win.press(3)"));
  assert!(end.pictures.is_empty() && !end.failed, "{end:?}");
}

#[test]
fn computer_sends_an_overview_unless_the_controls_confirm_the_result() {
  let world = MadeUp::new();
  let mut window = world.window(&world.app("Notes"), "wide", []);
  world.closes(&window);
  window.place.width = 1600;
  world.has_window(window, [field("Name", "old"), button("Save")]);
  let mut hands = Hands::seeing(&world);
  let shown = hands.says(&format!("{WINDOW} show(win.look({{ picture: true }}))"));
  assert!(shown.contains("768 x"), "{shown}");
  let changed = hands.run(&format!("{WINDOW} win.set(2, 'new')"));
  assert!(
    changed.text.contains("\"Name\" = \"new\"") && changed.pictures.is_empty() && !changed.failed,
    "{changed:?}"
  );
  let stale = hands.fails(&format!("{WINDOW} win.click([10, 10])"));
  assert!(stale.contains("The window has changed"), "{stale}");
  hands.says(&format!("{WINDOW} show(win.look({{ picture: true }}))"));
  let mixed = hands.run(&format!("{WINDOW} win.click([10, 10]); win.set(2, 'again')"));
  assert!(!mixed.failed && mixed.pictures.len() == 1, "{mixed:?}");
  let unclear = hands.run(&format!("{WINDOW} win.set(2, 'more'); win.press(3)"));
  assert!(
    !unclear.failed && unclear.text.contains("768 x") && unclear.pictures.len() == 1,
    "{unclear:?}"
  );
  let failed = hands.run(&format!("{WINDOW} win.set(2, 'other'); throw Error('oops')"));
  assert!(failed.failed && failed.pictures.len() == 1, "{failed:?}");
  let same = hands.run(&format!("{WINDOW} win.press(3); throw Error('oops')"));
  assert!(same.failed && same.pictures.len() == 1, "{same:?}");
}

#[test]
fn computer_keeps_the_last_shown_picture_for_a_point_when_the_overview_repeats() {
  let world = MadeUp::new();
  let window = world.window(&world.app("Notes"), "drawing", []);
  let mut hands = Hands::seeing(&world);
  let first = hands.run(LOOK);
  assert_eq!(first.pictures.len(), 1);
  let click = format!("{WINDOW} win.click([10, 10])");
  for _ in 0..2 {
    let end = hands.run(&click);
    assert!(!end.failed && end.pictures.is_empty(), "{end:?}");
    assert!(
      end.text.contains("[Picture of \"drawing\" of Notes unchanged]"),
      "{}",
      end.text
    );
  }
  assert_eq!(world.done()[0], world.done()[1]);
  let explicit = format!("{WINDOW} show(win.look({{picture:true}}))");
  assert_eq!(hands.run(&explicit).pictures, first.pictures);
  let both = hands.run(&format!("{explicit}; win.click([10, 10])"));
  assert!(!both.failed && both.text.contains("unchanged]"), "{both:?}");
  assert_eq!(both.pictures, first.pictures);
  let detail = format!("{WINDOW} show(win.look({{picture:[1,2,30,20]}}))");
  assert!(hands.says(&detail).contains("30 x 20"));
  assert_eq!(hands.run(LOOK).pictures, first.pictures);
  world.is_drawn(&window, || "changed at full size".into());
  assert!(hands.fails(&click).contains("The window has changed"));
  assert_eq!(hands.run(LOOK).pictures, first.pictures);
  hands.who = who("other");
  assert_eq!(hands.run(LOOK).pictures, first.pictures);
}

#[test]
fn computer_tells_what_has_changed_in_the_windows() {
  let (world, app) = notes();
  world.when_pressed("Save", {
    let app = app.clone();
    move |world| drop(world.window(&app, "Save as", [field("File", ""), button("Cancel")]))
  });
  let mut hands = Hands::seeing(&world);
  let end = hands.run(&format!("{WINDOW} win.look(); win.set(2, 'new'); win.press(3)"));
  assert_eq!(
    end.text,
    "Changed in \"a.txt\" of Notes:\nWith the same number as before: field \"Name\" = \"new\"\n\n\
     Now open as well: \"Save as\" of Notes.\n\n[Picture 1: \"Save as\" of Notes, 400 x 300]"
  );
  assert_eq!(&*end.pictures[0].bytes, b"Save as");

  // The front one now is the new one, and its picture has no numbers.
  let said = hands.fails(&format!("{WINDOW} win.press(3)"));
  assert!(said.contains("There is no control 3 in what you have seen"), "{said}");
}

/// `Remove` takes away `One`, and what is below moves up. As some lists do, this one has `Three` in the control of `Two` then.
fn with_rows() -> (MadeUp, Window) {
  let (world, app) = notes();
  let window = world.window(
    &app,
    "b.txt",
    [
      field("One", ""),
      button("Remove"),
      button("Two"),
      field("Notice", ""),
      button("Save"),
    ],
  );
  world.when_pressed("Remove", {
    let window = window.clone();
    move |world| {
      world.removes(&window, "One");
      world.renames(&window, "Two", "Three");
    }
  });
  (world, window)
}

#[test]
fn computer_refuses_a_number_that_stands_beside_something_else_and_names_the_new_one() {
  let (world, window) = with_rows();
  let mut hands = Hands::new(&world);
  let said = hands.says(LOOK);
  let [remove, two] = ["Remove", "Two"].map(|name| last_number(&said, name));
  let said = hands.fails(&format!("{WINDOW}\nwin.press({remove});\nwin.press({two});"));
  let three = last_number(&said, "Three");
  assert!(
    said.starts_with(&format!(
      "Failed in line 3: Nothing was done with {two}, for what stands near it is something else by now. This stands \
       there:\n"
    )),
    "{said}"
  );
  assert!(
    said.contains(&format!(
      "\nSo {two} is {three} now. If you still mean it, use {three}. Done before that: line 2 press {remove}."
    )),
    "{said}"
  );
  // What the refusal has told already is not told again.
  assert_eq!(said.matches("\"Three\"").count(), 1, "{said}");
  assert!(said.contains("Gone: field \"One\"."), "{said}");
  // Without a look before it.
  world.when_pressed("Three", {
    let window = window.clone();
    move |world| world.closes(&window)
  });
  let said = hands.says(&format!("{WINDOW} win.press({three})"));
  assert_eq!(said, "\"b.txt\" of Notes is closed.");
}

#[test]
fn computer_fills_in_a_form_and_sends_it_in_one_script() {
  let names = ["Name", "Town", "Boat", "Length", "Telephone", "From", "To", "Notes"];
  for how in ["win.set(FIELD, 'new NAME');", "win.type('new NAME');"] {
    let world = MadeUp::new();
    let app = world.app("Notes");
    let window = world.window(
      &app,
      "form",
      names.map(|name| field(name, "")).into_iter().chain([button("Send")]),
    );
    let mut hands = Hands::new(&world);
    let said = hands.says(LOOK);
    let fill = names.map(|name| {
      how
        .replace("FIELD", &last_number(&said, name).to_string())
        .replace("NAME", name)
    });
    let send = last_number(&said, "Send");
    if how.contains("type") {
      world.when_typed({
        let window = window.clone();
        move |world| world.leads_on(&window)
      });
    }
    let code = format!("{WINDOW} {} win.press({send});", fill.concat());
    let said = hands.says(&code);
    assert!(
      names
        .iter()
        .all(|name| world.value(name) == Some(format!("new {name}")))
    );
    assert!(
      said.contains("With the same number as before: field \"Notes\" = \"new Notes\""),
      "{said}"
    );
    // The app makes something else of it.
    world.sets(&window, "Length", "12 m");
    let said = hands.fails(&format!("{WINDOW} win.press({send})"));
    assert!(said.contains("\"Length\" = \"12 m\""), "{said}");
  }
}

#[test]
fn computer_waits_also_for_what_a_slow_app_tells_late() {
  let (world, window) = with_rows();
  world.tells_late(&window);
  world.once_looked_at(move |world| world.renames(&window, "Two", "Done"));
  let said = Hands::new(&world).says(&format!("{WINDOW} win.waitFor({{ text: 'Done' }}, 30); show('there')"));
  assert_eq!(said, "there");
}

#[test]
fn computer_does_not_take_for_gone_what_an_app_has_not_told_of() {
  let gone = |seconds: f32| format!("{WINDOW} win.waitFor({{ gone: 'Saving' }}, {seconds}); show('gone')");
  let saving = || {
    let (world, window) = with_rows();
    world.sets(&window, "Notice", "Saving");
    world.tells_the_next_look_nothing_of(&window, "Notice");
    (world, window)
  };
  let (world, _) = saving();
  let said = Hands::new(&world).fails(&gone(0.3));
  assert!(
    said.starts_with(
      "Failed in line 1: Nobody can tell after 0.3 seconds whether \"Saving\" is gone. The window could not be read to its end"
    ),
    "{said}"
  );
  let (world, _) = saving();
  let said = Hands::new(&world).fails(&gone(2.0));
  let still = "Failed in line 1: \"Saving\" was still in the window after 2 seconds. Look at it.";
  assert!(said.starts_with(still), "{said}");
  let (world, window) = saving();
  world.once_looked_at(move |world| world.sets(&window, "Notice", "Saved"));
  assert_eq!(Hands::new(&world).says(&gone(30.0)), "gone");
}

#[test]
fn computer_does_not_take_for_gone_what_is_only_out_of_sight() {
  let (world, window) = with_rows();
  world.sets(&window, "Notice", "Uploading 3 files");
  world.is_out_of_sight(&window, "Notice");
  let gone = |seconds: f32| format!("{WINDOW} win.waitFor({{ gone: 'uploading' }}, {seconds}); show('gone')");
  let mut hands = Hands::new(&world);
  let said = hands.fails(&gone(0.3));
  assert!(
    said.starts_with(
      "Failed in line 1: \"uploading\" was still in the window after 0.3 seconds, out of sight or far down in a long text. \
       Look at it."
    ),
    "{said}"
  );
  world.once_looked_at(move |world| world.sets(&window, "Notice", "Done"));
  assert_eq!(hands.says(&gone(30.0)), "gone");
}

#[test]
fn computer_waits_for_a_text_wherever_in_the_window_it_comes() {
  let wait = |seconds: f32| format!("{WINDOW} win.waitFor({{ text: 'build finished' }}, {seconds}); show('there')");
  let (world, window) = with_rows();
  world.is_out_of_sight(&window, "Notice");
  let mut hands = Hands::new(&world);
  let said = hands.fails(&wait(0.3));
  assert!(
    said.starts_with("Failed in line 1: There was no \"build finished\" in the window within 0.3 seconds. Look at it."),
    "{said}"
  );
  let shown = window.clone();
  world.once_looked_at(move |world| world.sets(&shown, "Notice", "Build finished"));
  assert_eq!(hands.says(&wait(30.0)), "there");

  let (world, window) = with_rows();
  let log = "Compiling\n".repeat(LONGEST_VALUE / 9);
  world.sets(&window, "Notice", &log);
  world.once_looked_at(move |world| world.sets(&window, "Notice", &format!("{log}Build finished")));
  assert_eq!(Hands::new(&world).says(&wait(30.0)), "there");
}

#[test]
fn computer_does_not_say_that_a_text_is_missing_where_nobody_can_tell() {
  let wait = "win.waitFor({ text: 'Saving' }, 0.3)";
  let (world, window) = with_rows();
  world.sets(&window, "Notice", "Saving");
  world.tells_the_next_look_nothing_of(&window, "Notice");
  let nobody = "Failed in line 1: Nobody can tell after 0.3 seconds whether \"Saving\" is in the window.";
  let said = Hands::new(&world).fails(&format!("{WINDOW} {wait}"));
  let why = "The window could not be read to its end";
  assert!(said.starts_with(&format!("{nobody} {why}")), "{said}");

  let world = MadeUp::new();
  world.window(&world.app("Notes"), "drawing", []);
  let said = Hands::new(&world).fails(&format!("{WINDOW} {wait}"));
  let why = "The app tells nothing of what is in this window but its title. Look at it.";
  assert!(said.starts_with(&format!("{nobody} {why}")), "{said}");
}

#[test]
fn computer_goes_by_the_title_where_an_app_tells_nothing_else() {
  let world = MadeUp::new();
  let window = world.window(&world.app("Notes"), "drawing", []);
  let mut hands = Hands::new(&world);
  let gone = |seconds: f32| format!("{WINDOW} win.waitFor({{ gone: 'Saving' }}, {seconds}); show('gone')");
  let said = hands.fails(&gone(0.3));
  assert!(
    said.contains("whether \"Saving\" is gone. The app tells nothing of what is in this window but its title."),
    "{said}"
  );
  world.is_called(&window, "Saving drawing");
  world.once_looked_at(move |world| world.is_called(&window, "drawing"));
  assert_eq!(hands.says(&gone(30.0)), "gone");
}

fn moves_at_each_look_until_it_is_done(world: &MadeUp, window: &Window, looks: u32) {
  let window = window.clone();
  world.once_looked_at(move |world| match looks {
    0 => world.sets(&window, "Notice", "Done"),
    looks => {
      world.sets(&window, "One", &looks.to_string());
      moves_at_each_look_until_it_is_done(world, &window, looks - 1);
    }
  });
}

#[test]
fn computer_knows_what_the_agent_has_seen_however_long_a_script_waits() {
  let (world, window) = with_rows();
  world.keeps_only_so_many_marks(2);
  let mut hands = Hands::seeing(&world);
  hands.says(&format!("{WINDOW} show(win.look({{ picture: true }}))"));
  moves_at_each_look_until_it_is_done(&world, &window, 6);
  let said = hands.says(&format!(
    "{WINDOW} const text = win.look(); win.waitFor({{ text: 'Done' }}, 60); show(text)"
  ));
  assert!(
    said.contains("Changed in \"b.txt\" of Notes:\n") && said.contains("\"Notice\" = \"Done\""),
    "{said}"
  );
  let save = last_number(&said, "Save");
  hands.says(&format!("{WINDOW} win.click([10, 90]); win.press({save})"));
}

#[test]
fn computer_says_once_that_there_is_no_picture_and_only_to_whoever_sees_them() {
  let world = MadeUp::new();
  let window = world.window(&world.app("Notes"), "drawing", []);
  let nothing = "The app tells nothing of what is in this window.";
  let drawing = "1 window \"drawing\"";
  assert_eq!(
    Hands::new(&world).says(LOOK),
    format!("{nothing} You cannot see it, so ask the user.\n{drawing}")
  );
  let mut seeing = Hands::seeing(&world);
  let hidden = seeing.run(&format!("{WINDOW} win.look()"));
  assert!(hidden.pictures.is_empty());
  let text = seeing.run(&format!("{WINDOW} show(win.look({{picture:false}}))"));
  assert!(text.pictures.is_empty());
  let hidden = seeing.run(&format!("{WINDOW} show(win.look({{picture:false}})); win.look()"));
  assert!(hidden.pictures.is_empty());
  assert_eq!(
    seeing.says(LOOK),
    format!("{nothing} Only a picture shows it.\n{drawing}\n\n[Picture 1: \"drawing\" of Notes, 400 x 300]")
  );
  world.is_kept_from_pictures(&window);
  let said = seeing.says(&format!("{WINDOW} show(win.look({{ picture: true }}))"));
  assert_eq!(
    said,
    format!(
      "There is no picture: the app does not let its window be captured.\n{nothing} Only a picture shows it.\n{drawing}"
    )
  );
}

#[test]
fn computer_takes_the_number_that_it_has_waited_for() {
  let (world, _) = with_rows();
  let mut hands = Hands::new(&world);
  let remove = last_number(&hands.says(LOOK), "Remove");
  hands.says(&format!(
    "{WINDOW} win.press({remove}); win.press(win.waitFor({{ control: 'Three' }}))"
  ));
  assert_eq!(world.done().len(), 2);
}

#[test]
fn computer_takes_no_number_before_it_has_looked() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  for _ in 0..2 {
    let said = hands.fails(&format!("{WINDOW} win.press(3)"));
    assert!(said.contains("There is no control 3 in what you have seen"), "{said}");
  }
  hands.says(&format!("{WINDOW} win.look(); win.press(3)"));
}

#[test]
fn computer_shows_what_stands_near_a_control_that_a_script_has_waited_for() {
  let (world, window) = with_rows();
  let mut hands = Hands::new(&world);
  let waits = format!("{WINDOW} return win.waitFor({{ control: 'Remove' }})");
  let said = hands.says(&waits);
  let remove = last_number(&said, "Remove");
  let seen = hands.says(LOOK);
  assert_eq!(
    said,
    format!("What was waited for in \"b.txt\" of Notes:\n{seen}\n{remove}")
  );
  world.renames(&window, "Notice", "Note");
  for code in [
    "show(win.look()); win.waitFor({ control: 'Save' })",
    "for (let n = 0; n < 3; n++) win.waitFor({ control: 'Save' })",
  ] {
    let said = hands.says(&format!("{WINDOW} {code}"));
    assert_eq!(said.matches("\"Save\"").count(), 1, "{code}: {said}");
    hands.says(&format!("{WINDOW} win.press({})", last_number(&said, "Save")));
  }

  // What it was beside is told as well if it is another one at the end.
  world.when_pressed("Save", {
    let window = window.clone();
    move |world| world.renames(&window, "Note", "Error")
  });
  let said = hands.says(&format!("{WINDOW} win.press(win.waitFor({{ control: 'Save' }}))"));
  assert!(said.contains("\"Note\"") && said.contains("\"Error\""), "{said}");
}

#[test]
fn computer_gives_no_number_of_what_it_has_waited_for_without_all_that_stands_near_it() {
  let world = MadeUp::new();
  let app = world.app("Notes");
  let wide = (0..30).map(|at| field(&at.to_string(), &"x".repeat(200)));
  world.window(&app, "wide", wide.chain([button("Save")]));
  let mut hands = Hands::new(&world);
  let waits = "show(win.waitFor({ control: 'Save' }));";
  let said = hands.fails(&format!("{WINDOW} show('x'.repeat(24000)); {waits}"));
  assert!(
    said.contains("this answer has no room left for what stands near it") && !said.contains("Save"),
    "{said}"
  );
  let said = hands.says(&format!("{WINDOW} win.waitFor({{ control: 'Save' }})"));
  assert_eq!(numbered(&said).count(), 32, "{said}");
  hands.says(&format!("{WINDOW} win.press({})", last_number(&said, "Save")));
}

#[test]
fn computer_counts_what_a_script_has_looked_at_also_in_later_calls() {
  for code in [
    "win.look()",
    "show(win.look().split('\\n')[2])",
    "throw new Error(win.look())",
  ] {
    let (world, _) = notes();
    let mut hands = Hands::new(&world);
    hands.run(&format!("{WINDOW} {code}"));
    hands.says(&format!("{WINDOW} win.press(3)"));
  }
}

#[test]
fn computer_shows_all_of_a_look_or_nothing() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  for (code, looks) in [
    ("show('x'.repeat(28600)); show(win.look())", 0),
    ("show('x'.repeat(28600)); show({ look: win.look() })", 0),
    ("show('x'.repeat(28600)); show(win.look().split('\\n'))", 0),
    ("show(win.look(), 'x'.repeat(30000), 'Again:\\n' + win.look())", 1),
  ] {
    let said = hands.says(&format!("{WINDOW} {code}"));
    assert!(said.contains(" KB more were shown than an answer can have"), "{code}");
    assert_eq!(said.matches("\"Save\"").count(), looks, "{code}");
    assert_eq!(numbered(&said).count(), looks * 4, "{code}");
  }
}

#[test]
fn computer_leaves_a_look_out_of_an_error_that_has_no_room_for_all_of_it() {
  let world = MadeUp::new();
  let app = world.app("Notes");
  let guests = (0..120).flat_map(|at| {
    let row = control("list item", "", None, Offer::Choose);
    let name = control("text", &format!("Guest {at}"), None, Offer::Press);
    [row, button("Delete"), name]
  });
  world.window(&app, "guests", guests);
  let mut hands = Hands::new(&world);
  let seen = hands.says(LOOK);
  assert!(seen.len() > 4000 && numbered(&seen).count() == 361, "{seen}");
  for code in [
    "throw new Error('No Save here:\\n' + win.look())",
    "throw 'No Save here: ' + win.look()",
    "throw { why: 'No Save here', look: win.look() }",
    "throw { why: 'No Save here', lines: win.look().split('\\n') }",
    "(async () => { throw new Error('No Save here:\\n' + win.look()) })()",
  ] {
    let said = hands.fails(&format!("{WINDOW} {code}"));
    assert!(
      said.contains("No Save here") && said.contains(" KB more of the error are left out. `show` has more room.]"),
      "{code}: {said}"
    );
    assert!(
      numbered(&said).count() == 0 && !said.contains("Delete"),
      "{code}: {said}"
    );
  }
  let said = hands.fails(&format!("{WINDOW} throw new Error('x'.repeat(5000))"));
  assert!(
    said.contains(&format!("{} [Here 1 KB more of the error", "x".repeat(4000))),
    "{said}"
  );
}

fn names(said: &str, number: u32) -> bool {
  let mut numbers = said.split(|sign: char| !sign.is_ascii_digit());
  numbers.any(|other| other == number.to_string())
}

#[test]
fn computer_names_a_new_number_only_where_all_that_is_near_its_control_comes_out() {
  let row = |at: usize, minutes: u32| format!("Guest {at}, {minutes} minutes ago {}", "word ".repeat(12));
  let guests = || {
    let world = MadeUp::new();
    let app = world.app("Notes");
    let rows = (0..100).map(|at| control("list item", &row(at, 3), None, Offer::Choose));
    let window = world.window(&app, "guests", rows);
    (world, window)
  };
  for is_out_of_sight in [false, true] {
    for ends in [
      "throw new Error(error.message + '\\n' + win.look())",
      "throw new Error('Not pressed: '.repeat(290) + error.message)",
      "throw { why: error.message, look: win.look() }",
      "show('x'.repeat(28000)); show(error.message + '\\n' + win.look())",
    ] {
      let (world, window) = guests();
      let mut hands = Hands::new(&world);
      let last = last_number(&hands.says(LOOK), &row(99, 3));
      for at in 0..100 {
        world.renames(&window, &row(at, 3), &row(at, 4));
      }
      if is_out_of_sight {
        world.is_out_of_sight(&window, &row(99, 4));
      }
      let press = format!("{WINDOW} try {{ win.press({last}) }} catch (error) {{");
      let said = hands.run(&format!("{press} {ends} }}")).text;
      let new = world.number(&row(99, 4));
      assert!(new != last && !names(&said, new), "{new}: {said}");
      assert!(said.contains("is something else by now. This stands there:"), "{said}");
      let said = hands.fails(&format!("{press} throw error }}"));
      assert!(said.contains(&format!("\nSo {last} is {new} now.")), "{said}");
    }
  }

  let (world, window) = guests();
  let mut hands = Hands::new(&world);
  let all = last_number(&hands.says(LOOK), "guests");
  world.tells_the_next_look_nothing_of(&window, &row(50, 3));
  let said = hands.fails(&format!(
    "{WINDOW} const look = win.look({{ inside: {all} }}); memory.new = Number(look.match(/(\\d+) window/)[1]); throw look"
  ));
  let new = hands.memory["new"].as_u64().unwrap() as u32;
  assert!(new != all && !names(&said, new), "{new}: {said}");
  assert!(said.contains("Some of what is inside it is missing"), "{said}");
}

#[test]
fn computer_tells_what_stands_there_now_once_whether_a_refusal_comes_out_or_not() {
  let (world, app) = notes();
  let window = world.window(&app, "b.txt", [field("Name", "old"), button("Save")]);
  for code in [
    "try { win.press(3) } catch {}",
    "try { win.press(3) } catch (error) { show(error.message) }",
    "win.press(3)",
  ] {
    let mut hands = Hands::new(&world);
    let save = last_number(&hands.says(LOOK), "Save");
    world.renames(&window, "Name", "Town");
    let end = hands.run(&format!("{WINDOW} {}", code.replace('3', &save.to_string())));
    assert_eq!(end.text.matches("field \"Town\"").count(), 1, "{code}: {}", end.text);
    let now = last_number(&end.text, "Save");
    assert_ne!(now, save);
    hands.says(&format!("{WINDOW} win.press({now})"));
    world.renames(&window, "Town", "Name");
  }
}

#[test]
fn computer_tells_after_a_call_that_was_stopped_what_is_new_since_its_first_look() {
  let (world, _) = with_rows();
  let mut hands = Hands::new(&world);
  let said = hands.says(LOOK);
  let [remove, two] = ["Remove", "Two"].map(|name| last_number(&said, name));
  let find_save = "win.look().split('\\n').find(line => line.includes('\"Save\"'))";
  let code = format!("{WINDOW} win.press({remove}); win.press(Number({find_save}.trim().split(' ')[0]))");
  let end = hands.is_stopped_by_save(&world, Why::Esc, Work::Script(code));
  assert!(end.failed && !end.text.contains("Three"), "{}", end.text);
  let said = hands.says(&format!("{WINDOW} win.key('a')"));
  assert!(said.contains("Gone: field \"One\"."), "{said}");
  let three = last_number(&said, "Three");
  hands.fails(&format!("{WINDOW} win.press({two})"));
  hands.says(&format!("{WINDOW} win.press({three})"));
}

#[test]
fn computer_shows_whole_cards_or_none_where_an_answer_has_no_room() {
  let world = MadeUp::new();
  let app = world.app("Notes");
  let old = "old".repeat(40);
  let row = |at: usize| format!("{at} {old}");
  // More than an error has room for, and less than what has changed may take.
  let window = world.window(
    &app,
    "b.txt",
    (0..30).map(|at| field(&row(at), "")).chain([button("Save")]),
  );
  let mut hands = Hands::new(&world);
  let save = last_number(&hands.says(LOOK), "Save");
  for at in 0..30 {
    world.renames(&window, &row(at), &row(at).replace("old", "new"));
  }
  let said = hands.fails(&format!("{WINDOW} win.press({save})"));
  let new = last_number(&said, "Save");
  let refused = "is something else by now. There is no room here for all of it, so look at the window again.";
  assert!(said.contains(refused), "{said}");
  assert_eq!(numbered(&said).count(), 32, "{said}");
  hands.says(&format!("{WINDOW} win.press({new})"));

  for at in 0..30 {
    world.sets(&window, &row(at).replace("old", "new"), &"long ".repeat(50));
  }
  let said = hands.says(&format!("{WINDOW} win.key('a')"));
  assert_eq!(
    said,
    "Changed in \"b.txt\" of Notes:\n... and 32 more have a new number. Look at the window to see them."
  );
  // It is the look that has the number, and the old one stays refused beside it.
  for looks in ["", "win.look();"] {
    let said = hands.fails(&format!("{WINDOW} {looks} win.press({new})"));
    let now = world.number("Save").to_string();
    assert!(numbered(&said).count() == 0 && !said.contains(&now), "{now}: {said}");
  }
  hands.says(&format!("{WINDOW} win.press(win.waitFor({{ control: 'Save' }}))"));
}

#[test]
fn computer_lets_what_one_agent_has_written_stay_new_for_the_other() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  hands.says(LOOK);
  let helper = Who {
    helper_of: Some("tester".into()),
    helper: Some(1),
    ..who("tester")
  };
  let agent = mem::replace(&mut hands.who, helper.clone());
  let save = last_number(&hands.says(LOOK), "Save");
  hands.who = agent;
  hands.says(&format!("{WINDOW} win.set(2, 'new'); win.press(3)"));
  hands.who = helper;
  let said = hands.fails(&format!("{WINDOW} win.press({save})"));
  assert!(said.contains("\"Name\" = \"new\""), "{said}");
  let now = last_number(&said, "Save");
  hands.says(&format!("{WINDOW} win.press({now})"));
}

#[test]
fn computer_knows_what_it_has_typed_and_only_where_it_has_typed_it() {
  let world = MadeUp::new();
  let app = world.app("Notes");
  let window = world.window(
    &app,
    "b.txt",
    [field("Search", ""), field("Guest", "Ada"), button("Remove")],
  );
  let mut hands = Hands::new(&world);
  let remove = last_number(&hands.says(LOOK), "Remove");
  hands.says(&format!("{WINDOW} win.type('C'); win.type('id'); win.press({remove})"));
  assert_eq!(world.value("Search").as_deref(), Some("Cid"));
  // By now it is the first guest that was found.
  world.sets(&window, "Search", "");
  hands.fails(&format!("{WINDOW} win.press({remove})"));
  let types = format!("{WINDOW} win.type('Cid');");
  world.when_typed(move |world| world.sets(&window, "Guest", "Cid"));
  let said = hands.fails(&format!("{types} win.press({remove})"));
  assert!(said.contains("\"Guest\" = \"Cid\""), "{said}");
  assert_eq!(world.done().len(), 4);
}

#[test]
fn computer_tells_what_is_new_since_the_agent_and_not_the_script_has_looked() {
  let (world, window) = with_rows();
  world.when_pressed("Save", {
    let window = window.clone();
    move |world| world.sets(&window, "Notice", "Error")
  });
  for looks in [
    "const text = win.look(); if (text.includes('Bad')) show('bad')",
    "show(win.look().split('\\n')[0])",
  ] {
    for before in ["win.look();", ""] {
      world.sets(&window, "Notice", "");
      let mut hands = Hands::new(&world);
      let save = last_number(&hands.says(LOOK), "Save");
      let said = hands.says(&format!("{WINDOW} {before} win.press({save}); {looks}"));
      assert!(
        said.contains("Changed in \"b.txt\" of Notes:\n") && said.contains("\"Notice\" = \"Error\""),
        "{before}, {looks}: {said}"
      );
    }
  }
  // Here the look tells it already.
  world.sets(&window, "Notice", "");
  let mut hands = Hands::new(&world);
  let save = last_number(&hands.says(LOOK), "Save");
  let said = hands.says(&format!("{WINDOW} win.press({save}); show(win.look())"));
  assert!(
    said.contains("\"Error\"") && said.ends_with("button \"Save\" [press]"),
    "{said}"
  );
}

#[test]
fn computer_tells_of_real_input_and_of_what_may_not_have_arrived() {
  let world = MadeUp::new();
  let app = world.app("Paint");
  world.window(&app, "drawing", []);
  world.needs_input(&app);
  let mut hands = Hands::new(&world);
  let said = hands.says("const win = computer.open('Paint').window();\nwin.type('a');\nwin.key('b'); win.key('b');");
  assert_eq!(
    said,
    "No control of \"drawing\" of Paint has a new number.\n\n\
     With the mouse and keyboard of the user: line 2 type, line 3 key (2 times).\n\
     Not known whether it has arrived: line 2 type, line 3 key (2 times). Look before you do it again, for twice can be \
     too much."
  );
  let asked = hands.listening.asked.borrow().clone();
  assert_eq!(asked[1..], [(); 3].map(|()| Wish::MouseAndKeyboard(app.clone())));
}

#[test]
fn computer_tells_of_an_action_that_went_out_and_then_failed() {
  let (world, app) = notes();
  world.needs_input(&app);
  world.fails_once_sent("Save", Trouble::Hangs { app: "Notes".into() });
  let mut hands = Hands::new(&world);
  let ways = "With the mouse and keyboard of the user: line 2 click 3.\n\
              Not known whether it has arrived: line 2 click 3. Look before you do it again, for twice can be too much.";
  let said = hands.fails(&format!("{WINDOW} win.look();\nwin.click(3)"));
  assert_eq!(
    said,
    format!(
      "Failed in line 2: Notes does not answer. Wait and look again, or tell the user that it hangs. Done before that: \
       line 2 click 3.\n\n{ways}"
    )
  );
  let said = hands.says(&format!("{WINDOW} win.look();\ntry {{ win.click(3) }} catch {{}}"));
  assert_eq!(said, ways);
}

#[test]
fn computer_brings_back_a_minimized_window_to_look_at_it() {
  let (world, app) = notes();
  let window = world.window(&app, "b.txt", [button("Save")]);
  world.minimizes(&window);
  let mut hands = Hands::seeing(&world);
  assert_eq!(
    hands
      .run(&format!("{WINDOW} show(win.look({{ picture: true }}))"))
      .pictures
      .len(),
    1
  );
}

#[test]
fn computer_says_that_an_app_hangs_and_asks_it_no_more() {
  let (world, app) = notes();
  world.when_pressed("Save", move |world| world.hangs(&app));
  let mut hands = Hands::seeing(&world);
  let said = hands.fails(&format!("{WINDOW} show(win.look());\nwin.press(3);\nwin.look()"));
  let (why, rest) = said.split_once("\n\n").unwrap();
  assert_eq!(
    why,
    "Failed in line 3: Notes does not answer. Wait and look again, or tell the user that it hangs. Done before that: line 2 \
     press 3."
  );
  assert_eq!(rest, NOTES);
}

#[test]
fn computer_says_which_text_came_out_differently() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  let one = |meant: &str, is: &str| CameOut {
    meant: meant.into(),
    is: is.into(),
  };
  assert!(!hands.says(&format!("{WINDOW} win.type('monday')")).contains("came out"));
  world.types_otherwise([one("monday", "Monday"), one("(a", "(a)\n")]);
  let said = hands.says(&format!("{WINDOW}\nwin.type('monday')"));
  assert!(
    said.contains(
      r#"What was typed in line 2 came out differently. Typed: "monday". In the field: "Monday".
What was typed in line 2 came out differently. Typed: "(a". In the field: "(a)\n".
The app may have changed that by itself"#
    ),
    "{said}"
  );
  world.types_otherwise((0..7).map(|_| one("a", "b")));
  let said = hands.says(&format!("{WINDOW} win.type('a')"));
  assert!(said.contains("So did 2 more texts."), "{said}");
  assert_eq!(said.matches("came out differently").count(), 5);
}

#[test]
fn computer_asks_an_app_no_more_that_hangs_while_text_is_typed() {
  let (world, app) = notes();
  world.needs_input(&app);
  let hangs = Trouble::HangsWhileTyping {
    app: "Notes".into(),
    done: 2,
    all: 4,
  };
  world.fails_once_sent("Save", hangs);
  let mut hands = Hands::new(&world);
  let said = hands.fails(&format!("{WINDOW} win.look();\nwin.click(3)"));
  assert!(
    said.contains("Notes does not answer") && said.contains("2 of the 4 signs"),
    "{said}"
  );
  let after_a_hang = world.reads();

  let (world, app) = notes();
  world.needs_input(&app);
  world.fails_once_sent("Save", Trouble::Refused("No.".into()));
  Hands::new(&world).fails(&format!("{WINDOW} win.look();\nwin.click(3)"));
  assert!(after_a_hang < world.reads(), "{after_a_hang}");
}

#[test]
fn computer_ends_when_it_is_stopped_whatever_the_script_does() {
  for (why, said) in [(Why::Esc, "The user pressed Esc"), (Why::Gone, "Nobody waits")] {
    for more in ["", "try { win.press(3) } catch {}\nshow('on');"] {
      let (world, _) = notes();
      let mut hands = Hands::seeing(&world);
      let code = format!("{WINDOW} show(win.look({{ picture: true }}));\nwin.press(3);\n{more}");
      let end = hands.is_stopped_by_save(&world, why, Work::Script(code));
      assert!(
        end.failed && end.text.starts_with(&format!("Failed: {said}")),
        "{}",
        end.text
      );
      assert!(end.text.contains("Done before that: line 2 press 3."), "{}", end.text);
      assert_eq!((world.done().len(), end.pictures.len()), (1, 1));
      assert_eq!(end.by_esc, why == Why::Esc);
      assert_eq!(world.hands_given_back(), 1);
    }
  }
}

#[test]
fn computer_tells_which_window_a_script_uses_also_if_it_only_looks() {
  let (world, app) = notes();
  let other = world.window(&app, "Secret plans", [button("Send")]);
  let front = world.window(&app, "b.txt", []);
  let mut hands = Hands::new(&world);
  let uses = |window: &Window| Act::Uses {
    window: window.handle.0 as i64,
    app: "Notes".into(),
  };
  hands.says("computer.apps(); computer.open('Notes').windows()");
  assert_eq!(*hands.listening.told.borrow(), []);
  hands.says(WINDOW);
  assert_eq!(hands.listening.told.take(), [uses(&front)]);
  hands.says("computer.open('Notes').windows()[1].look()");
  assert_eq!(hands.listening.told.take(), [uses(&other)]);
  hands.fails(&format!("{WINDOW} win.press(99)"));
  assert_eq!(hands.listening.told.take(), [uses(&front), uses(&front)]);
}

fn is_stopped_after_send(why: Why, while_it_lets_go: bool, then: &str) -> End {
  let (world, app) = notes();
  let window = world.window(&app, "b.txt", [button("Send")]);
  let send = world.number("Send");
  let is_sent = Rc::new(Cell::new(false));
  world.when_pressed("Send", {
    let is_sent = is_sent.clone();
    move |_| is_sent.set(true)
  });
  let mut hands = Hands::seeing(&world);
  let call = hands.listening.call(MINUTE);
  let stop = call.stop.clone();
  if while_it_lets_go {
    world.when_given_back(move |_| stop.now(why));
  } else {
    world.watch(&window, move || {
      if is_sent.get() {
        stop.now(why);
      }
      String::new()
    });
  }
  let code = format!("{WINDOW} win.look(); win.press({send});\n{then}");
  hands.does_in(&call, Work::Script(code))
}

#[test]
fn computer_ends_when_it_is_stopped_while_it_tells_what_has_changed() {
  for while_it_lets_go in [true, false] {
    for (then, at) in [("", ""), ("win.press(99)", " in line 2")] {
      let end = is_stopped_after_send(Why::Esc, while_it_lets_go, then);
      let said = format!("Failed{at}: The user pressed Esc, and that ends the call.");
      assert!(end.failed && end.by_esc && end.text.starts_with(&said), "{end:?}");
    }
  }
}

#[test]
fn computer_says_why_a_script_has_failed_also_when_the_time_ends_after_it() {
  for while_it_lets_go in [true, false] {
    let end = is_stopped_after_send(Why::Late, while_it_lets_go, "win.press(99)");
    let why =
      "Failed in line 2: There is no control 99 in what you have seen of this window. Look at all of it. Done before";
    assert!(end.failed && end.text.starts_with(why), "{end:?}");
    let end = is_stopped_after_send(Why::Late, while_it_lets_go, "");
    assert!(!end.failed, "{end:?}");
  }
}

#[test]
fn computer_lets_go_of_the_keys_before_it_breaks() {
  let (world, _) = notes();
  world.when_pressed("Save", |_| panic!("on purpose"));
  let mut hands = Hands::new(&world);
  let code = format!("{WINDOW} win.look(); try {{ win.press(3) }} catch {{ while (true) {{}} }}");
  let broken = catch_unwind(AssertUnwindSafe(|| hands.run(&code)));
  assert_eq!(broken.unwrap_err().downcast_ref::<&str>(), Some(&"on purpose"));
  assert_eq!(world.hands_given_back(), 1);
}

#[test]
fn computer_keeps_the_memory_of_an_agent() {
  let (world, _) = notes();
  let mut hands = Hands::new(&world);
  hands.says("memory.name = 'kept'; memory.list = [1, 2]");
  assert_eq!(hands.says("return memory"), "{\"name\":\"kept\",\"list\":[1,2]}");
  hands.fails("memory.name = 'changed'; computer.open('Nope')");
  assert_eq!(hands.says("return memory.name"), "changed");
  for (code, why) in [
    ("memory = 5", "`memory` is no longer an object."),
    ("memory.self = memory", "`memory` cannot be written as JSON."),
    (
      "memory.long = 'x'.repeat(300000)",
      "`memory` holds 294 KB, and only 256 KB are kept.",
    ),
  ] {
    let said = hands.says(code);
    assert_eq!(said, format!("{why} So it stays as it was before this call."));
    assert_eq!(hands.says("return memory.name"), "changed");
  }
  assert_eq!(hands.says("'text'"), "Done. Nothing was shown.");
}

#[test]
fn computer_cuts_an_answer_that_is_too_long() {
  let (world, _) = notes();
  let mut hands = Hands::seeing(&world);
  let said = hands.says("for (let n = 0; n < 1000; n++) show('ж'.repeat(1024))");
  assert!(said.len() < 29 * 1024 && said.starts_with("жж"), "{}", said.len());
  assert!(
    said.ends_with(
      "[Here 1973 KB more were shown than an answer can have. Look inside of one control, or show less at once.]"
    ),
    "{}",
    &said[said.len() - 200..]
  );

  let code = format!("{WINDOW} for (let n = 0; n < 20; n++) show(win.look({{ picture: true }}));");
  assert_eq!(hands.run(&code).pictures.len(), 20);
  let end = hands.run(&code.replace("20", "21"));
  assert!(
    end.failed && end.text.contains("One call takes no more than 20 pictures."),
    "{}",
    end.text
  );
  assert_eq!(end.pictures.len(), 20);
  let twice = hands.run(&format!(
    "{WINDOW} const look = win.look({{ picture: true }}); show(look, look);"
  ));
  assert_eq!(twice.pictures.len(), 1);
  assert_eq!(twice.text.matches(NOTES).count(), 1);
  assert!(twice.text.ends_with("[Picture 1, as above]"), "{}", twice.text);
}

#[test]
fn computer_shortens_only_looks_the_agent_has_seen() {
  let world = MadeUp::new();
  let fields = (0..50).map(|i| field(&format!("Item {i}"), "old"));
  let window = world.window(&world.app("Notes"), "many", fields);
  let mut hands = Hands::seeing(&world);
  hands.says(&format!("{WINDOW} win.look();"));
  let first = hands.says(LOOK);
  assert!(first.contains("Item 49"), "{first}");
  let end = hands.run(&format!("{WINDOW} return win.look({{picture:true}})"));
  assert!(
    end.text.contains("[controls unchanged]") && !end.text.contains("Item 49"),
    "{}",
    end.text
  );
  assert_eq!(end.pictures.len(), 1);
  hands.view_context += 1;
  assert_eq!(hands.says(LOOK), first);
  assert_eq!(
    hands.says(&format!("{WINDOW} return win.look().includes('Item 49')")),
    "true"
  );
  world.sets(&window, "Item 20", "new");
  let changed = hands.says(LOOK);
  assert!(
    changed.contains("[Changes") && changed.contains("Item 20\" = \"new") && !changed.contains("Item 49"),
    "{changed}"
  );
  assert!(changed.contains("Item 15") && changed.contains("Item 22"), "{changed}");
  let all = hands.says(&format!("{WINDOW} show(win.look()); show(win.look({{full:true}}))"));
  assert!(
    all.contains("Item 49") && !all.contains("[controls unchanged]"),
    "{all}"
  );
  assert!(
    hands
      .says(&format!("{WINDOW} return {{view:win.look()}}"))
      .contains("Item 49")
  );
  let item = last_number(&all, "Item 20");
  assert!(
    hands
      .says(&format!("{WINDOW} return win.look({{inside:{item}}})"))
      .contains("Item 20")
  );
  hands.says(LOOK);
  hands.says(&format!("{WINDOW} win.set({item}, 'another')"));
  world.sets(&window, "Item 20", "new");
  assert!(hands.says(LOOK).contains("Item 20"));
  hands.who = who("another");
  assert!(hands.says(LOOK).contains("Item 49"));
}

#[test]
fn computer_shows_the_same_controls_once_and_keeps_the_picture() {
  let (world, _) = notes();
  let mut hands = Hands::seeing(&world);
  for code in [
    "show(win.look()); show(win.look({picture:true}))",
    "show(win.look({picture:true})); show(win.look())",
  ] {
    let end = hands.run(&format!("{WINDOW} {code}"));
    assert_eq!(end.text, format!("{NOTES}\n[Picture 1: \"a.txt\" of Notes, 400 x 300]"));
    assert_eq!(end.pictures.len(), 1);
  }
  let said = hands.says(&format!(
    "{WINDOW} show('x', 'x'); show(win.look()); show(win.look()); win.set(2, 'new'); show(win.look());"
  ));
  assert!(said.starts_with(&format!("x\nx\n{NOTES}\n")), "{said}");
  assert_eq!(said.matches("button \"Save\"").count(), 2, "{said}");
  assert!(said.contains("\"Name\" = \"new\""), "{said}");
}
