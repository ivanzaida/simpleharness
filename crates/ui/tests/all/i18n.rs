use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::mpsc::channel;
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::Duration;

use lurq::app::App;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::approval::{FileChange, Part as Side};
use simpleharness_link::changes::Lines;
use simpleharness_ui::code::Stands;
use simpleharness_ui::diff::{self, Diff};
use simpleharness_ui::i18n::check::{Crate, Files};
use simpleharness_ui::i18n::{self, ENGLISH, Part, TEXTS, Texts, Words};
use simpleharness_ui::message_box::{MessageBox, Press, State};
use simpleharness_ui::output::{Output, Printed};
use simpleharness_ui::reply::{Pressed, Reply};
use simpleharness_ui::rows::changed;

use crate::support::Screen;

const FERRIES: Texts = Texts {
  language: "en",
  json_by_file: &[(
    "ferries",
    r#"{
      "leave": {
        "one": "{{count}} ferry leaves {{harbour}}",
        "other": "{{count}} ferries leave {{harbour}}"
      },
      "many": { "one": "One ferry", "other": "{{count}} ferries" },
      "late": "{{ferry}} is late in {{harbour}}",
      "only_in_english": "Timetable"
    }"#,
  )],
};

const UKRAINIAN: Texts = Texts {
  language: "uk",
  json_by_file: &[
    (
      "ferries",
      r#"{
        "leave": {
          "one": "З гавані {{harbour}} виходить {{count}} пором",
          "few": "З гавані {{harbour}} виходять {{count}} пороми",
          "many": "З гавані {{harbour}} виходить {{count}} поромів"
        },
        "late": "У гавані {{harbour}} запізнюється {{ferry}}"
      }"#,
    ),
    (
      "message_box",
      r#"{
        "attach": "Додати зображення",
        "message": "Повідомлення",
        "send": "Надіслати"
      }"#,
    ),
    (
      "code",
      r#"{
        "characters_left_out": {
          "one": "… ще {{count}} символ",
          "few": "… ще {{count}} символи",
          "many": "… ще {{count}} символів"
        }
      }"#,
    ),
    ("copy", r#"{ "copy": "Копіювати" }"#),
    ("send_later", r#"{ "send_later": "Надіслати пізніше" }"#),
    (
      "diff",
      r#"{
        "line_ends": {
          "changed": "Кінці рядків: {{is}}, а були {{was}}",
          "unix": "Unix",
          "windows": "Windows"
        },
        "moved_from": "Раніше {{path}}"
      }"#,
    ),
    ("output", r#"{ "not_shown": "Попередні {{size}} не показано" }"#),
    (
      "reply",
      r#"{ "beside": "Відкрити в бічній панелі", "code": "Код", "picture": "Зображення" }"#,
    ),
    (
      "words",
      r#"{ "size": { "kilobytes": "{{number}} КБ" }, "thousands": "\u00a0" }"#,
    ),
  ],
};

fn app() -> App {
  let app = App::new();
  i18n::install(&app, &[FERRIES, UKRAINIAN]);
  app
}

#[test]
fn i18n_has_every_text_of_the_components_and_none_too_many() {
  let faults = Crate::read("ui", &TEXTS).faults();
  assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}

#[test]
fn i18n_says_a_number_as_its_language_does() {
  let app = app();
  let words = Words::of_app(&app);
  let leave = |many| words.t_count_args("ferries.leave", many, [("harbour", "Odesa")]);
  for (many, says) in [
    (0, "0 ferries leave"),
    (1, "1 ferry leaves"),
    (2, "2 ferries leave"),
    (5, "5 ferries leave"),
    (11, "11 ferries leave"),
    (21, "21 ferries leave"),
    (1_234, "1,234 ferries leave"),
    (1_234_567, "1,234,567 ferries leave"),
  ] {
    assert_eq!(*leave(many), format!("{says} Odesa"));
  }
  assert_eq!(&*words.t_count("ferries.many", 1), "One ferry");
  assert_eq!(&*words.t_count("ferries.many", 3), "3 ferries");

  i18n::speak(&app, "uk");
  for (many, says) in [
    (0, "виходить 0 поромів"),
    (1, "виходить 1 пором"),
    (2, "виходять 2 пороми"),
    (5, "виходить 5 поромів"),
    (11, "виходить 11 поромів"),
    (21, "виходить 21 пором"),
    (1_234, "виходять 1\u{a0}234 пороми"),
  ] {
    assert_eq!(*leave(many), format!("З гавані Odesa {says}"));
  }
}

