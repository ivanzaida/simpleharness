mod changes;
pub mod changing;
pub mod editing;
pub mod just_put;
pub mod sent;

use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::{Now, Question};
use simpleharness_link::messages::Shown;
use simpleharness_link::settings::{AgentKind, deepseek};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::message_box::{self as drawn, Edits, Press, Slash, State, add_account};
use simpleharness_ui::signals::set;

use self::changes::{ChangesLine, ChangesLineProps};
use crate::chat::agent_menu::{AgentMenu, AgentMenuProps};
use crate::chat::attached::queue::{Message, Queue};
use crate::chat::attached::{Attaching, Pictures};
use crate::chat::going_back::brings_back_the_words;
use crate::chat::models::choice::listed;
use crate::chat::naming::Naming;
use crate::chat::slash::{self, OfChat, has_begun};
use crate::desk::Desk;
use crate::known::{self, OpenChat, Opening};
use crate::place::{Page, Place};
use crate::story::Says;

const ID: &str = "message";

#[derive(Clone, PartialEq)]
pub struct MessageBoxProps {
  pub chat: OpenChat,
}

pub struct MessageBox {
  desk: Desk,
  chat: OpenChat,
  pictures: Pictures,
  naming: Arc<Naming>,
  agent: Arc<dyn Fn(&mut Ctx) -> Element + Send + Sync>,
  on_press: Arc<dyn Fn(Press) + Send + Sync>,
  /// Who sums up the chat just now. That is no turn, so `answers` does not name it.
  sums_up: Memo<Option<String>>,
}

impl Component for MessageBox {
  type Props = MessageBoxProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<MessageBoxProps>().chat.clone());
    let add = AddAccount::default();
    let agent = {
      let (desk, chat, add) = (desk.clone(), chat.clone(), add.clone());
      Arc::new(move |ctx: &mut Ctx| who_answers(ctx, &desk, &chat, &add))
    };
    let naming = Arc::new(Naming::new(desk.clone(), chat.clone()));
    ctx.provide(Slash(Arc::new(OfChat::new(&desk, &chat, Words::of(ctx)))));
    ctx.on_effect(slash::knows_what_is_written(&desk, &chat));
    let sums_up = {
      let lines = chat.lines.clone();
      ctx.memo(move || {
        lines.with(|lines| match &lines.last()?.says {
          Says::Compacts(compacts) if compacts.became.is_none() => Some(compacts.by.agent.clone()),
          _ => None,
        })
      })
    };
    let on_press = {
      let (words, focus, naming) = (Words::of(ctx), ctx.focus_handle(), naming.clone());
      let attaching = Attaching {
        desk: desk.clone(),
        chat: chat.clone(),
      };
      Arc::new(move |press| match press {
        Press::Send if just_put::is_just_put(&attaching.desk, &attaching.chat) => {}
        Press::Send => sent::send(&attaching.desk, &attaching.chat, None),
        Press::SendLater(when) => sent::send(&attaching.desk, &attaching.chat, Some(when)),
        Press::SendWithoutAccount => {
          set(&add.is_needed, true);
          focus.focus(&add.button);
        }
        Press::Stop | Press::TakeBack => sent::stop(&attaching.chat),
        Press::Attach => attaching.chosen(&words),
        Press::Pasted(picture) => attaching.pasted(picture),
        Press::Files(files) => attaching.files(files),
        Press::StopsEditing => editing::ends(&attaching.desk, &attaching.chat),
        Press::ChangesLast => changing::changes_the_last(&attaching.desk, &attaching.chat),
        Press::LooksFor(letters) => naming.looks_for(letters),
      })
    };
    ctx.on_effect(editing::outlives_its_message(&chat));
    ctx.on_effect(brings_back_the_words(&desk, &chat));
    Self {
      pictures: Pictures::new(desk.clone(), chat.clone()),
      desk,
      chat,
      naming,
      agent,
      on_press,
      sums_up,
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let (chat, words, works) = (&self.chat, Words::of(ctx), self.works());
    let edits = chat.editing.with(|editing| {
      let editing = editing.as_ref()?;
      Some(match &editing.what {
        known::Edits::Earlier { .. } => Edits::Earlier,
        known::Edits::Waiting { .. } => Edits::Waiting,
        known::Edits::Planned { times, .. } => Edits::Planned(times.clone()),
      })
    });
    let state = self.state(works && edits == Some(Edits::Earlier));
    let draft = chat.in_box();
    let pictures = self.pictures.drawn(&words, &draft);
    let message = drawn::MessageBox {
      id: ID.into(),
      edits,
      text: draft.text,
      hint: self.hint(&words, works).to_string(),
      sees_no_pictures: !pictures.is_empty() && state != State::NotYet && self.sees_no_pictures(),
      pictures,
      state,
      agent_works: works,
      focus: self.desk.places.message_box().clone(),
      names_files: chat.project.with(Option::is_some),
      names: self.naming.names.clone(),
      agent: self.agent.clone(),
      on_press: self.on_press.clone(),
    };
    let changes = ChangesLineProps { chat: chat.clone() };
    Column::new()
      .width(Dimension::Pct(100.0))
      .flex_shrink(1.0)
      .child(ctx.mount_keyed::<ChangesLine>("changes", changes))
      .child(Element::from(message))
  }
}

