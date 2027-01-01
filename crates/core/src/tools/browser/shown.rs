use std::collections::BTreeMap;
use std::future::pending;
use std::pin::{Pin, pin};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::time::Duration;

use futures_util::future::join_all;
use serde::Deserialize;
use serde_json::{Value, json};
use simpleharness_link::chat::ChatId;
use simpleharness_link::pages::{
  AllowedPage, Does, On, PageAnswer, PageNow, PersonHas, Refused, Said, Shot, WhyNot, Within, loads_again,
};
use simpleharness_link::question::{AskedInPage, Who};
use simpleharness_link::told;
use simpleharness_link::visible::written_out;
use tokio::time::timeout;
use url::{Origin, Url};

use super::calls::{
  Clicking, Given, Hands, LastSeenAt, Limit, Looking, Opening, State, Waiting, address_of, milliseconds, one_part,
  only_for_the_browser,
};
use crate::browser::{Button, Choice, Fault, Host, OfTheBrowser, Pressed, Target, is_same_site, says_it_is_here};
use crate::question::Questions;
use crate::work::pages::{Asking, Heard, Pages as Windows};

const MOST_OPENED_BY_AGENTS: usize = 5;
const MOST_LISTED: usize = 50;
/// A window knows them without asking a page.
const LISTING: Duration = Duration::from_secs(5);
const WAITING: Duration = Duration::from_secs(10);
/// A page can lead from one site to the next, and that one on again.
const MOST_SITES: usize = 5;
const MOST_ON_THE_WAY: usize = 10;
const MOST_TEXT: usize = 3 * 1024 * 1024;
const MOST_PROBLEMS: usize = 50;
const LONGEST_PROBLEM: usize = 500;
const MOST_HAPPENED: usize = 10;
const LONGEST_SAID: usize = 200;
const LONGEST_FAULT: usize = 3_000;
const MOST_CHARACTERS_ASKED: usize = 2_000;

const NO_WINDOW: &str = "No window of simpleharness is open, so there is no page the user could see. Use `page`; it has \
                         none of the user's sign-ins. If only the user can go on, say so in your answer.";
const NO_PAGES: &str = "The window of simpleharness that is open cannot show pages. Use `page`; it has none of the user's \
                        sign-ins. If only the user can go on, say so in your answer.";
const NO_ANSWER: &str = "The window of simpleharness does not answer, so nobody knows which pages it shows. Use `page`, or \
                         try it again later.";
const PAGE_IS_GONE: &str = "The page is gone, with what was typed and signed in to.";
const CLOSED: &str = "The user has closed this page. Go on without it, and do not open it again unless they ask.";
const ONLY_THEIRS: &str = "The user has taken this page for themselves. Go on without it.";
const ONLY_THEY_CLOSE: &str = "This page is the user's own, and only they close it. Leave it open.";
const ONLY_THESE: &str = "A page beside the chat takes a number from its last `look()`, or `text=` with words that stand \
                          there. Other selectors are only for `page`.";

type TurnOf = Box<dyn Fn(&Who) -> Option<u64> + Send + Sync>;

pub struct Pane {
  windows: Arc<Windows>,
  chat: ChatId,
  turn_of: TurnOf,
  questions: Questions,
  known: Mutex<AllKnown>,
}

#[derive(Default)]
struct AllKnown {
  pages: Vec<Known>,
  opening: usize,
}

/// Counts as an open page until it is dropped, so that agents who open some at the same time stay within the limit.
struct Room<'a>(&'a Pane);

#[derive(Clone)]
struct Known {
  window: u64,
  number: u64,
  address: Url,
  title: String,
  /// The person had it since the window last said where it is.
  may_have_moved: bool,
  /// Also by way of other sites of this computer, as long as nobody has allowed one of them.
  comes_from_the_web: bool,
  /// Nobody was asked about these yet.
  came_over: Vec<OnTheWay>,
  /// Agents may be in it as long as it stays at this site. `None` if nobody was asked yet.
  allowed: Option<Url>,
  is_an_agents: bool,
  is_open: bool,
  one_question_at_a_time: Arc<tokio::sync::Mutex<()>>,
}

#[derive(Clone)]
struct OnTheWay {
  site: Url,
  comes_from_the_web: bool,
}

pub struct Mine {
  /// The same page has another one for each agent.
  id: u64,
  window: u64,
  number: u64,
  heard: u64,
}

#[derive(Default)]
struct Touched {
  notes: Vec<String>,
  problems: BTreeMap<u64, String>,
  person_was_there: bool,
}

#[derive(Default)]
pub struct Shown {
  touched: BTreeMap<u64, Touched>,
  closed_at: Vec<Url>,
  /// Stays if the script is stopped while the window works.
  unanswered: Option<&'static str>,
}

#[derive(Default, Deserialize)]
#[serde(deny_unknown_fields)]
struct Nothing {}

impl Pane {
  pub fn new(
    windows: Arc<Windows>,
    chat: ChatId,
    turn_of: impl Fn(&Who) -> Option<u64> + Send + Sync + 'static,
    questions: Questions,
  ) -> Self {
    Self {
      windows,
      chat,
      turn_of: Box::new(turn_of),
      questions,
      known: Mutex::default(),
    }
  }

