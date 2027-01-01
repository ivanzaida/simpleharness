use std::sync::{Arc, Mutex, PoisonError};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::Button;
use simpleharness_link::data_folder::{can_be_chosen, is_missing};
use simpleharness_link::told::Told;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice::{failed, working};
use simpleharness_ui::theme::Space;

use crate::chat::comes::{comes, moves_for_the_reader};
use crate::chat::computers_menu::places;
use crate::computers::Computers;
use crate::computers::names::{self, IS_A_MAC};
use crate::crashed::{AsksToReport, AsksToReportProps, Crashed};
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::connection::lost_at;
use crate::known::{Connection, OpenChat};
use crate::other_version::{OtherVersion, OtherVersionProps};
use crate::place::Dialog;
use crate::projects;
use crate::way::Computer;

const ALL: Dimension = Dimension::Pct(100.0);
const WIDEST: f32 = 680.0;

#[derive(Clone, PartialEq)]
pub enum Stands {
  Well,
  Starts,
  Failed { why: Told, is_tried_again: bool },
}

pub fn stands(ctx: &mut Ctx, desk: &Desk) -> Memo<Stands> {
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

fn notice(ctx: &mut Ctx, desk: &Desk, stands: Stands, starts: &str, is_new: bool) -> Option<Element> {
  match stands {
    Stands::Well => None,
    Stands::Starts => {
      let words = Words::of(ctx);
      let lost_at = lost_at(&desk.known).filter(|at| *at > 0);
      Some(working(&match desk.known.elsewhere() {
        Some(name) if lost_at.is_some() => words.t_args("computers.connection_gone", [("computer", written_out(name))]),
        Some(name) => words.t_args("devices.reaching", [("name", written_out(name))]),
        None => words.t(starts),
      }))
    }
    Stands::Failed { why, is_tried_again } => {
      if let Some(props) = OtherVersionProps::of(ctx, &why) {
        return Some(ctx.mount_keyed::<OtherVersion>("other-version", props));
      }
      let failed = FailedProps {
        why,
        is_tried_again,
        is_new,
      };
      Some(ctx.mount_keyed::<Failed>("failed", failed))
    }
  }
}

/// What the program that keeps the connection says of it is short, and knows no name and no time.
fn why_not_reached(ctx: &Ctx, desk: &Desk, why: &Told, is_new: bool) -> Option<Arc<str>> {
  let words = Words::of(ctx);
  let computer = written_out(desk.known.elsewhere()?);
  let since = lost_at(&desk.known).filter(|at| *at > 0);
  let since = since.map(|at| words.since_time(at, desk.clock.by_the_minute(), &desk.clock.zone()));
  let key = why.key.as_ref();
  if is_new && ["device.offline", "device.relay_away"].contains(&key) {
    return Some(words.t_args("computers.new_chat_offline", [("computer", &computer)]));
  }
  let relay = || {
    let here = desk.all().first()?.devices.as_ref()?.stands().get()?;
    Some(written_out(&here.relay.as_ref()?.address).into_owned())
  };
  match (key, since) {
    ("device.offline", None) => Some(words.t_args("computers.offline", [("computer", &*computer)])),
    ("device.offline", Some(since)) => {
      let args = [("computer", &*computer), ("since", &*since)];
      Some(words.t_args("computers.offline_since", args))
    }
    ("device.relay_away", None) => {
      let args = [("computer", &*computer), ("relay", &*relay()?)];
      Some(words.t_args("computers.relay_away", args))
    }
    ("device.relay_away", Some(since)) => {
      let args = [("computer", &*computer), ("relay", &*relay()?), ("since", &*since)];
      Some(words.t_args("computers.relay_away_since", args))
    }
    _ => None,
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
    let chat = ctx.props::<RunnerLineProps>().chat.clone();
    let is_new = chat.number.get().is_none();
    let stands = notice(ctx, &self.desk, self.stands.get(), "closing.runner_again", is_new);
    let moves = moves_for_the_reader(&chat);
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
    let notice = notice(ctx, &self.desk, self.stands.get(), "closing.runner_starting", false);
    // Without a notice this page is gone in a moment, and the card would only flicker.
    let crashed = notice.as_ref().and_then(|_| crashed(ctx, &self.desk));
    let middle = Column::new()
      .width(ALL)
      .max_width(WIDEST)
      .spacing(Space::Sm)
      .with_children(crashed)
      .with_children(notice);
    in_the_middle(middle)
  }
}

fn in_the_middle(of_the_page: Column) -> Column {
  Column::new()
    .size(ALL, ALL)
    .align_items(Alignment::Center)
    .justify(Justify::Center)
    .padding_horizontal(Space::Section)
    .padding_bottom(Space::Section.px() + Space::Sm.px())
    .child(of_the_page)
}

/// Another device has removed this computer while the window showed a chat of one.
pub struct RemovedPage(Desk);

impl Component for RemovedPage {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self(Desk::of(ctx))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (desk, words) = (&self.0, Words::of(ctx));
    let stands = desk.devices.as_ref().and_then(|devices| devices.stands().get());
    let (dialogs, name) = (desk.dialogs.clone(), stands.map(|stands| stands.name.clone()));
    let opens = move || {
      dialogs.open(Dialog::ConnectToRelay {
        name: name.clone().unwrap_or_default(),
      });
    };
    let connect = quiet(&words.t("computers.connect_again"))
      .id("connect-again")
      .on_click(desk.keys.presses().once("connect-again", opens));
    let says = words.t(match IS_A_MAC {
      true => "computers.removed_mac",
      false => "computers.removed_pc",
    });
    let notice = failed(ctx, &says, [connect]);
    in_the_middle(
      Column::new()
        .id("this-was-removed")
        .width(ALL)
        .max_width(WIDEST)
        .child(notice),
    )
  }
}