#[test]
fn i18n_puts_values_where_the_language_has_them() {
  let app = app();
  let words = Words::of_app(&app);
  let late = || words.t_args("ferries.late", [("ferry", "{{harbour}}"), ("harbour", "Odesa")]);
  let part = |text: &str| Part::Text(text.to_owned());
  let place = |name: &str| Part::Place(name.to_owned());
  assert_eq!(&*late(), "{{harbour}} is late in Odesa");
  assert_eq!(
    words.t_parts("ferries.late"),
    [place("ferry"), part(" is late in "), place("harbour")]
  );
  i18n::speak(&app, "uk");
  assert_eq!(&*late(), "У гавані Odesa запізнюється {{harbour}}");
  assert_eq!(
    words.t_parts("ferries.late"),
    [
      part("У гавані "),
      place("harbour"),
      part(" запізнюється "),
      place("ferry"),
    ]
  );
}

struct Wrong {
  asked: fn(&Words) -> String,
  fault: &'static str,
  read_instead: &'static str,
}

const WRONG_IN_UKRAINIAN: [Wrong; 6] = [
  Wrong {
    asked: |words| words.t("ferries.sunk").to_string(),
    fault: "there is no text `ferries.sunk` in `uk`",
    read_instead: "ferries.sunk",
  },
  Wrong {
    asked: |words| words.t("ferries.only_in_english").to_string(),
    fault: "there is no text `ferries.only_in_english` in `uk`",
    read_instead: "Timetable",
  },
  Wrong {
    asked: |words| words.t_count("ferries.many", 1).to_string(),
    fault: "there is no text `ferries.many.one` in `uk`",
    read_instead: "One ferry",
  },
  Wrong {
    asked: |words| words.t_args("ferries.late", [("ferry", "Kobzar")]).to_string(),
    fault: "the text `ferries.late` in `uk` gets no value for its place `harbour`",
    read_instead: "Kobzar is late in ",
  },
  Wrong {
    asked: |words| {
      let values = [("ferry", "Kobzar"), ("harbour", "Odesa"), ("day", "Monday")];
      words.t_args("ferries.late", values).to_string()
    },
    fault: "the text `ferries.late` in `uk` has no place `day`",
    read_instead: "Kobzar is late in Odesa",
  },
  Wrong {
    asked: |words| format!("{:?}", words.t_parts("ferries.sunk")),
    fault: "there is no text `ferries.sunk` in `uk`",
    read_instead: r#"[Text("ferries.sunk")]"#,
  },
];

#[test]
fn i18n_ends_a_test_where_a_text_is_wrong() {
  let app = app();
  i18n::speak(&app, "uk");
  let words = Words::of_app(&app);
  for Wrong { asked, fault, .. } in WRONG_IN_UKRAINIAN {
    let ended = catch_unwind(AssertUnwindSafe(|| asked(&words)));
    let why = ended.expect_err(fault).downcast::<String>().unwrap();
    assert_eq!(*why, fault);
  }
}

static LOG: Mutex<Vec<String>> = Mutex::new(Vec::new());

#[test]
fn i18n_gives_a_person_english_and_tells_the_log_once() {
  let app = app();
  i18n::speak(&app, "uk");
  i18n::fall_back_on_english(&app, |fault| LOG.lock().unwrap().push(fault.to_owned()));
  let words = Words::of_app(&app);
  for _ in 0..2 {
    for Wrong {
      asked, read_instead, ..
    } in WRONG_IN_UKRAINIAN
    {
      assert_eq!(asked(&words), read_instead);
    }
  }
  let log = LOG.lock().unwrap();
  for Wrong { fault, .. } in WRONG_IN_UKRAINIAN {
    assert_eq!(log.iter().filter(|logged| *logged == fault).count(), 1, "{fault}");
  }
}

