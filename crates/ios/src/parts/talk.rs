use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Button, Column, Popup, Row};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::buttons::round_plain;
use super::card::Card;
use super::code::code_card;
use super::menu::{WIDTH, panel};
use super::steps::{Line, StepsLine};
use super::waiting::change_or_not_send;
use super::{ALL, agent_mark, photo};
use crate::look::{BUBBLE, NOT_NOW, Size, line, symbol, wrapped};
use crate::made_up::{Answered, Broke, Choice, Entry, Goes, Photo, Step};
use crate::phone::Changes;
use crate::screens::chat::{Opened, Shown};
use crate::screens::held::Held;
use crate::stubs::Stub;

const OWN: f32 = 300.0;
const IN_THE_BUBBLE: f32 = 14.0;
const SENT_PICTURE: f32 = 112.0;

pub struct Talk;

impl Component for Talk {
  type Props = Opened;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<Opened>().clone();
    let shown = &opened.shown;
    let words = Words::of(ctx);
    let (_, chat) = shown.chat();
    let agent = shown.phone.world.agent(&chat.agent);
    let live = shown.phone.live(&shown.id);
    let works = live.works.get();
    let offline = shown.phone.offline_since(&chat.computer);
    let talk = live.talk.get();
    let goes_from = match live.draft.changes.get() {
      Some(Changes::Read(number)) => number,
      _ => talk.len(),
    };
    let last = talk.len().saturating_sub(1);
    let mut drawn: Vec<Element> = Vec::new();
    for (number, entry) in talk.iter().enumerate() {
      let mut parts: Vec<Element> = Vec::new();
      let says = |text: &str, is_own: bool, pictures: &[Photo]| Message {
        opened: opened.clone(),
        number,
        text: Arc::from(text),
        is_own,
        pictures: pictures.to_vec(),
      };
      match entry {
        Entry::Yours {
          yours,
          pictures,
          is_unread,
        } => {
          if number > 0 {
            parts.push(Row::new().height(8.0).into());
          }
          parts.push(ctx.mount_keyed::<MessageLine>(&format!("says-{number}"), says(yours, true, pictures)));
          if *is_unread {
            let unread = Unread {
              shown: shown.clone(),
              number,
            };
            parts.push(ctx.mount_keyed::<UnreadLine>(&format!("unread-{number}"), unread));
          }
        }
        Entry::Reply { reply, begins } => {
          if *begins {
            parts.push(byline(ctx, &chat.agent, &agent.name, &chat.model));
          }
          parts.push(ctx.mount_keyed::<MessageLine>(&format!("says-{number}"), says(reply, false, &[])));
        }
        Entry::Begins { .. } => parts.push(byline(ctx, &chat.agent, &agent.name, &chat.model)),
        Entry::Code { code, language } => {
          parts.push(code_card(ctx, &format!("code-{number}"), language, code));
        }
        Entry::Steps { steps } => {
          let line = Line {
            id: format!("steps-{number}"),
            steps: steps.clone(),
            is_at_work: false,
            looked: opened.looked.clone(),
          };
          parts.push(ctx.mount_keyed::<StepsLine>(&line.id.clone(), line));
        }
        Entry::AtWork { at_work } if works => {
          let mut steps = at_work.clone();
          if let Some(since) = &offline {
            let says = [("says", &*chat.says), ("time", &**since)];
            steps.says = words.t_args("talk.as_of", says).to_string();
            steps.after = String::new();
          }
          let line = Line {
            id: "at-work".to_owned(),
            steps,
            is_at_work: offline.is_none(),
            looked: opened.looked.clone(),
          };
          parts.push(ctx.mount_keyed::<StepsLine>("at-work", line));
        }
        Entry::AtWork { .. } => {}
        Entry::Plan { plan } => parts.push(plan_card(&words, plan, works && offline.is_none())),
        Entry::Broke { broke } if number == last && !works => parts.push(broke_card(&words, shown, broke)),
        Entry::Broke { .. } => {}
        Entry::Answers { answers } => parts.push(answers_card(&words, answers)),
      }
      if parts.is_empty() {
        continue;
      }
      let whole = Column::new()
        .key(format!("entry-{number}"))
        .width(ALL)
        .spacing(8.0)
        .opacity(if number > goes_from { NOT_NOW } else { 1.0 })
        .with_children(parts);
      drawn.push(whole.into());
    }
    Column::new().width(ALL).spacing(8.0).with_children(drawn)
  }
}

