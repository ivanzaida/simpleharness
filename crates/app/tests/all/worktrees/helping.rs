use lurq::app::events::MouseButton;
use simpleharness::place::Pane;
use simpleharness_link::agent::{Limit, Standing};
use simpleharness_link::chat::{Now, Question, Reply};
use simpleharness_link::helper::{Stage as At, Stopper};
use simpleharness_link::messages::Ask;
use simpleharness_link::question::Choice;
use simpleharness_link::turn::Ended;
use simpleharness_link::worktree::{Stage as Made, Stand};
use simpleharness_ui::presses::{DOUBLE, TO_SEE_IT};

use super::{SECOND, goes_to, looks, opened, restored, says};
use crate::support::conversation::{Conversation, helper};
use crate::support::helping::{
  LAST_ROW, Order, REVIEW, ROUTES, WINTER, asks_to_run, at_its_limit, became, changes, delegates, ended, folder_of,
  has_failed, side_by_side, went_on, with_lines,
};
use crate::support::scene::{
  self, CODEX, CSV, FERRY_TIMES, NORTHWIND, ROUTES as ROUTES_CHAT, claude, codex, deepseek_flash, time, world_with,
};
use crate::support::screen::Screen;
use crate::support::stage::Stage;
use crate::support::worktrees::contents;
use crate::support::world::World;

const GROUPS: &str = "1 waits for you, 2 running, 1 done";

fn helpers(screen: &mut Screen<'_>, helper: Option<u32>) {
  screen.desk.side.widen(520.0, true);
  screen.desk.side.open(Pane::Helpers { helper });
  screen.awaits_id("close-helpers");
  screen.settle();
  screen.wait(TO_SEE_IT);
}

fn rows(screen: &Screen<'_>) -> Vec<String> {
  screen.ids("pane-helper-")
}

fn row(helper: u32) -> String {
  format!("pane-helper-{helper}")
}

fn begins(name: &str) -> (Conversation, Order<'_>) {
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.said("Let helpers do them side by side.");
  scene::begins(&mut chat, &claude());
  (chat, Order::of(name, codex()))
}

fn stage_with(mut chat: Conversation) -> Stage {
  chat.ends_at(scene::now());
  Stage::with(world_with(chat))
}

fn limited(until: Option<u64>, accounts: &[&str]) -> impl Fn(&mut World) {
  let limits: Vec<_> = accounts
    .iter()
    .map(|account| Limit {
      account: (*account).to_owned(),
      model: None,
      ran_as: Vec::new(),
      until,
    })
    .collect();
  move |world| world.limits.clone_from(&limits)
}

#[test]
fn helping_side_by_side_is_seen_in_one_look() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  screen.until("somebody has looked", |screen| {
    says(screen, "branch-of-2").contains("2 commits")
  });
  assert_eq!(rows(&screen), [ROUTES, WINTER, REVIEW, LAST_ROW].map(row));
  assert_eq!(
    says(&screen, &row(ROUTES)),
    "routes · DeepSeek +38 −12 waits for you Stop"
  );
  let winter = says(&screen, &row(WINTER));
  assert!(
    winter.starts_with("winter · Claude Code +212 −40") && winter.ends_with("min Stop"),
    "{winter}"
  );
  assert_eq!(says(&screen, &row(REVIEW)), "review of last-row · DeepSeek 49 s Stop");
  assert_eq!(says(&screen, &row(LAST_ROW)), "last-row · Codex +23 −1 done");
  assert!(screen.shows(GROUPS), "{}", screen.texts());
  assert_eq!(
    says(&screen, "branch-of-2"),
    "winter · from main +212 −40 2 commits, 1 file not committed"
  );
  for line in [
    "Started last-row with Codex in a worktree",
    "Started winter with Claude Code in a worktree",
    "Started routes with DeepSeek in a worktree",
    "Started review of last-row with DeepSeek only reads",
    "last-row is done · 2 commits · 4 min 12 s",
  ] {
    let shown = says(&screen, "lines");
    assert!(shown.contains(line), "“{line}” is not in “{shown}”");
  }
  assert!(screen.shows("routes waits for your answer"), "the box says who");
  let approval = says(&screen, "approval-body");
  assert_eq!(
    approval, "routes · DeepSeek · Main · deepseek-flash Run cargo bench",
    "and nothing of another folder"
  );
  assert_eq!(looks(&stage), 1, "only at the one that is shown");
}

