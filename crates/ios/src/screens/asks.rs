use std::sync::Arc;
use std::time::Duration;

use lurq::app::biometry::AuthError;
use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Timeout};
use lurq::components::{Column, ScrollVertical};
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::phone::{Answer, Asked, Asks, Lasts};
use simpleharness_link::told::Told;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;

use super::chat::Opened;
use super::plan::Planning;
use super::questions::Answering;
use crate::live::Here;
use crate::look::{Size, wrapped};
use crate::parts::ALL;
use crate::parts::buttons::{prominent, quiet};
use crate::parts::card::Card;
use crate::parts::code::{change_card, command_card};
use crate::parts::sheet::{Inside, most, sheet};

/// The sheet has gone down by then, and what is in it can change unseen.
const UNTIL_THE_NEXT: Duration = Duration::from_millis(600);
/// The three buttons, the head and the screen above the sheet.
const AROUND: f32 = 360.0;

pub struct AskSheet {
  answers: Answers,
  answering: Answering,
  planning: Planning,
}

impl Component for AskSheet {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    let opened = ctx.props::<Opened>().clone();
    let (answering, planning) = (Answering::default(), Planning::default());
    let shown: Signal<Option<Asked>> = Signal::new(None);
    let brings = {
      let (opened, shown) = (opened.clone(), shown.clone());
      let (answering, planning) = (answering.clone(), planning.clone());
      move || {
        let next = opened.here.live.asks();
        let is_one = next.is_some();
        answering.begins();
        planning.begins();
        shown.set(next);
        set(&opened.asks, is_one && !is_busy(&opened));
      }
    };
    let next = ctx.create_timeout(UNTIL_THE_NEXT, brings.clone());
    let (live, asks, now) = (opened.here.live.clone(), opened.asks.clone(), shown.clone());
    let restarts = next.clone();
    ctx.on_effect(move || {
      let open = live.all_asks();
      let Some(before) = now.get_untracked() else {
        if !open.is_empty() {
          brings();
        }
        return;
      };
      if let Some(same) = open.iter().find(|asked| asked.question == before.question) {
        set(&now, Some(same.clone()));
        return;
      }
      set(&asks, false);
      if !open.is_empty() {
        restarts.restart();
      }
    });
    Self {
      answers: Answers {
        here: opened.here,
        shown,
        open: opened.asks,
        _next: next,
      },
      answering,
      planning,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let answers = self.answers.clone();
    let Some(asked) = answers.shown.get() else {
      return Element::new();
    };
    let (answering, planning) = (self.answering.clone(), self.planning.clone());
    let is_large = matches!(asked.what, Asks::Plan { .. });
    sheet(ctx, answers.open.clone(), is_large, move |ctx| {
      let words = Words::of(ctx);
      let mut inside = match &asked.what {
        Asks::Questions { all } if !all.is_empty() => answering.draw(ctx, &words, &asked.who, all, &answers),
        Asks::Plan { title, plan } => planning.draw(ctx, &words, title, plan, &answers),
        what => answers.yes_or_no(ctx, &words, &asked.who, what),
      };
      if let Some(why) = answers.here.live.trouble.get() {
        let card = Card {
          id: "asks-trouble",
          says: &words.told(&why),
          shade: Shade::Attention,
          is_in_a_sheet: true,
        };
        inside.parts.push(card.only_says());
      }
      inside
    })
  }
}

/// Then nothing opens by itself. The card above the message box says that something waits.
fn is_busy(opened: &Opened) -> bool {
  let here = &opened.here;
  let is_open = [&opened.menu, &opened.renames, &opened.deletes, &opened.agents]
    .into_iter()
    .any(Signal::get_untracked);
  is_open
    || opened.looked.is_open()
    || opened.held.with_untracked(Option::is_some)
    || here.live.draft.message().is_some()
    || !here.computer.is_there()
}

#[derive(Clone)]
pub struct Answers {
  pub here: Here,
  shown: Signal<Option<Asked>>,
  open: Signal<bool>,
  _next: Timeout,
}

impl PartialEq for Answers {
  fn eq(&self, other: &Self) -> bool {
    self.shown.id() == other.shown.id()
  }
}

impl Answers {
  pub fn gives(&self, answer: Answer) {
    if let Some(asked) = self.shown.get_untracked() {
      self.gives_to(asked.question, answer);
    }
  }

  fn gives_to(&self, question: u64, answer: Answer) {
    let is_shown = self
      .shown
      .with_untracked(|shown| shown.as_ref().is_some_and(|shown| shown.question == question));
    if is_shown {
      self.open.set(false);
    }
    self.here.answers(question, answer);
  }