  fn asking<'a>(&self, who: &'a Who) -> Asking<'a> {
    Asking {
      chat: self.chat,
      who,
      turn: (self.turn_of)(who),
    }
  }

  fn known(&self) -> MutexGuard<'_, AllKnown> {
    self.known.lock().unwrap_or_else(PoisonError::into_inner)
  }

  fn with<T>(&self, page: (u64, u64), does: impl FnOnce(&mut Known) -> T) -> Option<T> {
    let mut known = self.known();
    known.pages.iter_mut().find(|known| known.place() == page).map(does)
  }

  fn forget(&self, page: (u64, u64)) {
    self.known().pages.retain(|known| known.place() != page);
  }

  fn add(&self, page: Known) {
    self.forget(page.place());
    self.known().pages.push(page);
  }

  fn room(&self) -> Option<Room<'_>> {
    let there = self.windows.all();
    let mut known = self.known();
    let open = known.pages.iter().filter(|page| page.is_open && page.is_an_agents);
    let open = open.filter(|page| there.contains(&page.window)).count();
    let has_room = open + known.opening < MOST_OPENED_BY_AGENTS;
    has_room.then(|| {
      known.opening += 1;
      Room(self)
    })
  }

  fn window(&self) -> Result<u64, Fault> {
    let known = self.known();
    let open = known.pages.iter().filter(|page| page.is_open);
    let has_pages: Vec<_> = open.map(|page| page.window).collect();
    let chosen = self.windows.choose(self.chat, &has_pages);
    chosen.ok_or_else(|| Fault::new(NO_WINDOW))
  }

  fn is_at(&self, page: (u64, u64), now: &PageNow) -> bool {
    let is_allowed = |page: &mut Known| {
      page.is_at(now);
      page.is_allowed()
    };
    self.with(page, is_allowed) == Some(true)
  }

  fn why_not(&self, page: (u64, u64), name: &str, why: WhyNot) -> Fault {
    if matches!(why, WhyNot::Closed | WhyNot::OnlyTheirs) {
      self.with(page, |page| page.is_open = false);
    }
    why_not(name, why)
  }

  /// `None` if the window does not answer in time.
  async fn list(&self, window: u64, who: &Who) -> Option<Result<Vec<u64>, WhyNot>> {
    let before: Vec<_> = {
      let known = self.known();
      let pages = known.pages.iter().filter(|page| page.window == window);
      pages.map(|page| page.number).collect()
    };
    let asks = async {
      let mut call = self.windows.ask(window, self.asking(who), None, Does::List).await?;
      loop {
        match call.next().await? {
          Heard::Says(answer) => return Some(*answer),
          Heard::Waits { .. } => {}
        }
      }
    };
    let answer = timeout(LISTING, asks).await.ok().flatten()?;
    Some(answer.map(|said| {
      let Said::Pages(mut pages) = said else {
        return Vec::new();
      };
      pages.truncate(MOST_LISTED);
      self.is_listed(window, &before, &pages);
      pages.iter().map(|page| page.number).collect()
    }))
  }

  /// Another agent can have opened a page since the window was asked. That one is missing in the list and yet there.
  fn is_listed(&self, window: u64, before: &[u64], pages: &[PageNow]) {
    let mut known = self.known();
    known.pages.retain(|page| {
      let is_missing = !pages.iter().any(|listed| listed.number == page.number);
      page.window != window || !(is_missing && before.contains(&page.number))
    });
    for listed in pages {
      let is_it = |page: &&mut Known| page.place() == (window, listed.number);
      match known.pages.iter_mut().find(is_it) {
        Some(page) => {
          page.is_open = true;
          page.is_at(listed);
        }
        None => {
          let mut page = Known {
            window,
            number: listed.number,
            address: listed.address.clone(),
            title: String::new(),
            may_have_moved: false,
            comes_from_the_web: false,
            came_over: Vec::new(),
            allowed: None,
            is_an_agents: false,
            is_open: true,
            one_question_at_a_time: Arc::default(),
          };
          page.is_at(listed);
          known.pages.push(page);
        }
      }
    }
  }
}

impl Drop for Room<'_> {
  fn drop(&mut self) {
    self.0.known().opening -= 1;
  }
}

impl Known {
  fn place(&self) -> (u64, u64) {
    (self.window, self.number)
  }

  fn goes_to(&mut self, address: &Url, by_way_of: &[String]) {
    for site in by_way_of.iter().filter_map(|site| Url::parse(site).ok()) {
      self.goes_on_to(site);
      let is_known = |known: &OnTheWay| is_same_site(&known.site, &self.address);
      if !self.is_allowed() && self.came_over.len() < MOST_ON_THE_WAY && !self.came_over.iter().any(is_known) {
        self.came_over.push(OnTheWay {
          site: self.address.clone(),
          comes_from_the_web: self.comes_from_the_web,
        });
      }
    }
    self.goes_on_to(without_sign_in(address));
    self.title.clear();
    self.may_have_moved = false;
  }

  fn goes_on_to(&mut self, address: Url) {
    self.comes_from_the_web = is_in_the_web(&self.address) || (self.comes_from_the_web && !self.is_allowed());
    self.address = address;
  }

  fn is_at(&mut self, now: &PageNow) {
    self.goes_to(&now.address, &now.by_way_of);
    if now.let_in {
      self.is_now_allowed();
    }
    if self.is_allowed() {
      self.came_over.clear();
      self.title = cut(now.title.trim(), LONGEST_SAID);
    }
  }

  fn is_now_allowed(&mut self) {
    self.allowed = Some(self.address.clone());
    self.came_over.clear();
  }

  fn is_allowed(&self) -> bool {
    let allowed = self.allowed.as_ref();
    allowed.is_some_and(|allowed| is_same_site(allowed, &self.address))
  }

  fn at_its_site(&self) -> AllowedPage {
    AllowedPage {
      number: self.number,
      site: self.address.origin().ascii_serialization(),
    }
  }

  /// An address can hold the key to a sign-in, so of a site where agents may not be they get no more than its name.
  fn address_for_agents(&self) -> String {
    match self.address.origin() {
      _ if self.is_allowed() => self.address.to_string(),
      Origin::Opaque(_) => format!("{}:...", self.address.scheme()),
      site => site.ascii_serialization(),
    }
  }
}

