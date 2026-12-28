mod form;
mod remove;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{Effect, ElementRef, Memo};
use lurq::node::Element;
use lurq::ui::ButtonSize;
use simpleharness_link::settings::{KeptSecret, Settings};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::dialog::says;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::page::{note, section};
use simpleharness_ui::rows::card;
use simpleharness_ui::secrets::{Press, SecretRow};
use simpleharness_ui::theme::Space;

pub use self::form::{SecretForm, SecretFormProps};
pub use self::remove::{RemoveSecret, RemoveSecretProps};
use crate::desk::Desk;
use crate::place::{Dialog, SecretIs};
use crate::settings::lines::Lines;

/// Those that can be used in this project, or with `None` those for every project.
#[derive(Clone, PartialEq)]
pub struct SecretsProps {
  pub project: Option<String>,
}

pub struct Secrets {
  desk: Desk,
  secrets: Memo<Arc<[KeptSecret]>>,
  lines: Lines,
  _leads_on: Effect,
}

fn listed(settings: &Settings, project: Option<&str>) -> Vec<KeptSecret> {
  match project {
    Some(project) => settings.secrets_of(project).into_iter().cloned().collect(),
    None => {
      let all = settings.secrets.iter();
      all.filter(|secret| secret.project.is_none()).cloned().collect()
    }
  }
}

impl Component for Secrets {
  type Props = SecretsProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let project = ctx.props::<SecretsProps>().project.clone();
    let lines = Lines::provide(ctx);
    let settings = desk.known.settings().clone();
    let secrets: Memo<Arc<[KeptSecret]>> =
      ctx.memo(move || settings.with(|settings| listed(settings, project.as_deref()).into()));
    let ids = {
      let secrets = secrets.clone();
      move || secrets.with(|all| all.iter().map(|secret| secret.id.clone()).collect())
    };
    let leads_on = lines.leads_on_after_removal(&desk, ids, |dialog| match dialog {
      Dialog::RemoveSecret { secret } => Some(secret),
      _ => None,
    });
    Self {
      desk,
      secrets,
      lines,
      _leads_on: leads_on,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let words = Words::of(ctx);
    let project = ctx.props::<SecretsProps>().project.clone();
    let of_a_project = project.is_some();
    let add = {
      let dialogs = self.desk.dialogs.clone();
      let adds = move || {
        dialogs.open(Dialog::Secret(SecretIs::New {
          project: project.clone(),
        }));
      };
      quiet(&words.t("secrets.add"))
        .size(ButtonSize::Sm)
        .icon("plus")
        .id("add-secret")
        .ref_element(self.lines.adds().clone())
        .on_click(self.desk.keys.presses().once("add-secret", adds))
    };
    let secrets = self.secrets.get();
    let (rows, below) = match secrets.is_empty() {
      true => (card().padding(Space::Lg).child(says(&words.t("secrets.none"))), None),
      false => {
        let rows = secrets.iter().map(|secret| {
          let props = LineProps {
            secret: secret.clone(),
            of_a_project,
          };
          ctx.mount_keyed::<Line>(&secret.id, props)
        });
        let rows = card().with_children(rows.collect::<Vec<_>>());
        (rows, Some(note(&words.t("secrets.says"))))
      }
    };
    section(&words.t("secrets.heading"), Some(add.into()), rows.id("secrets")).with_children(below)
  }
}

#[derive(Clone, PartialEq)]
struct LineProps {
  secret: KeptSecret,
  of_a_project: bool,
}

struct Line {
  options: ElementRef,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for Line {
  type Props = LineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, options) = (Desk::of(ctx), ElementRef::new());
    let id = ctx.props::<LineProps>().secret.id.clone();
    Lines::of(ctx).are_led_to(&id, [options.clone()]);
    let on_press = move |press| {
      let secret = id.clone();
      desk.dialogs.open(match press {
        Press::Replace => Dialog::Secret(SecretIs::Kept { secret }),
        Press::Remove => Dialog::RemoveSecret { secret },
      });
    };
    Self {
      options,
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let LineProps { secret, of_a_project } = ctx.props::<LineProps>().clone();
    let row = SecretRow {
      id: format!("secret-{}", secret.id).into(),
      says_everywhere: of_a_project && secret.project.is_none(),
      name: secret.name,
      purpose: secret.purpose,
      used: secret.used,
      options: self.options.clone(),
      on_press: self.on_press.clone(),
    };
    Column::new().child(row)
  }
}