  /// Only whoever the iPhone knows can say yes.
  pub fn gives_if_recognised(&self, words: &Words, answer: Answer) {
    let around = self.here.phone.around();
    let Some(asked) = self.shown.get_untracked() else {
      return;
    };
    set(&self.here.live.trouble, None);
    if !around.kept.asks_the_face.get_untracked() {
      self.gives_to(asked.question, answer);
      return;
    }
    let recognised = around.system.recognises(&words.t("sheets.recognises"));
    let refused = [
      words.t("sheets.not_recognised"),
      words.t("sheets.locked_out"),
      words.t("sheets.cannot_recognise"),
    ];
    let own = self.clone();
    around.spawn(async move {
      let why = match recognised.await {
        Ok(()) => return own.gives_to(asked.question, answer),
        Err(AuthError::Cancelled) => return,
        Err(AuthError::Failed) => &refused[0],
        Err(AuthError::LockedOut) => &refused[1],
        Err(AuthError::Unavailable | AuthError::Other(_)) => &refused[2],
      };
      own.here.live.trouble.set(Some(Told::said(&**why)));
    });
  }

  fn yes_or_no(&self, ctx: &mut Ctx, words: &Words, who: &str, what: &Asks) -> Inside {
    let quiet_line = |says: &str| wrapped(says, Size::Subhead, Shade::Soft).width(ALL).into();
    let mut parts: Vec<Element> = Vec::new();
    let (title, why, notes, in_chat) = match what {
      Asks::Command {
        command,
        folder,
        why,
        notes,
        in_chat,
      } => {
        parts.push(command_card(command, None));
        if let Some(folder) = folder {
          parts.push(quiet_line(&words.t_args("sheets.in_folder", [("folder", &**folder)])));
        }
        (words.t("sheets.command"), why.as_ref(), &notes[..], *in_chat)
      }
      Asks::Change {
        files,
        why,
        notes,
        in_chat,
      } => {
        parts.extend(files.iter().map(|change| change_card(words, change)));
        let title = words.t_count("sheets.change", files.len());
        (title, why.as_ref(), &notes[..], *in_chat)
      }
      Asks::Other { needs, why, in_chat } => {
        let needs = needs
          .iter()
          .map(|needs| wrapped(needs, Size::Body, Shade::Text).width(ALL).into());
        parts.extend(needs);
        let title = words.t_args("sheets.allow", [("agent", who)]);
        (title, why.as_ref(), &[][..], *in_chat)
      }
      Asks::Questions { .. } | Asks::Plan { .. } | Asks::Elsewhere => {
        let computer = self.here.computer.name.get();
        let says = words.t_args("sheets.only_there", [("computer", &*computer)]);
        return Inside {
          title: words.t_args("sheets.asks", [("agent", who)]),
          back: None,
          parts: vec![quiet_line(&says)],
          last: Element::new(),
        };
      }
    };
    if let Some(why) = why {
      parts.push(quiet_line(
        &words.t_args("sheets.says", [("agent", who), ("why", &**why)]),
      ));
    }
    let notes = notes
      .iter()
      .map(|note| wrapped(note, Size::Subhead, Shade::Attention).width(ALL).into());
    parts.extend(notes);
    let lasts = in_chat.and_then(|lasts| lasts_for(words, lasts));
    let parts = Column::new().width(ALL).spacing(12.0).with_children(parts);
    let parts = ScrollVertical::new(parts)
      .id("asked-middle")
      .width(ALL)
      .max_height(most(ctx, AROUND));
    Inside {
      title,
      back: None,
      parts: vec![parts.into()],
      last: self.buttons(words, lasts),
    }
  }

  fn buttons(&self, words: &Words, lasts: Option<Arc<str>>) -> Element {
    let allows = |in_chat| {
      let (own, words) = (self.clone(), words.clone());
      move || own.gives_if_recognised(&words, Answer::Allow { in_chat })
    };
    let denies = self.clone();
    let once = prominent("allow-once", &words.t("sheets.allow_once"), allows(false));
    let always = lasts.map(|lasts| {
      let label = words.t("sheets.allow_in_chat");
      Column::new()
        .width(ALL)
        .spacing(6.0)
        .child(quiet("allow-in-chat", &label, Shade::Text, allows(true)))
        .child(wrapped(&lasts, Size::Footnote, Shade::Soft).width(ALL))
    });
    let deny = quiet("deny", &words.t("sheets.deny"), Shade::Removed, move || {
      denies.gives(Answer::Deny);
    });
    Column::new()
      .width(ALL)
      .spacing(10.0)
      .child(once)
      .with_children(always)
      .child(deny)
      .into()
  }
}

/// `None` for what this version cannot say, for then nobody knows what they would allow.
fn lasts_for(words: &Words, lasts: Lasts) -> Option<Arc<str>> {
  let key = match lasts {
    Lasts::Command => "sheets.lasts.command",
    Lasts::File => "sheets.lasts.file",
    Lasts::Edits => "sheets.lasts.edits",
    Lasts::Site => "sheets.lasts.site",
    Lasts::Tool => "sheets.lasts.tool",
    Lasts::Unknown => return None,
  };
  Some(words.t(key))
}
