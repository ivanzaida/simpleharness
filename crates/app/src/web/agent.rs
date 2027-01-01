pub mod hands;
pub mod secrets;
pub mod trace;
pub mod words;

use std::pin::pin;
use std::sync::{Arc, Weak};
use std::time::Duration;

use simpleharness_link::chat::ChatId;
use simpleharness_link::messages::Ask;
use simpleharness_link::pages::{
  AllowedPage, Does, Happened, PageAnswer, PageNow, PersonHas, Refused, Said, WhyNot, Within,
};
use simpleharness_link::question::Who;
use simpleharness_ui::clock::Clock;
use simpleharness_ui::marks;
use tokio_util::task::AbortOnDropHandle;
use url::Url;

use self::hands::{Asks, Because, Free, Hands, REST, Using, Way};
use self::trace::site_of;
use crate::known::{Known, lock};
use crate::web::keyboard::{Keyboard, Part};
use crate::web::pages::{Found, Inner, Pages};
use crate::web::rules::{is_web, reachable};
use crate::web::{Act, Aim, Leaves, Missing, NotDone, Page, Read, Reading, Spot, Stands, What};

const ACTING: Duration = Duration::from_secs(5);
/// A server that builds its page only now needs longer than a press.
const COMING: Duration = Duration::from_secs(30);
const AGAIN: Duration = Duration::from_millis(100);
const EMPTY: &str = "about:blank";

pub enum Wanted {
  Does(Box<InPage>),
  Leaves(u64),
  LeavesAll,
}

pub struct InPage {
  pub call: u64,
  pub chat: ChatId,
  pub who: Who,
  pub turn: Option<u64>,
  pub page: Option<AllowedPage>,
  pub does: Does,
}

impl Pages {
  pub(super) fn is_wanted(&self, wanted: Wanted) {
    let calls = &self.0.calls;
    match wanted {
      Wanted::Does(wanted) => {
        // It takes itself out at its end, which it cannot before it is in there.
        let mut calls = lock(calls);
        let call = wanted.call;
        let answering = self.0.runtime.spawn(answers(Arc::downgrade(&self.0), *wanted));
        calls.insert(call, AbortOnDropHandle::new(answering));
      }
      Wanted::Leaves(call) => {
        let given_up = lock(calls).remove(&call);
        drop(given_up);
      }
      Wanted::LeavesAll => {
        let given_up = std::mem::take(&mut *lock(calls));
        drop(given_up);
        self.all_hands(Hands::is_lost_by_all);
      }
    }
  }
}

async fn answers(pages: Weak<Inner>, wanted: InPage) {
  let InPage {
    call,
    chat,
    who,
    turn,
    page,
    does,
  } = wanted;
  let Some((known, clock)) = pages.upgrade().map(|inner| (inner.known.clone(), inner.clock.clone())) else {
    return;
  };
  let mut work = Work {
    pages: pages.clone(),
    known: known.clone(),
    clock,
    call,
    chat,
    who,
    turn,
    waits: false,
    until: None,
    waited_for_person: Duration::ZERO,
    happened: Vec::new(),
    way: Arc::default(),
  };
  let answer = work.answer(page, does).await;
  known.tells(Ask::PageSays { call, answer });
  drop(work);
  if let Some(pages) = pages.upgrade().map(Pages) {
    let done = lock(&pages.0.calls).remove(&call);
    drop(done);
  }
}

struct Work {
  pages: Weak<Inner>,
  known: Known,
  clock: Clock,
  call: u64,
  chat: ChatId,
  who: Who,
  turn: Option<u64>,
  waits: bool,
  until: Option<PersonHas>,
  waited_for_person: Duration,
  happened: Vec<Happened>,
  way: Arc<Way>,
}

#[derive(Clone, Copy, PartialEq)]
enum Takes {
  Nothing,
  TheFocus,
  ThePage,
}

struct At {
  page: Arc<dyn Page>,
  hands: Arc<Hands>,
  number: u64,
  allowed_site: String,
}

struct Plan {
  aim: Option<Aim>,
  marks: fn(&Hands, (f32, f32)),
  takes: Takes,
  within: Option<Within>,
  acts: Acts,
}

enum Acts {
  /// One after the other. Before the last there is nothing that counts as done.
  InThePage(Box<dyn Fn(Option<Spot>) -> Vec<Act> + Send + Sync>),
  GoesBack,
  GoesForward,
  GoesTo(String),
}

