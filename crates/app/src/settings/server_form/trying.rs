use std::pin::pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError, Weak};
use std::time::Duration;

use lurq::core::{Effect, Signal};
use simpleharness_link::messages::Ask;
use simpleharness_link::server::{Server, ServerState};
use simpleharness_link::settings::{Change, ServerForm};
use simpleharness_ui::clock::Clock;
use tokio::sync::mpsc::{UnboundedReceiver, unbounded_channel};
use tokio_util::task::AbortOnDropHandle;

use crate::desk::Desk;
use crate::known::SignInTo;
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
  pub stands: Signal<Stands>,
  /// What the runner has, as it was sent: a value that was typed has another name there.
  pub saved: Signal<Option<Arc<Server>>>,
  pub failures: Signal<Arc<[Failure]>>,
  pub leads: Signal<usize>,
  course: Mutex<Course>,
}

#[derive(Default)]
struct Course {
  only_tried: Option<String>,
  is_asking: bool,
  is_over: bool,
  following: Option<AbortOnDropHandle<()>>,
}

impl Trying {
  pub fn new(desk: Desk, opened: Opened, form: Arc<Form>, saved: Option<Server>) -> Arc<Self> {
    Arc::new(Self {
      desk,
      opened,
      form,
      stands: Signal::new(Stands::Begun),
      saved: Signal::new(saved.map(Arc::new)),
      failures: Signal::new(Arc::default()),
      leads: Signal::new(0),
      course: Mutex::default(),
    })
  }

  pub fn send(self: &Arc<Self>, form: ServerForm) {
    let before = self.stands.get_untracked();
    {
      let mut course = self.course();
      if before.is_busy() || course.is_asking || course.is_over {
        return;
      }
      course.is_asking = true;
      course.following = None;
    }
    self.failures.set(Arc::default());
    self.stands.set(match form.server.on {
      true => Stands::Connecting,
      false => Stands::Saving,
    });
    let this = self.clone();
    self.desk.spawn(async move { this.sends(form, before).await });
  }

  async fn sends(self: Arc<Self>, form: ServerForm, before: Stands) {
    let known = &self.desk.known;
    let server = Arc::new(form.server.clone());
    let saved = self.saved.get_untracked();
    let is_same = form.typed.is_empty() && saved.as_ref() == Some(&server);
    let change = match &saved {
      None => Change::AddServer(form),
      Some(saved) => Change::ChangeServer {
        server: saved.name.clone(),
        form,
      },
    };
    let mut answer = known.ask(Ask::Change(change)).await;
    // What has not changed is not connected anew by itself.
    if answer.is_ok() && is_same && server.on {
      answer = known.ask(Ask::Reconnect(server.name.clone())).await;
    }
    let given_up = {
      let mut course = self.course();
      course.is_asking = false;
      if answer.is_ok() && (saved.is_none() || course.only_tried.is_some()) {
        course.only_tried = Some(server.name.clone());
      }
      match course.is_over {
        true => Some(course.only_tried.take()),
        false => None,
      }
    };
    if let Some(added) = given_up {
      if let Some(added) = added {
        self.removes(added);
      }
      return;
    }
    match answer {
      Ok(_) => {
        self.saved.set(Some(server.clone()));
        match server.on {
          true => self.follow(server.name.clone()),
          false => self.ends(),
        }
      }
      Err(refusal) => self.fails(
        before,
        vec![Wrong {
          at: At::Nowhere,
          fault: Fault::Said(refusal.told.sentence),
        }],
      ),
    }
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
        if let Some(server) = self.saved.get_untracked() {
          self.desk.known.sign_in(SignInTo::Server(server.name.clone()));
        }
        self.ends();
      }
      ServerState::Failed { why, .. } if is_waiting => {
        if let Some(server) = self.saved.get_untracked() {
          self.fails(Stands::Failed, failed::faults(&self.form, &server.place, why));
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
    {
      let mut course = self.course();
      if course.is_over {
        return;
      }
      course.only_tried = None;
    }
    self.desk.dialogs.close(&self.opened);
  }

  pub fn give_up(&self) {
    let added = {
      let mut course = self.course();
      course.is_over = true;
      course.following = None;
      match course.is_asking {
        // It goes by the name that the answer decides.
        true => None,
        false => course.only_tried.take(),
      }
    };
    if let Some(added) = added {
      self.removes(added);
    }
  }

  /// Holds nothing of the form: what was typed there goes with the dialog, however long this takes.
  fn removes(&self, server: String) {
    let known = self.desk.known.clone();
    self.desk.spawn(async move {
      let removed = known.ask(Ask::Change(Change::RemoveServer(server))).await;
      if let Err(refusal) = removed {
        tracing::warn!(
          "a server that was only tried was not removed: {}",
          refusal.told.sentence
        );
      }
    });
  }

  fn course(&self) -> MutexGuard<'_, Course> {
    self.course.lock().unwrap_or_else(PoisonError::into_inner)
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