#[test]
fn helping_lines_of_a_helper_and_its_branch_agree() {
  let order = Order::of("winter", claude()).in_worktree(12);
  let mut chat = Conversation::new(CSV, FERRY_TIMES, "Last CSV row missing", 0);
  chat.said("Let a helper do it.");
  scene::begins(&mut chat, &claude());
  delegates(&mut chat, WINTER, &order);
  changes(&mut chat, WINTER, "src/time.rs", 4, 1);
  changes(&mut chat, WINTER, "src/time.rs", 2, 1);
  chat.ends_at(scene::now());
  let mut world = world_with(chat);
  world.has_worktree(12, CSV, Some(WINTER), with_lines(contents("winter", 0, 0, &[]), 5, 1));
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  screen.until("somebody has looked", |screen| {
    says(screen, "branch-of-2").contains("+5 −1")
  });
  let helper = says(&screen, &row(WINTER));
  assert!(helper.contains("+5 −1") && !helper.contains("+6 −2"), "{helper}");
  assert!(says(&screen, "branch-of-2").contains("+5 −1"));
}

#[test]
fn helping_has_a_name_for_a_screen_reader() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  assert_eq!(screen.label(&row(ROUTES)), "routes, DeepSeek, waits for you");
  assert_eq!(screen.label(&row(WINTER)), "winter, Claude Code, working");
  assert_eq!(screen.label(&format!("stop-{}", row(WINTER))), "Stop winter");
  assert_eq!(
    screen.label("approval"),
    "routes · DeepSeek · Main · deepseek-flash asks you to allow this"
  );
  screen.until("somebody has looked", |screen| {
    says(screen, "branch-of-2").contains("2 commits")
  });
  assert_eq!(
    screen.label("branch-of-2"),
    "Branch winter, from main, 2 commits, 1 file not committed"
  );
}

#[test]
fn helping_can_be_done_with_the_keyboard() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  goes_to(&mut screen, &row(ROUTES), "Tab");
  screen.key("Down");
  assert_eq!(screen.focus(), Some(row(WINTER)));
  screen.key("Down");
  assert_eq!(screen.focus(), Some(row(REVIEW)));
  screen.key("Enter");
  screen.settle();
  assert_eq!(screen.said(&row(REVIEW), "a11y_selected").as_deref(), Some("true"));
  assert!(!screen.is_there("branch-of-4"), "it has no worktree");
  goes_to(&mut screen, &format!("stop-{}", row(REVIEW)), "Tab");
  screen.key("Enter");
  screen.until("it is stopped", |screen| {
    says(screen, &row(REVIEW)).contains("stopped by you")
  });
  assert_eq!(screen.focus(), Some(row(REVIEW)));
  goes_to(&mut screen, &row(WINTER), "Up");
  screen.key("Enter");
  goes_to(&mut screen, "branch-of-2", "Tab");
  screen.wait(TO_SEE_IT);
  screen.key("Enter");
  screen.awaits_id("branch-of-2-menu");
  screen.settle();
  goes_to(&mut screen, "branch-of-2-changes", "Down");
  screen.key("Enter");
  screen.awaits_id("close-changes");
}

#[test]
fn helping_the_menu_of_a_branch_shows_the_changes_of_that_helper() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(ROUTES));
  screen.click("branch-of-3");
  screen.awaits_id("branch-of-3-remove");
  assert!(says(&screen, "branch-of-3-remove").ends_with("waits for you"));
  assert!(screen.is_dimmed("branch-of-3-remove"));
  screen.picture("helper-worktree-menu");
  screen.click("branch-of-3-open");
  assert_eq!(stage.opened_folders(), [folder_of("routes")]);
  screen.wait(DOUBLE);
  screen.click("branch-of-3");
  screen.awaits_id("branch-of-3-changes");
  screen.settle();
  screen.click("branch-of-3-changes");
  screen.awaits_id("close-changes");
  let asked = stage.asked(|ask| match ask {
    Ask::FileChange { path, .. } => Some(path.clone()),
    _ => None,
  });
  let path = format!(r"{}\src\routes.rs", folder_of("routes"));
  assert_eq!(asked.last(), Some(&path));
  assert_eq!(
    says(&screen, &format!("changed-file-{path}")),
    "routes.rs · src, by routes · DeepSeek +38 −12"
  );
}

