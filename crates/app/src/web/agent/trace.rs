use std::collections::VecDeque;

use simpleharness_link::pages::{Happened, Problem, Refused};
use simpleharness_ui::words::is_on_this_pc;
use url::Url;

const MOST_PROBLEMS: usize = 50;
const LONGEST_PROBLEM: usize = 500;
const MOST_HAPPENED: usize = 20;
const MOST_ON_THE_WAY: usize = 10;

#[derive(Default)]
pub struct Trace {
  is_heard: bool,
  newest_site: String,
  has_come_there_unheard: bool,
  way: Vec<String>,
  problems: VecDeque<Problem>,
  last: u64,
  happened: Vec<Happened>,
}

/// `None` for what is on no site of the web, such as `about:blank`.
pub fn site_of(address: &str) -> Option<String> {
  let url = Url::parse(address).ok()?;
  matches!(url.scheme(), "http" | "https").then(|| url.origin().ascii_serialization())
}

impl Trace {
  /// What has come up until then stays: that the person has the page now does not mean that they have led it there.
  pub fn is_heard(&mut self, is_heard: bool) {
    self.is_heard = is_heard;
  }

  pub fn goes_to(&mut self, address: &str, by_the_person: bool) {
    let Some(site) = site_of(address) else { return };
    let before = std::mem::replace(&mut self.newest_site, site.clone());
    if !self.is_heard && by_the_person {
      self.has_come_there_unheard |= before != site;
      return;
    }
    // Where the person has led it is a site like the others once the page goes on from there by itself.
    if std::mem::take(&mut self.has_come_there_unheard) {
      self.goes_over(before);
    }
    self.goes_over(site);
  }

  fn goes_over(&mut self, site: String) {
    if self.is_new_on_the_way(&site) && self.way.len() < MOST_ON_THE_WAY {
      self.way.push(site);
    }
  }

  /// A page can go round in circles for hours. But a server of this computer is another matter once the way has gone over the
  /// web.
  fn is_new_on_the_way(&self, site: &str) -> bool {
    let is_of_the_web = |site: &String| Url::parse(site).is_ok_and(|site| !is_on_this_pc(&site));
    let since = self.way.iter().position(is_of_the_web).unwrap_or_default();
    !self.way[since..].iter().any(|before| before == site)
  }

  pub fn is_at(&mut self, address: &str) {
    if let Some(site) = site_of(address) {
      self.newest_site = site;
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
      .retain(|known| known.site != self.newest_site || known.text != text);
    self.problems.push_back(Problem {
      number: self.last,
      site: self.newest_site.clone(),
      text,
    });
    if self.problems.len() > MOST_PROBLEMS {
      self.problems.pop_front();
    }
  }

  pub fn refuses(&mut self, what: Refused) {
    let happened = Happened {
      site: self.newest_site.clone(),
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

  pub fn forgets_what_happened(&mut self) {
    self.happened.clear();
  }

  pub fn take_happened_at(&mut self, site: &str) -> Vec<Happened> {
    let mut all = std::mem::take(&mut self.happened);
    all.retain(|happened| happened.site == site);
    all
  }

  pub fn take_way_between(&mut self, from: &str, to: &str) -> Vec<String> {
    let mut way = std::mem::take(&mut self.way);
    way.retain(|site| site != from && site != to);
    way.dedup();
    way
  }
}

#[cfg(test)]
mod tests {
  use super::*;

  const HOME: &str = "http://localhost:8080";
  const LOGIN: &str = "https://login.example";
  const OTHER: &str = "http://localhost:9000";

  #[test]
  fn browser_way_has_where_the_person_has_led_it_once_it_goes_on_by_itself() {
    let mut trace = Trace::default();
    trace.is_heard(true);
    trace.is_at(HOME);
    trace.is_heard(false);
    trace.goes_to(LOGIN, true);
    trace.is_heard(true);
    assert!(trace.take_way_between(HOME, LOGIN).is_empty());
    trace.goes_to(&format!("{LOGIN}/next"), true);
    trace.goes_to(OTHER, true);
    assert_eq!(trace.take_way_between(HOME, OTHER), [LOGIN]);

    trace.is_heard(false);
    trace.goes_to(LOGIN, true);
    trace.goes_to(HOME, true);
    trace.is_heard(true);
    trace.goes_to(OTHER, true);
    assert!(trace.take_way_between(HOME, OTHER).is_empty());
  }

  #[test]
  fn browser_way_has_where_the_page_goes_by_itself_while_the_person_is_at_it() {
    let mut trace = Trace::default();
    trace.is_at(HOME);
    trace.is_heard(false);
    trace.goes_to(LOGIN, false);
    trace.goes_to(OTHER, false);
    assert_eq!(trace.take_way_between(HOME, OTHER), [LOGIN]);
  }

  fn way(over: &[&str]) -> Vec<String> {
    let mut trace = Trace::default();
    trace.is_heard(true);
    over.iter().for_each(|address| trace.goes_to(address, true));
    trace.way
  }

  #[test]
  fn browser_way_has_what_goes_round_in_circles_once() {
    let round = [LOGIN, HOME].repeat(MOST_ON_THE_WAY);
    let far = "https://far.example";
    assert_eq!(way(&[&*round, &[far, OTHER]].concat()), [LOGIN, HOME, far, OTHER]);
    assert_eq!(
      way(&[OTHER, HOME, LOGIN, HOME, OTHER, LOGIN]),
      [OTHER, HOME, LOGIN, HOME, OTHER],
      "from the web a server of this computer is asked about anew"
    );
  }
}