#[test]
fn i18n_changes_the_words_that_are_shown_and_nothing_that_was_written() {
  let text = Signal::new(String::new());
  let (written, focus) = (text.clone(), Signal::new(0));
  let agent: Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync> = Arc::new(|_| Row::new().into());
  let on_press: Arc<dyn Fn(Press) + Send + Sync> = Arc::new(|_| {});
  let mut screen = Screen::of((640, 300), move |ctx| {
    let of_lurq = ctx.app_ref().locale().common.close.clone();
    let message = MessageBox {
      id: "message".into(),
      text: written.clone(),
      hint: String::new(),
      suggestion: None,
      edits: None,
      pictures: [].into(),
      sees_no_pictures: false,
      state: State::Ready,
      delivery: Default::default(),
      agent_works: false,
      focus: focus.clone(),
      caret: Signal::new(None),
      names_files: true,
      names: Signal::new(None),
      agent: agent.clone(),
      on_press: on_press.clone(),
    };
    Column::new()
      .child(message)
      .child(Row::new().id("of-lurq").child(Text::new(&of_lurq)))
      .into()
  });
  i18n::add(screen.app(), &UKRAINIAN);
  screen.click("message-text");
  screen.write("Fix the timetable");
  for (language, [message, attach, send, close]) in [
    (ENGLISH, ["Message", "Attach pictures", "Send", "Close"]),
    ("uk", ["Повідомлення", "Додати зображення", "Надіслати", "Закрити"]),
    (ENGLISH, ["Message", "Attach pictures", "Send", "Close"]),
  ] {
    i18n::speak(screen.app(), language);
    screen.settle();
    assert_eq!(screen.label("message"), message);
    assert_eq!(screen.label("message-text"), message);
    assert_eq!(screen.label("message-attach"), attach);
    assert_eq!(screen.label("message-send"), send);
    assert_eq!(screen.text("of-lurq"), close);
    assert_eq!(text.get_untracked(), "Fix the timetable");
    assert_eq!(screen.value("message-text"), "Fix the timetable");
    assert_eq!(screen.focus().as_deref(), Some("message-text"));
  }
}

#[test]
fn i18n_says_anew_what_was_worked_out_before() {
  let change = Arc::new(FileChange {
    path: "new.csv".to_owned(),
    before: Some(Side::Whole("one\n".to_owned())),
    after: Some(Side::Whole("one\r\n".to_owned())),
  });
  let printed = |text: &str, bytes_before: u64| {
    Signal::new(Printed {
      pieces: vec![text.into()],
      bytes_before,
      is_there: true,
      is_over: true,
      ..Printed::default()
    })
  };
  let (short, long) = (printed("ferry", 2000), printed(&"x".repeat(4003), 0));
  let on_press: Arc<dyn Fn(Pressed) + Send + Sync> = Arc::new(|_| {});
  let mut screen = Screen::of((640, 1200), move |_| {
    let diff = Diff {
      id: "diff".into(),
      label: "new.csv".into(),
      change: change.clone(),
      moved_from: Some("old.csv".into()),
      is_proposed: false,
      shown: diff::Shown::default(),
    };
    let output = |id: &str, printed: &Signal<Printed>| Output {
      id: id.into(),
      label: "Ferry".into(),
      has_heading: false,
      printed: printed.clone(),
      stands: Stands::InChat,
    };
    let reply = Reply {
      id: "reply".into(),
      text: "![](https://a.example/ferry.png)\n\n~~~\nferry\n~~~".into(),
      grows: false,
      on_press: on_press.clone(),
    };
    let lines = Lines {
      added: 1204,
      removed: 0,
    };
    Column::new()
      .child(changed(lines))
      .child(diff)
      .child(output("short", &short))
      .child(output("long", &long))
      .child(reply)
      .into()
  });
  i18n::add(screen.app(), &UKRAINIAN);
  let in_english = [
    "+1,204",
    "Moved from old.csv",
    "Line ends changed from Unix to Windows",
    "2 KB before this are not shown",
    "x … 3 more characters",
    "Picture",
    "Code",
  ];
  let in_ukrainian = [
    "+1\u{a0}204",
    "Раніше old.csv",
    "Кінці рядків: Windows, а були Unix",
    "Попередні 2 КБ не показано",
    "x … ще 3 символи",
    "Зображення",
    "Код",
  ];
  for (language, says) in [(ENGLISH, in_english), ("uk", in_ukrainian), (ENGLISH, in_english)] {
    i18n::speak(screen.app(), language);
    screen.settle();
    for says in says {
      assert!(screen.shows(says), "{says}");
    }
    let left_out = match language {
      ENGLISH => " … 3 more characters",
      _ => " … ще 3 символи",
    };
    screen.click("long");
    screen.key("Ctrl+A");
    screen.key("Ctrl+C");
    assert!(screen.copied().unwrap().ends_with(left_out), "in {language}");
  }
}