#[test]
fn helping_who_needs_you_comes_first() {
  let (mut chat, _) = begins("");
  let until = Some(time("2026-03-12 16:00"));
  type Does = fn(&mut Conversation, u32, Option<u64>);
  let ends: [(&str, Does); 10] = [
    ("done", |chat, number, _| ended(chat, number, Ended::Done, None)),
    ("by-you", |chat, number, _| ended(chat, number, Ended::Stopped, None)),
    ("by-the-agent", |chat, number, _| {
      ended(chat, number, Ended::Stopped, Some(Stopper::Agent));
    }),
    ("broken", |chat, number, _| ended(chat, number, has_failed(), None)),
    ("cut", |chat, number, _| ended(chat, number, Ended::Interrupted, None)),
    ("queued", |chat, number, _| chat.stage(number, At::WaitsForPlace)),
    ("being-made", |chat, number, _| chat.stage(number, At::MakesWorktree)),
    ("works", |_, _, _| {}),
    ("limited", |chat, number, until| {
      ended(chat, number, at_its_limit(until), None)
    }),
    ("asks", |chat, number, _| {
      asks_to_run(chat, number, "Codex", FERRY_TIMES, "cargo bench");
    }),
  ];
  for (number, (name, does)) in (1..).zip(ends) {
    delegates(&mut chat, number, &Order::of(name, codex()));
    does(&mut chat, number, until);
  }
  chat.wait(200);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(8));
  screen.click("more-pane-helper");
  screen.leave();
  screen.settle();
  let shown: Vec<_> = rows(&screen).iter().map(|id| says(&screen, id)).collect();
  assert_eq!(
    shown,
    [
      "asks · Codex waits for you Stop",
      "limited · Codex at its limit until 16:00 Go on",
      "being-made · Codex making its worktree Stop",
      "works · Codex 3 min Stop",
      "queued · Codex starts when another is done Stop",
      "broken · Codex failed Go on",
      "cut · Codex broke off Go on",
      "done · Codex done",
      "by-you · Codex stopped by you Go on",
      "by-the-agent · Codex stopped by Claude Code Go on",
    ]
  );
  assert!(
    screen.shows("1 waits for you, 5 stopped, 2 running"),
    "{}",
    screen.texts()
  );
  screen.picture("helpers-ten");
}

#[test]
fn helping_twenty_of_which_nine_wait() {
  let (mut chat, _) = begins("");
  let long = "a review of every departure and arrival between all of the islands in the winter";
  for number in 1..=20 {
    let name = match number {
      1 => long,
      2 | 3 => "tests",
      4 => "⛴️ ferries 👩‍👩‍👧",
      _ => "routes",
    };
    let order = Order::of(name, codex());
    delegates(&mut chat, number, &order);
    if number <= 9 {
      asks_to_run(&mut chat, number, "Codex", FERRY_TIMES, &format!("cargo test {number}"));
    }
  }
  changes(&mut chat, 1, "src/routes.rs", 12_345, 6_789);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  helpers(&mut screen, None);
  assert!(screen.shows("9 wait for you, 11 running"), "{}", screen.texts());
  assert_eq!(says(&screen, "more-wait"), "8 more wait");
  assert!(says(&screen, "approval").starts_with("a review of every departure"));
  assert!(
    says(&screen, &row(1)).contains("+12,345 −6,789 waits for you"),
    "numbers never give way"
  );
  screen.click("more-pane-helper");
  screen.leave();
  assert_eq!(rows(&screen), (1..=20).map(row).collect::<Vec<_>>());
  screen.resize(1000, 700);
  screen.settle();
  for part in ["place-of-panes", "page"] {
    assert_eq!(screen.sticks_out_of(part), [""; 0]);
  }
  screen.picture("helpers-twenty");
}

