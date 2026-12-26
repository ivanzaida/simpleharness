use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};

use lurq_browser::{Reply, Request};

/// Each reply counts until it is given or let go of, whichever thread does it.
#[derive(Default)]
pub struct Asks(AtomicUsize);

impl Asks {
  pub fn are_open(&self) -> bool {
    self.0.load(Ordering::Relaxed) > 0
  }

  pub fn until_answered<T: Send + 'static>(self: &Arc<Self>, reply: Reply<T>) -> Reply<T> {
    self.0.fetch_add(1, Ordering::Relaxed);
    let own = self.clone();
    Reply::new(move |answer: Option<T>| {
      own.0.fetch_sub(1, Ordering::Relaxed);
      match answer {
        Some(answer) => reply.give(answer),
        None => reply.refuse(),
      }
    })
  }

  /// Not what is suggested, for with that the focus stays in the page, and not a [`Request::Question`], whose reply nobody can
  /// take out of it.
  pub fn count(self: &Arc<Self>, request: Request) -> Request {
    match request {
      Request::Menu { of, items, reply } => Request::Menu {
        of,
        items,
        reply: self.until_answered(reply),
      },
      Request::List {
        at,
        items,
        chosen,
        reply,
      } => Request::List {
        at,
        items,
        chosen,
        reply: self.until_answered(reply),
      },
      Request::Picker { of, reply } => Request::Picker {
        of,
        reply: self.until_answered(reply),
      },
      Request::Dialog {
        address,
        kind,
        text,
        suggested,
        reply,
      } => Request::Dialog {
        address,
        kind,
        text,
        suggested,
        reply: self.until_answered(reply),
      },
      Request::Files {
        address,
        accepts,
        many,
        folder,
        reply,
      } => Request::Files {
        address,
        accepts,
        many,
        folder,
        reply: self.until_answered(reply),
      },
      Request::Download {
        address,
        suggested,
        size,
        reply,
      } => Request::Download {
        address,
        suggested,
        size,
        reply: self.until_answered(reply),
      },
      Request::SignIn { address, realm, reply } => Request::SignIn {
        address,
        realm,
        reply: self.until_answered(reply),
      },
      Request::BadCertificate {
        address,
        fault,
        issued_to,
        issued_by,
        reply,
      } => Request::BadCertificate {
        address,
        fault,
        issued_to,
        issued_by,
        reply: self.until_answered(reply),
      },
      other => other,
    }
  }
}
