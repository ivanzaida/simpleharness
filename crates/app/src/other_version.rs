use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Effect, Memo};
use lurq::node::Element;
use simpleharness_link::devices::{self as link, Updating};
use simpleharness_link::messages::{Ask, Messages, Refusal};
use simpleharness_link::runner::Talk;
use simpleharness_link::told;
use simpleharness_link::told::{Told, Value};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::quiet;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice::{failed, stands, working};
use simpleharness_ui::rows::Reached;
use simpleharness_ui::signals::until;

use crate::computers::Computers;
use crate::computers::names::IS_A_MAC;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::connection::refusal;
use crate::known::{Connection, Known};
use crate::updates;

const OLDER: &str = "device.older";
const NEWER: &str = "device.newer";
const BREAKS_OFF: &str = "device.breaks_off";
/// What was found can come a little after the answer that somebody has looked.
const PATIENCE: Duration = Duration::from_secs(1);

pub fn older(name: &str, version: &str) -> Told {
  told!("device.older", name, version, own = Messages::VERSION)
}

pub fn newer(name: &str, version: &str) -> Told {
  told!("device.newer", name, version, own = Messages::VERSION)
}

/// Most likely another build of the same version, of which the two cannot know.
pub fn breaks_off(name: &str) -> Told {
  told!("device.breaks_off", name)
}

fn to_this_version(device: &str, stops_everything: bool, by_itself: bool) -> link::Ask {
  link::Ask::Update {
    device: device.to_owned(),
    stops_everything,
    by_itself,
  }
}

/// Each time that it is met anew, so nothing is lost if the one before did not arrive.
pub fn updates_the_older(here: &Desk, all: impl Fn() -> Vec<Desk> + Send + Sync + 'static) -> Option<Effect> {
  let (devices, runtime) = (here.devices.clone()?, here.runtime().clone());
  Some(Effect::new(move || {
    let stands = devices.stands().get();
    for desk in all() {
      let is_older = |connection: &Connection| matches!(connection, Connection::Gone { why } if why.key == OLDER);
      let is_older = desk.known.connection().with(is_older);
      let Some(device) = desk.device.as_deref().filter(|_| is_older) else {
        continue;
      };
      if updating(stands.as_deref(), device) == Some(Updating::AtRest) {
        let (devices, ask) = (devices.clone(), to_this_version(device, false, true));
        runtime.spawn(async move { drop(devices.ask(ask).await) });
      }
    }
  }))
}

fn updating(stands: Option<&link::Stands>, device: &str) -> Option<Updating> {
  let there = stands?.devices.iter().find(|there| there.id == device)?;
  there.is_here.then(|| there.updating.clone())
}

pub fn reached(known: &Known) -> Reached {
  let is_other = |connection: &Connection| matches!(connection, Connection::Gone { why } if [OLDER, NEWER, BREAKS_OFF].contains(&&*why.key));
  match (known.is_away(), known.connection().with(is_other)) {
    (false, _) => Reached::Well,
    (true, true) => Reached::OtherVersion,
    (true, false) => Reached::Offline,
  }
}

#[derive(Clone, PartialEq)]
pub struct OtherVersionProps {
  why: Told,
}

impl OtherVersionProps {
  /// `None` in a window that works with another computer alone: it does not reach the devices.
  pub fn of(ctx: &mut Ctx, why: &Told) -> Option<Self> {
    let is_it = [OLDER, NEWER].contains(&&*why.key);
    let has_devices = is_it && Computers::of_window(ctx).here().devices.is_some();
    has_devices.then(|| Self { why: why.clone() })
  }
}

pub struct OtherVersion {
  desk: Desk,
  here: Desk,
  updating: Memo<Updating>,
  asking: Errand,
}