#[test]
fn i18n_changes_the_language_in_a_memo_too() {
  let (done, is_done) = channel();
  thread::spawn(move || {
    let app = app();
    let words = Words::of_app(&app);
    let memo = Memo::new(move || words.t("words.thousands"));
    let before = memo.get();
    i18n::speak(&app, "uk");
    let _ = done.send((before, memo.get()));
  });
  let says = is_done.recv_timeout(Duration::from_secs(10));
  assert_eq!(says, Ok((",".into(), "\u{a0}".into())), "it does not wait for ever");
}

fn files<const MANY: usize>(files: [(&str, &str); MANY]) -> Files {
  let files = files.into_iter();
  files
    .map(|(name, content)| (name.to_owned(), content.to_owned()))
    .collect()
}

#[test]
fn i18n_check_finds_what_a_person_would_read_in_the_code() {
  let source = r##"
    #![expect(dead_code, reason = "Not a text")]
    // "Not a text"
    /* "Not a text" */
    const TITLE: &str = "Ferry times";
    const NAME: &str = "ferry-times";
    fn shown<'a>(name: &'a str, quote: char) -> Element {
      let mark = if quote == '"' { "Quoted" } else { "ferry" };
      assert!(name != "Not a text", "Not a text either");
      tracing::warn!("{name} is not a text");
      let kind = match name {
        "Monday" | "Tuesday" => "Weekday",
        "Sunday" if quote == '\'' => "nothing".to_owned(),
        _ => format!("{quote} s"),
      };
      let more = count(3, "ferry late", r#"ferries "late""#);
      let many = (Text::new("ferry"), tip(more, "ferries"), item("one", "all"));
      on_page(ctx, "Ctrl+N", move || {
        desk.say("There is no ferry yet");
        true
      });
      field("Address:", "address:");
      match key {
        _ => Text::new("Inside a match"),
      }
      Row::new()
        .id("Not a text")
        .describe("a11y_role", "alert")
        .describe("a11y_name", "alert")
        .describe("a11y_name", format!("Remove {name}"))
        .child(icon("trash"))
        .child(Text::new("late"))
        .child("two \
                lines")
    }
    #[cfg(test)]
    mod tests {
      fn text() -> &'static str { "Not a text" }
    }
    const LAST: &str = "Können";
    #[test]
    fn alone() { Text::new("Not a text"); }
  "##;
  let demo = Crate {
    code_by_path: files([("demo/src/ferry.rs", source)]),
    ..Crate::default()
  };
  let expected = [
    (5, "Ferry times"),
    (8, "Quoted"),
    (12, "Weekday"),
    (13, "nothing"),
    (14, "{quote} s"),
    (16, "ferry late"),
    (16, "ferries \"late\""),
    (17, "ferry"),
    (17, "ferries"),
    (17, "one"),
    (17, "all"),
    (19, "There is no ferry yet"),
    (22, "Address:"),
    (24, "Inside a match"),
    (29, "alert"),
    (30, "Remove {name}"),
    (32, "late"),
    (33, "two \\\n                lines"),
    (40, "Können"),
  ]
  .map(|(line, text)| format!("demo/src/ferry.rs:{line}: “{text}” stands in the code and belongs into `i18n`"));
  assert_eq!(demo.faults(), expected);
}