impl Plan {
  fn of(does: &Does) -> Option<Self> {
    let types = |hands: &Hands, at| hands.does(marks::Does::Types, at);
    let leaves = |acts, within| Self {
      within,
      aim: None,
      marks: |_, _| {},
      takes: Takes::ThePage,
      acts,
    };
    Some(match does.clone() {
      Does::Click { on, twice, within } => Self {
        within,
        aim: Some(Aim::Press(on)),
        marks: Hands::presses,
        takes: Takes::TheFocus,
        acts: Acts::in_the_page(move |spot| spot.map(|spot| Act::Press { spot, twice }).into_iter().collect()),
      },
      Does::Fill { on, text, within } => Self {
        within,
        aim: Some(Aim::Field(on)),
        marks: types,
        takes: Takes::TheFocus,
        acts: Acts::in_the_page(move |spot| {
          let Some(spot) = spot else { return Vec::new() };
          let presses = spot.is_pressed_before.then_some(Act::Press { spot, twice: false });
          let (number, text) = (spot.number, text.clone());
          presses.into_iter().chain([Act::Write { number, text }]).collect()
        }),
      },
      Does::Press { on, keys, within } => Self {
        within,
        aim: on.map(Aim::Focus),
        marks: types,
        takes: Takes::TheFocus,
        acts: Acts::in_the_page(move |spot| {
          let on = spot.map(|spot| spot.number);
          vec![Act::Key { on, keys: keys.clone() }]
        }),
      },
      Does::Choose { on, choice, within } => Self {
        within,
        aim: Some(Aim::List(on)),
        marks: Hands::presses,
        takes: Takes::TheFocus,
        acts: Acts::in_the_page(move |spot| {
          let choose = |spot: Spot| Act::Choose {
            number: spot.number,
            choice: choice.clone(),
          };
          spot.map(choose).into_iter().collect()
        }),
      },
      Does::Scroll { right, down } => Self {
        within: None,
        aim: Some(Aim::Middle),
        marks: |hands, at| hands.does(marks::Does::Scrolls, at),
        takes: Takes::Nothing,
        acts: Acts::in_the_page(move |spot| {
          let scroll = |spot| Act::Scroll { spot, right, down };
          spot.map(scroll).into_iter().collect()
        }),
      },
      Does::GoBack { within } => leaves(Acts::GoesBack, within),
      Does::GoForward { within } => leaves(Acts::GoesForward, within),
      Does::GoTo { address, within } => leaves(Acts::GoesTo(address), within),
      _ => return None,
    })
  }
}

impl Acts {
  fn in_the_page(acts: impl Fn(Option<Spot>) -> Vec<Act> + Send + Sync + 'static) -> Self {
    Self::InThePage(Box::new(acts))
  }

  fn leaves(&self) -> bool {
    !matches!(self, Self::InThePage(_))
  }

  fn of(&self, spot: Option<Spot>, is_at: &str) -> Result<Vec<Act>, &'static str> {
    let leaves = match self {
      Self::InThePage(acts) => return Ok(acts(spot)),
      Self::GoesBack => Leaves::Back,
      Self::GoesForward => Leaves::Forward,
      Self::GoesTo(address) => {
        let to = Url::parse(is_at).and_then(|is_at| is_at.join(address));
        let to = to.map_err(|_| words::NO_ADDRESS)?;
        if site_of(to.as_str()) != site_of(is_at) {
          return Err(words::ONLY_ITS_SITE);
        }
        Leaves::To(to)
      }
    };
    Ok(vec![Act::Leave(leaves)])
  }
}

#[derive(Clone, Copy)]
struct Since {
  began: Duration,
  waited_for_person: Duration,
}

struct Limit {
  within: Duration,
  since: Option<Since>,
}

enum Tried {
  Done,
  PersonCame,
  TooLate,
  NotYet(String),
}

