use std::path::Path;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use simpleharness_link::fault::Unseen;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::notice::refused;

use crate::desk::Desk;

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
