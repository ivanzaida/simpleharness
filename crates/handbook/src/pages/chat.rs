use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::changes::Lines;
use simpleharness_link::memory::{Background, Memory, SaidBefore, Written};
use simpleharness_link::question::ProposedPlan;
use simpleharness_ui::at_work::{self, AtWork, Does};
use simpleharness_ui::chat::{
  WithCommand, begins, byline, changes_line, file_link, goes_on_from, not_compacted, summed_up, your_message,
  your_message_with_command,
};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::explained::Explained;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::memory::{Opened, Unfolded};
use simpleharness_ui::picture::{MorePictures, Picture, Whose};
use simpleharness_ui::reply::Reply;
use simpleharness_ui::step::{Opens, State, Step, Word, step};
use simpleharness_ui::theme::{Space, Type};
use simpleharness_ui::to_the_end::ToTheEnd;
use simpleharness_ui::under_message::{Act, Runs, Shows, Sum, Under, UnderMessage};

use crate::pages::Page;
use crate::pages::pictures::{PAGE_AFTER, PRINTED, small, there};
use crate::show::{Shown, all, component, keeps};

pub const PAGE: Page = Page::of("chat", "Chat", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const COLUMN: f32 = 760.0;
const BOX: f32 = 680.0;
const NARROW: f32 = 360.0;
const DONE: State = State::Done { after: None };
const MINUTE: u64 = 60_000;
const HOUR: u64 = 60 * MINUTE;
const CSV: Lines = Lines { added: 1, removed: 1 };

fn draw(ctx: &mut Ctx) -> Element {
  let words = Words::of(ctx);
  all([
    component("chat::begins")
      .within(BOX, "In a project", begins(&words, "ferry-times"))
      .within(
        BOX,
        "In one with a long name",
        begins(&words, "northwind-harbour-office-timetable-import-2026"),
      ),
    component("chat::your_message")
      .within(
        COLUMN,
        "Short",
        message("message-short", "Run the tests and review the change."),
      )
      .within(
        COLUMN,
        "Long",
        message(
          "message-long",
          "The timetable import loses the last row of some CSV files. Find out why, fix it and add tests.",
        ),
      )
      .within(COLUMN, "More than twenty lines", message("message-folded", &sailings()))
      .within(
        COLUMN,
        "With files that are named",
        message(
          "message-names",
          "Does @src/import/csv.rs keep a line that has only spaces? Look at @tests/csv-samples/ and at \
           @\"docs/two words.md\" too.",
        ),
      )
      .within(
        COLUMN,
        "With a web address and a local server",
        message(
          "message-pages",
          "Compare https://ferries.example/routes with http://localhost:3000.",
        ),
      )
      .within(
        COLUMN,
        "With a file whose path is long",
        message(
          "message-long-name",
          r"Compare it with @E:\shared\harbour-office\timetables\2026\winter\checked-by-hand\winter-2026.csv please.",
        ),
      ),
    with_command(),
    under_message(ctx),
    component("chat::byline")
      .state("With its model", byline("Codex", "GPT-6.3-Astra"))
      .state("Without", byline("Claude Code", "")),
    steps(ctx),
    at_work(ctx),
    component("step::Thought")
      .within(COLUMN, "While thinking and opened later", thought("thought"))
      .within(NARROW, "In a narrow window", thought("thought-narrow")),
    component("chat::changes_line").within(
      COLUMN,
      "At rest",
      changes_line(&words, "changes", 2, Lines { added: 23, removed: 1 }, || {}),
    ),
    component("chat::summed_up")
      .within(COLUMN, "At rest", summed_up(&words, "DeepSeek"))
      .within(NARROW, "With little room", summed_up(&words, "Claude Code")),
    memory(),
    not_done(ctx),
    goes_on(ctx),
    of_a_command(ctx),
    way_to_the_end(),
  ])
}

fn way_to_the_end() -> Shown {
  let button = |id: &str, works: Option<&str>, has_new_answer| ToTheEnd {
    id: id.into(),
    works: works.map(Arc::from),
    has_new_answer,
    on_press: Arc::new(|| {}),
  };
  component("to_the_end::ToTheEnd")
    .state("The turn is over", button("to-the-end", None, false))
    .state("An answer has come", button("to-the-end-answered", None, true))
    .state("Codex works", button("to-the-end-codex", Some("Codex"), false))
    .state(
      "Claude Code works",
      button("to-the-end-claude", Some("Claude Code"), false),
    )
    .state(
      "Any other agent works",
      button("to-the-end-deepseek", Some("DeepSeek"), false),
    )
    .state(
      "An answer has come, and Codex works on",
      button("to-the-end-both", Some("Codex"), true),
    )
}

fn with_command() -> Shown {
  let of = |id: &str, text: &str, name: &str, file: Option<&str>| {
    let command = WithCommand {
      name: name.into(),
      file: file.map(Arc::from),
    };
    let (folds, opens) = (Arc::new(|| {}), Arc::new(|_| {}));
    at_the_right(your_message_with_command(id, text, Some(command), false, folds, opens))
  };
  let release = "/release only a patch, for the fix of the last row";
  component("chat::your_message_with_command")
    .within(
      COLUMN,
      "A skill, whose file can be opened",
      of(
        "message-skill",
        release,
        "release",
        Some(r"E:\code\ferry-times\.claude\skills\release\SKILL.md"),
      ),
    )
    .within(
      COLUMN,
      "One of ours, with a file that is named",
      of(
        "message-plan",
        "/plan Skip blank lines in @src/import/csv.rs",
        "plan",
        None,
      ),
    )
}

fn memory() -> Shown {
  let said = |number, text: &str| SaidBefore {
    number,
    text: text.into(),
    pictures: Vec::new(),
    command: None,
  };
  let written = Written {
    decided: "One reader for all operators. Each keeps its own list of columns.".into(),
    did_not_work: "Reading the columns by their place: `midnight_line` has one more.".into(),
    found_out: String::new(),
    stands: "6 of 14 are done and their tests pass. Next is `north_harbours.rs`.".into(),
  };
  let files = [
    "baltic_lines",
    "harbour_link",
    "island_ferries",
    "coast_lines",
    "fjord_express",
    "lake_boats",
  ];
  let short = Memory {
    said: vec![
      said(1, "The last row of a CSV file is missing."),
      said(
        20,
        "Let the importers of the other operators use the new reader as well, one after the other.",
      ),
    ],
    left_out: 0,
    changed_files: files.map(|name| format!("src/import/{name}.rs")).into(),
    written,
    ..Memory::default()
  };
  let whole = Memory {
    left_out: 9,
    plan: Some(ProposedPlan {
      title: "One reader for all".into(),
      plan: "1. Write the reader\n2. Move each operator".into(),
    }),
    goal: Some("All tests pass".into()),
    background: vec![
      Background::Task {
        id: 1,
        command: "cargo watch -x test".into(),
      },
      Background::Helper {
        id: 1,
        name: "tests".into(),
        agent: "DeepSeek".into(),
      },
    ],
    ..short.clone()
  };
  let opened = |id: &str, memory: Memory, is_unfolded| Opened {
    id: id.into(),
    memory: memory.into(),
    unfolded: Signal::new(Unfolded {
      words: is_unfolded,
      files: is_unfolded,
    }),
    on_link: Arc::new(|_| {}),
  };
  component("memory::Opened")
    .within(COLUMN, "Below its line", opened("memory", short, false))
    .within(
      COLUMN,
      "With all that it can have, unfolded",
      opened("memory-whole", whole.clone(), true),
    )
    .within(NARROW, "With little room", opened("memory-narrow", whole, false))
}

fn not_done(ctx: &mut Ctx) -> Shown {
  let mut of = |id: &str, why: &str| {
    let again = quiet("Try again").id(id).on_click(|_| {});
    not_compacted(ctx, why, Some(again))
  };
  let limit = "Codex could not compact this chat: its account is at its limit until 20:00";
  let long = "Claude Code could not compact this chat. Claude Code was asked for the memory of this chat and has written none that can be used.";
  component("chat::not_compacted")
    .within(COLUMN, "It can be tried again", of("compact-again", limit))
    .within(NARROW, "With little room", of("compact-again-narrow", long))
}

fn goes_on(ctx: &mut Ctx) -> Shown {
  let mut from = |id: &str, chat: &str, is_there: bool| {
    let on_open = is_there.then(|| Arc::new(|| {}) as Arc<dyn Fn() + Send + Sync>);
    goes_on_from(ctx, id, chat, on_open)
  };
  let long = "Last CSV row missing in the timetable of the winter ferries";
  component("chat::goes_on_from")
    .within(COLUMN, "At rest", from("goes-on", "Last CSV row missing", true))
    .within(
      COLUMN,
      "The other chat was deleted",
      from("goes-on-gone", "Last CSV row missing", false),
    )
    .within(NARROW, "In one with a long name", from("goes-on-long", long, true))
}

fn of_a_command(ctx: &mut Ctx) -> Shown {
  let since = Clock::of(ctx).now() - 10_000;
  let poster = "generated-images/a-printed-winter-timetable.jpg";
  let far = "generated-images/2026/winter/checked-by-hand/a-printed-winter-timetable.jpg";
  let [alone, shown, long] = [
    ("script-file", poster),
    ("script-file-shown", poster),
    ("script-file-long", far),
  ]
  .map(|(id, path)| file_link(ctx, id, path, Arc::new(|| {})));
  let took = |millis| State::Done { after: Some(millis) };
  let started = |id: &str, text: &str, line: Step, shows: Vec<Element>| {
    let command = WithCommand {
      name: "generate-image".into(),
      file: Some(r"E:\code\ferry-times\.simpleharness\commands\generate-image.js".into()),
    };
    let (folds, opens) = (Arc::new(|| {}), Arc::new(|_| {}));
    let message = your_message_with_command(id, text, Some(command), false, folds, opens);
    let line = below(line, false).about([plain("/generate-image")]);
    let below = Column::new()
      .width(ALL)
      .spacing(Space::Sm)
      .child(line)
      .with_children(shows);
    Column::new()
      .width(ALL)
      .spacing(Space::Xl)
      .child(at_the_right(message))
      .child(below)
  };
  let picture = Picture {
    id: "script-picture".into(),
    label: "1 of 1 · a-printed-winter-timetable.jpg".into(),
    got: there(&PRINTED),
    whose: Whose::Tool,
    on_open: Arc::new(|| {}),
  };
  let markdown = Reply {
    id: "script-markdown".into(),
    text: "**Done.** Two boats leave later:\n\n| Route | Leaves |\n|---|---|\n| A1 | 07:40 |\n| A2 | 08:15 |".into(),
    grows: false,
    on_press: Arc::new(|_| {}),
  };
  let failed = State::Failed { after: Some(1000) };
  let failed = step("script-failed", failed, "Ran").result(Some("failed".into()));
  let reason = Text::new("timetable.png cannot be read.").variant(Type::Label.wrapped());
  component("chat::file_link")
    .within(COLUMN, "At rest", alone)
    .within(NARROW, "A long path", long)
    .within(
      COLUMN,
      "Under a command that you have started",
      started(
        "message-script",
        "/generate-image a printed winter timetable on a board --ratio 3:4",
        step("script-done", took(14_000), "Ran"),
        vec![picture.into(), shown, markdown.into()],
      ),
    )
    .within(
      COLUMN,
      "Under one that failed, its reason",
      started(
        "message-script-failed",
        "/generate-image the same in blue --from timetable.png",
        failed,
        vec![reason.into()],
      ),
    )
    .within(
      COLUMN,
      "Under one that runs, nothing yet",
      started(
        "message-script-running",
        "/generate-image a ferry at sunset",
        step("script-running", State::Running { since }, "Running"),
        vec![],
      ),
    )
}

fn under_message(ctx: &mut Ctx) -> Shown {
  let now = Clock::of(ctx).now();
  let under = |id: &str, under: Under, past: u64, acts: Vec<Act>| UnderMessage {
    id: id.into(),
    under,
    at: now - past,
    acts,
    sum: None,
    shows: Shows::Always,
    from: None,
  };
  let copies = |label: &str| Act::Copies {
    label_read_out: label.into(),
    text: "Run the tests and review the change.".into(),
  };
  let runs = |id: &'static str, symbol: &'static str, label: &str, label_read_out: &str, why_not_now: Option<&str>| {
    Act::Runs(Runs {
      id,
      symbol,
      label: label.into(),
      label_read_out: label_read_out.into(),
      why_not_now: why_not_now.map(Arc::from),
      on_press: Arc::new(|| {}),
    })
  };
  let forks = |label: &str| runs("fork", "split", "New chat from here", label, None);
  let goes_back = |label: &str, why_not_now: Option<&str>| {
    let short = "Go back to before this message";
    runs("back", "rotate-ccw", short, label, why_not_now)
  };
  let edits =
    |label: &str, why_not_now: Option<&str>| runs("edit", "pencil", "Edit and send again", label, why_not_now);
  let message = |why_not_now: Option<&str>| {
    vec![
      forks("New chat from here, before your message: Run the tests and review the change."),
      goes_back(
        "Go back to before your message: Run the tests and review the change.",
        why_not_now,
      ),
      edits(
        "Edit your message and send it again: Run the tests and review the change.",
        why_not_now,
      ),
      copies("Copy your message: Run the tests and review the change."),
    ]
  };
  component("under_message::UnderMessage")
    .within(
      COLUMN,
      "Under your message",
      at_the_right(under("under-message", Under::YourMessage, 3 * MINUTE, message(None))),
    )
    .within(
      COLUMN,
      "Under a reply",
      under(
        "under-reply",
        Under::Reply,
        0,
        vec![
          copies("Copy the reply of Codex: Done."),
          forks("New chat from here, after the reply of Codex: Done."),
        ],
      ),
    )
    .within(
      COLUMN,
      "Under a reply after several steps, with the sum of its turn",
      UnderMessage {
        sum: Some(Sum {
          steps: 15,
          lines: Some(Lines { added: 41, removed: 8 }),
          after: 99_000,
        }),
        ..under(
          "under-sum",
          Under::Reply,
          0,
          vec![
            copies("Copy the reply of Codex: Done."),
            forks("New chat from here, after the reply of Codex: Done."),
          ],
        )
      },
    )
    .within(
      COLUMN,
      "Under pictures alone",
      at_the_right(under(
        "under-pictures",
        Under::YourMessage,
        5 * HOUR,
        vec![
          forks("New chat from here"),
          goes_back("Go back to before this message", None),
          edits("Edit and send again", None),
        ],
      )),
    )
    .within(
      COLUMN,
      "Under a reply without words",
      under(
        "under-steps",
        Under::Reply,
        60 * 24 * HOUR,
        vec![forks("New chat from here")],
      ),
    )
    .within(
      COLUMN,
      "Under your message while an agent works",
      at_the_right(under(
        "under-not-now",
        Under::YourMessage,
        MINUTE,
        message(Some("Stop the agent first")),
      )),
    )
    .within(
      COLUMN,
      "Written on a phone, which is always said",
      at_the_right(UnderMessage {
        from: Some("Kim’s iPhone".into()),
        shows: Shows::WithThePointer,
        ..under("under-from", Under::YourMessage, MINUTE, message(None))
      }),
    )
    .within(
      COLUMN,
      "Not shown until the pointer or the focus is on it",
      at_the_right(UnderMessage {
        shows: Shows::WithThePointer,
        ..under("under-waits", Under::YourMessage, 24 * HOUR, message(None))
      }),
    )
}

fn sailings() -> String {
  let leaves = |at: usize| format!("A{},{:02}:{:02}", at % 3 + 1, 6 + at / 2, at % 2 * 30 + 10);
  let rows: Vec<String> = (0..32).map(leaves).collect();
  format!(
    "These are the times that the harbour office has sent:\n\nroute,leaves\n{}",
    rows.join("\n")
  )
}

fn at_the_right(shows: impl Into<Element>) -> Column {
  Column::new().width(ALL).align_items(Alignment::End).child(shows)
}

pub fn message(id: &str, text: &str) -> Element {
  let begins: (Arc<str>, Arc<str>, bool) = (id.into(), text.into(), false);
  keeps(begins, |_, kept| {
    let ((id, text, is_open), kept) = (kept.get(), kept.clone());
    let folds = move || kept.update(|(.., is_open)| *is_open = !*is_open);
    let on_press = Arc::new(|_| {});
    at_the_right(your_message(&id, &text, is_open, Arc::new(folds), on_press)).into()
  })
}

fn plain(says: &str) -> Word {
  Word::Plain(says.to_owned())
}

fn code(says: &str) -> Word {
  Word::Code(says.to_owned())
}

fn link(says: &str) -> Word {
  Word::Link(says.to_owned())
}

fn below(step: Step, is_open: bool) -> Step {
  step.opens(Opens::Below { is_open }, Arc::new(|| {}))
}

fn pane(step: Step, is_open: bool) -> Step {
  step.opens(Opens::Pane { is_open }, Arc::new(|| {}))
}

fn tests(id: &str, state: State, did: &str) -> Step {
  let passed = match state {
    State::Running { .. } | State::LastSeen { .. } => None,
    State::Failed { .. } => Some("1 failed"),
    State::Done { .. } | State::Stopped { .. } => Some("3 passed"),
  };
  step(id, state, did)
    .about([code("cargo test --test csv_rows")])
    .result(passed.map(str::to_owned))
}

fn said(command: &str, says: &str) -> Word {
  Word::Said(Explained {
    command: command.to_owned(),
    agent: "Codex".to_owned(),
    says: says.to_owned(),
  })
}

fn thought(id: &str) -> simpleharness_ui::step::Thought {
  simpleharness_ui::step::Thought {
    id: id.into(),
    words: "A blank line gives the parser one field. It needs four. I can skip that line in the reader. "
      .repeat(12)
      .into(),
  }
}

fn steps(ctx: &mut Ctx) -> Shown {
  let now = Clock::of(ctx).now();
  let after = |millis| State::Done { after: Some(millis) };
  let shown = component("step::step")
    .within(COLUMN, "Done", below(tests("step-done", after(6000), "Ran"), false))
    .within(
      COLUMN,
      "Running",
      below(
        tests("step-running", State::Running { since: now - 4000 }, "Running"),
        true,
      ),
    )
    .within(
      COLUMN,
      "Running when its computer was last reached",
      tests(
        "step-last-seen",
        State::LastSeen {
          since: now - 64_000,
          at: now - 60_000,
        },
        "Running",
      ),
    )
    .within(
      COLUMN,
      "Running since nobody knows when",
      tests("step-not-counted", State::Running { since: 0 }, "Running").counts(false),
    )
    .within(COLUMN, "Open in the chat", keeps(true, opened))
    .within(COLUMN, "Steps put together", keeps(true, grouped))
    .within(
      310.0,
      "Last step failed",
      below(
        step("step-group-failed", State::Failed { after: Some(840_000) }, "Edited")
          .about([plain("12 files, ran 9 commands, used multica, pencil and 3 more")])
          .lines(Some(Lines {
            added: 412,
            removed: 96,
          }))
          .result(Some("1 failed".into())),
        false,
      ),
    )
    .within(
      COLUMN,
      "With the pictures that it brought",
      keeps(false, |ctx, _| with_pictures(ctx, "step-pictures").into()),
    )
    .within(
      NARROW,
      "With pictures, longer than its room",
      keeps(false, |ctx, _| with_pictures(ctx, "step-pictures-narrow").into()),
    )
    .within(
      COLUMN,
      "Shown in the pane",
      pane(tests("step-shown", after(6000), "Read"), true),
    )
    .within(
      COLUMN,
      "Failed",
      below(tests("step-failed", State::Failed { after: Some(6000) }, "Ran"), false),
    )
    .within(
      COLUMN,
      "Failed, open in the chat",
      below(
        tests("step-failed-open", State::Failed { after: Some(6000) }, "Ran"),
        true,
      ),
    );
  more(shown)
}

fn at_work(ctx: &mut Ctx) -> Shown {
  let (now, words) = (Clock::of(ctx).now(), Words::of(ctx));
  let line = |id: &str, does: Does, seconds: u64, opens: Opens| AtWork {
    id: id.into(),
    agent: Some("Claude Code".into()),
    does,
    steps: 0,
    since: now - seconds * 1000,
    counts: seconds >= 3,
    opens,
    link_in_pane: false,
    on_press: Arc::new(|| {}),
    on_link: Arc::new(|_| {}),
    below: None,
    moves: true,
    words_pass_over: true,
    folds: None,
  };
  let runs = |did: &str, about: Word| Does::Runs {
    did: did.to_owned(),
    about: [about].into(),
    result: None,
  };
  let says = Does::Runs {
    did: String::new(),
    about: [said(
      "cargo clippy --workspace",
      "Checks the whole workspace for warnings",
    )]
    .into(),
    result: None,
  };
  let clippy = runs("Running", code("cargo clippy --workspace"));
  let after = |steps, line| AtWork { steps, ..line };
  let of = |agent: &str, line| AtWork {
    agent: Some(agent.into()),
    ..line
  };
  let has_made = |id: &str| {
    let made = |name: &str, did: &str, about: Word, after: u64| {
      let state = State::Done { after: Some(after) };
      let made = step(format!("{id}-{name}"), state, did).about([about]);
      made.opens(Opens::Below { is_open: false }, Arc::new(|| {}))
    };
    let runs = step(format!("{id}-now"), State::Running { since: now - 50_000 }, "Running");
    let runs = runs.about([code("cargo clippy --workspace")]);
    let edited = Lines { added: 9, removed: 5 };
    let steps = Column::new()
      .width(ALL)
      .padding_left(Space::Xl)
      .overflow_visible()
      .spacing(Space::Sm)
      .child(made("read", "Explored", plain("9 files, 3 searches"), 43_000))
      .child(made("edited", "Edited", plain("2 files"), 6000).lines(Some(edited)))
      .child(runs.opens(Opens::Below { is_open: false }, Arc::new(|| {})));
    Some(steps.into())
  };
  let below = |is_open| Opens::Below { is_open };
  let states = [
    (COLUMN, "Thinking", line("work-thinks", Does::Thinks, 4, Opens::Nothing)),
    (
      COLUMN,
      "Thinking, with its thoughts above it",
      line("work-tells", Does::Thinks, 13, below(true)),
    ),
    (
      COLUMN,
      "Less than three seconds",
      line("work-begins", Does::Thinks, 1, Opens::Nothing),
    ),
    (
      COLUMN,
      "The first step runs",
      after(1, line("work-runs", clippy.clone(), 4, below(false))),
    ),
    (
      COLUMN,
      "After several steps, in the words that the agent has for its command",
      after(15, line("work-says", says.clone(), 99, below(false))),
    ),
    (
      COLUMN,
      "Opened",
      AtWork {
        below: has_made("work-open"),
        ..after(15, line("work-open", says, 99, below(true)))
      },
    ),
    (
      COLUMN,
      "Thinking after several steps",
      after(15, line("work-thinks-again", Does::Thinks, 99, below(false))),
    ),
    (
      COLUMN,
      "With a link",
      after(
        3,
        line("work-reads", runs("Reading", link("camera.rs")), 9, below(false)),
      ),
    ),
    (COLUMN, "Writing", line("work-writes", Does::Writes, 1, Opens::Nothing)),
    (
      COLUMN,
      "Waiting for a step with a line of its own",
      line("work-waits", Does::Waits, 72, Opens::Nothing),
    ),
    (
      COLUMN,
      "No answer yet, after several steps",
      after(
        15,
        line(
          "work-unanswered",
          Does::Unanswered {
            again: now + 8000,
            attempt: (3, Some(10)),
          },
          99,
          below(false),
        ),
      ),
    ),
    (
      COLUMN,
      "Summing up after several steps",
      after(15, line("work-sums-up", Does::SumsUp, 99, below(false))),
    ),
    (
      COLUMN,
      "Codex",
      of("Codex", line("work-codex", Does::Thinks, 4, Opens::Nothing)),
    ),
    (
      COLUMN,
      "DeepSeek",
      of("DeepSeek", line("work-deepseek", Does::Thinks, 4, Opens::Nothing)),
    ),
    (
      COLUMN,
      "Another agent",
      of("Qwen", line("work-other", Does::Thinks, 4, Opens::Nothing)),
    ),
    (
      NARROW,
      "In a narrow window",
      after(15, line("work-narrow", clippy, 99, below(false))),
    ),
  ];
  let shown = component("at_work::at_work");
  states.into_iter().fold(shown, |shown, (within, says, line)| {
    shown.within(within, says, at_work::at_work(&words, line))
  })
}

fn more(shown: Shown) -> Shown {
  let took = |millis| State::Done { after: Some(millis) };
  // Whenever it has begun: no time stands there.
  let runs = State::Running { since: 0 };
  shown
    .within(
      COLUMN,
      "Waiting for the person",
      pane(
        step("step-waiting", runs, "Waiting").about([plain("for you in the browser")]),
        true,
      )
      .result(Some("harbour-office.example".to_owned()))
      .counts(false),
    )
    .within(COLUMN, "Done, with a link in it", edited("step-edited", "csv.rs", CSV))
    .within(
      COLUMN,
      "Open in the chat, and its link in the pane",
      below(step("step-picture", took(1000), "Read"), true)
        .about([link("harbour.png")])
        .on_link(Arc::new(|_| {}))
        .link_in_pane(true),
    )
    .within(
      COLUMN,
      "Done, opens in the pane",
      pane(step("step-delegated", took(74_000), "Delegated"), false)
        .about([plain("tests to DeepSeek")])
        .lines(Some(Lines { added: 22, removed: 0 })),
    )
    .within(
      COLUMN,
      "Done, with nothing to open",
      step("step-used", took(1000), "Used").about([plain("GitHub"), code("create_issue")]),
    )
    .within(
      COLUMN,
      "Stopped",
      below(step("step-stopped", State::Stopped { after: None }, "Ran"), false)
        .about([code("cargo test --test csv_rows")])
        .result(Some("broke off".to_owned())),
    )
    .within(
      COLUMN,
      "Looked up in its own chat",
      below(step("step-chat-searched", DONE, "Searched this chat"), false)
        .about([plain("“column list”")])
        .result(Some("3 places".to_owned())),
    )
    .within(
      COLUMN,
      "Read in its own chat",
      below(step("step-chat-read", DONE, "Read this chat"), false).about([plain("messages 14 to 16")]),
    )
    .within(
      COLUMN,
      "Quiet",
      step("step-quiet", DONE, "").about([plain("DeepSeek is writing csv_rows.rs")]),
    )
    .within(
      NARROW,
      "Longer than its room",
      below(step("step-long", took(12_000), "Ran"), false).about([code(
        "cargo test --workspace --all-features -- --nocapture import::csv::blank_lines",
      )]),
    )
    .within(
      NARROW,
      "A long path",
      edited(
        "step-path",
        r"E:\code\ferry-times\src\import\formats\harbour\csv_rows.rs",
        CSV,
      ),
    )
    .within(
      COLUMN,
      "A command in the words of its agent",
      below(step("step-says", took(7000), ""), false).about([said(
        "cargo clippy --workspace",
        "Checks the whole workspace for warnings",
      )]),
    )
    .within(
      COLUMN,
      "A command in the words of its agent, failed",
      below(step("step-says-failed", State::Failed { after: Some(6000) }, ""), false)
        .about([said("cargo test --test csv_rows", "Runs the tests of the import")])
        .result(Some("1 failed".to_owned())),
    )
    .within(
      NARROW,
      "The words of an agent, longer than their room",
      below(step("step-says-long", took(7000), ""), false).about([said(
        "cargo clippy --workspace",
        "Checks the whole workspace for warnings and all that the import of the timetables needs",
      )]),
    )
    .within(
      COLUMN,
      "The output of a task in the words of its agent, with the command under the pointer and with the focus",
      below(step("step-explained", took(6000), "Read"), false).about([
        Word::Plain("the output of".to_owned()),
        said("cargo test --test csv_rows", "Runs the tests of the import"),
      ]),
    )
}

fn with_pictures(ctx: &mut Ctx, id: &str) -> Step {
  let of = |at: usize, image| {
    let label = format!("Picture {at} of 5");
    small(&format!("{id}-small-{at}"), image, &label, Arc::new(|| {}))
  };
  let more = MorePictures {
    id: format!("{id}-small-more").into(),
    many: 2,
    on_open: Arc::new(|| {}),
  };
  let pictures = Row::new()
    .spacing(Space::Xs)
    .child(of(1, &PAGE_AFTER))
    .child(of(2, &PRINTED))
    .child(of(3, &PAGE_AFTER))
    .child(more);
  let took = State::Done { after: Some(6000) };
  below(step(id, took, "Ran"), false)
    .about([plain("2 commands, explored 5 files")])
    .at_end(ctx, pictures)
}

fn edited(id: &str, file: &str, lines: Lines) -> Step {
  below(step(id, DONE, "Edited"), false)
    .about([link(file)])
    .on_link(Arc::new(|_| {}))
    .lines(Some(lines))
}

fn grouped(_: &mut Ctx, open: &Signal<bool>) -> Element {
  let is_open = open.get();
  let open = open.clone();
  let toggle = Arc::new(move || open.update(|value| *value = !*value));
  let done = |after| State::Done { after: Some(after) };
  let group = step("step-group", done(48_000), "Ran")
    .about([plain("1 command, explored 5 files, used multica and pencil")])
    .opens(Opens::Below { is_open }, toggle);
  if !is_open {
    return group.into();
  }
  let used = |id, name, count: &str, took| {
    below(
      step(id, done(took), "Used")
        .about([code(name)])
        .result(Some(count.to_owned())),
      false,
    )
  };
  let inside = Column::new()
    .padding_left(Space::Lg)
    .spacing(Space::Sm)
    .child(used("step-group-1", "multica get_issue", "2 times", 1000))
    .child(used("step-group-2", "pencil read_skill", "3 times", 2000))
    .child(below(
      step("step-group-3", DONE, "Explored").about([plain("5 files")]),
      false,
    ))
    .child(below(
      step("step-group-4", done(1000), "Ran").about([code("git status --short")]),
      false,
    ))
    .child(used("step-group-5", "pencil execute", "4 times", 36000));
  group.below(inside).into()
}

fn opened(_: &mut Ctx, is_open: &Signal<bool>) -> Element {
  let folds = {
    let is_open = is_open.clone();
    Arc::new(move || is_open.update(|is_open| *is_open = !*is_open))
  };
  let is_open = is_open.get();
  let ran = tests("step-open", State::Done { after: Some(6000) }, "Ran").opens(Opens::Below { is_open }, folds);
  if !is_open {
    return ran.into();
  }
  let inside = Column::new()
    .spacing(Space::Sm)
    .child(edited("step-open-1", "csv.rs", CSV))
    .child(edited("step-open-2", "log.rs", Lines { added: 22, removed: 0 }));
  ran.below(inside).into()
}