impl Shown {
  pub fn sites(&self, mine: &[Mine], pane: &Pane) -> Vec<Url> {
    let touched = mine.iter().filter(|page| self.touched.contains_key(&page.id));
    let open = touched.filter_map(|page| pane.with((page.window, page.number), |known| known.address.clone()));
    self.closed_at.iter().cloned().chain(open).collect()
  }

  pub fn unanswered(&self) -> Option<String> {
    let name = self.unanswered?;
    let more = match changes(name) {
      true => " It isn't known whether that was still done, so do not simply repeat it.",
      false => "",
    };
    Some(format!("The window had not answered yet while `{name}` ran.{more}"))
  }
}

impl Hands<'_> {
  fn mine(&mut self, window: u64, number: u64) -> u64 {
    let mut shown = self.kept.shown.iter();
    if let Some(page) = shown.find(|page| (page.window, page.number) == (window, number)) {
      return page.id;
    }
    let id = self.kept.next();
    self.kept.shown.push(Mine {
      id,
      window,
      number,
      heard: 0,
    });
    id
  }

  fn place(&self, id: u64) -> Option<(u64, u64)> {
    let mut shown = self.kept.shown.iter();
    shown.find(|page| page.id == id).map(|page| (page.window, page.number))
  }

  pub fn is_beside_the_chat(&self, id: u64) -> bool {
    self.place(id).is_some()
  }

  pub(super) async fn show(&mut self, mut given: Given) -> Result<Value, Fault> {
    let name = given.name;
    let address = given.text("address")?;
    given.options::<Nothing>()?;
    let url = address_of(&address, None, "browser.show")?;
    // Nobody is asked for a site that no window could show.
    self.pane.window()?;
    let pane = self.pane;
    let mut room = pane.room();
    if room.is_none() {
      // The person may have closed some since.
      self.list().await?;
      room = pane.room();
    }
    let _room = room.ok_or_else(|| {
      Fault::new(format!(
        "Agents of this chat have opened {MOST_OPENED_BY_AGENTS} pages beside it already, and no more at a time. Close \
         one with its `close()`; `await browser.shown()` has them all."
      ))
    })?;
    self.guard.remember_if_named(&url);
    let asked = self.guard.may_open(&url, is_here(&url)).await;
    asked.map_err(|no| Fault::with(format!("The address was not opened. {no}"), cut(url.as_str(), 500)))?;
    let window = self.pane.window()?;
    match self.asks(window, name, None, Does::Show(url.clone())).await? {
      Ok(Said::Done(now)) => {
        self.pane.add(Known {
          window,
          number: now.number,
          address: url.clone(),
          title: String::new(),
          may_have_moved: false,
          comes_from_the_web: false,
          came_over: Vec::new(),
          allowed: Some(url),
          is_an_agents: true,
          is_open: true,
          one_question_at_a_time: Arc::default(),
        });
        let id = self.mine(window, now.number);
        self.hears(id, now);
        Ok(json!({"value": self.told(id)}))
      }
      Ok(_) => Err(not_understood()),
      Err(WhyNot::Failed(why)) => Err(Fault::with(
        "The address could not be opened.",
        cut(&why, LONGEST_FAULT),
      )),
      Err(WhyNot::TooLate) => Err(Fault::new("The address could not be opened in time.")),
      Err(why) => Err(why_not(name, why)),
    }
  }

  pub(super) async fn shown(&mut self, given: Given) -> Result<Value, Fault> {
    given.options::<Nothing>()?;
    let ids = self.list().await?;
    let all: Vec<_> = ids.into_iter().map(|id| self.told(id)).collect();
    Ok(json!({ "value": all }))
  }

  fn told(&self, id: u64) -> Value {
    let page = self.place(id).and_then(|place| {
      self
        .pane
        .with(place, |page| (page.address_for_agents(), page.title.clone()))
    });
    let (address, title) = page.unwrap_or_default();
    match title.is_empty() {
      true => json!({"id": id, "address": address}),
      false => json!({"id": id, "address": address, "title": title}),
    }
  }

  async fn list(&mut self) -> Result<Vec<u64>, Fault> {
    let (pane, who) = (self.pane, self.guard.who().clone());
    let windows = pane.windows.all();
    if windows.is_empty() {
      return Err(Fault::new(NO_WINDOW));
    }
    let lists = windows
      .into_iter()
      .map(async |window| Some((window, pane.list(window, &who).await?)));
    let answers: Vec<_> = join_all(lists).await.into_iter().flatten().collect();
    if answers.is_empty() {
      return Err(Fault::new(match pane.windows.all().is_empty() {
        true => NO_WINDOW,
        false => NO_ANSWER,
      }));
    }
    if answers.iter().all(|(_, answer)| *answer == Err(WhyNot::NoPages)) {
      return Err(Fault::new(NO_PAGES));
    }
    let mut ids = Vec::new();
    for (window, answer) in answers {
      let numbers = answer.unwrap_or_default();
      ids.extend(numbers.into_iter().map(|number| self.mine(window, number)));
    }
    Ok(ids)
  }

  fn person_has_it(&mut self, id: u64) {
    self.shown.touched.entry(id).or_default().person_was_there = true;
    if let Some(place) = self.place(id) {
      self.pane.with(place, |page| page.may_have_moved = true);
    }
  }

  async fn asks(
    &mut self,
    window: u64,
    name: &'static str,
    page: Option<AllowedPage>,
    does: Does,
  ) -> Result<PageAnswer, Fault> {
    let (pane, guard) = (self.pane, self.guard);
    let id = page.as_ref().map(|page| self.mine(window, page.number));
    let site = match (&page, &does) {
      (Some(page), _) => page.site.clone(),
      (None, Does::Show(url)) => url.origin().ascii_serialization(),
      _ => String::new(),
    };
    self.shown.unanswered = Some(name);
    let mut person_had_it = false;
    let answer = async {
      let call = pane.windows.ask(window, pane.asking(guard.who()), page, does).await;
      let mut call = call.ok_or_else(|| gone_before_it_heard(name))?;
      let (mut stands_still, mut asked) = (None, None);
      loop {
        let is_answered = async {
          match &mut asked {
            Some(asked) => _ = Pin::as_mut(asked).await,
            None => pending().await,
          }
        };
        let heard = tokio::select! {
          heard = call.next() => heard.ok_or_else(|| gone(name))?,
          // Only what the person does in the page ends it.
          () = is_answered => {
            asked = None;
            continue;
          }
        };
        match heard {
          Heard::Says(answer) => return Ok(*answer),
          Heard::Waits { for_person: false, .. } => (stands_still, asked) = (None, None),
          Heard::Waits {
            for_person: true,
            until,
          } => {
            stands_still.get_or_insert_with(|| guard.clock().stop());
            person_had_it = true;
            if let Some(id) = id {
              self.person_has_it(id);
            }
            asked = until.map(|until| {
              let who = guard.who();
              let in_page = AskedInPage {
                call: call.number,
                site: site.clone(),
                words: goes_on_once(until, &who.agent),
              };
              Box::pin(pane.questions.ask_in_page(who, in_page))
            });
          }
        }
      }
    };
    let answer = answer.await;
    self.shown.unanswered = None;
    let says_where_it_is = matches!(
      answer,
      Ok(Ok(Said::Done(_) | Said::Text { .. } | Said::Picture { .. }) | Err(WhyNot::Elsewhere { .. }))
    );
    if let Some(id) = id.filter(|_| person_had_it && !says_where_it_is) {
      // Another agent can have had it listed while the person had it, and it has gone on since.
      self.person_has_it(id);
    }
    answer
  }

  fn page(&self, id: u64) -> Result<Known, Fault> {
    let page = self
      .place(id)
      .and_then(|place| self.pane.with(place, |page| page.clone()));
    page.ok_or_else(|| {
      Fault::new("This page is closed, or only the user's now. `await browser.shown()` has those that are open.")
    })
  }

  /// A page can have left the site where it was last, by itself or with the person. Nobody is to be asked about that one then.
  async fn learns_where_it_is(&self, id: u64, name: &str) -> Result<(), Fault> {
    let page = self.page(id)?;
    if page.is_allowed() {
      return Ok(());
    }
    match self.pane.list(page.window, self.guard.who()).await {
      Some(Ok(_)) => Ok(()),
      Some(Err(why)) => Err(why_not(name, why)),
      None if self.pane.windows.all().contains(&page.window) => Err(Fault::new(NO_ANSWER)),
      None => Err(gone_before_it_heard(name)),
    }
  }

  fn page_of_the_web(&self, id: u64) -> Result<Known, Fault> {
    let page = self.page(id)?;
    match page.address.scheme() {
      "http" | "https" => Ok(page),
      _ => Err(Fault::new(
        "The page shows nothing from the web at the moment, so there is nothing to do in it.",
      )),
    }
  }

  async fn may_be_in(&self, id: u64) -> Result<Known, Fault> {
    let page = self.page_of_the_web(id)?;
    if !page.is_allowed() {
      let at = page.address_for_agents();
      for OnTheWay {
        site,
        comes_from_the_web,
      } in &page.came_over
      {
        let asked = self.guard.may_open(site, is_here(site) && !comes_from_the_web).await;
        asked.map_err(|no| {
          Fault::with(
            format!("The page has gone on by way of another site, and nothing was done there. {no}"),
            format!(
              "It came by way of {}\nIt is at {at}",
              site.origin().ascii_serialization()
            ),
          )
        })?;
      }
      // As with a hidden page: one from the web that leads to this computer asks also where its own pages do not.
      let within_this_computer = is_here(&page.address) && !page.comes_from_the_web;
      let asked = self.guard.may_open(&page.address, within_this_computer).await;
      let went_on = match &page.allowed {
        Some(_) => "The page has gone on to another site, and nothing was done there.",
        None => "Nothing was done in this page.",
      };
      asked.map_err(|no| Fault::with(format!("{went_on} {no}"), format!("It is at {at}")))?;
    }
    let mut page = page;
    page.is_now_allowed();
    let allowed = page.allowed.clone();
    self.pane.with(page.place(), |known| {
      known.allowed = allowed;
      known.came_over.clear();
    });
    Ok(page)
  }

  fn is_of_its_site(&self, id: u64, address: &str) -> Result<Url, Fault> {
    let page = self.page_of_the_web(id)?;
    let url = address_of(address, Some(page.address.as_str()), "shown.goto")?;
    let site = page.address.origin();
    match url.origin() == site {
      true => Ok(url),
      false => Err(Fault::with(
        "`goto` stays at the site where the page is, with the same scheme, host and port, so nothing was opened. For another \
         site take `browser.show` with the whole address, which opens a page of its own.",
        format!("The page is at {}", site.ascii_serialization()),
      )),
    }
  }

  async fn does(&mut self, id: u64, name: &'static str, does: Does) -> Result<Said, Fault> {
    let said = self.does_in_time(id, name, does).await?;
    said.ok_or_else(|| why_not(name, WhyNot::TooLate))
  }

  /// `None` if it came too late. The window is asked again only after it has said that nothing was done, for the page was at
  /// another site.
  async fn does_in_time(&mut self, id: u64, name: &'static str, mut does: Does) -> Result<Option<Said>, Fault> {
    self.learns_where_it_is(id, name).await?;
    for _ in 0..MOST_SITES {
      if let Does::GoTo { address, .. } = &does {
        // Nobody is asked about a site only to hear afterwards that the address is of another one.
        let url = self.is_of_its_site(id, address)?;
        self.guard.remember_if_named(&url);
      }
      let before = self.page(id)?.allowed;
      let page = self.may_be_in(id).await?;
      let place = page.place();
      match self
        .asks(page.window, name, Some(page.at_its_site()), does.clone())
        .await?
      {
        Err(WhyNot::Elsewhere {
          address,
          by_way_of,
          left,
        }) => {
          self.pane.with(place, |page| {
            page.goes_to(&address, &by_way_of);
            // While the person was asked about a site, the page can have gone back to where the agent was allowed already.
            if !page.is_allowed() {
              page.allowed = before;
            }
            if page.is_allowed() {
              page.came_over.clear();
            }
          });
          if let Some(left) = left
            && !goes_on_within(&mut does, left.into())
          {
            return Ok(None);
          }
        }
        Err(WhyNot::TooLate) => return Ok(None),
        Err(why) => return Err(self.pane.why_not(place, name, why)),
        // It can have gone on while it was read. To read it again changes nothing.
        Ok(Said::Text { page, .. } | Said::Picture { page, .. }) if !self.pane.is_at(place, &page) => {}
        Ok(said) => return Ok(Some(said)),
      }
    }
    Err(Fault::new(
      "The page goes on from one site to the next without end, so nothing was done there.",
    ))
  }

  async fn is_done(&mut self, id: u64, name: &'static str, does: Does) -> Result<(), Fault> {
    match self.is_done_in_time(id, name, does).await? {
      true => Ok(()),
      false => Err(why_not(name, WhyNot::TooLate)),
    }
  }

  async fn is_done_in_time(&mut self, id: u64, name: &'static str, does: Does) -> Result<bool, Fault> {
    match self.does_in_time(id, name, does).await? {
      Some(Said::Done(now)) => {
        self.hears(id, now);
        Ok(true)
      }
      Some(_) => Err(not_understood()),
      None => Ok(false),
    }
  }

  /// What is of a site where the agent may not be goes no further than here, also once the page is back from there.
  fn hears(&mut self, id: u64, now: PageNow) {
    let Some(place) = self.place(id) else { return };
    let allowed = self.pane.with(place, |page| {
      page.is_at(&now);
      page.allowed.clone().filter(|_| page.is_allowed())
    });
    let mine = self.kept.shown.iter().find(|page| page.id == id);
    let heard = mine.map_or(0, |page| page.heard);
    let touched = self.shown.touched.entry(id).or_default();
    let Some(allowed) = allowed.flatten() else { return };
    let is_allowed = |site: &str| Url::parse(site).is_ok_and(|site| is_same_site(&allowed, &site));
    for happened in now.happened.iter().filter(|happened| is_allowed(&happened.site)) {
      let note = noted(&happened.what);
      if touched.notes.len() < MOST_HAPPENED && !touched.notes.contains(&note) {
        touched.notes.push(note);
      }
    }
    let may_be_told = now.problems.into_iter().filter(|problem| is_allowed(&problem.site));
    let newest = may_be_told.rev().take(MOST_PROBLEMS);
    for problem in newest.filter(|problem| problem.number > heard) {
      touched
        .problems
        .insert(problem.number, cut(problem.text.trim(), LONGEST_PROBLEM));
    }
  }

  fn take_problems(&mut self, id: u64) -> Vec<String> {
    let touched = self.shown.touched.entry(id).or_default();
    let problems = std::mem::take(&mut touched.problems);
    if let Some((last, _)) = problems.last_key_value()
      && let Some(mine) = self.kept.shown.iter_mut().find(|page| page.id == id)
    {
      mine.heard = mine.heard.max(*last);
    }
    problems.into_values().collect()
  }

  pub(super) async fn beside_the_chat(&mut self, id: u64, mut given: Given) -> Result<Value, Fault> {
    let name = given.name;
    match name {
      "look" => {
        let target = given.maybe_target()?;
        let Looking { part } = given.options()?;
        let of = target.clone().map(on).transpose()?;
        let Said::Text { page, mut text } = self.does(id, name, Does::Look { of }).await? else {
          return Err(not_understood());
        };
        self.hears(id, page);
        let is_cut = text.len() > MOST_TEXT;
        text.truncate(text.floor_char_boundary(MOST_TEXT));
        let part = one_part("look", &text, is_cut, part, target.as_ref())?;
        return Ok(json!({ "value": part }));
      }
      "click" => {
        let on = on(given.target()?)?;
        let Clicking {
          button,
          click_count,
          modifiers,
          timeout,
        } = given.options()?;
        let not_here = match (button, click_count) {
          (Some(Button::Right), _) => Some("button: \"right\"".into()),
          (Some(Button::Middle), _) => Some("button: \"middle\"".into()),
          _ if !modifiers.is_empty() => Some(format!("modifiers: {}", json!(modifiers))),
          (_, Some(count)) if !matches!(count, 1 | 2) => Some(format!("clickCount: {count}")),
          _ => None,
        };
        if let Some(option) = not_here {
          return Err(Fault::new(format!(
            "`{{ {option} }}` is only for `page`. A page beside the chat is clicked with the left button and no key held, \
             once or with `{{ clickCount: 2 }}`."
          )));
        }
        let does = Does::Click {
          on,
          twice: click_count == Some(2),
          within: within(timeout),
        };
        self.is_done(id, name, does).await?;
      }
      "fill" => {
        let on = on(given.target()?)?;
        let text = given.text("text")?;
        let Limit { timeout } = given.options()?;
        let within = within(timeout);
        self.is_done(id, name, Does::Fill { on, text, within }).await?;
      }
      "press" => {
        let on = match given.has_two_texts() {
          true => Some(on(given.target()?)?),
          false => None,
        };
        let keys = given.text("key")?;
        let Limit { timeout } = given.options()?;
        let pressed = Pressed::read(&keys).map_err(Fault::new)?;
        let of_the_browser = pressed.of_the_browser().filter(|_| !loads_again(&keys));
        if let Some(instead) = of_the_browser.map(instead_beside_the_chat) {
          return Err(only_for_the_browser(&keys, instead));
        }
        let within = within(timeout);
        self.is_done(id, name, Does::Press { on, keys, within }).await?;
      }
      "selectOption" => {
        let on = on(given.target()?)?;
        let choice = given.next().map(Choice::deserialize);
        let Some(Ok(Choice::ValueOrLabel(choice))) = choice else {
          return Err(Fault::new(
            "In a page beside the chat one choice is taken, by its words or its value: `selectOption(15, \"Blue\")`. Several, \
             and those by their place, are only for `page`.",
          ));
        };
        let Limit { timeout } = given.options()?;
        let within = within(timeout);
        self.is_done(id, name, Does::Choose { on, choice, within }).await?;
      }
      "goto" => {
        let address = given.text("address")?;
        let Opening { timeout, .. } = given.options()?;
        let within = within(timeout);
        self.is_done(id, name, Does::GoTo { address, within }).await?;
      }
      "goBack" | "goForward" => {
        let Opening { timeout, .. } = given.options()?;
        let within = within(timeout);
        let does = match name {
          "goBack" => Does::GoBack { within },
          _ => Does::GoForward { within },
        };
        self.is_done(id, name, does).await?;
      }
      "wheel" => {
        let right: f64 = given.must("way to the right in pixels")?;
        let down: f64 = given.must("way down in pixels")?;
        given.options::<Nothing>()?;
        self.is_done(id, name, Does::Scroll { right, down }).await?;
      }
      "waitForSelector" => {
        let selector: String = given.must("selector")?;
        let Waiting { state, timeout } = given.options()?;
        let On::Text(text) = on(Target::Selector(selector))? else {
          return Err(Fault::new(ONLY_THESE));
        };
        let is_there = !matches!(state, Some(State::Hidden | State::Detached));
        let limit = milliseconds(timeout).unwrap_or(WAITING);
        let does = Does::WaitForText {
          text: text.clone(),
          is_there,
          within: limit.as_millis() as u64,
        };
        if !self.is_done_in_time(id, name, does).await? {
          return Err(Fault::new(format!(
            "`text={text}` {} within {} seconds. `look()` says what the page shows.",
            if is_there { "did not come" } else { "did not go" },
            limit.as_secs_f32()
          )));
        }
      }
      "waitForURL" => return self.wait_for_address(id, given).await,
      "screenshot" => {
        let place = given.must("place")?;
        let shooting = given.shooting()?;
        let shot = match shooting.target {
          Some(target) => Shot::Only(on(target)?),
          None if shooting.is_whole => Shot::Whole,
          None => Shot::InSight,
        };
        if let Some(words) = self.album.leaves_out("A screenshot was") {
          self.words_for_pictures.insert(place, words);
          return Ok(json!({}));
        }
        let Said::Picture { page, picture, is_cut } = self.does(id, name, Does::Picture(shot)).await? else {
          return Err(not_understood());
        };
        self.hears(id, page);
        self.puts_picture(place, picture.bytes, is_cut).await?;
      }
      "problems" => {
        given.options::<Nothing>()?;
        self.is_done(id, name, Does::Problems).await?;
        return Ok(json!({"value": self.take_problems(id)}));
      }
      "ask" => return self.asks_person(id, given).await,
      "close" => {
        given.options::<Nothing>()?;
        // It does nothing at the site where the page is, so nobody is asked for that.
        let page = self.page(id)?;
        match self
          .asks(page.window, name, Some(page.at_its_site()), Does::Close)
          .await?
        {
          Ok(Said::Closed) => {}
          Ok(_) => return Err(not_understood()),
          Err(why) => return Err(self.pane.why_not(page.place(), name, why)),
        }
        self.pane.forget(page.place());
        self.shown.closed_at.push(page.address);
        self.kept.shown.retain(|page| page.id != id);
      }
      _ => return Err(Fault::new(format!("`{name}` is only for `page`."))),
    }
    Ok(json!({}))
  }

  async fn wait_for_address(&mut self, id: u64, mut given: Given) -> Result<Value, Fault> {
    let wanted = given.text("address")?;
    let options = given.next();
    let Waiting { timeout, .. } = options.map_or_else(|| Ok(Waiting::default()), |options| given.read(options))?;
    let at: Option<LastSeenAt> = given.next().map(|at| given.read(at)).transpose()?;
    if at.as_ref().is_some_and(|at| at.fits) {
      return Ok(json!({}));
    }
    let now = self.guard.clock().now();
    let until = match &at {
      Some(at) => Duration::from_secs_f64(at.until.clamp(0.0, 3600.0)),
      None => now + milliseconds(timeout).unwrap_or(WAITING),
    };
    let does = Does::WaitForAddress {
      other_than: at.and_then(|at| Url::parse(&at.address).ok()),
      within: until.saturating_sub(now).as_millis() as u64,
    };
    if !self.is_done_in_time(id, given.name, does).await? {
      return Err(Fault::with(
        format!("The page did not get to `{wanted}` in time."),
        format!("It is at {} still.", cut(&self.page(id)?.address_for_agents(), 500)),
      ));
    }
    // The script gets the whole address to compare it, and that is to read something at the site.
    let address = self.may_be_in(id).await?.address_for_agents();
    Ok(json!({"value": {"address": address, "shown": 0, "until": until.as_secs_f64()}}))
  }

  /// The question comes into the chat only once the window shows the words, so nobody is asked where no page is to be seen.
  async fn asks_person(&mut self, id: u64, mut given: Given) -> Result<Value, Fault> {
    let (pane, guard, name) = (self.pane, self.guard, given.name);
    let words = given.text("text that says what the user is to do")?;
    given.options::<Nothing>()?;
    let words = written_out(words.trim()).into_owned();
    let length = words.chars().count();
    if length == 0 || length > MOST_CHARACTERS_ASKED {
      return Err(Fault::new(format!(
        "Say in 1 to {MOST_CHARACTERS_ASKED} characters what the user is to do in the page. These are {length}."
      )));
    }
    let one_question_at_a_time = self.page(id)?.one_question_at_a_time;
    let _only_this_one = {
      // It is the person who is waited for, who has the question of another agent before them.
      let _stands_still = guard.clock().stop();
      one_question_at_a_time.lock().await
    };
    self.learns_where_it_is(id, name).await?;
    for _ in 0..MOST_SITES {
      // Without a yes for its site: what is shown there is only the agent's own words, and what comes back is the person's.
      let page = self.page_of_the_web(id)?;
      let (place, page) = (page.place(), page.at_its_site());
      let site = page.site.clone();
      self.shown.touched.entry(id).or_default();
      self.shown.unanswered = Some(name);
      let does = Does::Ask(words.clone());
      let begins = async {
        let call = pane.windows.ask(place.0, pane.asking(guard.who()), Some(page), does);
        let mut call = call.await.ok_or_else(|| gone_before_it_heard(name))?;
        loop {
          match call.next().await.ok_or_else(|| gone(name))? {
            Heard::Waits { for_person: false, .. } => {}
            Heard::Waits { for_person: true, .. } => return Ok((call, None)),
            Heard::Says(answer) => return Ok((call, Some(*answer))),
          }
        }
      };
      let begins: Result<_, Fault> = begins.await;
      self.shown.unanswered = None;
      let mut call = match begins? {
        (call, None) => call,
        (_, Some(Err(WhyNot::Elsewhere { address, by_way_of, .. }))) => {
          pane.with(place, |page| page.goes_to(&address, &by_way_of));
          continue;
        }
        (_, Some(Err(why))) => return Err(pane.why_not(place, name, why)),
        (_, Some(Ok(_))) => return Err(not_understood()),
      };
      self.person_has_it(id);
      let _stands_still = guard.clock().stop();
      let asked = AskedInPage {
        call: call.number,
        site,
        words: words.clone(),
      };
      let mut done = pin!(pane.questions.ask_in_page(guard.who(), asked));
      loop {
        tokio::select! {
          // First: whoever has pressed "Done" and then closes the window has done it.
          biased;
          done = &mut done => {
            // A helper can have had it listed meanwhile, and the person has gone on since.
            self.person_has_it(id);
            return Ok(json!({"value": done.unwrap_or(false)}));
          }
          heard = call.next() => match heard {
            Some(Heard::Waits { .. }) => {}
            Some(Heard::Says(answer)) => {
              self.person_has_it(id);
              return Err(match *answer {
                Err(why) => pane.why_not(place, name, why),
                Ok(_) => not_understood(),
              });
            }
            None => return Err(gone(name)),
          },
        }
      }
    }
    Err(Fault::new(
      "The page goes on from one site to the next without end, so the user was not asked.",
    ))
  }

  /// What finds no room is told the next time.
  pub(super) fn about_shown(&mut self, room: usize) -> String {
    let there = self.pane.windows.all();
    let is_there = |id: &u64| {
      let place = self.place(*id).filter(|(window, _)| there.contains(window));
      place.and_then(|place| self.pane.with(place, |page| page.is_open)) == Some(true)
    };
    let ids: Vec<_> = self.shown.touched.keys().copied().filter(is_there).collect();
    let name = if ids.len() > 1 { "A page" } else { "The page" };
    let mut all: Vec<String> = Vec::new();
    let mut left = room;
    for id in ids {
      let Ok(page) = self.page(id) else { continue };
      let at = cut(&page.address_for_agents(), 500);
      let touched = self.shown.touched.entry(id).or_default();
      let mut lines = Vec::new();
      if page.may_have_moved {
        lines.push(format!(
          "{name} beside the chat was at {at} before the user had it to themselves. `look()` says how it is now."
        ));
      } else {
        lines.push(match page.is_allowed() {
          true => format!("{name} beside the chat is at {at}"),
          false => {
            format!("{name} beside the chat is at {at}, where nothing is done or read before the user allows it")
          }
        });
        if !page.title.is_empty() {
          lines.push(format!("Title: {}", page.title));
        }
        if touched.person_was_there {
          lines.push(
            "The user has had it to themselves meanwhile, so it may be otherwise than when you last looked.".into(),
          );
        }
      }
      lines.append(&mut touched.notes);
      let length = |lines: &[String]| lines.iter().map(|line| line.len() + 3).sum::<usize>();
      let problems: usize = touched.problems.values().map(|problem| problem.len() + 3).sum();
      if problems > 0 && length(&lines) + problems + 20 <= left {
        lines.push("New problems:".into());
        lines.extend(self.take_problems(id).iter().map(|problem| format!("- {problem}")));
      }
      let lines = cut(&lines.join("\n"), left);
      left = left.saturating_sub(lines.len() + 2);
      if !lines.is_empty() {
        all.push(lines);
      }
    }
    all.join("\n\n")
  }
}

