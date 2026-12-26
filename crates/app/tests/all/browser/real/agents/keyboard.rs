use simpleharness_ui::browser::Question;

use super::*;
use crate::browser::keyboard::TEXT;

impl Real<'_> {
  /// The person writes a letter each time that the window goes on, until the agent has its answer.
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

  fn waits(&mut self, time: Duration) {
    let began = Instant::now();
    while began.elapsed() < time {
      self.own.screen.turn();
      thread::sleep(Duration::from_millis(20));
    }
  }

  #[track_caller]
  fn until(&mut self, what: &str, holds: impl Fn(&mut Self) -> bool) {
    let began = Instant::now();
    while !holds(self) {
      assert!(began.elapsed() < PATIENCE, "{what}: {}", self.own.screen.texts());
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
  };
  let press = |on: Option<&str>, keys: &str| Does::Press {
    on: on.map(text),
    keys: keys.into(),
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
    };
    real.does_while_they_write(does, &mut written).unwrap();
  }
  let looked = real.look();
  assert!(looked.contains(r#"text field "Name" = "Ske""#), "{looked}");
  for does in [
    Does::Fill {
      on: name.clone(),
      text: "Ada".into(),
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
    let (stage, folder) = (super::super::super::stage(), Folder::new());
    let mut real = Real::shows(&stage, &folder, &site.page(&format!("/later?{what},3500")));
    let opens = |real: &mut Real<'_>| {
      real.page().opens().get_untracked().is_some()
        || real.own.tabs() > 1
        || real.own.screen.asked_for_a_file().is_some()
    };
    // The person is in the page and thinks. lurq_browser waits as well, by a clock of its own.
    real.presses(100.0, 20.0);
    real.own.screen.wait(REST);
    real.waits(REST);
    let began = Instant::now();
    real.is_done(click("Later"));
    assert!(began.elapsed() < Duration::from_millis(3500), "it is over before that");
    while began.elapsed() < Duration::from_millis(4_800) {
      assert!(!opens(&mut real), "{what}");
      real.own.screen.turn();
      thread::sleep(Duration::from_millis(20));
    }
    real.presses(100.0, 140.0);
    real.until("the person can", opens);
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

#[test]
fn browser_real_agent_does_not_leave_a_page_that_asks_first() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::super::stage(), Site::new(), Folder::new());
  let mut real = Real::shows(&stage, &folder, &site.page("/leaves"));
  real.presses(100.0, 20.0);
  real.types("Harbour");
  real.own.screen.wait(REST);
  let press = |keys: &str| Does::Press {
    on: None,
    keys: keys.into(),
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
