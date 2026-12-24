use std::sync::{Arc, Mutex};

use lurq::components::Column;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::settings::Theme;
use simpleharness_ui::accounts::{Help, Keyed, Said, card};
use simpleharness_ui::screen::{now, time};
use simpleharness_ui::theme::Shade;
use simpleharness_ui::usage::{AccountUsage, Allowance, Credits, ExtraUsage, Limit, NotAnswered, Says, heading};

use super::{
  DAY, FIVE_HOURS, WEEK, balance, dollars, extra, is_whole_in, last_ink, limit, money, of_model, resets, says,
};
use crate::accounts::times_shown_after_resting_at;
use crate::controls::{Paper, both, rgb};
use crate::support::Screen;

const NARROWEST: u32 = 404;
const DRAWN: u32 = 656;
const WIDEST: u32 = 800;
const SPARK: &str = "GPT-6.3-Codex-Spark";
const LONG: &str = "Harbour office team of the north and all that it has ever paid for";

fn account(name: &str, says: Says, helps: Option<Help>) -> AccountUsage {
  AccountUsage {
    id: "work".into(),
    agent: "Claude Code".into(),
    name: name.into(),
    says,
    helps,
    is_busy: false,
    on_press: Arc::new(|_| {}),
  }
}

fn numbers(allowances: Vec<Allowance>) -> Says {
  Says::Numbers {
    allowances: allowances.into(),
    not_answered: None,
  }
}

fn plan() -> Vec<Allowance> {
  vec![
    resets(FIVE_HOURS, 46, "2026-03-12 16:40"),
    resets(WEEK, 71, "2026-03-16 09:00"),
    extra(320, 2000),
  ]
}

fn shown_in(theme: Theme, wide: u32, account: AccountUsage) -> Screen {
  Screen::in_theme(theme, (wide, 480), move |_| {
    Column::new()
      .id("page")
      .width(wide as f32)
      .child(account.clone())
      .into()
  })
}

fn shown(account: AccountUsage) -> Screen {
  shown_in(Theme::Dark, DRAWN, account)
}

#[test]
fn usage_of_an_account_reads_as_one_sentence_a_line() {
  let all = vec![
    resets(FIVE_HOURS, 46, "2026-03-12 16:40"),
    resets(WEEK, 100, "2026-03-13 09:00"),
    Allowance::Limit(Limit {
      percent_used: None,
      ..limit(WEEK, 0)
    }),
    extra(320, 2000),
    Allowance::ExtraUsage(ExtraUsage {
      spent: dollars(320),
      of: None,
    }),
    Allowance::Credits(Credits::Left(587)),
    balance(money(56_100_000, "CNY")),
  ];
  let mut screen = shown(account("Work", numbers(all), None));
  assert_eq!(screen.label("work"), "Work");
  for (at, shows, read) in [
    (
      0,
      "5 hours 46% used resets at 16:40",
      "Work, 5 hours: 46% used, resets at 16:40",
    ),
    (
      1,
      "Week 100% used back tomorrow at 09:00",
      "Work, Week: 100% used, back tomorrow at 09:00",
    ),
    (2, "Week not known", "Work, Week: not known"),
    (
      3,
      "Extra usage 16% used $16.80 of $20.00 left",
      "Work, Extra usage: 16% used, $16.80 of $20.00 left",
    ),
    (4, "Extra usage $3.20 spent", "Work, Extra usage: $3.20 spent"),
    (5, "Credits 587 left", "Work, Credits: 587 left"),
    (6, "Balance ¥56.10 left", "Work, Balance: ¥56.10 left"),
  ] {
    let id = format!("work-{at}");
    assert_eq!(says(&screen, &id), shows);
    assert_eq!(screen.label(&id), read);
    assert_eq!(screen.is_there(&format!("bar-{id}")), [0, 1, 3].contains(&at), "{at}");
  }
  assert_eq!(screen.said("bar-work-0", "a11y_valuetext").as_deref(), Some("46% used"));
  assert_eq!(screen.said("bar-work-0", "a11y_name").as_deref(), Some("5 hours"));
}

#[test]
fn usage_of_an_account_without_numbers_is_one_line() {
  for (given, helps, shows) in [
    (Says::Asks, None, "Asking Claude Code"),
    (
      Says::Nothing(Said::trouble("Signed out")),
      Some(Help::SignIn),
      "Signed out Sign in",
    ),
    (
      Says::Nothing(Said::quiet("Not installed\nhere")),
      Some(Help::HowToInstall),
      "Not installed here How to install",
    ),
    (numbers(Vec::new()), None, "not known"),
  ] {
    let mut screen = shown(account("Work", given, helps));
    assert_eq!(says(&screen, "work"), format!("Work {shows}"));
    assert_eq!(screen.ids("work-"), ["work-0"]);
    assert_eq!(screen.bounds("work").height, 28.0 + 8.0);
  }
}

