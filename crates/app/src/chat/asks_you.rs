use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::{ChatId, Reply};
use simpleharness_link::mail::SuggestedChat;
use simpleharness_link::messages::Ask;
use simpleharness_link::told::Told;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::mail::{Asks, AsksYou, Press};

use crate::chat::title::TitleNow;
use crate::desk::Desk;
use crate::known::OpenChat;
use crate::story::Key;

#[derive(Clone, PartialEq)]
pub enum About {
  GoesOn { with: ChatId, title: String },
  NewChat(SuggestedChat),
}

#[derive(Clone, PartialEq)]
pub struct AsksYouLineProps {
  pub chat: OpenChat,
  pub question: u64,
  pub about: About,
}

#[derive(Clone, Default)]
struct Answer {
  /// It stays when the runner has taken it: the news that the question is gone can come later.
  press: Option<Press>,
  refused: Option<Told>,
}

pub struct AsksYouLine {
  desk: Desk,
  answer: Signal<Answer>,
  title: TitleNow,
  element: ElementRef,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
}

impl Component for AsksYouLine {
  type Props = AsksYouLineProps;

  fn create(ctx: &mut Ctx) -> Self {
    let AsksYouLineProps { chat, question, about } = ctx.props::<AsksYouLineProps>().clone();
    let (desk, is_new_chat) = (Desk::of(ctx), matches!(about, About::NewChat(_)));
    let answer = chat.own::<Answer>(Key::Entry(question));
    let on_press = {
      let (desk, answer) = (desk.clone(), answer.clone());
      Arc::new(move |press| {
        let reply = match (press, is_new_chat) {
          (press, false) => Reply::GoesOn(press == Press::Yes),
          (Press::Yes, true) => Reply::NewChat(None),
          (Press::NotNow, true) => Reply::Dropped,
        };
        answers(&desk, &chat, question, &answer, (press, reply));
      })
    };
    Self {
      desk,
      answer,
      title: TitleNow::default(),
      element: ElementRef::new(),
      on_press,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let AsksYouLineProps { question, about, .. } = ctx.props::<AsksYouLineProps>().clone();
    let (known, words) = (&self.desk.known, Words::of(ctx));
    let asks = match about {
      About::GoesOn { with, title } => {
        let title = self.title.get(known, with).unwrap_or(title);
        Asks::GoesOn {
          with: match title.is_empty() {
            true => words.t("words.new_chat"),
            false => title.into(),
          },
        }
      }
      About::NewChat(SuggestedChat { name, brief, by, mode }) => {
        let settings = known.settings().get();
        let account = settings
          .account(&by.account)
          .map(|account| account.name.as_str().into());
        let with = [Some(by.agent.as_str().into()), account, Some(words.mode(mode))];
        Asks::NewChat {
          name: name.into(),
          brief: brief.into(),
          with: with.into_iter().flatten().collect(),
        }
      }
    };
    let Answer { press, refused } = self.answer.get();
    let card = AsksYou {
      id: format!("asks-{question}").into(),
      asks,
      can_be_answered: !known.is_away(),
      answering: press,
      refused: refused.map(|told| words.told(&told)),
      on_press: self.on_press.clone(),
    };
    Column::new()
      .width(Dimension::Pct(100.0))
      .ref_element(self.element.clone())
      .child(Element::from(card))
  }

  fn on_unmounted(&self) {
    let has_focus = self.element.focus_visible_within_signal().get_untracked();
    if has_focus && self.answer.with_untracked(|answer| answer.press.is_some()) {
      self.desk.places.to_message_box();
    }
  }
}

fn answers(desk: &Desk, chat: &OpenChat, question: u64, answer: &Signal<Answer>, (press, reply): (Press, Reply)) {
  if answer.with_untracked(|answer| answer.press.is_some()) {
    return;
  }
  let Some(chat) = chat.number.get_untracked() else {
    return;
  };
  answer.set(Answer {
    press: Some(press),
    refused: None,
  });
  let (known, answer) = (desk.known.clone(), answer.clone());
  desk.spawn(async move {
    if let Err(refusal) = known.ask(Ask::Answer { chat, question, reply }).await {
      answer.set(Answer {
        press: None,
        refused: Some(refusal.told),
      });
    }
  });
}
