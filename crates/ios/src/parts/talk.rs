use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Placement};
use lurq::components::{Button, Column, Popup, Row};
use lurq::core::{ElementRef, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::chat::Picture;
use simpleharness_link::phone::{Account, Agent, Answered, Ask, Broke, Goes, Line, Planned, WhenItGoes, With};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::buttons::round_plain;
use super::card::Card;
use super::menu::{WIDTH, panel};
use super::reply::{Reply, ReplyText};
use super::steps::{Steps, StepsLine};
use super::waiting::change_or_not_send;
use super::{ALL, agent_mark, photo};
use crate::computer::{Computer, Reached};
use crate::live::{Changes, Here, Shown, works};
use crate::look::{BUBBLE, NOT_NOW, PRESSED, Size, TOUCH, line, symbol, wrapped};
use crate::screens::chat::{Opened, shows_older};
use crate::screens::held::Held;
use crate::screens::step::loads;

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
    let here = &opened.here;
    let live = &here.live;
    let words = Words::of(ctx);
    let (talk, stands) = (live.talk.get(), live.stands.get());
    if !live.has_come.get() {
      let waits = !here.computer.is_away() && live.lost.with(Option::is_none);
      return Column::new().width(ALL).with_children(waits.then(loads));
    }
    let is_there = here.computer.is_there();
    let is_at_work = works(live.now());
    let as_of = as_of(&words, &here.computer);
    let goes_from = match live.draft.changes.get() {
      Some(Changes::Read(number)) => talk
        .lines
        .iter()
        .position(|line| matches!(line, Line::You { number: of, .. } if *of == number)),
      _ => None,
    };
    let last = talk.lines.len().saturating_sub(1);
    let mut drawn: Vec<Element> = Vec::new();
    if talk.before > 0 && is_there {
      drawn.push(older(&words, here));
    }
    for (at, line) in talk.lines.iter().enumerate() {
      let number = talk.before + at;
      let part = match line {
        Line::You {
          number: said,
          text,
          pictures,
          meanwhile,
        } => {
          let says = Message {
            opened: opened.clone(),
            at: number,
            text: text.as_str().into(),
            is_own: true,
            grows: false,
            changes: (!meanwhile).then_some(*said),
            pictures: pictures.clone(),
          };
          let over = if number > 0 { 8.0 } else { 0.0 };
          let says = ctx.mount_keyed::<MessageLine>(&format!("says-{number}"), says);
          Column::new().width(ALL).padding_top(over).child(says).into()
        }
        Line::Agent { agent, name, model } => {
          let of = Named {
            computer: here.computer.clone(),
            agent: *agent,
            name: name.clone(),
            model: model.clone(),
          };
          ctx.mount_keyed::<Byline>(&format!("agent-{number}"), of)
        }
        Line::Text { text } => {
          let says = Message {
            opened: opened.clone(),
            at: number,
            text: text.as_str().into(),
            is_own: false,
            grows: is_at_work && at == last,
            changes: None,
            pictures: Vec::new(),
          };
          ctx.mount_keyed::<MessageLine>(&format!("says-{number}"), says)
        }
        Line::Steps { all, works } => {
          let works = *works && is_at_work && at == last;
          let steps = Steps {
            id: format!("steps-{number}"),
            all: all.clone(),
            works,
            as_of: as_of.clone().filter(|_| works),
            looked: opened.looked.clone(),
          };
          ctx.mount_keyed::<StepsLine>(&steps.id.clone(), steps)
        }
        Line::Plan { steps } => plan_card(&words, steps, is_at_work && is_there),
        Line::Answers { all } => answers_card(&words, all),
        // What it says is over once somebody has gone on.
        Line::Broke { broke } if at == last && !is_at_work => broke_card(&words, here, broke),
        Line::Broke { .. } | Line::Unknown => continue,
      };
      let goes = goes_from.is_some_and(|from| at > from);
      let whole = Column::new()
        .key(format!("line-{number}"))
        .width(ALL)
        .opacity(if goes { NOT_NOW } else { 1.0 })
        .child(part);
      drawn.push(whole.into());
    }
    let is_shown = matches!(talk.lines.last(), Some(Line::Steps { works: true, .. }));
    if is_at_work && !is_shown {
      drawn.push(at_work(&words, as_of));
    }
    for waiting in stands
      .waiting
      .iter()
      .filter(|waiting| waiting.goes != WhenItGoes::Later)
    {
      let sent = Sent {
        opened: opened.clone(),
        number: waiting.number,
        words: waiting.words.as_str().into(),
        pictures: waiting.pictures.clone(),
        agent: waiting.agent.as_str().into(),
        is_unread: waiting.goes == WhenItGoes::Unread,
      };
      drawn.push(ctx.mount_keyed::<SentLine>(&format!("sent-{}", waiting.number), sent));
    }
    Column::new().width(ALL).spacing(8.0).with_children(drawn)
  }
}