#[test]
fn helping_a_press_counts_only_for_the_approval_that_was_read() {
  let (mut chat, _) = begins("");
  for (number, name) in [(1, "routes"), (2, "winter"), (3, "docs")] {
    delegates(&mut chat, number, &Order::of(name, codex()));
    asks_to_run(&mut chat, number, "Codex", FERRY_TIMES, &format!("cargo test {name}"));
  }
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  screen.wait(SECOND);
  assert_eq!(says(&screen, "more-wait"), "2 more wait");
  let (x, y) = screen.bounds("approval-allow").center();
  let first = stage.world(|world| world.chat(CSV).unwrap().open_questions()[0]);
  // Another window has answered, and the next one takes its place under the pointer.
  let allows = Reply::Decision(simpleharness_link::approval::Decision::Allow { offer: None });
  stage.chat(CSV, |chat| chat.answered(first, allows));
  screen.until("the next one is there", |screen| {
    says(screen, "approval-body").contains("winter")
  });
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.key("Ctrl+Enter");
  screen.settle();
  let answers = || stage.asked(|ask| matches!(ask, Ask::Answer { .. }).then_some(()));
  assert_eq!(answers(), [], "nobody has read it yet");
  assert_eq!(says(&screen, "more-wait"), "1 more waits");
  screen.wait(SECOND);
  screen.click("approval-allow");
  screen.until("the last one is there", |screen| {
    says(screen, "approval-body").contains("docs")
  });
  assert_eq!(answers().len(), 1);
  assert!(!screen.is_there("more-wait"));
}

#[test]
fn helping_renders_what_one_can_press_for_no_word_of_a_helper() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(REVIEW));
  for (front, shown) in [("Helpers", None), ("Changes", Some(Pane::Changes { file: None }))] {
    if let Some(shown) = shown {
      screen.desk.side.open(shown);
      screen.settle();
    }
    let renders = screen.renders(|screen| {
      for word in ["It ", "is ", "right."] {
        screen
          .stage
          .chat(CSV, |chat| chat.as_helper(WINTER, |chat| chat.text(word)));
        screen.settle();
      }
    });
    for own in ["Chat", "Asking", "ApprovalRow", "MessageBox", "Panes", "Works", front] {
      assert_eq!(renders.get(own), None, "{own}: {renders:?}");
    }
  }
}

#[test]
fn helping_a_question_that_only_the_program_answers_holds_nobody_back() {
  let (mut chat, order) = begins("docs");
  delegates(&mut chat, 1, &order);
  let choice = Choice {
    question: "What should it be called?".to_owned(),
    options: Vec::new(),
    several: false,
  };
  chat.asks(helper("Codex", "Claude Code", 1), Question::Choices(vec![choice]));
  asks_to_run(&mut chat, 1, "Codex", FERRY_TIMES, "cargo doc");
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  assert!(
    says(&screen, "question").contains("docs · Codex"),
    "{}",
    says(&screen, "question")
  );
  assert!(says(&screen, "question").contains("1 more waits"));
  assert!(screen.shows("docs waits for your answer"));
}

#[test]
fn helping_a_row_that_is_pressed_is_the_one_that_was_meant() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  let stop = format!("stop-{}", row(WINTER));
  screen.hover(&stop);
  let (x, y) = screen.bounds(&stop).center();
  stage.chat(CSV, |chat| {
    for question in chat.open_questions() {
      chat.answered(question, Reply::Dropped);
    }
    ended(chat, ROUTES, Ended::Done, None);
  });
  screen.until("another one has ended", |screen| {
    says(screen, &row(ROUTES)).ends_with("done")
  });
  assert_eq!(
    rows(&screen),
    [ROUTES, WINTER, REVIEW, LAST_ROW].map(row),
    "nothing moves"
  );
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.until("it is stopped", |screen| {
    says(screen, &row(WINTER)).contains("stopped by you")
  });
  let stopped = stage.asked(|ask| match ask {
    Ask::StopHelper { helper, .. } => Some(*helper),
    _ => None,
  });
  assert_eq!(stopped, [WINTER]);
  screen.wait(DOUBLE);
  screen.leave();
  assert_eq!(rows(&screen)[0], row(REVIEW), "the only one that works");
}

/// The pointer comes only with the press, as that of somebody who has read the list from afar.
#[test]
fn helping_a_press_right_after_the_list_was_sorted_stops_nobody() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  let stop = |helper| format!("stop-{}", row(helper));
  screen.leave();
  let (x, y) = screen.bounds(&stop(ROUTES)).center();
  stage.chat(CSV, |chat| {
    for question in chat.open_questions() {
      chat.answered(question, Reply::Dropped);
    }
    ended(chat, ROUTES, Ended::Done, None);
  });
  screen.until("the next one stands there", |screen| rows(screen)[0] == row(WINTER));
  assert_eq!(screen.bounds(&stop(WINTER)).center(), (x, y));
  let stopped = || {
    stage.asked(|ask| match ask {
      Ask::StopHelper { helper, .. } => Some(*helper),
      _ => None,
    })
  };
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.settle();
  assert_eq!(stopped(), [0; 0]);
  assert_eq!(screen.said(&stop(WINTER), "a11y_busy"), None);
  screen.wait(TO_SEE_IT);
  screen.click_at(x, y, MouseButton::Left, 1);
  screen.until("it is stopped", |_| !stopped().is_empty());
  assert_eq!(stopped(), [WINTER]);
}