#[derive(Clone, PartialEq)]
struct FailedProps {
  why: Told,
  is_tried_again: bool,
  is_new: bool,
}

struct Failed {
  desk: Desk,
  computers: Computers,
  choosing: Errand,
  button: ElementRef,
}

impl Component for Failed {
  type Props = FailedProps;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      desk: Desk::of(ctx),
      computers: Computers::of_window(ctx),
      choosing: Errand::default(),
      button: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let FailedProps {
      why,
      is_tried_again,
      is_new,
    } = ctx.props::<FailedProps>().clone();
    let (desk, words) = (self.desk.clone(), Words::of(ctx));
    let again = quiet(&words.t("common.try_again"))
      .id("runner-try-again")
      .ref_element(self.button.clone())
      .loading(is_tried_again)
      .on_click(move |_| desk.known.try_again());
    if let Some(told) = why_not_reached(ctx, &self.desk, &why, is_new) {
      let another = is_new.then(|| self.another(&words)).flatten();
      return failed(ctx, &told, another.into_iter().chain([again]));
    }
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

impl Failed {
  /// The first that has the project of this new chat and can be reached.
  fn another(&self, words: &Words) -> Option<Button> {
    let project = self.desk.known.shown().get().project.get();
    let places = places(&self.computers, &self.desk, project.as_deref());
    let (desk, folder) = places.into_iter().find(|(desk, _)| desk.known.is_there())?;
    let says = match (desk.computer, IS_A_MAC) {
      (Computer::THIS, true) => words.t("computers.use_this_mac"),
      (Computer::THIS, false) => words.t("computers.use_this_pc"),
      _ => words.t_args("computers.use", [("computer", names::name(words, &desk))]),
    };
    let presses = self.desk.keys.presses();
    let uses = quiet(&says).id("use-another-computer");
    Some(uses.on_click(presses.once("use-another-computer", move || {
      projects::begin_chat(&desk, &folder);
    })))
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