#[derive(Clone)]
pub struct Message {
  pub opened: Opened,
  pub number: usize,
  pub text: Arc<str>,
  pub is_own: bool,
  pub pictures: Vec<Photo>,
}

impl PartialEq for Message {
  fn eq(&self, other: &Self) -> bool {
    self.opened == other.opened
      && self.number == other.number
      && self.text == other.text
      && self.is_own == other.is_own
      && self.pictures == other.pictures
  }
}

/// What is said, and held down for a moment it opens a menu.
struct MessageLine {
  said: ElementRef,
}

impl Component for MessageLine {
  type Props = Message;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      said: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let message = ctx.props::<Message>().clone();
    let pictures = message.pictures.iter().enumerate().map(|(at, of)| {
      let (seen, all) = (message.opened.seen.clone(), message.pictures.clone());
      Button::empty()
        .id(format!("picture-{}-{at}", message.number))
        .size(SENT_PICTURE, SENT_PICTURE)
        .rounded(12.0)
        .border_inside(1.0, Shade::Line)
        .clip()
        .child(photo(*of, SENT_PICTURE, SENT_PICTURE))
        .on_click(move |_| seen.set(Some((all.clone(), at))))
    });
    let pictures = pictures.collect::<Vec<_>>();
    let pictures = (!pictures.is_empty()).then(|| Row::new().spacing(8.0).with_children(pictures));
    let (held, of, said) = (message.opened.held.clone(), message.clone(), self.said.clone());
    let text = (!message.text.is_empty()).then(|| {
      Column::new()
        .id(format!("says-{}", message.number))
        .ref_element(self.said.clone())
        .child(said_by(&message.text, message.is_own))
        .on_long_press(move |_| {
          held.set(Some(Held {
            message: of.clone(),
            at: said.bounds(),
          }));
        })
    });
    Column::new()
      .width(ALL)
      .spacing(8.0)
      .align_items(if message.is_own {
        Alignment::End
      } else {
        Alignment::Start
      })
      .with_children(pictures)
      .with_children(text)
  }
}

pub fn said_by(text: &str, is_own: bool) -> Element {
  let text = wrapped(text, Size::Body, Shade::Text);
  if !is_own {
    return text.into();
  }
  Row::new()
    .padding_horizontal(IN_THE_BUBBLE)
    .padding_vertical(10.0)
    .rounded(BUBBLE)
    .background(Shade::Raised2)
    .child(text.max_width(OWN - 2.0 * IN_THE_BUBBLE))
    .into()
}

#[derive(Clone, PartialEq)]
struct Unread {
  shown: Shown,
  number: usize,
}

struct UnreadLine {
  is_open: Signal<bool>,
  dots: ElementRef,
}

impl Component for UnreadLine {
  type Props = Unread;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      is_open: Signal::new(false),
      dots: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Unread { shown, number } = ctx.props::<Unread>().clone();
    let words = Words::of(ctx);
    let agent = &shown.phone.world.agent(&shown.chat().1.agent).name;
    let opens = self.is_open.clone();
    let dots = round_plain(
      &format!("unread-{number}"),
      words.t("talk.more"),
      "ellipsis",
      20.0,
      Shade::Soft,
      move || opens.set(true),
    );
    let does = |then: fn(&Shown, usize)| {
      let (shown, is_open) = (shown.clone(), self.is_open.clone());
      move || {
        Stub::Waiting.stands_in();
        is_open.set(false);
        then(&shown, number);
      }
    };
    let change = does(|shown, number| {
      shown.phone.live(&shown.id).begins_to_change(Changes::Unread(number));
    });
    let away = does(|shown, number| shown.phone.live(&shown.id).takes_back(number));
    let menu = panel("unread-menu", WIDTH, change_or_not_send(&words, change, away));
    let menu = Popup::new(self.dots.clone(), menu)
      .open_signal(self.is_open.clone())
      .placement(Placement::BottomEnd);
    Row::new()
      .width(ALL)
      .justify(Justify::End)
      .align_items(Alignment::Center)
      .child(line(
        &words.t_args("talk.unread", [("agent", &**agent)]),
        Size::Footnote,
        Shade::Soft,
      ))
      .child(dots.ref_element(self.dots.clone()))
      .child(menu)
  }
}

