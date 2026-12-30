use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::later::{End, Every, Times};
use simpleharness_ui::clock::Clock;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::theme::Space;
use simpleharness_ui::waiting::{Goes, Holds, Message, Missed, OnPress, Sender, UnreadLine, Waiting};

use crate::pages::Page;
use crate::show::{all, component};

pub const PAGE: Page = Page::of("waiting", "Messages that wait", draw);

const ALL: Dimension = Dimension::Pct(100.0);
const COLUMN: f32 = 656.0;
const NARROWEST: f32 = 320.0;

const CLAUDE: &str = "Claude Code";
const CODEX: &str = "Codex";
const LONG: &str = "If clippy only complains about older code, leave that for another day.\n\nIf it complains about what is \
  new, change that first, run it once more, and only then write the message for the commit.";

const MINUTE: u64 = 60_000;
const DAY: u64 = 24 * 60 * MINUTE;

fn draw(ctx: &mut Ctx) -> Element {
  let turn = |agent: &str| Goes::AfterTurn {
    agent: agent.to_owned(),
  };
  let not_sent = |why: Option<&str>| Goes::NotSent {
    why: why.map(Arc::from),
  };
  let limit = Some("The limit of this account is used up until 18:00.");
  let crlf = |goes| message(CLAUDE, "Keep the old test for CRLF files as well.", goes);
  let review = |goes| message(CODEX, "Review the change and run all tests.", goes);
  let states = [
    (
      "With an address",
      "address",
      vec![message(CODEX, "Check https://ferries.example/routes", turn(CLAUDE))],
    ),
    (
      "One, for the agent at work. Ctrl+Enter in the empty message box presses its arrow",
      "one",
      vec![sent_at_will(crlf(turn(CLAUDE)))],
    ),
    (
      "Another one for another agent",
      "two",
      vec![sent_at_will(crlf(turn(CLAUDE))), review(turn(CLAUDE))],
    ),
    (
      "More than three scroll, and the newest is in view",
      "many",
      vec![
        review(turn(CLAUDE)),
        message(CODEX, LONG, turn(CLAUDE)),
        message(CLAUDE, "Write the message for the commit.", turn(CODEX)),
        message(CLAUDE, "Then push it.", turn(CODEX)),
        message(CODEX, "And tell me what is left.", turn(CLAUDE)),
      ],
    ),
    (
      "After Stop, or a limit",
      "not-sent",
      vec![crlf(not_sent(None)), review(not_sent(limit))],
    ),
    (
      "The second one for the agent at work can go before the first one",
      "behind",
      vec![review(turn(CLAUDE)), sent_at_will(crlf(turn(CODEX)))],
    ),
    (
      "To be changed or removed while the agent may be getting it",
      "asked",
      vec![
        crlf(Goes::Asked {
          agent: CLAUDE.to_owned(),
        }),
        review(turn(CLAUDE)),
      ],
    ),
    (
      "While the worktree of its chat is made",
      "worktree",
      vec![crlf(Goes::OnceItHasAWorktree)],
    ),
    (
      "With pictures, or only pictures, and while it goes",
      "pictures",
      vec![
        with_pictures(crlf(Goes::Now), 1),
        with_pictures(message(CLAUDE, "", turn(CLAUDE)), 3),
        with_pictures(message(CLAUDE, LONG, turn(CLAUDE)), 12),
      ],
    ),
    (
      "From another chat, and from a helper that waits for the answer",
      "others",
      vec![
        from(
          Sender::Chat("Read the winter timetable".into()),
          "The feed is done. It has the times past midnight as well.",
        ),
        from(Sender::Helper("winter".into()), LONG),
        crlf(turn(CLAUDE)),
      ],
    ),
  ];
  let now = Clock::of(ctx).now();
  let at = |minutes: u64| now + minutes * MINUTE;
  let nine = at(18 * 60 + 40);
  let planned = |message: Message, next, every, times_left: Option<u32>| Message {
    goes: Goes::Planned {
      times: Times {
        next,
        every,
        clock: "09:00".to_owned(),
        end: times_left.map(|times_left| End {
          last: next + 6 * DAY,
          times_left,
        }),
      },
    },
    ..message
  };
  let import = || {
    message(
      CLAUDE,
      "Look at the log of the nightly import and mend what broke.",
      turn(CLAUDE),
    )
  };
  let files = || message(CLAUDE, "Look whether the new files are there.", turn(CLAUDE));
  let every_weekday = || planned(import(), nine, Some(Every::Weekday), None);
  let missed = |message: Message, was_for, why| Message {
    goes: Goes::Missed { was_for, why },
    can_go_now: true,
    ..message
  };
  let of_planned = [
    (
      "Planned ones stand below, the next one first",
      "planned",
      vec![
        crlf(turn(CLAUDE)),
        planned(files(), at(30), Some(Every::Minutes(30)), Some(6)),
        every_weekday(),
      ],
    ),
    (
      "While none works the arrow sends one now. What was missed has a row of its own",
      "missed",
      vec![
        missed(
          review(turn(CLAUDE)),
          at(0) - 6 * DAY + 250 * MINUTE,
          Some(Missed::ComputerWasOff),
        ),
        missed(
          import(),
          at(0) - 320 * MINUTE,
          Some(Missed::Said("Claude Code is signed out.".into())),
        ),
        sent_at_will(every_weekday()),
      ],
    ),
  ];
  let narrow = vec![
    crlf(turn(CLAUDE)),
    with_pictures(review(turn("Ollama on the workstation in the studio")), 2),
    review(not_sent(None)),
    missed(import(), at(0) - 320 * MINUTE, None),
    every_weekday(),
  ];
  let begins = |id, messages| Begins { id, messages };
  let shown = states
    .into_iter()
    .chain(of_planned)
    .fold(component("waiting::Waiting"), |shown, (word, id, messages)| {
      shown.within(COLUMN, word, tried(begins(id, messages)))
    });
  let unread = |number, asking, held| {
    Column::new().width(ALL).align_items(Alignment::End).child(UnreadLine {
      number,
      agent: CLAUDE.into(),
      asking,
      held,
      on_press: Arc::new(|_, _| {}),
    })
  };
  all([
    shown.within(NARROWEST, "With the least room", tried(begins("narrow", narrow))),
    component("waiting::UnreadLine")
      .within(COLUMN, "Before the next step", unread(1, false, None))
      .within(COLUMN, "Waiting for the agent", unread(2, true, None))
      .within(
        COLUMN,
        "Until a script in a page is over",
        unread(3, false, Some(Holds::Page)),
      )
      .within(
        COLUMN,
        "Until a script on the computer is over",
        unread(4, false, Some(Holds::Computer)),
      )
      .within(
        COLUMN,
        "Until a search of the web is over",
        unread(8, false, Some(Holds::Search)),
      )
      .within(
        COLUMN,
        "Until a page of the web is there",
        unread(9, false, Some(Holds::Site)),
      )
      .within(
        COLUMN,
        "Until a command of the project is over",
        unread(5, false, Some(Holds::Command("/release".into()))),
      )
      .within(
        COLUMN,
        "Until a server has answered",
        unread(6, false, Some(Holds::Server("github".into()))),
      )
      .within(
        COLUMN,
        "Until the person has answered",
        unread(7, false, Some(Holds::Question)),
      ),
  ])
}