#[test]
fn helping_a_press_right_after_the_branch_has_moved_opens_no_menu() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  let before = screen.bounds("branch-of-2").y;
  let more = Order::of("one more", deepseek_flash());
  stage.chat(CSV, |chat| delegates(chat, 9, &more));
  screen.until("there is one more", |screen| rows(screen).len() == 5);
  assert!(screen.bounds("branch-of-2").y > before);
  screen.press_without_a_pointer("branch-of-2");
  screen.settle();
  assert!(!screen.is_there("branch-of-2-menu"));
  screen.click("branch-of-2");
  screen.settle();
  assert!(!screen.is_there("branch-of-2-menu"));
  screen.wait(TO_SEE_IT);
  screen.click("branch-of-2");
  screen.awaits_id("branch-of-2-menu");
}

/// The first look at a worktree takes git a second or more.
#[test]
fn helping_nothing_moves_in_a_question_while_it_is_read() {
  let stage = Stage::with(side_by_side());
  let looks = stage.holds_replies(|ask| matches!(ask, Ask::LookAtWorktree(_)));
  let mut screen = opened(&stage);
  screen.awaits_id("approval");
  let shown = |screen: &mut Screen<'_>| (says(screen, "approval-body"), screen.bounds("approval-allow").center());
  let before = shown(&mut screen);
  assert_eq!(before.0, "routes · DeepSeek · Main · deepseek-flash Run cargo bench");
  helpers(&mut screen, Some(ROUTES));
  looks.go();
  screen.until("somebody has looked", |screen| {
    says(screen, "branch-of-3").contains("not committed")
  });
  screen.desk.side.close(&Pane::Helpers { helper: Some(ROUTES) });
  screen.settle();
  assert_eq!(shown(&mut screen), before);
}

#[test]
fn helping_a_helper_ends_while_its_menu_is_open() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  screen.click("branch-of-2");
  screen.awaits_id("branch-of-2-remove");
  screen.until("somebody has looked", |screen| {
    says(screen, "branch-of-2-remove").ends_with("still working")
  });
  stage.chat(CSV, |chat| ended(chat, WINTER, Ended::Done, None));
  screen.until("it can be removed now", |screen| {
    says(screen, "branch-of-2-remove") == "Remove worktree"
  });
  assert!(screen.is_there("branch-of-2-menu"));
  assert_eq!(
    says(&screen, "branch-of-2"),
    "winter · from main +212 −40 not merged, 1 file not committed"
  );
}

#[test]
fn helping_the_folder_of_a_helper_is_gone() {
  let mut world = side_by_side();
  world.tree(11).stand = Stand::Gone;
  let stage = Stage::with(world);
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(LAST_ROW));
  screen.awaits_id("restore-branch-of-1");
  assert_eq!(says(&screen, "branch-of-1"), "last-row · folder is gone Restore");
  screen.click("restore-branch-of-1");
  screen.until("it is there again", |screen| !screen.is_there("restore-branch-of-1"));
  assert_eq!(restored(&stage), 1);
}

#[test]
fn helping_in_a_worktree_is_said_only_until_that_is_removed() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  let says_worktree = |screen: &Screen<'_>, helper: u32| {
    let row = format!("helper-{helper}");
    screen.is_there(&row).then(|| says(screen, &row).contains("worktree"))
  };
  let remove = |tree| {
    stage.change(move |world| {
      world.tree(tree).worktree.stage = Made::Removed;
      world.tree(tree).stand = Stand::Gone;
    });
  };
  screen.until("somebody has looked", |screen| {
    says_worktree(screen, WINTER) == Some(true) && says_worktree(screen, ROUTES) == Some(true)
  });
  remove(12);
  screen.until("it is removed", |screen| says_worktree(screen, WINTER) == Some(false));
  assert_eq!(says_worktree(&screen, ROUTES), Some(true), "that one is still there");

  screen.open(ROUTES_CHAT);
  screen.settle();
  remove(13);
  screen.open(CSV);
  screen.until("it was removed meanwhile", |screen| {
    says_worktree(screen, ROUTES) == Some(false)
  });

  stage.change(|world| {
    world.tree(12).worktree.stage = Made::Made;
    world.tree(12).stand = Stand::There(contents("winter", 2, 2, &[]));
  });
  screen.until("it is there again", |screen| {
    says_worktree(screen, WINTER) == Some(true)
  });

  helpers(&mut screen, Some(WINTER));
  screen.until("its page is there", |screen| {
    says(screen, "branch-of-2").contains("2 commits")
  });
  remove(12);
  screen.until("its page says so too", |screen| {
    says(screen, "branch-of-2").contains("removed")
  });
}