impl Work {
  async fn answer(&mut self, page: Option<AllowedPage>, does: Does) -> PageAnswer {
    match does {
      Does::Show(address) => {
        let Some(mut ends) = self.pages.upgrade().map(|pages| pages.is_over.subscribe()) else {
          return Err(WhyNot::NoPages);
        };
        // A page that is not in a tab yet would not go with the others.
        tokio::select! {
          biased;
          _ = ends.wait_for(|is_over| *is_over) => Err(WhyNot::Closed),
          answer = self.shows(address) => answer,
        }
      }
      Does::List => self.lists(),
      does => {
        let found = page.and_then(|allowed| Some((self.found(allowed.number)?, allowed)));
        let Some((Found { page, is_an_agents }, AllowedPage { number, site })) = found else {
          return Err(WhyNot::Closed);
        };
        let hands = page.hands().clone();
        let Some(using) = self.uses(&hands) else {
          return Err(WhyNot::OnlyTheirs);
        };
        let at = At {
          number,
          page,
          hands: hands.clone(),
          allowed_site: site,
        };
        let closes = matches!(does, Does::Close);
        if closes && !is_an_agents {
          return Err(WhyNot::OnlyTheyClose);
        }
        let answer = tokio::select! {
          biased;
          answer = self.works(&at, does) => answer,
          why = hands.is_over() => Err(why),
        };
        if closes && answer.is_ok() {
          drop(using);
          if let Some(pages) = self.pages.upgrade().map(Pages) {
            pages.closes_for_an_agent(self.chat, at.number);
          }
        }
        answer
      }
    }
  }

  fn found(&self, number: u64) -> Option<Found> {
    Pages(self.pages.upgrade()?).found(self.chat, number)
  }

  fn uses(&self, hands: &Arc<Hands>) -> Option<Using> {
    hands.may_be_used_by(&self.who, self.call, self.turn)
  }

  fn is_waiting(&mut self, waits: bool, until: Option<PersonHas>) {
    if (self.waits, self.until) != (waits, until) {
      (self.waits, self.until) = (waits, until);
      let (call, for_person) = (self.call, waits);
      self.known.tells(Ask::PageWaits {
        call,
        for_person,
        until,
      });
    }
  }

  async fn works(&mut self, at: &At, does: Does) -> PageAnswer {
    if let Some(plan) = Plan::of(&does) {
      return self.acts(at, &plan).await;
    }
    match does {
      Does::Look { of } => {
        let read = self.reads(at, Reading::Look(of)).await?;
        let page = self.now(at, &read);
        let What::Text(text) = read.what else {
          return Err(WhyNot::Failed(words::NOT_KNOWN.into()));
        };
        let text = at.hands.secrets.hide(&text);
        Ok(Said::Text { page, text })
      }
      Does::Picture(shot) => {
        let read = self.reads(at, Reading::Picture(shot)).await?;
        let page = self.now(at, &read);
        let What::Picture { picture, is_cut } = read.what else {
          return Err(WhyNot::Failed(words::NOT_KNOWN.into()));
        };
        Ok(Said::Picture { page, picture, is_cut })
      }
      Does::WaitForText { text, is_there, within } => {
        let reading = Reading::Is { text, there: is_there };
        let is_so = |read: &Read| read.what == What::Is(true);
        self.awaits(at, reading, within, is_so).await
      }
      Does::WaitForAddress { other_than, within } => {
        let hands = at.hands.clone();
        let is_so = move |read: &Read| {
          let now = told_url(&hands, &read.address);
          other_than.as_ref().is_none_or(|before| now != *before)
        };
        self.awaits(at, Reading::WhereItIs, within, is_so).await
      }
      Does::Problems => {
        let read = self.reads(at, Reading::WhereItIs).await?;
        Ok(Said::Done(self.now(at, &read)))
      }
      Does::Ask(words) => self.asks(at, &words).await,
      Does::Close => {
        self.has_it_for_itself(at, Takes::ThePage).await;
        Ok(Said::Closed)
      }
      _ => Err(WhyNot::Failed(words::NOT_KNOWN.into())),
    }
  }

