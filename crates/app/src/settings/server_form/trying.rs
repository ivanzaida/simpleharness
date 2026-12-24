use std::collections::BTreeMap;
use std::mem;
use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use futures_util::future::BoxFuture;
use lurq::core::{Effect, Signal};
use simpleharness_link::messages::Ask;
use simpleharness_link::server::{Server, ServerState};
use simpleharness_link::settings::{Change, ServerForm, Typed};
use simpleharness_link::told::Told;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::output::Printed;
use simpleharness_ui::signals::until;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio_util::task::AbortOnDropHandle;

use crate::desk::Desk;
use crate::known::connection::{No, another, asking, surely};
use crate::known::{Connection, SignInTo};
use crate::place::Opened;
use crate::settings::server_form::failed;
use crate::settings::server_form::form::{At, Fault, Form, Wrong};

/// A reply can overtake the news of what it has changed.
const UNTIL_TOLD: Duration = Duration::from_secs(1);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Stands {
  Begun,
  Saving,
  Connecting,
  Failed,
}

impl Stands {
  pub fn is_busy(self) -> bool {
    matches!(self, Self::Saving | Self::Connecting)
  }
}

pub struct Failure {
  pub wrong: Wrong,
  pub text: Option<String>,
}

pub struct Trying {
  desk: Desk,
  opened: Opened,
  form: Arc<Form>,
  adds: bool,
  pub stands: Signal<Stands>,
  /// What the runner has, as it was sent: a value that was typed has another name there.
  pub saved: Signal<Option<Arc<ServerForm>>>,
  pub failures: Signal<Arc<[Failure]>>,
  pub printed: Signal<Option<Signal<Printed>>>,
  pub leads: Signal<usize>,
  course: Mutex<Course>,
}

#[derive(Default)]
struct Course {
  /// What goes with the dialog. Two while nobody knows whether the runner has heard of the other name.
  tried: Vec<String>,
  is_asking: bool,
  is_unclear: bool,
  is_over: bool,
  following: Option<AbortOnDropHandle<()>>,
}

struct Sent {
  form: ServerForm,
  is_same: bool,
  was: Option<String>,
  had: Option<Server>,
  before: Stands,
}

impl Trying {
  pub fn new(desk: Desk, opened: Opened, form: Arc<Form>, server: Option<Server>) -> Arc<Self> {
    let typed = BTreeMap::new();
    let saved = server.map(|server| Arc::new(ServerForm { server, typed }));
    Arc::new(Self {
      desk,
      opened,
      form,
      adds: saved.is_none(),
      stands: Signal::new(Stands::Begun),
      saved: Signal::new(saved),
      failures: Signal::new(Arc::default()),
      printed: Signal::new(None),
      leads: Signal::new(0),
      course: Mutex::default(),
    })
  }

  pub fn has(&self, read: &ServerForm) -> bool {
    fn typed(form: &ServerForm) -> impl Iterator<Item = (&String, &str)> {
      form.typed.iter().map(|(name, typed)| (name, Typed::reveal(typed)))
    }
    self.saved.with(|saved| {
      let saved = saved.as_ref();
      saved.is_some_and(|saved| saved.server == read.server && typed(saved).eq(typed(read)))
    })
  }

  pub fn send(self: &Arc<Self>, form: ServerForm) {
    let before = self.stands.get_untracked();
    {
      let mut course = self.course();
      if before.is_busy() || course.is_asking || course.is_unclear || course.is_over {
        return;
      }
      course.is_asking = true;
      course.following = None;
    }
    self.begins(&form);
    let settings = self.desk.known.settings().get_untracked();
    let saved = self.saved.get_untracked();
    let sent = Sent {
      is_same: form.typed.is_empty() && self.has(&form),
      was: saved.map(|saved| saved.server.name.clone()),
      had: settings.server(&form.server.name).cloned(),
      before,
      form,
    };
    let this = self.clone();
    self.desk.spawn(async move { this.sends(sent).await });
  }

  fn begins(&self, form: &ServerForm) {
    self.failures.set(Arc::default());
    self.printed.set(None);
    self.stands.set(match form.server.on {
      true => Stands::Connecting,
      false => Stands::Saving,
    });
  }