fn within(timeout: Option<f64>) -> Option<Within> {
  milliseconds(timeout).map(|limit| Within::new(limit.as_millis() as u64))
}

/// `false` if nothing is left for an act. What is only waited for is looked for once more: that the page has gone on can be it.
fn goes_on_within(does: &mut Does, left: u64) -> bool {
  match does {
    Does::Click { within, .. }
    | Does::Fill { within, .. }
    | Does::Press { within, .. }
    | Does::Choose { within, .. }
    | Does::GoBack { within }
    | Does::GoForward { within }
    | Does::GoTo { within, .. } => {
      *within = Some(Within { left, runs: true });
      left > 0
    }
    Does::WaitForText { within, .. } | Does::WaitForAddress { within, .. } => {
      *within = left;
      true
    }
    _ => true,
  }
}

fn goes_on_once(person: PersonHas, agent: &str) -> String {
  let words = match person {
    PersonHas::AnsweredThePage => told!("browser.waits_for_answer", agent),
    PersonHas::LeftThePage => told!("browser.waits_until_left", agent),
  };
  words.sentence
}

fn changes(name: &str) -> bool {
  matches!(
    name,
    "click" | "fill" | "press" | "selectOption" | "goBack" | "goForward" | "goto"
  )
}

fn instead_beside_the_chat(of: OfTheBrowser) -> &'static str {
  match of {
    OfTheBrowser::Back => "Take `shown.goBack()`.",
    OfTheBrowser::Forward => "Take `shown.goForward()`.",
    OfTheBrowser::LoadAgain => "Take `shown.press(\"F5\")`.",
    OfTheBrowser::Address => "Take `shown.goto` with an address of the same site, and `browser.show` for any other.",
    OfTheBrowser::NewPage => "Take `browser.show` with the address.",
    OfTheBrowser::OtherPage => "`await browser.shown()` has them all.",
    OfTheBrowser::Close => "Take `shown.close()`.",
  }
}