#[test]
fn usage_from_before_stays_and_says_from_when_it_is() {
  let before = |why: &str| Says::Numbers {
    allowances: plan().into(),
    not_answered: Some(NotAnswered {
      why: why.to_owned(),
      numbers_from: time("2026-03-12 14:10"),
    }),
  };
  let screen = shown(account("Work", before("Claude Code didn’t answer"), None));
  assert_eq!(screen.ids("work-").len(), 4);
  assert_eq!(
    says(&screen, "work-3"),
    "Claude Code didn’t answer. This is from 14:10."
  );
  let screen = shown(account("Work", before("It is signed out."), Some(Help::SignIn)));
  assert_eq!(says(&screen, "work-3"), "It is signed out. This is from 14:10. Sign in");
}

#[test]
fn usage_of_an_account_has_one_button_beside_what_it_helps() {
  let two = vec![
    Allowance::Credits(Credits::Left(3)),
    balance(dollars(842)),
    balance(money(56_100_000, "CNY")),
  ];
  let pressed = Arc::new(Mutex::new(Vec::new()));
  let adds = pressed.clone();
  let mut screen = shown(AccountUsage {
    agent: "DeepSeek".into(),
    on_press: Arc::new(move |help| adds.lock().unwrap().push(help)),
    ..account("Main", numbers(two), Some(Help::AddMoney))
  });
  assert_eq!(says(&screen, "work-1"), "Balance $8.42 left Add money");
  assert_eq!(screen.label("add-money-work"), "Add money to DeepSeek, Main");
  screen.click("add-money-work");
  screen.key("Shift+Tab");
  screen.key("Tab");
  assert_eq!(screen.focus().as_deref(), Some("add-money-work"));
  screen.key("Enter");
  assert_eq!(*pressed.lock().unwrap(), [Help::AddMoney, Help::AddMoney]);

  let screen = shown(account("Main", numbers(plan()), Some(Help::SignIn)));
  assert_eq!(says(&screen, "work-0"), "5 hours 46% used resets at 16:40 Sign in");
}

#[test]
fn usage_of_an_account_is_orange_only_where_little_is_left() {
  let from_before = |resets_at| {
    Allowance::Limit(Limit {
      resets_at: Some(resets_at),
      ..limit(WEEK, 100)
    })
  };
  let all = vec![
    resets(WEEK, 89, "2026-03-16 09:00"),
    resets(WEEK, 90, "2026-03-16 09:00"),
    from_before(now() - DAY),
    extra(320, 2000),
    balance(dollars(99)),
    balance(dollars(100)),
  ];
  for theme in both() {
    let mut paper = Paper(shown_in(theme, DRAWN, account("Work", numbers(all.clone()), None)));
    paper.hold_still();
    let orange = |paper: &mut Paper, at| last_ink(paper, &format!("work-{at}")) == rgb(Shade::Attention, theme);
    let is_orange: Vec<bool> = (0..all.len()).map(|at| orange(&mut paper, at)).collect();
    assert_eq!(is_orange, [false, true, false, false, true, false]);
  }
}

#[test]
fn usage_of_an_account_stands_as_drawn() {
  let mut screen = shown(account("Work", numbers(plan()), None));
  for at in 0..3 {
    let line = screen.bounds(&format!("work-{at}"));
    let bar = screen.bounds(&format!("bar-work-{at}"));
    assert_eq!((line.x, line.height), (176.0, 28.0));
    assert_eq!((bar.x, bar.width, bar.height), (272.0, 72.0, 8.0));
    assert_eq!(line.y, 4.0 + 28.0 * at as f32);
  }
  let mut screen = shown_in(Theme::Dark, WIDEST, account("Work", numbers(plan()), None));
  assert_eq!(screen.bounds("bar-work-1").width, 216.0);
}

#[test]
fn usage_of_an_account_cuts_nothing_but_its_name() {
  let of_fable = Limit {
    resets_at: Some(time("2026-09-28 09:00")),
    ..limit(WEEK, 12)
  };
  let mut all = plan();
  all.extend([
    of_model("Fable", of_fable),
    of_model(SPARK, limit(FIVE_HOURS, 100)),
    resets(30 * 24 * 60, 100, "2026-03-18 01:00"),
    balance(money(i64::MIN, "USD")),
    Allowance::Credits(Credits::Unlimited),
  ]);
  let whole = Says::Numbers {
    allowances: all.into(),
    not_answered: Some(NotAnswered {
      why: "Claude Code was asked for a while and said nothing at all, so it was stopped".into(),
      numbers_from: now(),
    }),
  };
  let refused = Says::Nothing(Said::trouble("DeepSeek doesn’t accept the key"));
  for scale in [1.0, 1.25, 1.5] {
    for wide in [NARROWEST, DRAWN, WIDEST] {
      for (says, helps) in [
        (&whole, Help::AddMoney),
        (&whole, Help::SignIn),
        (&refused, Help::ReplaceKey),
      ] {
        let mut screen = shown_in(Theme::Dark, wide, account(LONG, says.clone(), Some(helps)));
        screen.app().theme().set_text_scale(scale);
        screen.settle();
        assert_eq!(screen.sticks_out_of("page"), [""; 0], "{wide} wide, {scale} as large");
        let bars = screen.ids("bar-work-");
        let bars: Vec<_> = bars.iter().map(|bar| screen.bounds(bar)).collect();
        for bar in &bars {
          assert!(bar.width >= 24.0, "{bar:?} on {wide}, {scale} as large");
          assert_eq!(bar.x, bars[0].x, "on {wide}, {scale} as large");
        }
        if wide >= DRAWN && !bars.is_empty() {
          is_whole_in(&mut screen, "work-4", &format!("5 hours, {SPARK}"));
        }
      }
    }
  }
  let mut screen = shown(account(LONG, whole, None));
  let name = screen.bounds("work");
  is_whole_under_the_pointer(&mut screen, (name.x + 60.0, name.y + 18.0), LONG);
}

