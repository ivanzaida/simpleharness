use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Memo;
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::approval::Mode;
use simpleharness_link::settings::Account;
use simpleharness_ui::accounts::{AgentHeading, Keyed, first_start_card, first_start_heading};
use simpleharness_ui::controls::{main, scroll};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{note, section};
use simpleharness_ui::theme::{NOT_NOW, Space};

use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::Agent;
use crate::projects;
use crate::settings::agents::group::{NoAccount, NoAccountProps, OnPress, id_of};
use crate::settings::agents::stands::{Answers, Broken, Stands, press};

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 560.0;

pub struct FirstStart {
  desk: Desk,
  broken: Broken,
}

impl Component for FirstStart {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    Answers::provide(ctx);
    Self {
      broken: Broken::found(ctx, &desk),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let is_away = self.desk.known.is_away();
    let middle = Column::new()
      .width(ALL)
      .max_width(WIDEST)
      .spacing(Space::Section)
      .child(ctx.mount::<AddsProject>(()))
      .child(ctx.mount::<YourAgents>(()));
    let content = Column::new()
      .width(ALL)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Section)
      .padding_bottom(Space::Section)
      .inert(is_away)
      .opacity(if is_away { NOT_NOW } else { 1.0 })
      .child(middle);
    Column::new()
      .size(ALL, ALL)
      .justify(Justify::Center)
      .padding_bottom(Space::Sm)
      .child(scroll(content).max_height(ALL))
  }

  fn on_mounted(&self) {
    self.broken.ask_again();
  }
}

struct AddsProject {
  desk: Desk,
  adds: Errand,
}

impl Component for AddsProject {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      adds: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let add = {
      let (desk, adds) = (self.desk.clone(), self.adds.clone());
      main(&words.t("agents.first_start.add_project"))
        .icon("plus")
        .id("first-project")
        .loading(self.adds.is_busy())
        .on_click(move |_| projects::add(&desk, &adds))
    };
    let refused = self.adds.refused().map(|refusal| words.told(&refusal.told));
    let mode = self.desk.known.settings().with(|settings| settings.general.mode);
    let description = match mode {
      Mode::Read => words.t("agents.first_start.read"),
      Mode::Write => words.t("agents.first_start.note"),
      Mode::Autopilot => words.t("agents.first_start.autopilot"),
    };
    first_start_heading(
      &words.t("agents.first_start.title"),
      &description,
      add,
      refused.as_deref(),
    )
  }
}

struct YourAgents {
  agents: Memo<Vec<Agent>>,
}

impl Component for YourAgents {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let known = Desk::of(ctx).known.clone();
    Self {
      agents: ctx.memo(move || known.agents()),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let lines = self.agents.get().into_iter().map(|Agent { kind, accounts }| {
      let key: Arc<str> = kind.name().into();
      let agent = match accounts.into_iter().next() {
        Some(first) => Element::component_keyed::<FirstAccount>(first.id.clone(), first),
        None => Element::component_keyed::<NoAccount>(key.clone(), NoAccountProps { agent: kind }),
      };
      Keyed { key, agent }
    });
    let words = Words::of(ctx);
    section(&words.t("agents.first_start.agents"), None, first_start_card(lines))
      .child(note(&words.t("agents.first_start.one")).id("first-agent-note"))
  }
}

struct FirstAccount {
  desk: Desk,
  stands: Memo<Stands>,
  on_press: OnPress,
}

impl Component for FirstAccount {
  type Props = Account;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, id) = (Desk::of(ctx), ctx.props::<Account>().id.clone());
    Self {
      stands: Stands::watched(ctx, &desk, &id),
      on_press: {
        let desk = desk.clone();
        Arc::new(move |help| press(&desk, &id, help))
      },
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let account = ctx.props::<Account>();
    let (words, stands) = (Words::of(ctx), self.stands.get());
    AgentHeading {
      id: id_of(account.agent.name()),
      agent: account.agent.name().to_owned(),
      said: Some(stands.said(account, &self.desk.clock, &words)),
      helps: stands.helps,
      is_busy: false,
      refused: stands
        .sign_in_refused
        .map(|refusal| words.told(&refusal.told).to_string()),
      on_press: self.on_press.clone(),
    }
  }
}