fn gone_before_it_heard(name: &str) -> Fault {
  match name {
    "show" => gone(name),
    _ => Fault::new(format!(
      "The window with this page has been closed, and nothing was done. {PAGE_IS_GONE}"
    )),
  }
}

fn gone(name: &str) -> Fault {
  Fault::new(match name {
    "show" => "The window was closed before the page was open.".into(),
    name if changes(name) => format!(
      "The window with this page was closed while `{name}` ran. It isn't known whether that was still done, so do not \
       simply repeat it. {PAGE_IS_GONE}"
    ),
    name => format!("The window with this page was closed while `{name}` ran. {PAGE_IS_GONE}"),
  })
}

fn why_not(name: &str, why: WhyNot) -> Fault {
  match why {
    WhyNot::NoPages => Fault::new(NO_PAGES),
    WhyNot::Closed if changes(name) => Fault::new(format!("{CLOSED} It isn't known whether `{name}` was still done.")),
    WhyNot::Closed => Fault::new(CLOSED),
    WhyNot::OnlyTheirs if changes(name) => {
      Fault::new(format!("{ONLY_THEIRS} It isn't known whether `{name}` was still done."))
    }
    WhyNot::OnlyTheirs => Fault::new(ONLY_THEIRS),
    WhyNot::OnlyTheyClose => Fault::new(ONLY_THEY_CLOSE),
    WhyNot::TooLate => Fault::new(format!("`{name}` could not be done in time, so nothing was done.")),
    WhyNot::Elsewhere { .. } => Fault::new("The page has gone on to another site, and nothing was done there."),
    WhyNot::Unclear => Fault::new(format!(
      "The user came into the page while `{name}` ran. It isn't known whether that was still done, so look at the page \
       before you do it again."
    )),
    WhyNot::Failed(why) => Fault::with(format!("`{name}` did not work."), cut(&why, LONGEST_FAULT)),
  }
}