#[test]
fn i18n_check_finds_keys_and_texts_that_do_not_belong_together() {
  let demo = Crate {
    texts_by_language: [
      (
        ENGLISH.to_owned(),
        files([
          ("common", r#"{ "cancel": "Cancel" }"#),
          (
            "ferries",
            r#"{
              "late": "{{ferry}} is late",
              "many": { "one": "{{count}} ferry", "other": "{{count}} ferries" },
              "nobody": "Nobody reads this",
              "Loud": "{ferry} is loud",
              "torn": { "one": "{{count}} of {{all}}", "other": "{{count}}" },
              "twice": "Close"
            }"#,
          ),
        ]),
      ),
      (
        "uk".to_owned(),
        files([
          ("common", r#"{ "cancel": "Скасувати" }"#),
          (
            "ferries",
            r#"{
              "late": "{{harbour}} запізнюється",
              "many": { "one": "пором", "other": "{{count}} пороми" },
              "Loud": "Гучно",
              "torn": "Рвано",
              "twice": "Закрити",
              "more": "Більше"
            }"#,
          ),
        ]),
      ),
    ]
    .into(),
    english_of_others: files([
      ("ferries", r#"{ "twice": "Close" }"#),
      ("common", r#"{ "stop": "Stop" }"#),
    ]),
    code_by_path: files([(
      "demo/src/ferry.rs",
      r#"
        let key = if is_late { "ferries.late" } else { "ferries.gone" };
        words.t("ferries.many");
        words.t_count("ferries.late", 3);
        words.t("harbour.name");
        words.t(&format!("ferries.{name}"));
        ctx.memo(move || words.t("common.stop"));
        (words.t_count("ferries.torn", 1), words.t("ferries.twice"), "ferries.Loud")
      "#,
    )]),
    code_of_others_by_path: files([("other/src/ferry.rs", r#"words.t("ferries.Loud")"#)]),
  };
  let faults = demo.faults();
  let expected = [
    "demo/src/ferry.rs:2: there is no text `ferries.gone`",
    "demo/src/ferry.rs:3: the text `ferries.many` needs a number",
    "demo/src/ferry.rs:4: the text `ferries.late` has no forms for a number",
    "demo/src/ferry.rs:5: there is no text `harbour.name`",
    "demo/src/ferry.rs:6: the key `ferries.{name}` is put together, so that nobody can tell what is used",
    "nobody uses the text `common.cancel`",
    "nobody uses the text `ferries.nobody`",
    "`ui` has a text `ferries.twice` as well",
    "the text `ferries.Loud` in `en` has a key that is not in small letters",
    "the text `ferries.Loud` in `en` has a brace that belongs to no place: {ferry} is loud",
    "the text `ferries.torn` in `en` has other places than the English one: {{count}}",
    "there is no text `ferries.nobody` in `uk`",
    "the text `ferries.Loud` in `uk` has a key that is not in small letters",
    "the text `ferries.late` in `uk` has other places than the English one: {{harbour}} запізнюється",
    "the text `ferries.many` in `uk` has the forms {\"one\", \"other\"} and needs {\"few\", \"many\", \"one\"}",
    "the text `ferries.more` in `uk` is not there in English",
    "the text `ferries.torn` in `uk` has forms for a number in one language alone",
    "the text `ferries.torn` in `uk` has other places than the English one: Рвано",
  ];
  assert_eq!(faults, expected, "{}", faults.join("\n"));
}