  async fn has_it_for_itself(&mut self, at: &At, takes: Takes) -> Free {
    let mut changes = at.hands.changes();
    let began = self.clock.passed();
    let (mut needs_since, mut is_shown, mut keeps_out) = (None, false, None);
    loop {
      changes.borrow_and_update();
      let free = at.hands.is_free();
      let is_theirs = free.is_some() && self.would_take_it_from_the_person(at, takes).await;
      if let Some(free) = free.filter(|free| !is_theirs && at.hands.is_still_free(*free)) {
        self.is_waiting(false, None);
        self.waited_for_person += self.clock.passed().saturating_sub(began);
        return free;
      }
      if is_theirs != keeps_out.is_some() {
        keeps_out = is_theirs.then(|| at.hands.keeps_agents_out(Because::HasTheirFocus));
      }
      let until = match is_theirs {
        true => Some(PersonHas::LeftThePage),
        false => at.hands.waits_until(),
      };
      let now = self.clock.passed();
      needs_since = until.map(|_| needs_since.unwrap_or(now));
      let rests = needs_since.map(|since| REST.saturating_sub(now.saturating_sub(since)));
      let has_to_ask = rests == Some(Duration::ZERO);
      let is_still_so = |has: &PersonHas| at.hands.still_waits_until(*has);
      let asked = if has_to_ask {
        until
      } else {
        self.until.filter(is_still_so)
      };
      self.is_waiting(true, asked);
      if has_to_ask && until == Some(PersonHas::AnsweredThePage) {
        is_shown = is_shown || self.shows_where_it_asks(at);
      }
      let looks_again = self.clock.after(rests.filter(|rests| !rests.is_zero()).unwrap_or(REST));
      tokio::select! {
        // The sender is in the hands, so it cannot be gone.
        _ = changes.changed() => {}
        // Where the focus stands in the page, the page does not tell by itself.
        () = looks_again, if until.is_some() => {}
      }
    }
  }

  async fn would_take_it_from_the_person(&self, at: &At, takes: Takes) -> bool {
    let is_in = |there: fn(&Keyboard) -> bool| {
      let pages = self.pages.upgrade().map(Pages);
      pages.is_some_and(|pages| pages.has_the_keyboard(self.chat, at.number, there))
    };
    match takes {
      Takes::Nothing => false,
      Takes::ThePage if is_in(|keyboard| keyboard.is_in(Part::Address)) => true,
      Takes::TheFocus | Takes::ThePage => {
        let is_theirs = at.hands.has_the_focus_where_the_person_left_it() && is_in(Keyboard::is_with_the_page);
        // Of one that does not say it nothing else comes either.
        is_theirs && is_missing(&*at.page).is_none() && at.page.is_used_by_keys().await.unwrap_or(false)
      }
    }
  }

  fn shows_where_it_asks(&self, at: &At) -> bool {
    let pages = self.pages.upgrade().map(Pages);
    pages.is_none_or(|pages| pages.may_show_where_it_asks(self.chat, at.number))
  }

  async fn reads(&mut self, at: &At, what: Reading) -> Result<Read, WhyNot> {
    let mut left = ACTING.as_millis() / AGAIN.as_millis();
    loop {
      let free = self.has_it_for_itself(at, Takes::Nothing).await;
      let turn = at.hands.one_agent_at_a_time.lock().await;
      if !at.hands.is_still_free(free) {
        continue;
      }
      if let Some(why) = is_not_there(at) {
        return Err(why);
      }
      let read = at.page.reads(what.clone()).await;
      // The person can have typed something meanwhile that is in there.
      if !at.hands.is_still_free(free) {
        continue;
      }
      drop(turn);
      match read {
        Ok(read) if site_of(&read.address).as_ref() == Some(&at.allowed_site) => return Ok(read),
        Ok(read) => return Err(elsewhere(at, &read.address)),
        Err(NotDone::ByPerson) => at.hands.is_touched(),
        Err(NotDone::NotYet(_)) if left > 0 => {
          left -= 1;
          self.clock.after(AGAIN).await;
        }
        Err(NotDone::NotYet(why) | NotDone::Never(why)) => return Err(self.has_failed(at, &why).await),
      }
    }
  }

  /// Of another site than the allowed one the agent gets nothing, also not in the words for why it has failed.
  async fn has_failed(&mut self, at: &At, why: &str) -> WhyNot {
    if let Some(why) = is_not_there(at) {
      return why;
    }
    match at.page.reads(Reading::WhereItIs).await {
      Ok(read) if site_of(&read.address).as_ref() != Some(&at.allowed_site) => elsewhere(at, &read.address),
      _ => WhyNot::Failed(at.hands.secrets.hide(why)),
    }
  }

  fn begins_to_wait(&self) -> Since {
    Since {
      began: self.clock.passed(),
      waited_for_person: self.waited_for_person,
    }
  }

  fn left_of(&self, within: Duration, since: Since) -> Duration {
    let waited = self.waited_for_person - since.waited_for_person;
    let passed = (self.clock.passed() - since.began).saturating_sub(waited);
    within.saturating_sub(passed)
  }