  async fn sends(self: Arc<Self>, sent: Sent) {
    let known = &self.desk.known;
    let another = another(known);
    let form = sent.form.clone();
    let change = match &sent.was {
      None => Change::AddServer(form),
      Some(was) => Change::ChangeServer {
        server: was.clone(),
        form,
      },
    };
    let mut answer = asking(known, Ask::Change(change)).await;
    if let Some(was) = &sent.was
      && !matches!(answer, Err(No::Refused(_)))
    {
      // Else the row still says why its last sign-in failed, and so does the next server that gets the old name.
      known.cancel(&SignInTo::Server(was.clone()));
    }
    if answer.is_ok() && sent.is_same && sent.form.server.on {
      let again = asking(known, Ask::Reconnect(sent.form.server.name.clone())).await;
      // What has not changed is connected anew by the next runner, but not by this one.
      if !matches!(again, Err(No::Lost(_))) {
        answer = again;
      }
    }
    match answer {
      Ok(_) => self.is_heard(sent),
      Err(no @ No::Refused(_)) => self.is_refused(sent, no.refusal().told),
      Err(no @ No::Lost(_)) => self.finds_out(sent, no.refusal().told, another),
      Err(no @ No::Unclear(_)) => {
        let clock = self.desk.clock.clone();
        let told = Box::pin(async move { clock.after(UNTIL_TOLD).await });
        self.finds_out(sent, no.refusal().told, told);
      }
    }
  }

  fn is_heard(self: &Arc<Self>, sent: Sent) {
    let Server { name, on, .. } = &sent.form.server;
    let (name, on) = (name.clone(), *on);
    if !self.settles(Some(name.clone())) {
      return;
    }
    self.saved.set(Some(Arc::new(sent.form)));
    match on {
      true => self.follow(name),
      false => self.ends(),
    }
  }

  fn is_refused(&self, sent: Sent, why: Told) {
    if self.settles(sent.was) {
      self.fails(sent.before, vec![nowhere(why)]);
    }
  }

  /// `server` is the name that the runner has it by. It gives `false` if the dialog was closed meanwhile.
  fn settles(&self, server: Option<String>) -> bool {
    let given_up = {
      let mut course = self.course();
      (course.is_asking, course.is_unclear) = (false, false);
      course.tried = server.filter(|_| self.adds).into_iter().collect();
      course.is_over.then(|| mem::take(&mut course.tried))
    };
    let is_open = given_up.is_none();
    self.removes(given_up.unwrap_or_default());
    is_open
  }

  /// The runner did not answer, but it may have heard it.
  fn finds_out(self: &Arc<Self>, sent: Sent, why: Told, once: BoxFuture<'static, ()>) {
    let mut course = self.course();
    course.is_asking = false;
    let name = &sent.form.server.name;
    if self.adds && !course.tried.contains(name) {
      course.tried.push(name.clone());
    }
    if course.is_over {
      let given_up = mem::take(&mut course.tried);
      drop(course);
      return self.removes(given_up);
    }
    course.is_unclear = true;
    let (this, connection) = (Arc::downgrade(self), self.desk.known.connection().clone());
    let finding = self.desk.runtime().spawn(async move {
      let (mut once, mut is_said) = (once, false);
      let is_away = until(&connection, |connection| {
        matches!(connection, Connection::Again | Connection::Gone { .. })
      });
      tokio::select! {
        biased;
        () = &mut once => {}
        () = is_away => {
          if let Some(this) = this.upgrade() {
            this.fails(sent.before, vec![nowhere(why.clone())]);
            is_said = true;
          }
          once.await;
        }
      }
      let Some(this) = this.upgrade() else {
        return;
      };
      let settings = this.desk.known.settings().get_untracked();
      if settings.server(&sent.form.server.name) != sent.had.as_ref() {
        this.begins(&sent.form);
        this.is_heard(sent);
      } else if is_said {
        this.settles(sent.was);
      } else {
        this.is_refused(sent, why);
      }
    });
    course.following = Some(AbortOnDropHandle::new(finding));
  }

