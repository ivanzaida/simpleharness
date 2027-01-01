use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Memo;
use lurq::node::Element;
use simpleharness_link::settings::{Change, KeptSecret};
use simpleharness_ui::controls::{main, quiet};
use simpleharness_ui::dialog::{buttons, question, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::come_and_go;
use simpleharness_ui::rows::{card, row};
use simpleharness_ui::theme::Space;
use simpleharness_ui::words::in_one_line;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::Opened;
use crate::settings::choice::{ask_and_wait, refused};

#[derive(Clone, PartialEq)]
pub struct RemoveSecretProps {
  pub opened: Opened,
  pub secret: String,
}

pub struct RemoveSecret {
  desk: Desk,
  going: Memo<Option<KeptSecret>>,
  removes: Errand,
}

impl Component for RemoveSecret {
  type Props = RemoveSecretProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let RemoveSecretProps { opened, secret } = ctx.props::<RemoveSecretProps>().clone();
    let settings = desk.known.settings().clone();
    let going =
      ctx.memo(move || settings.with(|settings| settings.secrets.iter().find(|other| other.id == secret).cloned()));
    let (left, dialogs) = (going.clone(), desk.dialogs.clone());
    ctx.on_effect(move || {
      // Another window can remove it too.
      if left.with(Option::is_none) {
        dialogs.close(&opened);
      }
    });
    Self {
      desk,
      going,
      removes: Errand::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let RemoveSecretProps { opened, secret } = ctx.props::<RemoveSecretProps>().clone();
    let words = Words::of(ctx);
    let (is_busy, refusal) = (self.removes.is_busy(), self.removes.refused());
    let going = self.going.get();
    let shown = going.as_ref().map(|going| {
      let row = row(&going.name).symbol("key-round").code();
      let purpose = in_one_line(&going.purpose);
      card().child(if purpose.is_empty() { row } else { row.detail(purpose) })
    });
    let what_goes = going.as_ref().map(|going| {
      says(&words.t(match going.project {
        Some(_) => "secrets.remove.value_goes",
        None => "secrets.remove.value_goes_everywhere",
      }))
    });
    let presses = self.desk.keys.presses();
    let removes = {
      let (desk, errand, opened) = (self.desk.clone(), self.removes.clone(), opened.clone());
      move || {
        let (dialogs, opened) = (desk.dialogs.clone(), opened.clone());
        let (known, clock, secret) = (desk.known.clone(), desk.clock.clone(), secret.clone());
        let removed = async move {
          let change = Change::RemoveSecret(secret.clone());
          ask_and_wait(&known, &clock, change, move |settings| {
            settings.secrets.iter().all(|other| other.id != secret)
          })
          .await
        };
        errand.run(&desk, removed, move |()| dialogs.close(&opened));
      }
    };
    let remove = quiet(&words.t("common.remove"))
      .id("remove")
      .loading(is_busy)
      .disabled(self.desk.known.is_away())
      .on_click(presses.once("remove", removes));
    let cancel = {
      let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
      main(&words.t("common.cancel"))
        .id("cancel")
        .on_click(presses.once("cancel", move || dialogs.close(&opened)))
    };
    question(ctx, &opened, &words.t("secrets.remove.title"))
      .id("remove-secret")
      .child(
        come_and_go("body")
          .gap(Space::Lg)
          .row_if("shown", shown)
          .row_if("what-goes", what_goes)
          .row_if("refused", refused(&words, refusal)),
      )
      .footer(buttons([remove, cancel]))
  }
}
