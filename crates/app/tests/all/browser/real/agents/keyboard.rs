use simpleharness_ui::browser::Question;
use simpleharness_ui::keys::IS_A_MAC;

use super::*;

impl Real<'_> {
  fn does_while_they_write(&mut self, does: Does, written: &mut String) -> PageAnswer {
    let site = self.site.clone();
    let call = self.own.asks(&who("Codex"), Some((self.number, &site)), does);
    let began = Instant::now();
    while self.own.answer(call).is_none() {
      assert!(began.elapsed() < PATIENCE, "it is not answered");
      let letter = char::from(b'a' + (written.len() % 26) as u8);
      self.own.screen.key(&letter.to_string());
      written.push(letter);
      self.own.screen.wait(Duration::from_millis(20));
      thread::sleep(Duration::from_millis(15));
    }
    self.own.answer(call).unwrap()
  }

  /// lurq_browser waits as well, by a clock of its own.
  fn thinks(&mut self) {
    self.own.screen.wait(REST);
    self.waits(REST);
  }

  fn waits(&mut self, time: Duration) {
    let began = Instant::now();
    while began.elapsed() < time {
      self.own.screen.turn();
      thread::sleep(Duration::from_millis(20));
    }
  }
}

#[test]
fn browser_real_agent_writes_in_its_page_and_you_in_your_message() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/import"));
  real.own.screen.click(TEXT);
  let mut written = String::new();
  let fill = |name: &str, value: &str| Does::Fill {
    on: text(name),
    text: value.into(),
    within: None,
  };
  let press = |on: Option<&str>, keys: &str| Does::Press {
    on: on.map(text),
    keys: keys.into(),
    within: None,
  };
  let looked = real.look();
  assert!(looked.contains(r#"text field "Name" empty"#), "{looked}");
  let name = looked.split('[').find(|line| line.contains("\"Name\"")).unwrap();
  let name = On::Number(name.split(' ').next().unwrap().parse().unwrap());
  // Before anybody has ever pressed in the page.
  for keys in ["Shift+S", "k", "e"] {
    let does = Does::Press {
      on: Some(name.clone()),
      keys: keys.into(),
      within: None,
    };
    real.does_while_they_write(does, &mut written).unwrap();
  }
  let looked = real.look();
  assert!(looked.contains(r#"text field "Name" = "Ske""#), "{looked}");
  for does in [
    Does::Fill {
      on: name.clone(),
      text: "Ada".into(),
      within: None,
    },
    press(None, "End"),
    press(None, "Shift+L"),
    click("Confirm"),
    click("Where am I"),
    click("Save"),
    Does::Scroll { right: 0.0, down: 90.0 },
  ] {
    real.does_while_they_write(does, &mut written).unwrap();
    assert_eq!(real.own.screen.focus().as_deref(), Some(TEXT));
  }
  let missing = real.does_while_they_write(fill("nothing of this name", "a"), &mut written);
  assert!(matches!(missing, Err(WhyNot::Failed(_))));
  let looked = real.look();
  assert!(looked.contains("Saved AdaL Harbour"), "{looked}");
  assert_eq!(real.own.screen.value(TEXT), written);
  assert!(!real.own.screen.is_there("browser-asks"));
  drop(real);
}

#[test]
fn browser_real_agent_opens_nothing_with_a_press_that_would_take_your_keys() {
  let _one = one_at_a_time();
  let site = Site::new();
  for what in ["picker", "window", "choose"] {
    // WebKit forgets sooner that somebody has pressed before a page opens a file.
    let after = if IS_A_MAC && what == "choose" { 900 } else { 3500 };
    let (stage, folder) = (super::super::super::stage(), Folder::new());
    let mut real = Real::shows(&stage, &folder, &site.page(&format!("/later?{what},{after}")));
    let opens = |real: &mut Real<'_>| {
      real.page().opens().get_untracked().is_some()
        || real.own.tabs() > 1
        || real.own.screen.asked_for_a_file().is_some()
    };
    // Beside all that takes letters.
    real.presses(100.0, 300.0);
    real.thinks();
    let began = Instant::now();
    real.is_done(click("Later"));
    let took = began.elapsed();
    assert!(took < Duration::from_millis(after), "it is over before that: {took:?}");
    while began.elapsed() < Duration::from_millis(4_800) {
      assert!(!opens(&mut real), "{what}");
      real.own.screen.turn();
      thread::sleep(Duration::from_millis(20));
    }
    real.presses(100.0, 140.0);
    real.until(&format!("{what} of the person"), opens);
    drop(real);
    has_ended(folder.path());
  }
}

#[test]
fn browser_real_agent_waits_until_you_have_answered_the_page() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/later?confirm,1500"));
  real.until("it asks", |real| real.page().asks().get_untracked().is_some());
  let asked = real.page().asks().get_untracked().unwrap();
  assert!(matches!(asked.asks, Question::Confirm { .. }), "{asked:?}");
  let own = real.site.clone();
  let page = Some((real.number, &*own));
  let calls = [click("Later"), Does::Look { of: None }].map(|does| real.own.asks(&who("Codex"), page, does));
  for call in calls {
    real.own.waits_for_the_person(call);
  }
  real.waits(Duration::from_secs(1));
  assert!(calls.iter().all(|call| real.own.answer(*call).is_none()));
  assert!(real.page().asks().get_untracked().is_some(), "it is still asked");
  real.own.screen.click("browser-asks-main");
  for call in calls {
    real.own.answers(call).unwrap();
  }
  drop(real);
}

#[cfg_attr(
  target_os = "macos",
  ignore = "lurq_browser 0.91 does not ask whether a page is to be left"
)]
#[test]
fn browser_real_agent_does_not_leave_a_page_that_asks_first() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/leaves"));
  real.presses(100.0, 20.0);
  real.types("Harbour");
  real.own.screen.click(TEXT);
  let press = |keys: &str| Does::Press {
    on: None,
    keys: keys.into(),
    within: None,
  };
  let now = real.is_done(press("F5"));
  assert_eq!(now.address.path(), "/leaves");
  assert!(
    now
      .problems
      .iter()
      .any(|said| said.text.contains("whether it may be left")),
    "{now:?}"
  );
  assert!(real.look().contains("Harbour"), "it is still there");
  assert!(!real.own.screen.is_there("browser-asks"));
  assert!(!real.page().loads().get_untracked());

  // It was not left, so what it asks from now on is asked.
  real.presses(100.0, 20.0);
  real.own.screen.key("Enter");
  let asks = |real: &mut Real<'_>| real.own.screen.is_there("browser-asks");
  real.until("the page says something", asks);
  real.own.screen.click("browser-asks-main");
  real.until("it has its answer", |real| !asks(real));
  real.own.screen.click("browser-reload");
  real.until("the person is asked", asks);
  assert_eq!(real.page().asks().get_untracked().unwrap().asks, Question::Leave);
  drop(real);
}

