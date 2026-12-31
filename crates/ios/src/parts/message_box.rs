use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Button, Column, Row};
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::attach::{Attach, To, attached};
use super::buttons::{round_plain, round_strong, stop};
use super::{ALL, agent_mark, field, on_glass};
use crate::live::{Changes, Here, needs_the_person, works};
use crate::look::{GROUP, NOT_NOW, PRESSED, Size, TOUCH, line, symbol, wrapped};
use crate::says;
use crate::screens::chat::Opened;

pub const AT_REST: f32 = 52.0;
const ROWS: usize = 6;

pub struct MessageBox {
  is_focused: Signal<bool>,
}

impl Component for MessageBox {
  type Props = Opened;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      is_focused: ctx.signal(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Opened { here, agents, .. } = ctx.props::<Opened>().clone();
    let words = Words::of(ctx);
    let live = &here.live;
    let draft = live.draft.clone();
    let is_offline = here.computer.is_away();
    let now = live.now();
    let works = works(now);
    let sends = live.sends.get();
    let has_text = draft.text.with(|text| !text.trim().is_empty());
    let has_pictures = draft.pictures.with(|pictures| !pictures.is_empty());
    let changes = draft.changes.get();
    let has_more = has_pictures || changes.is_some();
    let is_writing = self.is_focused.get() || has_more || (has_text && !is_offline);

    let attach = ctx.mount_keyed::<Attach>(
      "attach",
      To {
        around: here.phone.around().clone(),
        draft: draft.clone(),
        can_be_sent: !is_offline,
      },
    );
    let nothing_to_send = !has_text && !has_pictures;
    let stops = |is_strong| {
      let here = here.clone();
      stop(words.t("talk.stop"), is_strong, move || here.stops())
    };
    let mut ends = Vec::new();
    if works && !is_offline {
      ends.push(stops(nothing_to_send));
    }
    if !works || is_offline || !nothing_to_send {
      ends.push(send(&here, &words, is_offline || sends));
    }

    let agent = live.chat.with(|chat| chat.as_ref().map(|chat| chat.agent_name.clone()));
    let agent = agent.unwrap_or_default();
    let needs_you = needs_the_person(now) && !is_offline;
    let hint = match (is_writing, needs_you) {
      (true, _) => words.t("talk.message"),
      (false, true) => words.t_args("talk.waits_for_your_answer", [("agent", &*agent)]),
      (false, false) => words.t("talk.hint"),
    };
    let (over, beside) = if is_writing { (10.0, 12.0) } else { (0.0, 0.0) };
    let (focused, left) = (self.is_focused.clone(), self.is_focused.clone());
    let field = field(ctx, "message", draft.text.clone(), &hint, Size::Body.wrapped())
      .multiline()
      .rows(1, ROWS)
      .width(ALL)
      .on_focus(move || focused.set(true))
      .on_blur(move || left.set(false));
    let field = Column::new()
      .key("field")
      .flex(1.0)
      .min_width(0.0)
      .padding_vertical(over)
      .padding_horizontal(beside)
      .child(field);
    let (first, tools) = if is_writing {
      let tools = Row::new()
        .key("tools")
        .width(ALL)
        .align_items(Alignment::Center)
        .child(attach)
        .with_children(agent_choice(ctx, &here, &words, &agents))
        .child(Row::new().flex(1.0))
        .child(Row::new().spacing(2.0).with_children(ends));
      (Row::new().child(field), Some(tools))
    } else {
      (Row::new().child(attach).child(field).with_children(ends), None)
    };
    let first = first.key("first").width(ALL).align_items(Alignment::Center);
    let whole = Column::new()
      .width(ALL)
      .min_height(AT_REST)
      .padding(4.0)
      .rounded(GROUP)
      .with_children(changes.map(|changes| note(&here, &words, changes)))
      .with_children(attached(&words, &draft))
      .child(first)
      .with_children(tools);
    on_glass(ctx, whole)
  }
}

fn send(here: &Here, words: &Words, not_now: bool) -> Element {
  let here = here.clone();
  let send = round_strong("send", words.t("talk.send"), "arrow-up", TOUCH, move || {
    if !not_now {
      here.sends();
    }
  });
  Row::new()
    .key("send")
    .opacity(if not_now { NOT_NOW } else { 1.0 })
    .child(send)
    .into()
}

fn note(here: &Here, words: &Words, changes: Changes) -> Element {
  let says = match changes {
    Changes::Read(_) => words.t("talk.all_after_goes"),
    Changes::Waiting(_) => words.t("talk.takes_its_place"),
  };
  let draft = here.live.draft.clone();
  let away = round_plain(
    "change-away",
    words.t("talk.keep_it"),
    "x",
    18.0,
    Shade::Soft,
    move || draft.clears(),
  );
  Row::new()
    .key("note")
    .width(ALL)
    .padding_left(12.0)
    .spacing(8.0)
    .align_items(Alignment::Center)
    .child(symbol("pencil").size(16.0).color(Shade::Soft))
    .child(wrapped(&says, Size::Footnote, Shade::Soft).flex(1.0).min_width(0.0))
    .child(away)
    .into()
}

fn agent_choice(ctx: &Ctx, here: &Here, words: &Words, agents: &Signal<bool>) -> Option<Element> {
  let with = here.live.with()?;
  let account = here.computer.account(&with.account);
  let mark = account.map(|account| agent_mark(ctx, account.agent, &account.agent_name, 18.0));
  let says = says::model_and_effort(words, here.model_name(&with).as_deref(), &with);
  let opens = agents.clone();
  let button = Button::empty()
    .id("agent-choice")
    .name(words.t("talk.agent"))
    .height(TOUCH)
    .min_width(0.0)
    .padding_horizontal(8.0)
    .spacing(6.0)
    .align_items(Alignment::Center)
    .active(|style| style.opacity(PRESSED))
    .with_children(mark)
    .child(line(&says, Size::Subhead, Shade::Text).max_lines(1).min_width(0.0))
    .child(symbol("chevron-down").size(14.0).color(Shade::Soft))
    .on_click(move |_| opens.set(true));
  Some(button.into())
}