#[test]
fn helping_goes_on_after_a_limit_with_an_account_that_is_free() {
  let until = Some(time("2026-03-12 16:00"));
  let set = |accounts: &[&str]| {
    let (mut chat, order) = begins("importer");
    delegates(&mut chat, 1, &order.in_worktree(11));
    ended(&mut chat, 1, at_its_limit(until), None);
    let stage = stage_with(chat);
    stage.change(limited(until, accounts));
    stage.change(|world| world.standings.insert(NORTHWIND.to_owned(), Ok(Standing::default())));
    stage
  };
  let button = format!("go-on-{}", row(1));

  let stage = set(&[CODEX]);
  let mut screen = opened(&stage);
  helpers(&mut screen, None);
  assert_eq!(says(&screen, &button), "Go on with Northwind client");
  assert_eq!(screen.label(&button), "Let importer go on with Northwind client");
  let held = stage.holds(|ask| matches!(ask, Ask::GoOnHelper { .. }));
  screen.double_click(&button);
  screen.until("it is asked", |_| !went_on(&stage).is_empty());
  screen.wait(DOUBLE);
  screen.click(&button);
  screen.settle();
  held.go();
  screen.until("it works again", |screen| screen.is_there(&format!("stop-{}", row(1))));
  assert_eq!(went_on(&stage), [(1, Some(NORTHWIND.to_owned()))]);

  let stage = set(&[CODEX, NORTHWIND]);
  let mut screen = opened(&stage);
  helpers(&mut screen, None);
  assert_eq!(says(&screen, &button), "Go on", "nobody is free, but one can still try");
  let why = "The account is at its limit.";
  stage.refuses(|ask| matches!(ask, Ask::GoOnHelper { .. }), why);
  screen.click(&button);
  screen.awaits(why);
  assert_eq!(went_on(&stage), [(1, None)]);
}

#[test]
fn helping_a_limit_whose_time_is_over_is_no_longer_one() {
  let (mut chat, order) = begins("importer");
  delegates(&mut chat, 1, &order);
  let until = Some(scene::now() + 60_000);
  ended(&mut chat, 1, at_its_limit(until), None);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  helpers(&mut screen, None);
  assert!(says(&screen, &row(1)).contains("at its limit until"));
  screen.wait(61 * SECOND);
  screen.until("its time is over", |screen| {
    says(screen, &row(1)).contains("was at its limit")
  });
  screen.click(&format!("go-on-{}", row(1)));
  screen.until("it works again", |screen| screen.is_there(&format!("stop-{}", row(1))));
  assert_eq!(went_on(&stage), [(1, None)]);
}

#[test]
fn helping_goes_on_only_where_that_helps() {
  let (mut chat, order) = begins("importer");
  delegates(&mut chat, 1, &order);
  ended(&mut chat, 1, Ended::Done, None);
  let mut older = Order::of("older", codex());
  older.terms.works_for = None;
  delegates(&mut chat, 2, &older);
  ended(&mut chat, 2, Ended::Stopped, None);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  helpers(&mut screen, None);
  assert_eq!(screen.ids("go-on-"), [""; 0]);
}

#[test]
fn helping_the_box_says_how_many_work_when_the_agent_is_done() {
  let (mut chat, _) = begins("");
  for number in 1..=6 {
    delegates(&mut chat, number, &Order::of("tests", deepseek_flash()));
  }
  chat.ends(Ended::Done);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  screen.awaits("6 helpers are working");
  stage.chat(CSV, |chat| {
    for number in 2..=6 {
      ended(chat, number, Ended::Done, None);
    }
  });
  screen.awaits("1 helper is working");
  assert!(screen.is_there("message-stop"));
  stage.chat(CSV, |chat| ended(chat, 1, Ended::Done, None));
  screen.awaits("Ask for a follow-up");
}