  fn follow(self: &Arc<Self>, name: String) {
    let (says, hears) = unbounded_channel();
    let servers = self.desk.known.servers().clone();
    let listening = Effect::new(move || {
      let state = servers.with(|all| all.iter().find(|own| own.name == name).map(|own| own.state.clone()));
      let _ = says.send(state);
    });
    let (this, clock) = (Arc::downgrade(self), self.desk.clock.clone());
    let following = self.desk.runtime().spawn(async move {
      let _listening = listening;
      hear(this, clock, hears).await;
    });
    let following = AbortOnDropHandle::new(following);
    let mut course = self.course();
    if !course.is_over {
      course.following = Some(following);
    }
  }

  fn hears(&self, state: &ServerState) {
    let is_waiting = self.stands.get_untracked() == Stands::Connecting;
    match state {
      ServerState::Ready { .. } => self.ends(),
      ServerState::NeedsSignIn => {
        if let Some(saved) = self.saved.get_untracked()
          && self.keeps()
        {
          self.desk.known.sign_in(SignInTo::Server(saved.server.name.clone()));
          self.desk.dialogs.close(&self.opened);
        }
      }
      ServerState::Failed { why, output, .. } if is_waiting => {
        if let Some(saved) = self.saved.get_untracked() {
          let has_printed = !output.is_empty();
          self.printed.set(has_printed.then(|| Printed::whole(output.as_str())));
          self.fails(Stands::Failed, failed::faults(&self.form, &saved.server.place, why));
        }
      }
      ServerState::Off if is_waiting => self.ends(),
      ServerState::Failed { .. } | ServerState::Off | ServerState::Connecting => {}
    }
  }

  fn fails(&self, stands: Stands, wrong: Vec<Wrong>) {
    let failures = wrong.into_iter().map(|wrong| Failure {
      text: self.form.text_at(&wrong.at),
      wrong,
    });
    self.failures.set(failures.collect());
    self.stands.set(stands);
    self.lead();
  }

  pub fn lead(&self) {
    self.leads.update(|leads| *leads += 1);
  }

  pub fn ends(&self) {
    if self.keeps() {
      self.desk.dialogs.close(&self.opened);
    }
  }

  /// Not if the dialog was closed before: then the server goes.
  fn keeps(&self) -> bool {
    let mut course = self.course();
    if !course.is_over {
      course.tried.clear();
    }
    !course.is_over
  }

  pub fn give_up(&self) {
    let tried = {
      let mut course = self.course();
      course.is_over = true;
      course.following = None;
      match course.is_asking {
        // It goes by the name that the answer decides.
        true => return,
        false => mem::take(&mut course.tried),
      }
    };
    self.removes(tried);
  }

  /// Holds nothing of the form: what was typed there goes with the dialog, however long this takes.
  fn removes(&self, servers: Vec<String>) {
    for server in servers {
      surely(&self.desk.known, Ask::Change(Change::RemoveServer(server)), |_| {});
    }
  }

  fn course(&self) -> MutexGuard<'_, Course> {
    self.course.lock().unwrap_or_else(PoisonError::into_inner)
  }
}

fn nowhere(why: Told) -> Wrong {
  Wrong {
    at: At::Nowhere,
    fault: Fault::Said(why),
  }
}

/// Takes what comes after the reply, and what was there if nothing has changed for a while: a second failure can have the
/// same words as the first.
async fn hear(trying: Weak<Trying>, clock: Clock, mut hears: UnboundedReceiver<Option<ServerState>>) {
  let mut now = hears.recv().await.flatten();
  let mut is_new = false;
  let mut patience = pin!(clock.after(UNTIL_TOLD));
  loop {
    tokio::select! {
      biased;
      next = hears.recv() => match next {
        Some(next) if next != now => (now, is_new) = (next, true),
        Some(_) => continue,
        None => return,
      },
      () = &mut patience, if !is_new => is_new = true,
    }
    if let (Some(state), Some(trying)) = (&now, trying.upgrade()) {
      trying.hears(state);
    }
  }
}