fn as_of(words: &Words, computer: &Computer) -> Option<Arc<str>> {
  match computer.reached.get() {
    Reached::Away { since: Some(since) } => {
      let clock = &computer.around.clock;
      Some(words.for_time(since, clock.by_the_minute(), &clock.zone()))
    }
    _ => None,
  }
}

fn older(words: &Words, here: &Here) -> Element {
  let here = here.clone();
  Button::empty()
    .key("older")
    .id("older")
    .width(ALL)
    .height(TOUCH)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .active(|style| style.opacity(PRESSED))
    .child(line(&words.t("talk.older"), Size::Subhead, Shade::Soft))
    .on_click(move |_| shows_older(&here))
    .into()
}

fn at_work(words: &Words, as_of: Option<Arc<str>>) -> Element {
  let works = words.t("steps.works");
  let (says, turns) = match &as_of {
    Some(time) => (
      words.t_args("steps.as_of", [("says", &*works), ("time", &**time)]),
      None,
    ),
    None => {
      let turns = symbol("loader-circle").size(16.0).color(Shade::Text).spin(true);
      (works, Some(turns))
    }
  };
  let shade = if turns.is_some() { Shade::Text } else { Shade::Soft };
  Row::new()
    .key("at-work")
    .id("at-work")
    .width(ALL)
    .height(TOUCH)
    .spacing(8.0)
    .align_items(Alignment::Center)
    .with_children(turns)
    .child(line(&says, Size::Subhead, shade).max_lines(1).min_width(0.0))
    .into()
}

#[derive(Clone, PartialEq)]
pub struct Message {
  pub opened: Opened,
  /// Its place in the talk.
  pub at: usize,
  pub text: Arc<str>,
  pub is_own: bool,
  pub grows: bool,
  /// The number of one that can still be said in another way.
  pub changes: Option<u64>,
  pub pictures: Vec<Picture>,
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
    let pictures = pictures(
      ctx,
      &message.opened,
      &format!("picture-{}", message.at),
      &message.pictures,
    );
    let (held, of, said) = (message.opened.held.clone(), message.clone(), self.said.clone());
    let text = (!message.text.is_empty()).then(|| {
      Column::new()
        .id(format!("says-{}", message.at))
        .ref_element(self.said.clone())
        .child(said_by(ctx, &message))
        .on_long_press(move |_| {
          held.set(Some(Held {
            message: of.clone(),
            at: said.bounds(),
          }));
        })
    });
    let text = match message.is_own {
      true => text,
      false => text.map(|text| text.width(ALL)),
    };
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

pub fn said_by(ctx: &mut Ctx, message: &Message) -> Element {
  match message.is_own {
    true => bubble(&message.text),
    false => {
      let reply = Reply {
        id: format!("reply-{}", message.at),
        text: message.text.clone(),
        grows: message.grows,
      };
      ctx.mount_keyed::<ReplyText>("reply", reply)
    }
  }
}

fn bubble(text: &str) -> Element {
  let text = wrapped(text, Size::Body, Shade::Text);
  Row::new()
    .padding_horizontal(IN_THE_BUBBLE)
    .padding_vertical(10.0)
    .rounded(BUBBLE)
    .background(Shade::Raised2)
    .child(text.max_width(OWN - 2.0 * IN_THE_BUBBLE))
    .into()
}

fn pictures(ctx: &mut Ctx, opened: &Opened, id: &str, all: &[Picture]) -> Option<Element> {
  if all.is_empty() {
    return None;
  }
  let shown: Arc<[Picture]> = all.into();
  let each = all.iter().enumerate().map(|(at, of)| {
    let picture = SentPicture {
      id: format!("{id}-{at}"),
      opened: opened.clone(),
      all: shown.clone(),
      at,
    };
    ctx.mount_keyed::<PictureOfTalk>(&format!("{at}-{}", of.name), picture)
  });
  let each: Vec<_> = each.collect();
  let row = Row::new()
    .max_width(OWN + SENT_PICTURE)
    .wrap()
    .justify(Justify::End)
    .spacing(8.0)
    .with_children(each);
  Some(row.into())
}

#[derive(Clone, PartialEq)]
struct SentPicture {
  id: String,
  opened: Opened,
  all: Arc<[Picture]>,
  at: usize,
}

struct PictureOfTalk {
  shown: Signal<Shown>,
}

impl Component for PictureOfTalk {
  type Props = SentPicture;