  fn is_over(&self, limit: &Limit) -> bool {
    limit
      .since
      .is_some_and(|since| self.left_of(limit.within, since).is_zero())
  }

  fn with_what_is_left(&self, mut why: WhyNot, limit: &Limit) -> WhyNot {
    if let (WhyNot::Elsewhere { left, .. }, Some(since)) = (&mut why, limit.since) {
      *left = Some(self.left_of(limit.within, since).as_millis() as u32);
    }
    why
  }

  async fn awaits(&mut self, at: &At, reading: Reading, within: u64, is_so: impl Fn(&Read) -> bool) -> PageAnswer {
    let (within, since) = (Duration::from_millis(within), self.begins_to_wait());
    loop {
      let read = self.reads(at, reading.clone()).await.map_err(|why| {
        let since = Some(since);
        self.with_what_is_left(why, &Limit { within, since })
      })?;
      if is_so(&read) {
        return Ok(Said::Done(self.now(at, &read)));
      }
      let left = self.left_of(within, since);
      if left.is_zero() {
        return Err(WhyNot::TooLate);
      }
      self.clock.after(AGAIN.min(left)).await;
    }
  }

  async fn acts(&mut self, at: &At, plan: &Plan) -> PageAnswer {
    let runs = plan.within.is_some_and(|within| within.runs);
    let mut limit = Limit {
      within: plan.within.map_or(ACTING, |within| Duration::from_millis(within.left)),
      since: runs.then(|| self.begins_to_wait()),
    };
    if let Err(why) = self.acts_in_time(at, plan, &mut limit).await {
      return Err(self.with_what_is_left(why, &limit));
    }
    // It is done, wherever the page is now. What is there now is for the agent only once the person has left it.
    self.has_it_for_itself(at, Takes::Nothing).await;
    let mut now = self.now(at, &where_it_is(at).await);
    now.happened = std::mem::take(&mut self.happened);
    // Only now: a redirect can come while the person has the page, or after that.
    now.happened.extend(self.way.refused().map(|other| Happened {
      site: at.allowed_site.clone(),
      what: Refused::Site(other.clone()),
    }));
    Ok(Said::Done(now))
  }

  async fn acts_in_time(&mut self, at: &At, plan: &Plan, limit: &mut Limit) -> Result<(), WhyNot> {
    let mut last: Option<String> = None;
    loop {
      match self.tries_to_act(at, plan, limit).await? {
        Tried::Done => return Ok(()),
        Tried::PersonCame => {}
        Tried::TooLate => {
          return Err(match last {
            Some(why) => self.has_failed(at, &why).await,
            None => WhyNot::TooLate,
          });
        }
        Tried::NotYet(why) => {
          let since = *limit.since.get_or_insert_with(|| self.begins_to_wait());
          let left = self.left_of(limit.within, since);
          if left.is_zero() {
            return Err(self.has_failed(at, &why).await);
          }
          last = Some(why);
          self.clock.after(AGAIN.min(left)).await;
        }
      }
    }
  }

  async fn tries_to_act(&mut self, at: &At, plan: &Plan, limit: &Limit) -> Result<Tried, WhyNot> {
    let At {
      page,
      hands,
      allowed_site,
      ..
    } = at;
    let free = self.has_it_for_itself(at, plan.takes).await;
    let _turn = hands.one_agent_at_a_time.lock().await;
    if !hands.is_still_free(free) {
      return Ok(Tried::PersonCame);
    }
    // One can go on from where nothing has come, as a person can.
    let is_left_as_it_is = plan.acts.leaves() && is_missing(&**page).is_some();
    if let Some(why) = is_not_there(at).filter(|_| !is_left_as_it_is || has_no_browser(&**page)) {
      return Err(why);
    }
    // Another agent can have had the page until now.
    if self.is_over(limit) {
      return Ok(Tried::TooLate);
    }
    let is_at = match is_left_as_it_is {
      true => page.address().get_untracked(),
      false => match page.reads(Reading::WhereItIs).await {
        Ok(read) => read.address,
        Err(why) => return self.not_done(at, why).await,
      },
    };
    if site_of(&is_at).as_ref() != Some(allowed_site) {
      return Err(elsewhere(at, &is_at));
    }
    let acting = hands.begins_to_act(free, &self.way);
    let within = match plan.within {
      Some(_) => limit
        .since
        .map_or(limit.within, |since| self.left_of(limit.within, since)),
      None => COMING,
    };
    let tried = self.tries_while_it_is_free(at, plan, free, (&is_at, within)).await;
    self.hears_what_happened(hands, allowed_site);
    drop(acting);
    tried
  }

