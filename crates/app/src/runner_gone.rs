use std::sync::{Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::data_folder::{can_be_chosen, is_missing};
use simpleharness_link::told::Told;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice::{failed, working};
use simpleharness_ui::theme::Space;

use crate::chat::comes::{comes, moves_for_the_reader};
use crate::crashed::{AsksToReport, AsksToReportProps, Crashed};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::{Connection, OpenChat};

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 680.0;

#[derive(Clone, PartialEq)]
enum Stands {
  Well,
  Starts,
  Failed { why: Told, is_tried_again: bool },
}

fn stands(ctx: &mut Ctx, desk: &Desk) -> Memo<Stands> {
  let connection = desk.known.connection().clone();
  // For the first second a new try is only `Starting`. The reason stays meanwhile, or it would flicker with every press.
  let failure = Mutex::new(None::<Told>);
  ctx.memo(move || {
    let mut failure = failure.lock().unwrap_or_else(PoisonError::into_inner);
    let (stands, why) = match (connection.get(), failure.take()) {
      (Connection::Gone { why }, _) => (failed_for(&why, false), Some(why)),
      (Connection::Starting, Some(why)) => (failed_for(&why, true), Some(why)),
      (Connection::Again, _) => (Stands::Starts, None),
      (Connection::Starting | Connection::There, _) => (Stands::Well, None),
    };
    *failure = why;
    stands
  })
}

fn failed_for(why: &Told, is_tried_again: bool) -> Stands {
  Stands::Failed {
    why: why.clone(),
    is_tried_again,
  }
}

fn notice(ctx: &mut Ctx, desk: &Desk, stands: Stands, starts: &str) -> Option<Element> {
  match stands {
    Stands::Well => None,
    Stands::Starts => {
      let words = Words::of(ctx);
      Some(working(&match desk.known.elsewhere() {
        Some(name) => words.t_args("devices.reaching", [("name", written_out(name))]),
        None => words.t(starts),
      }))
    }
    Stands::Failed { why, is_tried_again } => {
      Some(ctx.mount_keyed::<Failed>("failed", FailedProps { why, is_tried_again }))
    }
  }
}

#[derive(Clone, PartialEq)]
pub struct RunnerLineProps {
  pub chat: OpenChat,
}

/// Whether the person is asked for a report is known only once the runner has said it.
fn asks_or_crashed(ctx: &mut Ctx, desk: &Desk) -> Option<Element> {
  match desk.known.crash().get() {
    Some(crash) => {
      let key = format!("crash-{}", crash.number);
      Some(ctx.mount_keyed::<AsksToReport>(&key, AsksToReportProps { crash }))
    }
    None => crashed(ctx, desk),
  }
}

fn crashed(ctx: &mut Ctx, desk: &Desk) -> Option<Element> {
  desk
    .faults
    .are_there()
    .then(|| ctx.mount_keyed::<Crashed>("crashed", ()))
}

pub struct RunnerLine {
  desk: Desk,
  stands: Memo<Stands>,
}

impl Component for RunnerLine {
  type Props = RunnerLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    Self {
      stands: stands(ctx, &desk),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let crash = asks_or_crashed(ctx, &self.desk);
    let stands = notice(ctx, &self.desk, self.stands.get(), "closing.runner_again");
    let moves = moves_for_the_reader(&ctx.props::<RunnerLineProps>().chat);
    Column::new()
      .width(ALL)
      .child(comes("crash", crash, moves))
      .child(comes("stands", stands, moves))
  }
}

pub struct RunnerPage {
  desk: Desk,
  stands: Memo<Stands>,
}

impl Component for RunnerPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    Self {
      stands: stands(ctx, &desk),
      desk,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let notice = notice(ctx, &self.desk, self.stands.get(), "closing.runner_starting");
    // Without a notice this page is gone in a moment, and the card would only flicker.
    let crashed = notice.as_ref().and_then(|_| crashed(ctx, &self.desk));
    let middle = Column::new()
      .width(ALL)
      .max_width(WIDEST)
      .spacing(Space::Sm)
      .with_children(crashed)
      .with_children(notice);
    Column::new()
      .size(ALL, ALL)
      .align_items(Alignment::Center)
      .justify(Justify::Center)
      .padding_horizontal(Space::Section)
      .padding_bottom(Space::Section.px() + Space::Sm.px())
      .child(middle)
  }
}

#[derive(Clone, PartialEq)]
struct FailedProps {
  why: Told,
  is_tried_again: bool,
}

struct Failed {
  desk: Desk,
  choosing: Errand,
  button: ElementRef,
}

impl Component for Failed {
  type Props = FailedProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      choosing: Errand::default(),
      button: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let FailedProps { why, is_tried_again } = ctx.props::<FailedProps>().clone();
    let (desk, words) = (self.desk.clone(), Words::of(ctx));
    let again = quiet(&words.t("common.try_again"))
      .id("runner-try-again")
      .ref_element(self.button.clone())
      .loading(is_tried_again)
      .on_click(move |_| desk.known.try_again());
    let told = words.told(&why);
    if !can_be_chosen(&why) || self.desk.known.elsewhere().is_some() {
      return failed(ctx, &told, [again]);
    }
    let told = match (self.choosing.refused(), is_missing(&why)) {
      (Some(refusal), _) => words.told(&refusal.told),
      (None, true) => words.t_args("storage.missing.what_to_do", [("why", told)]),
      (None, false) => told,
    };
    let (desk, choosing) = (self.desk.clone(), self.choosing.clone());
    let choose = quiet(&words.t("storage.missing.choose"))
      .id("runner-choose-folder")
      .loading(self.choosing.is_busy())
      .disabled(is_tried_again)
      .on_click(
        self
          .desk
          .keys
          .presses()
          .once("runner-choose-folder", move || chooses(&desk, &choosing)),
      );
    failed(ctx, &told, [choose, again])
  }

  fn on_unmounted(&self) {
    let is_gone = |connection: &Connection| matches!(connection, Connection::Gone { .. });
    let is_over = !self.desk.known.connection().with_untracked(is_gone);
    if is_over && self.button.focus_signal().get_untracked() {
      self.desk.places.to_message_box();
    }
  }
}

fn chooses(desk: &Desk, choosing: &Errand) {
  let own = desk.clone();
  let choose = async move {
    match own.outside.folder("", &own.window).await {
      Some(folder) => own.known.works_in(folder).await,
      None => Ok(()),
    }
  };
  choosing.run(desk, choose, |()| {});
}