  fn create(ctx: &mut Ctx) -> Self {
    let SentPicture { opened, all, at, .. } = ctx.props::<SentPicture>();
    Self {
      shown: opened.here.picture(&all[*at]),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let SentPicture { id, opened, all, at } = ctx.props::<SentPicture>().clone();
    let inside: Element = match self.shown.get() {
      Shown::There(shot) => photo(&shot, SENT_PICTURE, SENT_PICTURE).into(),
      Shown::Loading => symbol("image").size(24.0).color(Shade::Soft).into(),
      Shown::Gone => symbol("image-off").size(24.0).color(Shade::Soft).into(),
    };
    Button::empty()
      .id(id)
      .size(SENT_PICTURE, SENT_PICTURE)
      .rounded(12.0)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .background(Shade::Raised)
      .border_inside(1.0, Shade::Line)
      .clip()
      .child(inside)
      .on_click(move |_| opened.seen.shows(all.clone(), at))
  }
}

/// One that is with the computer and not in the talk yet.
#[derive(Clone, PartialEq)]
struct Sent {
  opened: Opened,
  number: u64,
  words: Arc<str>,
  pictures: Vec<Picture>,
  agent: Arc<str>,
  is_unread: bool,
}

struct SentLine {
  is_open: Signal<bool>,
  dots: ElementRef,
}

impl Component for SentLine {
  type Props = Sent;