impl Component for OtherVersion {
  type Props = OtherVersionProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, here) = (Desk::of(ctx), Computers::of_window(ctx).here().clone());
    let (device, devices) = (desk.device.clone(), here.devices.clone());
    let updating = ctx.memo(move || {
      let stands = devices.as_ref().and_then(|devices| devices.stands().get());
      let device = device.as_deref();
      device
        .and_then(|device| updating(stands.as_deref(), device))
        .unwrap_or_default()
    });
    Self {
      desk,
      here,
      updating,
      asking: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let why = ctx.props::<OtherVersionProps>().why.clone();
    let computer = written_out(self.desk.known.elsewhere().unwrap_or_default());
    let value = |name| match why.values.get(name) {
      Some(Value::Text(text)) => written_out(text),
      _ => Default::default(),
    };
    let (version, own) = (value("version"), value("own"));
    let args = [("computer", &*computer), ("version", &*version), ("own", &*own)];
    let words = Words::of(ctx);
    let refused = self.asking.refused().map(|refusal| words.told(&refusal.told));
    if why.key == NEWER {
      let has_failed = refused.is_some();
      let says = match refused {
        Some(why) => words.t_args("computers.newer_not_found", args.into_iter().chain([("why", &*why)])),
        None if IS_A_MAC => words.t_args("computers.newer_mac", args),
        None => words.t_args("computers.newer_pc", args),
      };
      let label = words.t(match IS_A_MAC {
        true => "computers.update_this_mac",
        false => "computers.update_this_pc",
      });
      let (here, asking) = (self.here.clone(), self.asking.clone());
      let update = quiet(&label)
        .id("update-this-computer")
        .loading(self.asking.is_busy())
        .on_click(
          self
            .desk
            .keys
            .presses()
            .once("update-this-computer", move || updates_this(&here, &asking)),
        );
      return match has_failed {
        true => failed(ctx, &says, [update]),
        false => stands(ctx, &says, [update]),
      };
    }
    let (says, label, stops_everything) = match (self.updating.get(), refused) {
      (Updating::AtRest | Updating::Goes, None) => return working(&words.t_args("computers.older_goes", args)),
      (Updating::Waits, None) => (
        words.t_args("computers.older_waits", args),
        "computers.stop_and_update",
        true,
      ),
      (Updating::Failed { why }, None) => (not_updated(&words, args, &written_out(&why)), "common.try_again", false),
      (_, Some(why)) => (not_updated(&words, args, &why), "common.try_again", false),
    };
    let (here, asking, device) = (self.here.clone(), self.asking.clone(), self.desk.device.clone());
    let asks = move || {
      if let Some((devices, device)) = here.devices.clone().zip(device.as_deref()) {
        let ask = to_this_version(device, stops_everything, false);
        asking.run(&here, async move { devices.ask(ask).await }, |_| {});
      }
    };
    let update = quiet(&words.t(label))
      .id("update-that-computer")
      .loading(self.asking.is_busy())
      .on_click(self.desk.keys.presses().once("update-that-computer", asks));
    match stops_everything {
      true => stands(ctx, &says, [update]),
      false => failed(ctx, &says, [update]),
    }
  }
}

fn not_updated(words: &Words, args: [(&str, &str); 3], why: &str) -> Arc<str> {
  words.t_args("computers.older_failed", args.into_iter().chain([("why", why)]))
}

fn updates_this(here: &Desk, asking: &Errand) {
  let desk = here.clone();
  let is_offered = |desk: &Desk| desk.known.update().with_untracked(|now| now.wanted().is_some());
  let looks = async move {
    if !is_offered(&desk) {
      desk.known.ask(Ask::LookForUpdate).await?;
      tokio::select! {
        () = until(desk.known.update(), |now| now.wanted().is_some()) => {}
        () = desk.clock.after(PATIENCE) => {}
      }
    }
    match is_offered(&desk) {
      true => Ok(desk),
      false => Err::<_, Refusal>(refusal(told!("device.nothing_newer"))),
    }
  };
  asking.run(here, looks, |desk| updates::open(&desk));
}