fn not_understood() -> Fault {
  Fault::new("What the window said about this page was not understood.")
}

fn on(target: Target) -> Result<On, Fault> {
  match target {
    Target::Number(number) => Ok(On::Number(number)),
    Target::Selector(selector) => {
      let words = selector.trim_start().strip_prefix("text=").map(str::trim);
      let words = words.filter(|words| !words.is_empty());
      Ok(On::Text(words.ok_or_else(|| Fault::new(ONLY_THESE))?.into()))
    }
  }
}

fn noted(refused: &Refused) -> String {
  let said = |words: &str| Value::from(cut(words.trim(), LONGEST_SAID)).to_string();
  match refused {
    Refused::Dialog(words) => format!(
      "The page said in a dialog: {}. It was answered with \"Cancel\".",
      said(words)
    ),
    Refused::File => "The page wanted a file. In a page beside the chat only the user gives one.".into(),
    Refused::Window(url) => format!(
      "The page wanted a new window for {}, which was not opened.",
      said(url.as_str())
    ),
    Refused::Download(url) => format!(
      "The page led to a file, {}. Nothing was downloaded.",
      said(url.as_str())
    ),
    Refused::Site(Some(site)) => format!(
      "The page wanted to go on to another site, {}. This page is the user's own, and they have let you into it only for the \
       site where it is, so it has stayed there.",
      said(site)
    ),
    Refused::Site(None) => {
      "It did not go all the way: this page is the user's own, and they have let you into it only for the site \
                            where it is, so it does not leave that."
        .into()
    }
    Refused::Program(url) => format!(
      "The page wanted to start another program with the address {}, which was not done.",
      said(url.as_str())
    ),
  }
}

fn is_here(url: &Url) -> bool {
  url.host_str().is_some_and(says_it_is_here)
}

/// A page that is still empty has not been there.
fn is_in_the_web(url: &Url) -> bool {
  !is_here(url) && url.scheme() != "about"
}

fn without_sign_in(url: &Url) -> Url {
  let mut url = url.clone();
  // These fail only for an address that can hold none.
  let _ = url.set_username("");
  let _ = url.set_password(None);
  url
}

fn cut(text: &str, most: usize) -> String {
  match text.floor_char_boundary(most) {
    end if end < text.len() => format!("{}...", &text[..end]),
    _ => text.into(),
  }
}

#[cfg(test)]
mod tests;