fn byline(ctx: &Ctx, agent: &str, name: &str, model: &str) -> Element {
  Row::new()
    .width(ALL)
    .padding_top(16.0)
    .spacing(8.0)
    .align_items(Alignment::Center)
    .child(agent_mark(ctx, agent, 18.0))
    .child(line(name, Size::SubheadStrong, Shade::Text))
    .child(line(model, Size::Subhead, Shade::Soft))
    .into()
}

fn broke_card(words: &Words, shown: &Shown, broke: &Broke) -> Element {
  let (_, chat) = shown.chat();
  let live = shown.phone.live(&shown.id);
  let agent = &*shown.phone.world.agent(&chat.agent).name;
  let account = live.choice.get().account;
  let (says, shade) = match broke {
    Broke::Failed(why) => {
      let gave_up = words.t_args("talk.gave_up", [("agent", agent), ("why", &**why)]);
      (gave_up, Shade::Attention)
    }
    Broke::Limit { until, .. } => {
      let of = [("agent", agent), ("account", &*account), ("time", &**until)];
      (words.t_args("talk.at_its_limit", of), Shade::Attention)
    }
    Broke::Stopped => (words.t_args("talk.you_stopped", [("agent", agent)]), Shade::Soft),
  };
  let card = Card {
    id: "broke",
    says: &says,
    shade,
    is_in_a_sheet: false,
  };
  let shown = shown.clone();
  match broke {
    Broke::Limit { next, .. } => {
      let (label, next) = (words.t_args("talk.use", [("name", &**next)]), next.clone());
      card.offers("go-on", &label, move || {
        let choice = &shown.phone.live(&shown.id).choice;
        choice.update(|choice: &mut Choice| choice.account.clone_from(&next));
        shown.phone.goes_on(shown.chat().1);
      })
    }
    Broke::Failed(_) | Broke::Stopped => card.offers("go-on", &words.t("talk.again"), move || {
      shown.phone.goes_on(shown.chat().1);
    }),
  }
}

fn framed(spacing: f32, inside: impl IntoIterator<Item = Element>) -> Element {
  Column::new()
    .width(ALL)
    .padding(IN_THE_BUBBLE)
    .spacing(spacing)
    .rounded(BUBBLE)
    .border_inside(1.0, Shade::Line)
    .with_children(inside)
    .into()
}

fn answers_card(words: &Words, answers: &[Answered]) -> Element {
  let rows = answers.iter().map(|Answered { asked, said }| {
    let said = match said {
      Some(said) => wrapped(said, Size::Subhead, Shade::Text),
      None => wrapped(&words.t("talk.not_answered"), Size::Subhead, Shade::Soft),
    };
    Column::new()
      .width(ALL)
      .spacing(2.0)
      .child(wrapped(asked, Size::Footnote, Shade::Soft).width(ALL))
      .child(said.width(ALL))
      .into()
  });
  framed(12.0, rows.collect::<Vec<_>>())
}

fn plan_card(words: &Words, plan: &[Step], works: bool) -> Element {
  let done = plan.iter().filter(|step| step.state == Goes::Done).count();
  let count = words.t_args(
    "talk.done",
    [("done", done.to_string()), ("all", plan.len().to_string())],
  );
  let head = Row::new()
    .spacing(8.0)
    .child(line(&words.t("talk.plan"), Size::SubheadStrong, Shade::Text))
    .child(line(&count, Size::Subhead, Shade::Soft));
  let steps = plan.iter().map(|step| {
    let (mark, shade) = match step.state {
      Goes::Done => ("check", Shade::Soft),
      Goes::AtWork if works => ("loader-circle", Shade::Text),
      Goes::AtWork | Goes::Open => ("circle", Shade::Soft),
    };
    let turns = mark == "loader-circle";
    Row::new()
      .spacing(8.0)
      .align_items(Alignment::Center)
      .child(symbol(mark).size(16.0).color(shade).spin(turns))
      .child(line(&step.says, Size::Subhead, shade))
      .into()
  });
  framed(10.0, std::iter::once(head.into()).chain(steps).collect::<Vec<_>>())
}
