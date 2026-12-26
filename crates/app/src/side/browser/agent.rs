use std::mem::replace;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Stack};
use lurq::core::{ElementRef, Ref};
use lurq::node::Element;
use simpleharness_link::chat::{Question, Reply as Answered};
use simpleharness_link::messages::Ask;
use simpleharness_ui::browser::{AgentAsks, AgentRow, Answer, At, InUse, Reply, Uses};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::marks::{Corners, Frame, Line};
use simpleharness_ui::signals::until;
use simpleharness_ui::words::site;
use tokio::time::timeout;
use url::Url;

use super::{ALL, OfChatProps, OnePage, PageProps};
use crate::desk::Desk;
use crate::known::{OpenChat, lock};
use crate::place::Pane;
use crate::story::Asked;
use crate::web::Page;
use crate::web::pages::SignInLasts;

/// The words can be in the page before the chat has heard that it is asked.
const HEARS_OF_IT: Duration = Duration::from_secs(10);

#[derive(Clone, Copy, PartialEq, Eq)]
enum Has {
  Nothing,
  Row,
  Question,
}

/// By itself, because it renders with whatever the agent does.
pub(super) struct OfAgent {
  desk: Desk,
  place: ElementRef,
  has: Mutex<Has>,
  on_press: Arc<dyn Fn() + Send + Sync>,
  on_reply: Arc<dyn Fn(Reply) + Send + Sync>,
}

impl Component for OfAgent {
  type Props = OnePage;

  fn create(ctx: &mut Ctx) -> Self {
    let own = Desk::of(ctx);
    let desk = own.clone();
    let OnePage { page, of_chat, .. } = ctx.props::<OnePage>().clone();
    let hands = page.map(|page| page.hands().clone());
    let on_press = {
      let hands = hands.clone();
      move || {
        if let Some(hands) = &hands {
          hands.takes_over(!hands.is_taken_over());
        }
      }
    };
    let on_reply = move |reply| {
      let asks = hands.as_ref().and_then(|hands| hands.shown().asks.get_untracked());
      if let Some(asks) = asks {
        answers(&desk, &of_chat.chat, asks.call, reply == Reply::Done);
        // The button that had the focus goes.
        desk.places.to_message_box();
      }
    };
    Self {
      desk: own,
      place: ElementRef::new(),
      has: Mutex::new(Has::Nothing),
      on_press: Arc::new(on_press),
      on_reply: Arc::new(on_reply),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let OnePage {
      page, lasts, of_chat, ..
    } = ctx.props::<OnePage>().clone();
    let around_last_stop = of_chat.of.keyboard().last_stop_of_agent().clone();
    let place = Column::new().width(ALL).ref_element(self.place.clone());
    let Some(page) = page else { return place };
    let shown = page.hands().shown();
    let (asks, agent) = (shown.asks.get(), shown.agent.get());
    self.gives_the_focus_on(match (&asks, &agent) {
      (Some(_), _) => Has::Question,
      (_, Some(_)) => Has::Row,
      _ => Has::Nothing,
    });
    if let Some(asks) = asks {
      let address = Url::parse(&page.address().get()).ok();
      let site = address.as_ref().map(site).unwrap_or_default();
      let note = match lasts {
        SignInLasts::WithPage => "browser.asks.ends_with_page",
        SignInLasts::ForProject => "browser.asks.kept_for_project",
        SignInLasts::ForYou => "browser.asks.kept_for_you",
      };
      let note = Words::of(ctx).t_args(note, [("site", &*site), ("agent", &*asks.agent)]);
      return place.child(Element::from(AgentAsks {
        around_last_stop,
        agent: asks.agent,
        words: asks.words,
        note,
        on_press: self.on_reply.clone(),
      }));
    }
    let row = agent.map(|agent| AgentRow {
      around_last_stop,
      agent,
      at: shown.at.get(),
      on_press: self.on_press.clone(),
    });
    place.with_children(row.map(Element::from))
  }
}

impl OfAgent {
  /// Without it the next Tab would go into the page, which keeps all keys, and past the question that has just come.
  fn gives_the_focus_on(&self, has: Has) {
    if replace(&mut *lock(&self.has), has) != has && self.place.focus_visible_within() {
      self.desk.places.to_message_box();
    }
  }
}

fn answers(desk: &Desk, chat: &OpenChat, call: u64, done: bool) {
  let Some(number) = chat.number.get_untracked() else {
    return;
  };
  let (known, asked) = (desk.known.clone(), chat.asked.clone());
  let is_it = move |asked: &Arc<Asked>| matches!(&asked.question, Question::InPage(asked) if asked.call == call);
  desk.runtime().spawn(async move {
    let is_asked = until(&asked, move |asked| asked.iter().any(is_it));
    if timeout(HEARS_OF_IT, is_asked).await.is_err() {
      return;
    }
    let question = asked.with_untracked(|asked| asked.iter().find(|asked| is_it(asked)).map(|asked| asked.number));
    if let Some(question) = question {
      // Whoever refuses it does not ask any more either.
      let reply = Answered::InPage { done };
      let _ = known
        .ask(Ask::Answer {
          chat: number,
          question,
          reply,
        })
        .await;
    }
  });
}

pub(super) struct OverPage;

impl Component for OverPage {
  type Props = PageProps;