#[test]
fn helping_the_chat_says_what_became_of_each() {
  let (mut chat, order) = begins("last-row");
  let order = order.in_worktree(11);
  delegates(&mut chat, 1, &order);
  chat.ends(Ended::Done);
  let until = Some(time("2026-03-12 16:00"));
  for (how, by, commits, files) in [
    (Ended::Done, None, &["one", "two"][..], &[][..]),
    (Ended::Done, None, &[], &["a.rs"]),
    (at_its_limit(until), None, &["one"], &[]),
    (Ended::Stopped, Some(Stopper::EndOfTurn), &[], &[]),
    (Ended::Interrupted, None, &[], &[]),
    (has_failed(), None, &[], &[]),
  ] {
    chat.add(became(1, &order, how, by, commits, files));
  }
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  let shown = says(&screen, "lines");
  for line in [
    "last-row is done · 2 commits · 4 min 12 s",
    "last-row is done · 1 file not committed · 4 min 12 s",
    "last-row has stopped · Codex is at its limit until 16:00 · 1 commit",
    "last-row was stopped with the turn",
    "last-row was cut off",
    "last-row has stopped · It ran out of words",
  ] {
    assert!(shown.contains(line), "“{line}” is not in “{shown}”");
  }
  let first = screen
    .ids("woken-")
    .into_iter()
    .find(|id| id.ends_with("-line"))
    .unwrap();
  screen.click(&first);
  screen.awaits_id("close-helpers");
  assert_eq!(screen.said(&row(1), "a11y_selected").as_deref(), Some("true"));
}

#[test]
fn helping_goes_on_while_nobody_looks() {
  let (mut chat, _) = begins("");
  for number in 1..=6 {
    delegates(&mut chat, number, &Order::of("tests", codex()));
  }
  chat.ends(Ended::Done);
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  helpers(&mut screen, None);
  assert!(screen.shows("6 running"));
  drop(screen);
  stage.chat(CSV, |chat| {
    ended(chat, 1, Ended::Done, None);
    asks_to_run(chat, 2, "Codex", FERRY_TIMES, "cargo bench");
  });
  let mut screen = opened(&stage);
  helpers(&mut screen, None);
  assert!(screen.shows("1 waits for you, 4 running, 1 done"), "{}", screen.texts());
}

#[test]
fn helping_breaks_off_with_the_runner() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  stage.crash();
  screen.until("the runner is back", |screen| {
    screen.wait(SECOND);
    says(screen, &row(WINTER)).ends_with("broke off Go on")
  });
  assert!(!screen.is_there("approval"));
  screen.until("somebody looks again", |screen| {
    says(screen, "branch-of-2").contains("not merged")
  });
}

#[test]
fn helping_files_are_opened_where_the_helper_works() {
  let stage = Stage::with(side_by_side());
  let mut screen = opened(&stage);
  helpers(&mut screen, Some(WINTER));
  screen.until("somebody has looked", |screen| {
    says(screen, "branch-of-2").contains("2 commits")
  });
  let explored = screen.ids("step-").into_iter();
  let explored = explored.filter(|id| says(&screen, id).starts_with("Explored 5 files"));
  let explored = explored.last().expect("the helper has read five files");
  screen.click(&explored);
  screen.settle();
  screen.click_text("3.csv");
  screen.until("the file has a tab", |screen| !screen.ids("close-file-").is_empty());
  let files = stage.asked(|ask| match ask {
    Ask::File { project, path } => Some((project.clone(), path.clone())),
    _ => None,
  });
  let path = format!(r"{}\tests/winter/3.csv", folder_of("winter"));
  assert_eq!(files, [(FERRY_TIMES.to_owned(), path)]);
}

#[test]
fn helping_a_chat_without_worktrees_looks_as_it_did() {
  let (mut chat, order) = begins("tests");
  delegates(&mut chat, 1, &order.waited_for());
  chat.listed.now = Now::Working;
  let stage = stage_with(chat);
  let mut screen = opened(&stage);
  helpers(&mut screen, None);
  assert!(!screen.is_there("branch-of-1"));
  assert_eq!(looks(&stage), 0);
}