#[track_caller]
fn is_whole_under_the_pointer(screen: &mut Screen, at: (f32, f32), cut: &str) {
  let before = screen.texts().matches(cut).count();
  assert_eq!(times_shown_after_resting_at(screen, at, cut), before + 1);
}

#[test]
fn usage_of_an_account_cuts_the_name_of_a_limit_last() {
  let shown = |wide, model: &str| {
    let spark = Limit {
      resets_at: Some(time("2026-03-18 01:00")),
      ..limit(FIVE_HOURS, 100)
    };
    let all = numbers(vec![of_model(model, spark), extra(320, 2000)]);
    let mut screen = shown_in(Theme::Dark, wide, account(LONG, all, None));
    screen.settle();
    screen
  };
  for (wide, high) in [(WIDEST, 28.0), (DRAWN, 28.0), (460, 28.0 + 2.0 * 22.0)] {
    let mut screen = shown(wide, SPARK);
    is_whole_in(&mut screen, "work-0", &format!("5 hours, {SPARK}"));
    assert_eq!(screen.bounds("work-0").height, high, "{wide} wide");
  }
  for wide in [NARROWEST, DRAWN, WIDEST] {
    let mut screen = shown(wide, LONG);
    assert_eq!(screen.sticks_out_of("page"), [""; 0], "{wide} wide");
    let line = screen.bounds("work-0");
    let at = (line.x + 40.0, line.y + 14.0);
    is_whole_under_the_pointer(&mut screen, at, &format!("5 hours, {LONG}"));
  }
}

#[test]
fn usage_of_a_limit_of_unknown_length_is_a_line_like_any_other() {
  let unknown = Limit {
    minutes: None,
    ..limit(0, 61)
  };
  let all = numbers(vec![Allowance::Limit(unknown.clone()), of_model("Fable", unknown)]);
  let mut screen = shown(account("Work", all, None));
  for (at, name) in [(0, "Limit"), (1, "Limit, Fable")] {
    let id = format!("work-{at}");
    assert_eq!(says(&screen, &id), format!("{name} 61% used"));
    assert_eq!(screen.label(&id), format!("Work, {name}: 61% used"));
    assert_eq!(screen.said(&format!("bar-{id}"), "a11y_name").as_deref(), Some(name));
  }
}

#[test]
fn usage_of_one_account_renders_no_other_and_no_heading() {
  let share = Signal::new(46);
  let nothing: Arc<dyn Fn(Help) + Send + Sync> = Arc::new(|_| {});
  let mut screen = {
    let share = share.clone();
    Screen::of((DRAWN, 480), move |_| {
      let of = |id: &str, percent| AccountUsage {
        id: id.into(),
        on_press: nothing.clone(),
        ..account("Work", numbers(vec![Allowance::Limit(limit(WEEK, percent))]), None)
      };
      let agents = [("Claude Code", "claude", share.get()), ("Codex", "codex", 61)];
      let agents = agents.map(|(agent, id, percent)| Keyed {
        key: id.into(),
        agent: Column::new()
          .child(heading(&format!("usage-of-{id}"), agent))
          .child(of(id, percent)),
      });
      card(agents).into()
    })
  };
  let renders = screen.renders(|screen| {
    share.set(47);
    screen.settle();
  });
  assert_eq!(says(&screen, "claude-0"), "Week 47% used");
  assert_eq!(renders.get("Account"), Some(&1), "{renders:?}");
  assert_eq!(renders.get("Heading"), None, "{renders:?}");
}

#[test]
fn usage_that_is_asked_for_turns_until_it_comes() {
  let shows = Signal::new(account("Work", Says::Asks, None));
  let given = shows.clone();
  let mut screen = Screen::of((DRAWN, 200), move |_| Element::from(given.get()));
  assert_eq!(says(&screen, "work-0"), "Asking Claude Code");
  screen.hold_still();
  assert!(screen.draws_in(std::time::Duration::from_millis(500)) > 5);
  shows.set(account("Work", numbers(plan()), None));
  screen.settle();
  assert_eq!(says(&screen, "work-0"), "5 hours 46% used resets at 16:40");
  assert!(screen.draws_in(std::time::Duration::from_millis(500)) < 5);
}