fn message(agent: &str, words: &str, goes: Goes) -> Message {
  Message {
    number: 0,
    agent: agent.to_owned(),
    words: words.to_owned(),
    pictures: 0,
    from: None,
    can_go_now: matches!(goes, Goes::NotSent { .. }),
    goes,
  }
}

fn from(sender: Sender, words: &str) -> Message {
  Message {
    from: Some(sender),
    ..message(CLAUDE, words, Goes::AfterStep)
  }
}

fn with_pictures(message: Message, pictures: usize) -> Message {
  Message { pictures, ..message }
}

fn sent_at_will(message: Message) -> Message {
  Message {
    can_go_now: true,
    ..message
  }
}

fn first_for_ctrl_enter(messages: &[Message]) -> Option<u64> {
  let mut waiting = messages
    .iter()
    .filter(|message| !matches!(message.goes, Goes::Planned { .. } | Goes::Missed { .. }));
  Some(waiting.find(|message| message.can_go_now)?.number)
}

fn tried(begins: Begins) -> Element {
  Element::component_keyed::<Tried>(begins.id, begins)
}

#[derive(Clone, PartialEq)]
struct Begins {
  id: &'static str,
  messages: Vec<Message>,
}

struct Tried {
  messages: Signal<Vec<Message>>,
  on_press: OnPress,
  on_link: simpleharness_ui::reply::OnPress,
}

impl Component for Tried {
  type Props = Begins;

  fn create(ctx: &mut Ctx) -> Self {
    let begins = ctx.props::<Begins>().clone();
    let numbered = (1..).zip(begins.messages);
    let messages = ctx.signal(
      numbered
        .map(|(number, message)| Message { number, ..message })
        .collect(),
    );
    let on_press = {
      let messages: Signal<Vec<Message>> = messages.clone();
      // Sent, changed in the box or removed, it leaves its row.
      Arc::new(move |number, _| messages.update(|messages| messages.retain(|message| message.number != number)))
    };
    Self {
      messages,
      on_press,
      on_link: Arc::new(|_| {}),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (id, messages) = (ctx.props::<Begins>().id, self.messages.get());
    let next = messages.iter().map(|message| message.number).max().unwrap_or_default() + 1;
    let waiting = (!messages.is_empty()).then(|| Waiting {
      id: format!("waiting-{id}").into(),
      ctrl_enter_sends: first_for_ctrl_enter(&messages),
      messages: messages.into(),
      on_press: self.on_press.clone(),
      on_link: self.on_link.clone(),
    });
    let more = {
      let messages = self.messages.clone();
      move |_| {
        let more = sent_at_will(message(CLAUDE, "One more.", Goes::AfterTurn { agent: CLAUDE.into() }));
        messages.update(|messages| messages.push(Message { number: next, ..more }));
      }
    };
    Column::new()
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Start)
      .with_children(waiting)
      .child(quiet("One more").id(format!("more-{id}")).on_click(more))
  }
}