  fn create(_: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let PageProps(page) = ctx.props::<PageProps>().clone();
    let shown = page.hands().shown();
    let (agent, at, asks) = (shown.agent.get(), shown.at.get(), shown.asks.with(Option::is_some));
    let over = Stack::new().absolute(0.0, 0.0, ALL, ALL).pointer_events_none();
    let Some(agent) = agent.filter(|_| at != At::Out && !asks) else {
      return over;
    };
    let frame = Frame {
      agent,
      corners: Corners::Pane,
      line: Line::Thin,
      is_faint: at != At::Works,
    };
    let points = ctx.mount_keyed::<Points>("points", PageProps(page));
    over.child(Element::from(frame)).child(points)
  }
}

/// By itself, because it renders with each step of the cursor.
struct Points {
  page: Arc<dyn Page>,
}

impl Component for Points {
  type Props = PageProps;

  fn create(ctx: &mut Ctx) -> Self {
    let PageProps(page) = ctx.props::<PageProps>().clone();
    Self { page }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let hands = self.page.hands();
    hands.has_marks(true, ctx.reduced_motion());
    let cursor = hands.shown().cursor.get().map(Element::from);
    Stack::new().size(ALL, ALL).with_children(cursor)
  }

  fn on_unmounted(&self) {
    self.page.hands().has_marks(false, false);
  }
}

pub(super) struct AsksToClose {
  has_focus: Arc<AtomicBool>,
  led: Ref<u64>,
  on_press: Arc<dyn Fn(Answer) + Send + Sync>,
}

impl Component for AsksToClose {
  type Props = OfChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, OfChatProps { chat, of }) = (Desk::of(ctx), ctx.props::<OfChatProps>().clone());
    let has_focus = Arc::new(AtomicBool::new(false));
    let (closing, places, had_focus) = (of.closing().clone(), desk.places.clone(), has_focus.clone());
    ctx.on_effect(move || {
      // It can go without an answer, for the turn can end, and somebody can write elsewhere at that moment.
      if closing.with(Option::is_none) && had_focus.load(Ordering::Relaxed) {
        places.to_message_box();
      }
    });
    let on_press = move |answer| match answer {
      Answer::Keep => desk.pages.keeps_open(&chat),
      Answer::Close => {
        if desk
          .pages
          .closes_anyway(&chat)
          .is_some_and(|closing| closing.closes_pane)
        {
          desk.side.close(&Pane::Browser);
        }
      }
    };
    Self {
      has_focus,
      led: ctx.create_ref(0),
      on_press: Arc::new(on_press),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let of = ctx.props::<OfChatProps>().of.clone();
    if of.keyboard().is_led_to_the_page() {
      self.led.set(self.led.get() + 1);
    }
    let used = of.are_to_be_closed();
    let uses = match &*used {
      [] => return Element::from(Column::new().absolute_position(0.0, 0.0)),
      [one] => {
        let agent = one.hands().and_then(|hands| hands.shown().agent.get());
        Uses::Agent(agent.unwrap_or_default())
      }
      _ => Uses::Several,
    };
    let asks = InUse {
      uses,
      asks_for_focus: self.led.get(),
      on_press: self.on_press.clone(),
    };
    let has_focus = |has| {
      let own = self.has_focus.clone();
      move || own.store(has, Ordering::Relaxed)
    };
    Stack::new()
      .absolute(0.0, 0.0, ALL, ALL)
      .on_focus(has_focus(true))
      .on_blur(has_focus(false))
      .child(Element::from(asks))
      .into()
  }
}
