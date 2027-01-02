mod failed;
mod form;
mod pairs;
mod trying;

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::{Effect, ElementRef, Ref, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, Input};
use simpleharness_link::visible::written_out;
use simpleharness_ui::controls::{CODE, field, main, quiet, segments, working};
use simpleharness_ui::dialog::{buttons, dialog, refused, says};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::motion::{ComeAndGo, come_and_go, grows};
use simpleharness_ui::name_value::{self, NameAndValue, Pair, Press, Secret, Value, line, more};
use simpleharness_ui::servers::what_it_said;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Space;

use self::form::{At, Form, Runs, Wrong};
use self::pairs::One;
use self::trying::{Stands, Trying};
use crate::computers::names;
use crate::desk::Desk;
use crate::place::Opened;
use crate::settings::follows::{Followed, Follows, Goes};

type Rows = Vec<(&'static str, Element)>;

const OF_THE_ENVIRONMENT: &str = "${NAME}";
const LOCK_NOTE: &str = match cfg!(target_os = "macos") {
  true => "server_form.lock_note_on_a_mac",
  false => "server_form.lock_note",
};

#[derive(Clone, PartialEq)]
pub struct ServerFormProps {
  pub opened: Opened,
  pub server: Option<String>,
}

pub struct ServerForm {
  desk: Desk,
  form: Arc<Form>,
  trying: Arc<Trying>,
  edits: Option<String>,
  told: Signal<Vec<At>>,
  wrong: Signal<Vec<Wrong>>,
  is_as_saved: Signal<bool>,
  shows_more: Signal<bool>,
  leads_to_more: Arc<AtomicBool>,
  led: Ref<Led>,
  follows: Ref<Followed>,
  on_secret: Arc<dyn Fn(Press) + Send + Sync>,
  _checks: Effect,
}

impl Component for ServerForm {
  type Props = ServerFormProps;

  fn create(ctx: &mut Ctx) -> Self {
    let desk = Desk::of(ctx);
    let ServerFormProps { opened, server } = ctx.props::<ServerFormProps>().clone();
    let settings = desk.known.settings().clone();
    let server = server.and_then(|name| settings.with_untracked(|settings| settings.server(&name).cloned()));
    let form = Arc::new(Form::begin(server.as_ref(), &Words::of(ctx), &ctx.focus_handle()));
    let edits = server.as_ref().map(|server| server.name.clone());
    let trying = Trying::new(desk.clone(), opened, form.clone(), server);
    let (told, wrong) = (Signal::new(Vec::new()), Signal::new(Vec::new()));
    let is_as_saved = Signal::new(false);
    // Not a memo: that follows only what its first run has read, and headers come later.
    let checks = {
      let (form, trying) = (form.clone(), trying.clone());
      let (told, wrong, is_as_saved) = (told.clone(), wrong.clone(), is_as_saved.clone());
      Effect::new(move || {
        let saved = trying.saved.get();
        let read = form.read(&settings.get(), saved.as_ref().map(|saved| &saved.server));
        set(&is_as_saved, read.as_ref().is_ok_and(|read| trying.has(read)));
        let told = told.get();
        let mut all = read.err().unwrap_or_default();
        all.retain(|wrong| wrong.fault.is_told_at_once() || told.contains(&wrong.at));
        for failure in &*trying.failures.get() {
          if form.text_at(&failure.wrong.at) == failure.text {
            all.push(failure.wrong.clone());
          }
        }
        set(&wrong, all);
      })
    };
    Self {
      desk,
      on_secret: Arc::new(form.client_secret.turns()),
      form,
      trying,
      edits,
      told,
      wrong,
      is_as_saved,
      shows_more: Signal::new(false),
      leads_to_more: Arc::default(),
      led: Ref::new(Led::default()),
      follows: Ref::new(Followed::default()),
      _checks: checks,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let opened = ctx.props::<ServerFormProps>().opened.clone();
    let words = Words::of(ctx);
    let stands = self.trying.stands.get();
    let wrong = self.wrong.get();
    self.leads(ctx, &wrong);
    let shown = Shown {
      wrong,
      led: self.led.get(),
      is_busy: stands.is_busy(),
      words: words.clone(),
    };
    self.shows_what_opened();
    let send = self.sends();
    opened.on_enter(send.clone());
    let title = match (&self.edits, self.desk.known.elsewhere()) {
      (Some(name), None) => words.t_args("server_form.edit", [("name", written_out(name))]),
      (Some(name), Some(computer)) => {
        let of = [("name", written_out(name)), ("computer", written_out(computer))];
        words.t_args("computers.dialogs.edit_server", of)
      }
      (None, _) => names::title(&words, &self.desk, "server_form.add", "computers.dialogs.add_server"),
    };
    let form = &self.form;
    let own = match form.runs.get() {
      Runs::OnTheWeb => self.on_the_web(&shown),
      Runs::Here => self.here(&shown),
    };
    let runs = self.runs(ctx, &shown);
    let stays = self.edits.is_some() && stands == Stands::Failed && self.is_as_saved.get();
    let presses = self.desk.keys.presses();
    let buttons = buttons([
      self.leaves(&opened, stays, &words),
      self.goes_on(stands, &words).on_click(presses.once("server-save", send)),
    ]);
    let name = shown.line(
      At::Name,
      &form.places.name,
      &words.t("common.name"),
      &form.name,
      None,
      |name| name.id("server-name"),
    );
    let fields = come_and_go("fields")
      .gap(Space::Lg)
      .row("name", name)
      .row("runs", runs)
      .rows(own)
      .rows(self.options(&shown));
    let follows = Element::component_keyed::<Follows>("follows", self.follows.get());
    dialog(ctx, &opened, &title)
      .id("server-form")
      .child(Column::new().child(fields).child(follows))
      .footer(self.footer(&shown, stays, buttons))
  }

  fn on_unmounted(&self) {
    self.trying.give_up();
  }
}

impl ServerForm {
  fn sends(&self) -> impl Fn() + Clone + Send + Sync + use<> {
    let (desk, form, trying) = (self.desk.clone(), self.form.clone(), self.trying.clone());
    let (told, shows_more) = (self.told.clone(), self.shows_more.clone());
    let edits = self.edits.is_some();
    move || {
      let stands = trying.stands.get_untracked();
      if stands.is_busy() || desk.known.is_away() {
        return;
      }
      let settings = desk.known.settings().get_untracked();
      let saved = trying.saved.get_untracked();
      match form.read(&settings, saved.as_ref().map(|saved| &saved.server)) {
        Err(wrong) => {
          if wrong.iter().any(|wrong| wrong.at.is_more()) {
            set(&shows_more, true);
          }
          told.set(wrong.into_iter().map(|wrong| wrong.at).collect());
          trying.lead();
        }
        Ok(read) => {
          told.set(Vec::new());
          match edits && trying.has(&read) && stands == Stands::Begun {
            true => trying.ends(),
            false => trying.send(read),
          }
        }
      }
    }
  }

  fn leads(&self, ctx: &Ctx, wrong: &[Wrong]) {
    let leads = self.trying.leads.get();
    if self.led.with(|led| led.times == leads) {
      return;
    }
    let at = wrong.first().map(|wrong| &wrong.at);
    let to_value = match at {
      Some(At::ValueOf(id)) => Some(id.clone()),
      _ => None,
    };
    if let Some(place) = at.and_then(|at| self.form.place_of(at)) {
      self.follows(place.clone(), Goes::IntoView);
      if to_value.is_none() {
        ctx.focus(&place);
      }
    }
    self.led.set(Led { times: leads, to_value });
  }

  /// The dialog ends with what has opened, so there is more above it wherever there is room.
  fn shows_what_opened(&self) {
    if self.leads_to_more.swap(false, Ordering::Relaxed) {
      self.follows(self.form.places.more.clone(), Goes::ToTheTop);
    }
  }

  fn follows(&self, place: ElementRef, goes: Goes) {
    let times = self.follows.with(|last| last.times) + 1;
    let places = vec![place];
    self.follows.set(Followed { places, goes, times });
  }

  fn runs(&self, ctx: &mut Ctx, shown: &Shown) -> Element {
    let words = &shown.words;
    let label = words.t("server_form.runs");
    let places = [
      (Runs::OnTheWeb, words.t("server_form.on_the_web")),
      (Runs::Here, words.t("server_form.here")),
    ];
    let form = self.form.clone();
    let (is_busy, control) = (shown.is_busy, self.desk.keys.presses().control("server-runs"));
    let on_change = move |chosen: &Runs| {
      if !is_busy && control.hears() {
        form.moves(*chosen);
      }
    };
    let control = segments(ctx, &label, self.form.runs.get(), places, on_change, |places| {
      places.id("server-runs")
    });
    field(&label, control).into()
  }

  fn on_the_web(&self, shown: &Shown) -> Rows {
    let (form, words) = (&self.form, &shown.words);
    let note = match self.edits {
      Some(_) => words.t("server_form.address_note_edit"),
      None => words.t("server_form.address_note"),
    };
    let label = words.t("server_form.address");
    let address = shown.line(
      At::Address,
      &form.places.address,
      &label,
      &form.address,
      Some(&note),
      |address| address.state(CODE, true).id("server-address"),
    );
    vec![("address", address), self.pairs(shown)]
  }

  fn here(&self, shown: &Shown) -> Rows {
    let (form, words) = (&self.form, &shown.words);
    let (label, note) = (words.t("server_form.command"), words.t("server_form.command_note"));
    let command = shown.line(
      At::Command,
      &form.places.command,
      &label,
      &form.command,
      Some(&note),
      |command| command.state(CODE, true).id("server-command"),
    );
    let printed = self.trying.printed.get();
    let command = come_and_go("command").gap(Space::Md).row("command", command).row_if(
      "printed",
      printed.map(|printed| what_it_said(words, "server-printed", printed)),
    );
    let (label, note) = (words.t("server_form.folder"), words.t("server_form.folder_note"));
    let hint = words.t("server_form.folder_hint");
    let folder = shown.line(
      At::Folder,
      &form.places.folder,
      &label,
      &form.folder,
      Some(&note),
      |folder| folder.placeholder(&hint).id("server-folder"),
    );
    vec![("command", command.into()), ("folder", folder), self.pairs(shown)]
  }

  fn pairs(&self, shown: &Shown) -> (&'static str, Element) {
    let words = &shown.words;
    let pairs = self.form.pairs();
    let (id, label, add) = match pairs.pair {
      Pair::Header => (
        "headers",
        words.t("server_form.headers"),
        words.t("server_form.add_header"),
      ),
      Pair::Variable => (
        "variables",
        words.t("server_form.variables"),
        words.t("server_form.add_variable"),
      ),
    };
    let (adds, button) = (pairs.clone(), pairs.adds.clone());
    let control = self.desk.keys.presses().control(id);
    let all = pairs.all.get();
    let list = name_value::Pairs {
      id: id.into(),
      label,
      add,
      note: words.t_args(LOCK_NOTE, [("example", OF_THE_ENVIRONMENT)]),
      pairs: all
        .iter()
        .map(|one| (one.id.clone(), shown.pair(pairs.pair, one)))
        .collect(),
      is_busy: shown.is_busy,
      adds: button,
      on_add: Arc::new(move || {
        if control.hears() {
          adds.add();
        }
      }),
    };
    (id, list.into())
  }

  fn options(&self, shown: &Shown) -> Rows {
    let (form, words) = (&self.form, &shown.words);
    let runs = form.runs.get();
    let behind = match runs {
      Runs::OnTheWeb => words.t("server_form.more_on_the_web"),
      Runs::Here => words.t("server_form.more_here"),
    };
    let is_open = self.shows_more.get();
    let label = words.t("server_form.more");
    let turns = {
      let (shows_more, leads) = (self.shows_more.clone(), self.leads_to_more.clone());
      let control = self.desk.keys.presses().control("server-more");
      move || {
        if control.hears() {
          leads.store(!is_open, Ordering::Relaxed);
          shows_more.set(!is_open);
        }
      }
    };
    let turns = more("server-more", &label, &behind, is_open, turns);
    let mut options = vec![("more", placed("more", &form.places.more, turns))];
    if !is_open {
      return options;
    }
    if runs == Runs::OnTheWeb {
      let label = words.t("server_form.client_id");
      let id = shown.line(
        At::ClientId,
        &form.places.client_id,
        &label,
        &form.client_id,
        None,
        |id| id.state(CODE, true).id("server-client-id"),
      );
      let secret = Secret {
        id: "client-secret".into(),
        label: words.t("server_form.client_secret"),
        typed: form.client_secret.typed.clone(),
        is_saved: form.client_secret.value.get() == Value::Saved,
        wrong: shown.says(&At::ClientSecret),
        is_busy: shown.is_busy,
        on_press: self.on_secret.clone(),
      };
      let client = Row::new().spacing(Space::Lg).child(half(id)).child(half(placed(
        "client-secret",
        &form.places.client_secret,
        secret,
      )));
      let label = words.t("server_form.scopes");
      let scopes = line(&label, &form.scopes, shown.is_busy)
        .state(CODE, true)
        .id("server-scopes");
      let scopes = field(&label, scopes).description(&words.t("server_form.scopes_note"));
      options.push(("client", client.into()));
      options.push(("scopes", scopes.into()));
    }
    let label = words.t("server_form.time");
    let time = shown.line(At::Time, &form.places.time, &label, &form.time.text, None, |time| {
      time.id("server-time")
    });
    options.push(("time", time));
    options
  }

  /// What it says belongs to no field, and above the buttons it is seen however far the fields are scrolled.
  fn footer(&self, shown: &Shown, stays: bool, buttons: Row) -> ComeAndGo {
    come_and_go("footer")
      .gap(Space::Lg)
      .rows(self.says(shown, stays))
      .row("buttons", buttons.width(Dimension::Pct(100.0)))
  }

  fn says(&self, shown: &Shown, stays: bool) -> Option<(&'static str, Element)> {
    if let Some(refusal) = shown.says(&At::Nowhere) {
      return Some(("refused", refused(&refusal).id("server-refused").into()));
    }
    let saved = self.trying.saved.get().filter(|_| stays)?;
    let name = written_out(&saved.server.name);
    let stays = shown.words.t_args("server_form.stays", [("name", name)]);
    Some(("stays", says(&stays).id("server-stays").into()))
  }

  fn leaves(&self, opened: &Opened, stays: bool, words: &Words) -> Button {
    // What was changed stays so, and there is nothing left to cancel.
    let label = match stays {
      true => words.t("common.close"),
      false => words.t("common.cancel"),
    };
    let (dialogs, opened) = (self.desk.dialogs.clone(), opened.clone());
    let presses = self.desk.keys.presses();
    quiet(&label)
      .id("server-cancel")
      .on_click(presses.once("server-cancel", move || dialogs.close(&opened)))
  }

  fn goes_on(&self, stands: Stands, words: &Words) -> Button {
    let begins = || match self.edits {
      Some(_) => words.t("server_form.save"),
      None => words.t("server_form.add"),
    };
    let button = match stands {
      Stands::Begun => main(&begins()),
      Stands::Saving => main(&begins()).loading(true),
      Stands::Connecting => working(main(&words.t("server_form.connecting"))),
      Stands::Failed => main(&words.t("common.try_again")),
    };
    button
      .id("server-save")
      .disabled(!stands.is_busy() && self.desk.known.is_away())
  }
}

/// In what is wrong another one can become the first while one types, and the focus must not go there.
#[derive(Clone, Default)]
struct Led {
  times: usize,
  to_value: Option<Arc<str>>,
}

struct Shown {
  wrong: Vec<Wrong>,
  led: Led,
  is_busy: bool,
  words: Words,
}

impl Shown {
  fn says(&self, at: &At) -> Option<String> {
    let wrong = self.wrong.iter().find(|wrong| wrong.at == *at)?;
    Some(wrong.fault.says(&self.words).to_string())
  }

  fn line(
    &self,
    at: At,
    place: &ElementRef,
    label: &str,
    text: &Signal<String>,
    note: Option<&str>,
    sets: impl FnOnce(Input) -> Input,
  ) -> Element {
    let field = field(label, sets(line(label, text, self.is_busy)));
    let field = match (self.says(&at), note) {
      (Some(why), _) => field.error(&why),
      (None, Some(note)) => field.description(note),
      (None, None) => field,
    };
    placed(&format!("{at:?}"), place, field)
  }

  fn pair(&self, pair: Pair, one: &One) -> Element {
    let row = NameAndValue {
      id: one.id.clone(),
      pair,
      name: one.name.clone(),
      typed: one.locked.typed.clone(),
      value: one.locked.value.get(),
      wrong_name: self.says(&At::NameOf(one.id.clone())),
      wrong_value: self.says(&At::ValueOf(one.id.clone())),
      is_busy: self.is_busy,
      takes_focus: one.is_new.get(),
      times_led_to_value: match self.led.to_value.as_ref() == Some(&one.id) {
        true => self.led.times,
        false => 0,
      },
      removes: one.removes.clone(),
      on_press: one.on_press.clone(),
    };
    at_its_place(&one.id, &one.place, row)
  }
}

fn placed(key: &str, place: &ElementRef, what: impl Into<Element>) -> Element {
  at_its_place(key, place, grows("what", what))
}

fn at_its_place(key: &str, place: &ElementRef, what: impl Into<Element>) -> Element {
  Column::new().key(key).ref_element(place.clone()).child(what).into()
}

fn half(what: Element) -> Column {
  Column::new().flex_full(1.0, 1.0, Some(0.0)).child(what)
}
