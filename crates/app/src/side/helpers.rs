use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Memo, Ref};
use lurq::node::Element;
use simpleharness_ui::helper_task;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::pane::{Helper, List, Picked, halves, nothing};

use super::stops::{Rows, Stops, Work, chosen, place, stop};
use crate::chat::transcript::{Transcript, TranscriptProps};
use crate::desk::Desk;
use crate::known::{OpenChat, Opening};
use crate::place::Pane;
use crate::story;

#[derive(Clone, PartialEq)]
pub struct HelpersProps {
  pub chat: OpenChat,
  pub helper: Option<u32>,
}

pub struct Helpers {
  desk: Desk,
  /// A helper changes with each word it writes, and hardly ever in what its row says.
  rows: Memo<Rows<Helper>>,
  first: Ref<Option<u32>>,
  on_press: Arc<dyn Fn(Picked<u32>) + Send + Sync>,
}

impl Component for Helpers {
  type Props = HelpersProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<HelpersProps>().chat.clone());
    let rows = {
      let (helpers, stops) = (chat.helpers.clone(), Stops::of(&chat));
      ctx.memo(move || stops.with(|stops| helpers.with(|helpers| rows(helpers, stops))))
    };
    let on_press = {
      let desk = desk.clone();
      move |picked| match picked {
        Picked::Chosen(helper) => desk.side.open(Pane::Helpers { helper: Some(helper) }),
        Picked::Stop(number) => {
          let helpers = chat.helpers.get_untracked();
          if let Some(helper) = helpers.iter().find(|helper| helper.number == number) {
            stop(&desk, &chat, Work::Helper(number), helper.state);
          }
        }
      }
    };
    Self {
      desk,
      rows,
      first: ctx.create_ref(None),
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let HelpersProps { chat, helper } = ctx.props::<HelpersProps>().clone();
    let words = Words::of(ctx);
    let (rows, is_read) = (self.rows.get(), chat.opening.get() == Opening::There);
    let says = |text| match is_read {
      true => nothing(&words.t(text)),
      false => Column::new().into(),
    };
    let Some(number) = chosen(&self.first, helper, rows.shown.first().map(|row| row.number)) else {
      return says("helpers.no_helpers");
    };
    let below = match rows.shown.iter().any(|row| row.number == number) {
      true => {
        let helper = Some(number);
        ctx.mount_keyed::<Transcript>(&number.to_string(), TranscriptProps { chat, helper })
      }
      false => says("helpers.gone"),
    };
    if rows.shown.is_empty() {
      return below;
    }
    let why = rows.says_why(&words);
    let list = List {
      id: "helper".into(),
      label: words.t("helpers.helpers"),
      items: rows.shown,
      chosen: Some(number),
      is_whole: false,
      on_press: self.on_press.clone(),
    };
    halves(list.stops(!self.desk.known.is_away(), why), Some(below))
  }
}

fn rows(helpers: &[Arc<story::Helper>], stops: &Stops) -> Rows<Helper> {
  let mut helpers: Vec<_> = helpers.iter().collect();
  helpers.sort_by_key(|helper| place(helper.state));
  let refused = helpers.iter().filter_map(|helper| {
    let why = stops.refused(Work::Helper(helper.number), helper.state)?;
    Some((helper.number, why))
  });
  let shown = helpers.iter().map(|helper| Helper {
    number: helper.number,
    name: helper.name.as_str().into(),
    agent: helper.by.agent.as_str().into(),
    works_for: helper.works_for.as_str().into(),
    state: helper.state,
    is_stopping: stops.is_on_its_way(Work::Helper(helper.number), helper.state),
  });
  Rows {
    refused: refused.collect(),
    shown: shown.collect(),
  }
}

#[derive(Clone, PartialEq)]
pub struct HelperTaskProps {
  pub from: Arc<str>,
  pub text: Arc<str>,
}

pub struct HelperTask;

impl Component for HelperTask {
  type Props = HelperTaskProps;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let HelperTaskProps { from, text } = ctx.props::<HelperTaskProps>().clone();
    helper_task::HelperTask { from, text }
  }
}
