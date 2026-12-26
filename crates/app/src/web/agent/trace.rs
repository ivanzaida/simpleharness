use std::collections::VecDeque;

use simpleharness_link::pages::{Happened, Problem, Refused};
use url::Url;

/// As many as an answer has room for.
const MOST_PROBLEMS: usize = 50;
const LONGEST_PROBLEM: usize = 500;
const MOST_HAPPENED: usize = 20;
const MOST_ON_THE_WAY: usize = 10;

#[derive(Default)]
pub struct Trace {
  is_heard: bool,
  /// Where it is, or is to go.
  site: String,
  way: Vec<String>,
  problems: VecDeque<Problem>,
  last: u64,
  happened: Vec<Happened>,
}

/// As in `https://example.com`, or `None` for what is on no site of the web.
pub fn site_of(address: &str) -> Option<String> {
  let url = Url::parse(address).ok()?;
  matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

impl Trace {
  /// What came up before is not told later either, but for the problems that an agent could have asked for already.
  pub fn is_heard(&mut self, is_heard: bool) {
    if self.is_heard && !is_heard {
      self.way.clear();
      self.happened.clear();
    }
    self.is_heard = is_heard;
  }

  pub fn goes_to(&mut self, address: &str) {
    let Some(site) = site_of(address) else { return };
    if self.is_heard && self.way.last() != Some(&site) && self.way.len() < MOST_ON_THE_WAY {
      self.way.push(site.clone());
    }
    self.site = site;
  }

  pub fn is_at(&mut self, address: &str) {
    if let Some(site) = site_of(address) {
      self.site = site;
    }
  }

  pub fn complains(&mut self, text: &str) {
    let text = text.trim();
    if !self.is_heard || text.is_empty() {
      return;
    }
    let text = match text.char_indices().nth(LONGEST_PROBLEM) {
      Some((end, _)) => format!("{}...", &text[..end]),
      None => text.to_owned(),
    };
    self.last += 1;
    self
      .problems
      .retain(|known| known.site != self.site || known.text != text);
    self.problems.push_back(Problem {
      number: self.last,
      site: self.site.clone(),
      text,
    });
    if self.problems.len() > MOST_PROBLEMS {
      self.problems.pop_front();
    }
  }

  pub fn refuses(&mut self, what: Refused) {
    let happened = Happened {
      site: self.site.clone(),
      what,
    };
    if self.is_heard && self.happened.len() < MOST_HAPPENED && !self.happened.contains(&happened) {
      self.happened.push(happened);
    }
  }

  pub fn problems_at(&self, site: &str) -> Vec<Problem> {
    let own = self.problems.iter().filter(|problem| problem.site == site);
    own.cloned().collect()
  }

  pub fn take_happened_at(&mut self, site: &str) -> Vec<Happened> {
    let mut all = std::mem::take(&mut self.happened);
    all.retain(|happened| happened.site == site);
    all
  }

  /// Without the site from which it set out and the one where it is.
  pub fn take_way(&mut self, from: &str, to: &str) -> Vec<String> {
    let mut way = std::mem::take(&mut self.way);
    way.retain(|site| site != from && site != to);
    way.dedup();
    way
  }
}
