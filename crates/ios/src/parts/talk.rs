use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::{ALL, agent_mark, made_up_picture};
use crate::look::{BUBBLE, PRESSED, Size, TOUCH, line, symbol, wrapped};
use crate::made_up::{Agent, Entry, Goes, Step, Steps};
use crate::phone::Sent;
use crate::screens::chat::Shown;
use crate::stubs::Stub;

const OWN: f32 = 300.0;
const IN_THE_BUBBLE: f32 = 14.0;
const SENT_PICTURE: f32 = 160.0;

pub struct Talk;

impl Component for Talk {
  type Props = Shown;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let shown = ctx.props::<Shown>().clone();
    let words = Words::of(ctx);
    let (_, chat) = shown.chat();
    let live = shown.phone.live(&shown.id);
    let works = live.works.get();
    let sent = live.sent.get();
    let mut entries: Vec<Element> = Vec::new();
    for (number, entry) in chat.talk.iter().enumerate() {
      match entry {
        Entry::Yours { yours } => entries.push(own(yours, false)),
        Entry::Reply { reply, begins } => {
          if *begins {
            entries.push(byline(ctx, &chat.agent));
          }
          entries.push(wrapped(reply, Size::Body, Shade::Text).width(ALL).into());
        }
        Entry::Steps { steps } => entries.push(steps_line(&format!("steps-{number}"), steps, false)),
        Entry::AtWork { at_work } if works => entries.push(steps_line("at-work", at_work, true)),
        Entry::AtWork { .. } => {}
        Entry::Plan { plan } => entries.push(plan_card(&words, plan, works)),
      }
    }
    entries.extend(sent.iter().map(|Sent { text, has_picture }| own(text, *has_picture)));
    Column::new().width(ALL).spacing(8.0).with_children(entries)
  }
}

fn own(text: &str, has_picture: bool) -> Element {
  let picture = has_picture.then(|| made_up_picture(SENT_PICTURE));
  let bubble = (!text.is_empty()).then(|| {
    Row::new()
      .padding_horizontal(IN_THE_BUBBLE)
      .padding_vertical(10.0)
      .rounded(BUBBLE)
      .background(Shade::Raised2)
      .child(wrapped(text, Size::Body, Shade::Text).max_width(OWN - 2.0 * IN_THE_BUBBLE))
  });
  Column::new()
    .width(ALL)
    .spacing(8.0)
    .align_items(Alignment::End)
    .with_children(picture)
    .with_children(bubble)
    .into()
}

fn byline(ctx: &Ctx, agent: &Agent) -> Element {
  Row::new()
    .width(ALL)
    .padding_top(8.0)
    .spacing(8.0)
    .align_items(Alignment::Center)
    .child(agent_mark(ctx, &agent.id, 18.0))
    .child(line(&agent.name, Size::SubheadStrong, Shade::Text))
    .child(line(&agent.model, Size::Subhead, Shade::Soft))
    .into()
}

fn steps_line(id: &str, steps: &Steps, is_at_work: bool) -> Element {
  let turns = is_at_work.then(|| Element::from(symbol("loader-circle").size(16.0).color(Shade::Text).spin(true)));
  let shade = if is_at_work { Shade::Text } else { Shade::Soft };
  Button::empty()
    .id(id)
    .width(ALL)
    .height(TOUCH)
    .spacing(8.0)
    .align_items(Alignment::Center)
    .justify(Justify::Start)
    .active(|style| style.opacity(PRESSED))
    .with_children(turns)
    .child(line(&steps.says, Size::Subhead, shade).max_lines(1))
    .child(line(&steps.after, Size::Subhead, Shade::Soft))
    .child(symbol("chevron-right").size(14.0).color(Shade::Soft))
    .on_click(|_| Stub::StepDetails.stands_in())
    .into()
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
  });
  Column::new()
    .width(ALL)
    .padding(14.0)
    .spacing(10.0)
    .rounded(BUBBLE)
    .border_inside(1.0, Shade::Line)
    .child(head)
    .with_children(steps)
    .into()
}
