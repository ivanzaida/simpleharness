/// `since` is in milliseconds since 1970, `after` is how many it took.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
  Running { since: u64 },
  Done { after: Option<u64> },
  Failed { after: Option<u64> },
  Stopped { after: Option<u64> },
}