  /// Also of a try after which it begins anew: what was refused there the page need not ask again.
  fn hears_what_happened(&mut self, hands: &Hands, site: &str) {
    for happened in hands.with_trace(|trace| trace.take_happened_at(site)) {
      let happened = told(hands, happened);
      if !self.happened.contains(&happened) {
        self.happened.push(happened);
      }
    }
  }

  async fn tries_while_it_is_free(
    &mut self,
    at: &At,
    plan: &Plan,
    free: Free,
    (is_at, within): (&str, Duration),
  ) -> Result<Tried, WhyNot> {
    let At { page, hands, .. } = at;
    let is_still_free = || hands.is_still_free(free);
    let found = match plan.aim.clone() {
      Some(aim) => page.finds(aim).await.map(Some),
      None => Ok(None),
    };
    // Why nothing was found can hold what the person has typed since.
    if !is_still_free() {
      return Ok(Tried::PersonCame);
    }
    let spot = match found {
      Ok(spot) => spot,
      Err(why) => return self.not_done(at, why).await,
    };
    if let Some(spot) = spot {
      let glides = hands.glides_to(spot.at);
      tokio::select! {
        () = self.clock.after(glides) => {}
        () = hands.is_free_no_more(free) => return Ok(Tried::PersonCame),
      }
    }
    if plan.takes != Takes::Nothing {
      // The page can have led it into a field since, such as one of a dialog that the person has opened.
      if self.would_take_it_from_the_person(at, plan.takes).await {
        return Ok(Tried::PersonCame);
      }
      if hands.has_the_focus_where_the_person_left_it()
        && is_missing(&**page).is_none()
        && let Err(why) = page.remembers_the_focus().await
      {
        return self.not_done(at, why).await;
      }
      if !hands.takes_the_focus_if_still_free(free) {
        return Ok(Tried::PersonCame);
      }
    }
    if let Some(at) = spot.map(|spot| spot.at).or(hands.mark_is_at()) {
      (plan.marks)(hands, at);
    }
    let acts = match plan.acts.of(spot, is_at) {
      Ok(acts) => acts,
      Err(why) => return Err(WhyNot::Failed(why.into())),
    };
    let sent_at = self.clock.passed();
    for act in acts {
      if !is_still_free() {
        return Ok(Tried::PersonCame);
      }
      match page.does(act).await {
        Ok(()) => {}
        Err(NotDone::Never(_)) if !is_still_free() => break,
        Err(why) => return self.not_done(at, why).await,
      }
    }
    if !is_still_free() {
      // The runner then does not say that the page is where it was.
      self.is_waiting(true, None);
      return Err(WhyNot::Unclear);
    }
    if plan.acts.leaves() {
      let passed = self.clock.passed().saturating_sub(sent_at);
      self.arrives(at, free, within.saturating_sub(passed)).await?;
    } else if let Err(NotDone::Never(why)) = page.comes_to_rest().await {
      return Err(WhyNot::Failed(why));
    }
    // Such as after a file, or a step within the page: then nothing else says that it is over.
    if is_still_free() && !page.loads().get_untracked() && is_missing(&**page).is_none() {
      hands.leads_the_page_no_more();
    }
    Ok(Tried::Done)
  }

  async fn arrives(&self, at: &At, free: Free, within: Duration) -> Result<(), WhyNot> {
    let mut over = pin!(self.clock.after(within));
    let still_comes = || at.page.loads().get_untracked() && at.hands.is_still_free(free);
    let mut has_come = false;
    loop {
      tokio::select! {
        biased;
        rests = at.page.comes_to_rest() => if let Err(NotDone::Never(why)) = rests {
          return Err(WhyNot::Failed(why));
        },
        () = &mut over => break,
      }
      // One that loads on and on, such as with a picture that never ends, is there all the same.
      if has_come || !still_comes() {
        return Ok(());
      }
      // Asked where it is, a page that is on its way says nothing before the next one is there.
      has_come = !at.hands.is_led();
      tokio::select! {
        () = self.clock.after(AGAIN) => {}
        () = &mut over => break,
      }
    }
    match still_comes() && at.hands.is_led() {
      true => Err(WhyNot::Failed(words::STILL_ON_ITS_WAY.into())),
      false => Ok(()),
    }
  }

