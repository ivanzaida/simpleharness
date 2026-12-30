use std::path::Path;
use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::crash::Crash;
use simpleharness_link::fault::Unseen;
use simpleharness_link::messages::Ask;
use simpleharness_ui::crash_report::{CrashReport, Press};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice::refused;

use crate::desk::Desk;
use crate::errand::Errand;

pub struct Faults {
  unseen: Signal<Option<Unseen>>,
}

impl Default for Faults {
  fn default() -> Self {
    Self {
      unseen: Signal::new(None),
    }
  }
}

impl Faults {
  pub fn look_in(&self, folder: &Path) {
    match Unseen::find(folder) {
      Ok(unseen) => self.unseen.set(unseen),
      Err(error) => tracing::warn!("nobody knows whether something has crashed: {error}"),
    }
  }

  pub fn are_there(&self) -> bool {
    self.unseen.with(Option::is_some)
  }

  fn mark_seen(&self) {
    if let Some(Err(error)) = self.unseen.get_untracked().map(|unseen| unseen.mark_seen()) {
      tracing::warn!("the crash will be told of again: {error}");
    }
    self.unseen.set(None);
  }
}

pub struct Crashed {
  desk: Desk,
}

impl Component for Crashed {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    Self { desk: Desk::of(ctx) }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (desk, says) = (self.desk.clone(), Words::of(ctx).t("crashed.last_time"));
    refused(ctx, "crashed-close", &says, move || {
      desk.faults.mark_seen();
      desk.places.to_message_box();
    })
  }
}

#[derive(Clone, PartialEq)]
pub struct AsksToReportProps {
  pub crash: Arc<Crash>,
}

pub struct AsksToReport {
  desk: Desk,
  answers: Errand,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for AsksToReport {
  type Props = AsksToReportProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, answers) = (Desk::of(ctx), Errand::default());
    let number = ctx.props::<AsksToReportProps>().crash.number.clone();
    let on_press = {
      let (desk, answers) = (desk.clone(), answers.clone());
      Arc::new(move |press| {
        let number = number.clone();
        let ask = match press {
          Press::Send { crash, always } => Ask::SendCrash {
            crash: Box::new((*crash).clone()),
            always,
          },
          Press::Forget => Ask::ForgetCrash(number),
        };
        let then = desk.clone();
        answers.ask(&desk, ask, move |_| {
          then.faults.mark_seen();
          then.places.to_message_box();
        });
      })
    };
    Self {
      desk,
      answers,
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let refused = self.answers.refused().map(|refusal| words.told(&refusal.told));
    CrashReport {
      crash: ctx.props::<AsksToReportProps>().crash.clone(),
      is_busy: self.answers.is_busy() || self.desk.known.is_away(),
      refused,
      on_press: self.on_press.clone(),
    }
  }
}