#[test]
fn browser_real_agent_leaves_you_the_password_that_you_are_writing() {
  let _one = one_at_a_time();
  let (site, folder) = (Site::new(), Folder::new());
  let fill = Does::Fill {
    on: On::Number(2),
    text: "Ada".into(),
    within: None,
  };
  let press = Does::Press {
    on: None,
    keys: "Backspace".into(),
    within: None,
  };
  let sends = |real: &mut Real<'_>| {
    let looked = real.look();
    assert!(looked.contains("filled") && !looked.contains("7731"), "{looked}");
    real.own.screen.key("Enter");
    let address = |real: &Real<'_>| real.page().address().get_untracked();
    real.until("it is sent", |real| address(real).contains("word="));
    assert!(address(real).ends_with(&format!("word={SECRET}")), "{}", address(real));
  };

  let stage = super::super::super::stage();
  let mut real = Real::shows(&stage, &folder, &site.page("/leaky"));
  let looked = real.look();
  assert!(looked.contains(r#"[2 text field "Name" empty]"#), "{looked}");
  real.presses(60.0, 40.0);
  real.types("Sker");
  real.thinks();
  let own = real.site.clone();
  let calls = [fill.clone(), press, click("Name")];
  let calls = calls.map(|does| real.own.asks(&who("Codex"), Some((real.number, &own)), does));
  for call in calls {
    real.until("it waits until the person has left the field", |real| {
      real.own.screen.wait(Duration::from_millis(100));
      real.own.waits_until(call) == Some(PersonHas::LeftThePage)
    });
  }
  real.thinks();
  real.types("ry-7731");
  assert!(calls.iter().all(|call| real.own.answer(*call).is_none()));
  assert!(real.look().contains(r#"text field "Name" empty"#));
  sends(&mut real);
  let answers = calls.map(|call| format!("{:?}", real.own.answers(call))).concat();
  assert!(!answers.contains("7731"), "{answers}");
  drop(real);

  let stage = super::super::super::stage();
  let mut real = Real::shows(&stage, &folder, &site.page("/leaky"));
  real.look();
  real.presses(60.0, 40.0);
  real.types("Sker");
  real.own.screen.click(TEXT);
  real.is_done(fill);
  real.own.screen.key("F6");
  real.rests();
  real.types("ry-7731");
  assert!(real.look().contains(r#"text field "Name" = "Ada""#));
  sends(&mut real);
  drop(real);
  has_ended(folder.path());
}

#[test]
fn browser_real_agent_leaves_you_the_editor_that_is_a_whole_body() {
  let _one = one_at_a_time();
  let (site, folder) = (Site::new(), Folder::new());
  for edited in ["frame", "design"] {
    let stage = super::super::super::stage();
    let mut real = Real::shows(&stage, &folder, &site.page(&format!("/editors?{edited}")));
    assert!(real.look().contains(r#"[1 text field "Name" empty]"#), "{edited}");
    real.presses(60.0, 60.0);
    real.types("Har");
    real.own.screen.click(TEXT);
    real.is_done(Does::Fill {
      on: On::Number(1),
      text: "Ada".into(),
      within: None,
    });
    real.own.screen.key("F6");
    real.rests();
    real.types("bour");
    let title = real.page().title().get_untracked();
    assert_eq!(title, "Written Harbour", "{edited}: {}", real.look());
    drop(real);
  }
  has_ended(folder.path());
}

#[test]
fn browser_real_page_says_whether_you_write_in_it() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::super::stage(), Site::new(), Folder::new());
  let port = site.address().rsplit_once(':').unwrap().1.to_owned();
  let mut real = Real::shows(
    &stage,
    &folder,
    &site.page(&format!("/kinds-of-field?localhost:{port}")),
  );
  let runtime = runtime();
  let is_used = |real: &Real<'_>| runtime.block_on(real.page().is_used_by_keys()).unwrap();
  assert!(!is_used(&real));
  for (place, (what, takes_letters)) in [
    ("a line", true),
    ("lines", true),
    ("a text that can be edited", true),
    ("something closed", true),
    ("a frame", true),
    ("a frame of another site", true),
    ("a checkbox", false),
    ("a button", false),
    ("a line that cannot be changed", true),
    ("words", false),
  ]
  .into_iter()
  .enumerate()
  {
    real.presses(30.0, 50.0 * place as f32 + 20.0);
    assert_eq!(is_used(&real), takes_letters, "{what}");
  }

  real.presses(30.0, 320.0);
  for (key, what) in [("Tab", "a button"), ("Shift+Tab", "a checkbox")] {
    real.own.screen.key(key);
    real.rests();
    assert!(is_used(&real), "{what} by keyboard");
  }
  drop(real);
}

#[test]
fn browser_real_agent_leaves_you_the_button_that_you_have_come_to_by_tab() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/presses"));
  real.presses(60.0, 30.0);
  for key in ["Tab", "Shift+Tab"] {
    real.own.screen.key(key);
    real.rests();
  }
  real.thinks();
  let own = real.site.clone();
  let elsewhere = click("Far from it");
  let call = real.own.asks(&who("Codex"), Some((real.number, &own)), elsewhere);
  real.until("it waits until the person has left the button", |real| {
    real.own.screen.wait(Duration::from_millis(100));
    real.own.waits_until(call) == Some(PersonHas::LeftThePage)
  });
  let presses_it = |real: &mut Real<'_>, times: &str| {
    real.own.screen.key("Enter");
    real.rests();
    let looked = real.look();
    assert!(looked.contains(times), "{times}: {looked}");
  };
  presses_it(&mut real, "Pressed 2");
  assert_eq!(real.own.answer(call), None);
  real.own.screen.click(TEXT);
  real.own.answers(call).unwrap();
  let comes_back = |real: &mut Real<'_>| {
    real.own.screen.key("F6");
    real.rests();
    assert!(runtime().block_on(real.page().is_used_by_keys()).unwrap());
  };
  comes_back(&mut real);
  presses_it(&mut real, "Pressed 3");

  real.own.screen.click(TEXT);
  real.thinks();
  let call = real.own.asks(&who("Codex"), Some((real.number, &own)), click("Press"));
  real.own.answers(call).unwrap();
  comes_back(&mut real);
  presses_it(&mut real, "Pressed 5");
  drop(real);
}

#[test]
fn browser_real_page_that_wants_to_close_stays_once_you_have_sent_it_elsewhere() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/fares"));
  real
    .own
    .screen
    .desk
    .show_beside(&Url::parse(&site.page("/links")).unwrap());
  let has_come = |real: &mut Real<'_>, title: &str| {
    real.page().title().get_untracked() == title && !real.page().loads().get_untracked()
  };
  real.until("the links are there", |real| has_come(real, "Links"));
  real.rests();
  real.presses(50.0, 170.0);
  let is_there = |real: &Real<'_>, path: &str| real.page().address().get_untracked() == site.page(path);
  real.until("the link has opened a window", |real| {
    real.own.tabs() == 3 && is_there(real, "/closes") && has_come(real, "Closes")
  });
  let page = std::sync::Arc::downgrade(&real.page());
  real.own.screen.click("browser-address");
  real.own.screen.key("Ctrl+A");
  site.lets_its_page_close();
  let wants = |real: &mut Real<'_>| real.page().wants_to_close().get_untracked();
  real.until("it wants to close", wants);
  real.own.screen.write(&site.page("/opened"));
  real.own.screen.key("Enter");
  real.until("it is there", |real| has_come(real, "Opened"));
  real.thinks();
  assert!(is_there(&real, "/opened") && real.own.tabs() == 3 && page.strong_count() > 0);

  real.presses(150.0, 150.0);
  real.until("a script of the next page has closed it", |real| real.own.tabs() == 2);
  assert_eq!(page.strong_count(), 0);
  drop(real);
}
