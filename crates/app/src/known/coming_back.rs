//! The browser of a sign-in on another computer is here. What it brings back to a port of this computer is handed on.

use std::sync::{Arc, Mutex, Weak};

use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::sign_in::{SignInTo, comes_back_to};
use simpleharness_link::told;
use url::Url;

use crate::desk;
use crate::known::connection::{asking, refusal};
use crate::known::{Inner, KeptWith, Known, accounts, lock};

/// Of the runner here, for the others.
#[derive(Default)]
pub struct Receptions(Mutex<Vec<Reception>>);

struct Reception {
  number: u64,
  port: u16,
  there: Weak<Inner>,
  to: SignInTo,
}

pub fn shows(known: &Known, page: Url, to: SignInTo) {
  let back = comes_back_to(&page).and_then(|back| back.port());
  let (Some(port), Some(computer)) = (back, known.elsewhere()) else {
    return desk::show(&*known.0.outside, &page);
  };
  let KeptWith::RunnerHere { here, .. } = &known.0.kept_with else {
    return accounts::cannot_sign_in(known, &to, refusal(told!("sign_in.no_way_back", computer)));
  };
  let (window, here) = (Arc::downgrade(&known.0), here.clone());
  let receives = asking(&here, Ask::Receive(port));
  known.0.runtime.spawn(async move {
    let received = receives.await;
    let Some(known) = window.upgrade().map(Known) else {
      return;
    };
    match received {
      Ok(Reply::Receives(number)) => {
        let reception = Reception {
          number,
          port,
          there: window,
          to: to.clone(),
        };
        lock(&here.0.receptions.0).push(reception);
        // It can have been cancelled in the meantime.
        match accounts::waits_for_browser(&known, &to) {
          true => desk::show(&*known.0.outside, &page),
          false => is_over(&known, &to),
        }
      }
      Ok(_) => {}
      Err(no) => accounts::cannot_sign_in(&known, &to, no.refusal()),
    }
  });
}

pub fn is_over(known: &Known, to: &SignInTo) {
  let KeptWith::RunnerHere { here, .. } = &known.0.kept_with else {
    return;
  };
  let window = Arc::downgrade(&known.0);
  let is_own = |own: &mut Reception| own.to == *to && own.there.ptr_eq(&window);
  let over: Vec<_> = lock(&here.0.receptions.0).extract_if(.., is_own).collect();
  for reception in over {
    here.tells(Ask::StopReceiving(reception.number));
  }
}

pub fn has_come(here: &Known, reception: u64, visit: u64, path: String) {
  let there = {
    let all = lock(&here.0.receptions.0);
    let own = all.iter().find(|own| own.number == reception);
    own.and_then(|own| Some((Known(own.there.upgrade()?), own.port)))
  };
  let asked = there.map(|(there, port)| asking(&there, Ask::BrowserCameBack { port, path }));
  let window = Arc::downgrade(&here.0);
  here.0.runtime.spawn(async move {
    let page = match asked {
      Some(asked) => match asked.await {
        Ok(Reply::Handed(page)) => Some(page),
        _ => None,
      },
      None => None,
    };
    if let Some(here) = window.upgrade().map(Known) {
      here.tells(Ask::ShowBrowser { visit, page });
    }
  });
}