  async fn not_done(&mut self, at: &At, why: NotDone) -> Result<Tried, WhyNot> {
    match why {
      NotDone::ByPerson => {
        at.hands.is_touched();
        Ok(Tried::PersonCame)
      }
      NotDone::NotYet(why) => Ok(Tried::NotYet(why)),
      NotDone::Never(why) => Err(self.has_failed(at, &why).await),
    }
  }

  fn now(&self, at: &At, read: &Read) -> PageNow {
    page_now(at.number, &at.hands, &at.allowed_site, read)
  }

  /// The page is the person's until the call is given up, so this ends only if the page does.
  async fn asks(&mut self, at: &At, words: &str) -> PageAnswer {
    let address = at.page.address().get_untracked();
    if !at.hands.is_shared_at(&address) {
      return Err(WhyNot::OnlyTheirs);
    }
    if site_of(&address).is_some_and(|site| site != at.allowed_site) {
      return Err(elsewhere(at, &address));
    }
    let asks = Asks {
      call: self.call,
      agent: self.who.agent.as_str().into(),
      words: words.into(),
    };
    let mut changes = at.hands.changes();
    while !at.hands.asks_unless_another_does(asks.clone()) {
      // The runner would take it for the words being there if it were told that this waits.
      let _ = changes.changed().await;
    }
    self.is_waiting(true, None);
    while !self.shows_where_it_asks(at) {
      self.clock.after(REST).await;
    }
    std::future::pending().await
  }

  fn lists(&self) -> PageAnswer {
    let Some(pages) = self.pages.upgrade().map(Pages) else {
      return Err(WhyNot::NoPages);
    };
    if !pages.lets_agents_in() {
      return Err(WhyNot::NoPages);
    }
    let all = pages
      .shared_from_the_oldest_in(self.chat)
      .into_iter()
      .map(|(number, page)| {
        let hands = page.hands();
        let address = page.address().get_untracked();
        let site = site_of(&address).unwrap_or_default();
        let read = Read {
          address,
          title: page.title().get_untracked(),
          what: What::Nothing,
        };
        let now = PageNow {
          problems: Vec::new(),
          ..page_now(number, hands, &site, &read)
        };
        match hands.is_in_hand() {
          true => PageNow {
            title: String::new(),
            ..now
          },
          false => now,
        }
      });
    Ok(Said::Pages(all.collect()))
  }

  async fn shows(&mut self, address: Url) -> PageAnswer {
    let address = reachable(address);
    let opened = {
      let Some(pages) = self.pages.upgrade().map(Pages) else {
        return Err(WhyNot::NoPages);
      };
      if !pages.lets_agents_in() {
        return Err(WhyNot::NoPages);
      }
      if !is_web(&address) {
        return Err(WhyNot::Failed(words::ONLY_WEB.into()));
      }
      pages.opens_for_an_agent(self.chat, &address)
    };
    let Some(opened) = opened else {
      return Err(WhyNot::Failed(words::missing(Missing::NoBrowser, "")));
    };
    let page = opened.page().clone();
    let hands = page.hands().clone();
    let site = address.origin().ascii_serialization();
    let using = self.uses(&hands);
    let acting = hands.is_free().map(|free| hands.begins_to_act(free, &self.way));
    loop {
      let _ = page.comes_to_rest().await;
      if let Some(why) = is_missing(&*page) {
        return Err(WhyNot::Failed(why));
      }
      match page.reads(Reading::WhereItIs).await {
        Ok(read) if site_of(&read.address).is_some() => break,
        Err(NotDone::Never(why)) => return Err(WhyNot::Failed(why)),
        _ => self.clock.after(AGAIN).await,
      }
    }
    let number = {
      let Some(pages) = self.pages.upgrade().map(Pages) else {
        return Err(WhyNot::NoPages);
      };
      pages.shows_that_of_an_agent(opened)
    };
    self.hears_what_happened(&hands, &site);
    drop(acting);
    let at = At {
      number,
      page,
      hands,
      allowed_site: site,
    };
    let answer = tokio::select! {
      biased;
      now = self.is_there(&at) => Ok(Said::Done(PageNow { happened: std::mem::take(&mut self.happened), ..now })),
      why = at.hands.is_over() => Err(why),
    };
    drop(using);
    answer
  }

