use std::sync::Arc;

use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::Memo;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, ButtonSize};
use simpleharness_link::told::Told;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::spinner;
use simpleharness_ui::dialog::says;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::section_of;
use simpleharness_ui::rows::{card, row};
use simpleharness_ui::theme::{NOT_NOW, Space};

use crate::computers::names;
use crate::desk::Desk;
use crate::known::connection::lost_at;
use crate::runner_gone::{self, Stands};

const ALL: Dimension = Dimension::Pct(100.0);

/// What a page says of one of several computers, with its name above it.
pub struct Part {
  desk: Desk,
  stands: Memo<Stands>,
}

impl Part {
  pub fn of(ctx: &mut Ctx, desk: &Desk) -> Self {
    Self {
      desk: desk.clone(),
      stands: runner_gone::stands(ctx, desk),
    }
  }

  /// `waits` stands there while nothing of that computer is known yet.
  pub fn section(
    &self,
    ctx: &mut Ctx,
    waits: &str,
    button: Option<Button>,
    card: impl FnOnce(&mut Ctx) -> Element,
  ) -> Column {
    let (words, known) = (Words::of(ctx), &self.desk.known);
    let (is_away, has_begun) = (known.is_away(), known.has_begun().get());
    let (note, why) = match self.stands.get() {
      Stands::Failed { why, .. } if is_offline(&why) => (Some(self.offline(&words)), None),
      // What has become of the runner of this computer stands below the page.
      Stands::Failed { why, .. } => (None, known.elsewhere().map(|_| words.told(&why))),
      Stands::Starts if has_begun => (Some(words.t("computers.connects")), None),
      Stands::Starts | Stands::Well => (None, None),
    };
    let is_failed = matches!(self.stands.get(), Stands::Failed { .. });
    let card = match (has_begun, why.as_ref().filter(|_| !has_begun)) {
      (true, _) => dimmed(card(ctx), is_away),
      (false, Some(why)) => says_alone(why),
      (false, None) if is_failed => says_alone(waits),
      (false, None) => {
        let name = names::name(&words, &self.desk);
        let connects = row(&words.t_args("devices.reaching", [("name", name)]));
        self::card().width(ALL).child(connects.leading(spinner())).into()
      }
    };
    let button = button.map(|button| button.size(ButtonSize::Sm).disabled(is_away || !has_begun).into());
    section_of(&names::name(&words, &self.desk), note.as_deref(), button, card)
      .width(ALL)
      .with_children(why.filter(|_| has_begun).map(|why| says(&why)))
  }

  fn offline(&self, words: &Words) -> Arc<str> {
    let clock = &self.desk.clock;
    match lost_at(&self.desk.known).filter(|at| *at > 0) {
      Some(at) => {
        let since = words.since_time(at, clock.by_the_minute(), &clock.zone());
        words.t_args("computers.is_offline_since", [("since", since)])
      }
      None => words.t("computers.is_offline"),
    }
  }
}

fn is_offline(why: &Told) -> bool {
  ["device.offline", "device.relay_away"].contains(&why.key.as_ref())
}

fn says_alone(text: &str) -> Element {
  let around = Space::Lg.px() - Space::Xs.px();
  let says = Column::new().padding(around).child(says(text));
  card().width(ALL).child(says).into()
}

pub fn dimmed(shown: impl Into<Element>, is_away: bool) -> Element {
  Column::new()
    .width(ALL)
    .inert(is_away)
    .opacity(if is_away { NOT_NOW } else { 1.0 })
    .child(shown)
    .into()
}

pub fn project_on(words: &Words, project: &str, desk: &Desk) -> String {
  let computer = names::name(words, desk);
  format!("{} · {computer}", written_out(project))
}
