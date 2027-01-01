use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::Signal;
use lurq::node::Element;
use lurq::ui::Field;
use simpleharness_link::settings::{Change, KeptSecret, NewSecret, Project, Typed};
use simpleharness_link::told::Told;
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{CODE, field, input, main, secret, segments, working};
use simpleharness_ui::dialog::{buttons, dialog, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{Grows, come_and_go, grows};
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use crate::desk::Desk;
use crate::errand::Errand;
use crate::place::{Opened, SecretIs};
use crate::settings::accounts::{cancel, on_enter};
use crate::settings::choice::ask_and_wait;

const WIDTH: f32 = 524.0;
const OF_THE_NAME: [&str; 4] = [
  "secret.no_name",
  "secret.long_name",
  "secret.changes_programs",
  "secret.is_there",
];
const OF_THE_VALUE: [&str; 3] = ["secret.too_short", "secret.too_long", "secret.no_text"];

#[derive(Clone, PartialEq)]
pub struct SecretFormProps {
  pub opened: Opened,
  pub secret: SecretIs,
}

pub struct SecretForm(Arc<Inner>);

struct Inner {
  desk: Desk,
  opened: Opened,
  is: SecretIs,
  replaces: Option<KeptSecret>,
  name: Signal<String>,
  value: Signal<String>,
  purpose: Signal<String>,
  is_everywhere: Signal<bool>,
  saving: Errand,
}

impl Component for SecretForm {
  type Props = SecretFormProps;

  fn create(ctx: &mut Ctx) -> Self {
    let SecretFormProps { opened, secret } = ctx.props::<SecretFormProps>().clone();
    let desk = Desk::of(ctx);
    let settings = desk.known.settings().get_untracked();
    let replaces = match &secret {
      SecretIs::Kept { secret } => settings.secrets.iter().find(|kept| kept.id == *secret).cloned(),
      _ => None,
    };
    let (name, purpose) = match &secret {
      SecretIs::Wanted { name, purpose, .. } => (name.clone(), purpose.clone()),
      _ => Default::default(),
    };
    Self(Arc::new(Inner {
      desk,
      opened,
      is_everywhere: Signal::new(secret.project().is_none()),
      is: secret,
      replaces,
      name: Signal::new(name),
      value: Signal::new(String::new()),
      purpose: Signal::new(purpose),
      saving: Errand::default(),
    }))
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Self(inner) = self;
    let words = Words::of(ctx);
    let (is_busy, refusal) = (inner.saving.is_busy(), inner.saving.refused());
    let why = refusal.map(|refusal| refusal.told);
    let of = |keys: &[&str]| why.as_ref().filter(|why| keys.contains(&&*why.key));
    let (title, label) = match &inner.is {
      SecretIs::Kept { .. } => {
        let name = inner.replaces.as_ref().map_or("", |kept| &kept.name);
        (
          words.t_args("secrets.replace_of", [("name", name)]),
          words.t("secrets.replace"),
        )
      }
      _ => (words.t("secrets.add"), words.t("secrets.add")),
    };
    let mut form = come_and_go("fields").gap(Space::Lg);
    if let SecretIs::Wanted { command, .. } = &inner.is {
      let command = written_out(command);
      form = form.row("wanted", says(&words.t_args("secrets.wanted", [("command", command)])));
    }
    let is_new = !matches!(inner.is, SecretIs::Kept { .. });
    let is_wanted = matches!(inner.is, SecretIs::Wanted { .. });
    if is_new {
      let label = words.t("common.name");
      let name = input(&label, &inner.name)
        .state(CODE, true)
        .read_only(is_busy || is_wanted)
        // Then the focus begins in the value.
        .focusable(!is_wanted)
        .on_input(inner.hears());
      let name = field(&label, name.id("secret-name"));
      form = form.row("name", noted(&words, name, "secrets.name_note", of(&OF_THE_NAME)));
    }
    let label_of_value = words.t("secrets.value");
    let value = secret(&label_of_value, &inner.value)
      .read_only(is_busy)
      .on_input(inner.hears());
    let value = field(&label_of_value, value.id("secret-value"));
    form = form.row("value", noted(&words, value, "secrets.value_note", of(&OF_THE_VALUE)));
    if is_new {
      let label = words.t("secrets.purpose");
      let purpose = input(&label, &inner.purpose).read_only(is_busy).on_input(inner.hears());
      let purpose = field(&label, purpose.id("secret-purpose"));
      form = form.row("purpose", noted(&words, purpose, "secrets.purpose_note", None));
      form = form.row_if("where", self.places(ctx, &words, is_busy));
    }
    let elsewhere = why
      .as_ref()
      .filter(|why| !OF_THE_NAME.contains(&&*why.key) && !OF_THE_VALUE.contains(&&*why.key));
    on_enter(&inner.opened, inner, Inner::saves);
    let save = {
      let saving = inner.clone();
      let saves = inner.desk.keys.presses().once("secret-save", move || saving.saves());
      let button = if is_busy { working(main(&label)) } else { main(&label) };
      button
        .id("secret-save")
        .disabled(!is_busy && inner.desk.known.is_away())
        .on_click(saves)
    };
    let form = form.row_if(
      "refused",
      elsewhere.map(|why| refused(&words.told(why)).id("secret-refused")),
    );
    dialog(ctx, &inner.opened, &title)
      .id("secret-form")
      .width(WIDTH)
      .child(form)
      .footer(buttons([
        cancel("secret-cancel", &words, &inner.desk, &inner.opened),
        save,
      ]))
  }
}

fn noted(words: &Words, field: Field, note: &str, wrong: Option<&Told>) -> Grows {
  let field = match wrong {
    Some(why) => field.error(&words.told(why)),
    None => field.description(&words.t(note)),
  };
  grows("field", field)
}

impl SecretForm {
  /// On the page for every project there is nothing to choose.
  fn places(&self, ctx: &mut Ctx, words: &Words, is_busy: bool) -> Option<Field> {
    let Self(inner) = self;
    let project = Project {
      folder: inner.is.project()?.to_owned(),
      ..Project::default()
    };
    let label = words.t("secrets.where");
    let here = words.t_args("secrets.here", [("project", written_out(project.name()))]);
    let places = [(false, here), (true, words.t("secrets.in_every"))];
    let control = inner.desk.keys.presses().control("secret-where");
    let (is_everywhere, saving) = (inner.is_everywhere.clone(), inner.saving.clone());
    let chooses = move |chosen: &bool| {
      if !is_busy && control.hears() {
        set(&is_everywhere, *chosen);
        saving.forget();
      }
    };
    let control = segments(ctx, &label, inner.is_everywhere.get(), places, chooses, |places| {
      places.id("secret-where")
    });
    Some(field(&label, control))
  }
}

impl Inner {
  fn hears<E: ?Sized>(self: &Arc<Self>) -> impl Fn(&E) + Send + Sync + 'static {
    let saving = self.saving.clone();
    move |_| saving.forget()
  }

  fn saves(self: &Arc<Self>) {
    if self.saving.is_busy() || self.desk.known.is_away() {
      return;
    }
    let value = Typed::new(self.value.get_untracked());
    let name = self.name.with_untracked(|name| name.trim().to_owned());
    let project = self.is.project().filter(|_| !self.is_everywhere.get_untracked());
    let project = project.map(str::to_owned);
    let before = self.replaces.as_ref().map(|kept| kept.key.clone());
    let change = match &self.is {
      SecretIs::Kept { secret } => Change::ReplaceSecret {
        secret: secret.clone(),
        value,
      },
      _ => Change::AddSecret(NewSecret {
        name: name.clone(),
        value,
        purpose: self.purpose.get_untracked(),
        project: project.clone(),
      }),
    };
    let (known, clock) = (self.desk.known.clone(), self.desk.clock.clone());
    let saved = async move {
      ask_and_wait(&known, &clock, change, move |settings| match &before {
        Some(before) => settings.secrets.iter().all(|kept| kept.key != *before),
        None => settings
          .secrets
          .iter()
          .any(|kept| kept.project == project && kept.name == name),
      })
      .await
    };
    let own = self.clone();
    self.saving.run(&self.desk, saved, move |()| {
      own.value.set(String::new());
      own.desk.dialogs.close(&own.opened);
    });
  }
}