  fn create(_ctx: &mut Ctx) -> Self {
    Self {
      is_open: Signal::new(false),
      dots: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let sent = ctx.props::<Sent>().clone();
    let words = Words::of(ctx);
    let pictures = pictures(
      ctx,
      &sent.opened,
      &format!("sent-picture-{}", sent.number),
      &sent.pictures,
    );
    let text = (!sent.words.is_empty()).then(|| bubble(&sent.words));
    let unread = sent.is_unread.then(|| self.unread(&words, &sent));
    Column::new()
      .width(ALL)
      .padding_top(8.0)
      .spacing(8.0)
      .align_items(Alignment::End)
      .with_children(pictures)
      .with_children(text)
      .with_children(unread)
  }
}

impl SentLine {
  fn unread(&self, words: &Words, sent: &Sent) -> Element {
    let (here, number) = (sent.opened.here.clone(), sent.number);
    let opens = self.is_open.clone();
    let id = format!("unread-{number}");
    let dots = round_plain(&id, words.t("talk.more"), "ellipsis", 20.0, Shade::Soft, move || {
      opens.set(true);
    });
    let (changes, takes_back) = (here.clone(), here);
    let (closes, goes) = (self.is_open.clone(), self.is_open.clone());
    let change = move || {
      closes.set(false);
      changes.begins_to_change_what_waits(number);
    };
    let away = move || {
      goes.set(false);
      takes_back.does(Ask::DoNotSend {
        chat: takes_back.live.id,
        waiting: number,
      });
    };
    let menu = panel("unread-menu", WIDTH, change_or_not_send(words, change, away));
    let menu = Popup::new(self.dots.clone(), menu)
      .open_signal(self.is_open.clone())
      .placement(Placement::BottomEnd);
    let says = words.t_args("talk.unread", [("agent", &*sent.agent)]);
    Row::new()
      .width(ALL)
      .justify(Justify::End)
      .align_items(Alignment::Center)
      .child(line(&says, Size::Footnote, Shade::Soft))
      .child(dots.ref_element(self.dots.clone()))
      .child(menu)
      .into()
  }
}

#[derive(Clone, PartialEq)]
struct Named {
  computer: Computer,
  agent: Agent,
  name: String,
  model: Option<String>,
}

struct Byline;

impl Component for Byline {
  type Props = Named;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Named {
      computer,
      agent,
      name,
      model,
    } = ctx.props::<Named>().clone();
    let model = model.map(|model| computer.name_of_model(&model));
    Row::new()
      .width(ALL)
      .padding_top(16.0)
      .spacing(8.0)
      .align_items(Alignment::Center)
      .child(agent_mark(ctx, agent, &name, 18.0))
      .child(line(&name, Size::SubheadStrong, Shade::Text))
      .with_children(model.map(|model| line(&model, Size::Subhead, Shade::Soft).max_lines(1).min_width(0.0)))
  }
}

fn broke_card(words: &Words, here: &Here, broke: &Broke) -> Element {
  let live = &here.live;
  let agent = live.chat.with(|chat| chat.as_ref().map(|chat| chat.agent_name.clone()));
  let agent = agent.unwrap_or_default();
  let clock = &here.phone.around().clock;
  let (says, shade) = match broke {
    Broke::Failed { why } => {
      let gave_up = words.t_args("talk.gave_up", [("agent", &*agent), ("why", &**why)]);
      (gave_up, Shade::Attention)
    }
    Broke::Limit {
      account,
      until: Some(until),
    } => {
      let until = words.until(*until, clock.by_the_minute(), &clock.zone());
      let of = [("agent", &*agent), ("account", &**account), ("until", &*until)];
      (words.t_args("talk.at_its_limit_until", of), Shade::Attention)
    }
    Broke::Limit { account, until: None } => {
      let of = [("agent", &*agent), ("account", &**account)];
      (words.t_args("talk.at_its_limit", of), Shade::Attention)
    }
    Broke::Stopped => (words.t_args("talk.stopped", [("agent", &*agent)]), Shade::Soft),
    Broke::Interrupted => (words.t_args("talk.interrupted", [("agent", &*agent)]), Shade::Attention),
  };
  let card = Card {
    id: "broke",
    says: &says,
    shade,
    is_in_a_sheet: false,
  };
  let goes_on = here.clone();
  let other = matches!(broke, Broke::Limit { .. })
    .then(|| other_account(here))
    .flatten();
  match other {
    Some((account, with)) => {
      let label = words.t_args("talk.use", [("name", &*account.name)]);
      card.offers("go-on", &label, move || goes_on.goes_on(Some(with.clone())))
    }
    None => card.offers("go-on", &words.t("talk.again"), move || goes_on.goes_on(None)),
  }
}

/// Another one of the same agent that can go on now.
fn other_account(here: &Here) -> Option<(Account, With)> {
  let with = here.live.with()?;
  let own = here.computer.account(&with.account)?;
  let other = here.computer.accounts.with(|all| {
    let mut others = all.iter().filter(|account| {
      account.id != own.id && account.agent_name == own.agent_name && !account.signed_out && !account.at_limit
    });
    others.next().cloned()
  })?;
  let account = other.id.clone();
  Some((other, With { account, ..with }))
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

fn plan_card(words: &Words, plan: &[Planned], works: bool) -> Element {
  let done = plan.iter().filter(|step| step.goes == Goes::Done).count();
  let count = words.t_args(
    "talk.done",
    [("done", done.to_string()), ("all", plan.len().to_string())],
  );
  let head = Row::new()
    .spacing(8.0)
    .child(line(&words.t("talk.plan"), Size::SubheadStrong, Shade::Text))
    .child(line(&count, Size::Subhead, Shade::Soft));
  let steps = plan.iter().map(|step| {
    let (mark, shade) = match step.goes {
      Goes::Done => ("check", Shade::Soft),
      Goes::AtWork if works => ("loader-circle", Shade::Text),
      Goes::AtWork | Goes::Open => ("circle", Shade::Soft),
    };
    let turns = mark == "loader-circle";
    Row::new()
      .width(ALL)
      .spacing(8.0)
      .child(symbol(mark).size(16.0).color(shade).spin(turns))
      .child(wrapped(&step.says, Size::Subhead, shade).flex(1.0).min_width(0.0))
      .into()
  });
  framed(10.0, std::iter::once(head.into()).chain(steps).collect::<Vec<_>>())
}