  async fn is_there(&mut self, at: &At) -> PageNow {
    self.has_it_for_itself(at, Takes::Nothing).await;
    self.now(at, &where_it_is(at).await)
  }
}

fn told_address(hands: &Hands, address: &str) -> String {
  let without_name = Url::parse(address).map(|mut url| {
    // These fail only for an address that can hold none.
    let _ = (url.set_username(""), url.set_password(None));
    url.to_string()
  });
  match without_name {
    Ok(address) => hands.secrets.hide_in_address(&address),
    Err(_) => EMPTY.to_owned(),
  }
}

fn told(hands: &Hands, Happened { site, what }: Happened) -> Happened {
  let url = |url: Url| match url.cannot_be_a_base() {
    // Of one such as `mailto:` nothing can be taken apart.
    true => Url::parse(&hands.secrets.hide(url.as_str())).unwrap_or(url),
    false => told_url(hands, url.as_str()),
  };
  let what = match what {
    Refused::Dialog(words) => Refused::Dialog(hands.secrets.hide(&words)),
    Refused::Window(address) => Refused::Window(url(address)),
    Refused::Download(address) => Refused::Download(url(address)),
    Refused::Program(address) => Refused::Program(url(address)),
    what @ (Refused::File | Refused::Site(_)) => what,
  };
  Happened { site, what }
}

fn told_url(hands: &Hands, address: &str) -> Url {
  let told = Url::parse(&told_address(hands, address));
  told.unwrap_or_else(|_| Url::parse(EMPTY).expect("it is an address"))
}

fn page_now(number: u64, hands: &Hands, allowed: &str, read: &Read) -> PageNow {
  let site = site_of(&read.address).unwrap_or_default();
  let hide = |text: &str| hands.secrets.hide(text);
  let (by_way_of, problems) =
    hands.with_trace(|trace| (trace.take_way_between(allowed, &site), trace.problems_at(allowed)));
  let is_allowed = site == allowed && !site.is_empty();
  let problems = problems.into_iter().filter(|_| is_allowed).map(|mut problem| {
    problem.text = hide(&problem.text);
    problem
  });
  PageNow {
    number,
    address: told_url(hands, &read.address),
    title: if is_allowed { hide(&read.title) } else { String::new() },
    let_in: hands.is_let_in(),
    by_way_of,
    problems: problems.collect(),
    happened: Vec::new(),
  }
}

fn elsewhere(at: &At, address: &str) -> WhyNot {
  let site = site_of(address).unwrap_or_default();
  WhyNot::Elsewhere {
    address: told_url(&at.hands, address),
    by_way_of: at
      .hands
      .with_trace(|trace| trace.take_way_between(&at.allowed_site, &site)),
    left: None,
  }
}

async fn where_it_is(at: &At) -> Read {
  let read = match is_missing(&*at.page) {
    Some(_) => None,
    None => at.page.reads(Reading::WhereItIs).await.ok(),
  };
  read.unwrap_or_else(|| Read {
    address: at.page.address().get_untracked(),
    title: String::new(),
    what: What::Nothing,
  })
}

fn is_not_there(at: &At) -> Option<WhyNot> {
  let why = is_missing(&*at.page)?;
  let address = at.page.address().get_untracked();
  Some(match site_of(&address).as_ref() == Some(&at.allowed_site) {
    true => WhyNot::Failed(why),
    false => elsewhere(at, &address),
  })
}

fn has_no_browser(page: &dyn Page) -> bool {
  let is_so = |stands: &Stands| {
    matches!(
      stands,
      Stands::Missing(Missing::NoBrowser) | Stands::Covered(Missing::NoBrowser)
    )
  };
  page.stands().with_untracked(is_so)
}

fn is_missing(page: &dyn Page) -> Option<String> {
  let missing = match page.stands().get_untracked() {
    Stands::Missing(missing) | Stands::Covered(missing) => missing,
    Stands::Stuck => return Some(words::NO_ANSWER.into()),
    Stands::Shown => return None,
  };
  let site = site_of(&page.address().get_untracked()).unwrap_or_default();
  Some(words::missing(missing, &site))
}