impl MessageBox {
  fn works(&self) -> bool {
    if self.desk.known.is_away() {
      return false;
    }
    let chat = &self.chat;
    let has_asked = || chat.asked.with(|asked| !asked.is_empty());
    let works = |listed: &Arc<Shown>| listed.chat.now != Now::Idle;
    has_asked()
      || chat.listed.get().as_ref().is_some_and(works)
      || Queue::of(chat).with(Queue::message) == Message::Taken
  }

  /// An earlier message cannot take the place of what an agent answers just now.
  fn state(&self, has_to_wait: bool) -> State {
    let chat = &self.chat;
    if chat.sending.get() || Queue::of(chat).with(Queue::message) == Message::OnItsWay {
      State::OnItsWay
    } else if self.desk.known.is_away() {
      State::CannotSend
    } else if has_to_wait {
      State::NotYet
    } else if self.desk.known.has_no_account() {
      State::NoAccount
    } else if chat.goes_with().is_none() {
      State::CannotSend
    } else if self.is_known_who_answers() {
      State::Ready
    } else if chat.opening.get() == Opening::Reading {
      State::NotYet
    } else {
      State::CannotSend
    }
  }

  /// Until the chat has been read, `goes_with` names the account that its project begins with, whoever has answered last.
  fn is_known_who_answers(&self) -> bool {
    let chat = &self.chat;
    let (is_chosen, has_answered) = (chat.chosen.with(Option::is_some), chat.answers.with(Option::is_some));
    is_chosen || has_answered || chat.opening.get() == Opening::There
  }

  fn hint(&self, words: &Words, works: bool) -> Arc<str> {
    let chat = &self.chat;
    if !works {
      let has_begun = chat.listed.get().is_some_and(|listed| has_begun(&listed));
      return words.t(if has_begun {
        "message_box.follow_up"
      } else {
        "message_box.describe"
      });
    }
    let waits = match chat.asked.get().first().map(|asked| &asked.question) {
      Some(Question::Choices(_)) => return words.t("message_box.answer_above"),
      Some(Question::Approval(_) | Question::Plan(_) | Question::InPage(_)) => true,
      None => false,
    };
    let answers = || chat.answers.with(|by| by.as_ref().map(|by| by.agent.clone()));
    // Unknown only until the chat has been read.
    let Some(agent) = self.sums_up.get().or_else(answers) else {
      return Arc::default();
    };
    let agent = [("agent", agent)];
    match waits {
      true => words.t_args("message_box.waits", agent),
      false => words.t_args("message_box.works", agent),
    }
  }

  fn sees_no_pictures(&self) -> bool {
    let known = &self.desk.known;
    let (settings, with) = (known.settings().get(), self.chat.goes_with());
    let account = with.as_ref().and_then(|with| settings.account(&with.account));
    let (Some(with), Some(account)) = (&with, account) else {
      return false;
    };
    let models = listed(known, &account.id).unwrap_or_default();
    let model = with.model.as_ref().or(account.model.as_ref());
    let model = match model {
      Some(model) => models.iter().find(|listed| listed.id == *model),
      None => models.first(),
    };
    match (model.and_then(|model| model.sees_pictures), &account.agent) {
      (Some(sees_pictures), _) => !sees_pictures,
      // Its `images` is false for every model, and is not meant so.
      (None, agent) if agent.name() == deepseek().name() => false,
      (None, AgentKind::Api { images, .. }) => !images,
      (None, AgentKind::ClaudeCode { .. } | AgentKind::Codex { .. }) => false,
    }
  }
}

#[derive(Clone)]
struct AddAccount {
  button: ElementRef,
  is_needed: Signal<bool>,
}

impl Default for AddAccount {
  fn default() -> Self {
    Self {
      button: ElementRef::new(),
      is_needed: Signal::new(false),
    }
  }
}

fn who_answers(ctx: &mut Ctx, desk: &Desk, chat: &OpenChat, add: &AddAccount) -> Element {
  if desk.known.has_no_account() {
    let places = desk.places.clone();
    return add_account(ctx, add.is_needed.get())
      .id("message-add-account")
      .ref_element(add.button.clone())
      .on_click(move |_| places.go(Place::Settings(Page::Agents)))
      .mount(ctx);
  }
  ctx.mount_keyed::<AgentMenu>("agent-menu", AgentMenuProps { chat: chat.clone() })
}
