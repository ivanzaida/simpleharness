mod changes;
pub mod changing;
pub mod editing;
pub mod in_turn;
pub mod just_put;
pub mod sent;
pub mod through;

use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Interval, Timeout};
use lurq::components::Column;
use lurq::core::{ElementRef, Memo, Signal};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::chat::{Now, Question, SuggestionStage};
use simpleharness_link::goal::{self, Goal};
use simpleharness_link::messages::Shown;
use simpleharness_link::settings::{AgentKind, deepseek};
use simpleharness_link::visible::written_out;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::message_box::{self as drawn, Edits, Press, Slash, State, add_account};
use simpleharness_ui::signals::set;

use self::changes::{ChangesLine, ChangesLineProps};
use self::through::Way;
use crate::chat::agent_menu::{AgentMenu, AgentMenuProps};
use crate::chat::asking::{asked_by, first, first_in_a_page, name_of};
use crate::chat::attached::queue::{Message, Queue, is_on_its_way};
use crate::chat::attached::{Attaching, Pictures};
use crate::chat::going_back::brings_back_the_words;
use crate::chat::making::is_made_a_worktree;
use crate::chat::models::choice::listed;
use crate::chat::naming::Naming;
use crate::chat::slash::{self, OfChat, has_begun};
use crate::desk::Desk;
use crate::known::{self, OpenChat, Opening};
use crate::place::{Page, Place};
use crate::story::{Helper, HelperIsAt, Line, Says, last_turn_is_over};

const ID: &str = "message";
/// Nothing tells that an input method has given up its word.
const LOOKS_AGAIN: Duration = Duration::from_millis(50);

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
  agent_that_sums_up: Memo<Option<String>>,
  helpers_that_work_on: Memo<Option<usize>>,
  is_turn_open: Memo<bool>,
  works_between_turns: Memo<bool>,
  command_that_runs: Memo<Option<String>>,
  is_suggesting: Memo<bool>,
  between_inputs: Timeout,
  until_a_word_is_written: Interval,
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
    ctx.provide(sent::typed_since(&chat));
    ctx.on_effect(slash::knows_what_is_written(&desk, &chat));
    let agent_that_sums_up = {
      let lines = chat.lines.clone();
      ctx.memo(move || {
        lines.with(|lines| {
          let last = lines.iter().rev().find(|line| match &line.says {
            Says::Agent { .. } => true,
            Says::Compacts(compacts) => !compacts.in_turn,
            _ => false,
          })?;
          match &last.says {
            Says::Compacts(compacts) if compacts.end.is_none() => Some(compacts.by.agent.clone()),
            _ => None,
          }
        })
      })
    };
    let helpers_that_work_on = {
      let chat = chat.clone();
      ctx.memo(move || {
        let is_over = chat.lines.with(|lines| last_turn_is_over(lines));
        let at_work = |helper: &&Arc<Helper>| !helper.is_over() && helper.is_at != HelperIsAt::Place;
        let many = chat.helpers.with(|helpers| helpers.iter().filter(at_work).count());
        (is_over && many > 0).then_some(many)
      })
    };
    let is_turn_open = {
      let chat = chat.clone();
      ctx.memo(move || !chat.lines.with(|lines| last_turn_is_over(lines)))
    };
    let works_between_turns = {
      let chat = chat.clone();
      ctx.memo(move || {
        let is_running = |line: &Arc<Line>| matches!(&line.says, Says::Script(run) if run.end.is_none());
        let runs_a_script = chat.lines.with(|lines| lines.iter().any(is_running));
        let has_helpers = chat.helpers.with(|all| all.iter().any(|helper| !helper.is_over()));
        let goes_on = |goal: &Arc<Goal>| matches!(goal.state, goal::State::AtWork | goal::State::Checking);
        let has_goal = chat.goal.with(|goal| goal.as_ref().is_some_and(goes_on));
        runs_a_script || has_helpers || has_goal
      })
    };
    let command_that_runs = {
      let lines = chat.lines.clone();
      ctx.memo(move || {
        lines.with(|lines| {
          lines.iter().rev().find_map(|line| match &line.says {
            Says::Script(run) if run.began.is_some() && run.end.is_none() => Some(run.script.name.clone()),
            _ => None,
          })
        })
      })
    };
    let is_suggesting = {
      let settings = desk.known.settings().clone();
      ctx.memo(move || settings.with(|settings| settings.general.suggest_next))
    };
    let on_press = {
      let (words, focus, naming) = (Words::of(ctx), ctx.focus_handle(), naming.clone());
      let attaching = Attaching {
        desk: desk.clone(),
        chat: chat.clone(),
      };
      Arc::new(move |press| match press {
        _ if is_on_its_way(&attaching.chat) && !goes_beside_a_picture(&press) => {}
        Press::Send | Press::Steer if just_put::is_just_put(&attaching.desk, &attaching.chat) => {}
        Press::Send | Press::Steer => sent::send(&attaching.desk, &attaching.chat, None, press == Press::Steer),
        Press::SendLater(when) => sent::send(&attaching.desk, &attaching.chat, Some(when), false),
        Press::SendWithoutAccount => {
          set(&add.is_needed, true);
          focus.focus(&add.button);
        }
        Press::Stop | Press::TakeBack => sent::stop(&attaching.chat),
        Press::Attach => attaching.chosen(&words),
        Press::Pasted(picture) => attaching.pasted(picture),
        Press::Files(files) => attaching.files(files),
        Press::StopsEditing => editing::ends(&attaching.desk, &attaching.chat),
        Press::GoesBack(caret) => through::goes(&attaching.desk, &attaching.chat, Way::Back, caret),
        Press::GoesForward(caret) => through::goes(&attaching.desk, &attaching.chat, Way::Forward, caret),
        Press::DoesNotSend => editing::takes_back(&attaching.desk, &attaching.chat),
        Press::SendWaiting if just_put::is_just_put(&attaching.desk, &attaching.chat) => {}
        Press::SendWaiting => attaching.chat.send_first(),
        Press::LooksFor(letters) => naming.looks_for(letters),
      })
    };
    ctx.on_effect(editing::outlives_its_message(&chat));
    ctx.on_effect(through::goes_on(&desk, &chat));
    ctx.on_effect(brings_back_the_words(&desk, &chat));
    in_turn::box_opens(&chat);
    let between_inputs = {
      let chat = chat.clone();
      ctx.create_timeout(Duration::ZERO, move || in_turn::acts(&chat))
    };
    let until_a_word_is_written = {
      let chat = chat.clone();
      ctx.create_interval(LOOKS_AGAIN, move || in_turn::acts(&chat))
    };
    Self {
      pictures: Pictures::new(desk.clone(), chat.clone()),
      desk,
      chat,
      naming,
      agent,
      on_press,
      agent_that_sums_up,
      helpers_that_work_on,
      is_turn_open,
      works_between_turns,
      command_that_runs,
      is_suggesting,
      between_inputs,
      until_a_word_is_written,
    }
  }

  fn on_unmounted(&self) {
    in_turn::box_closes(&self.chat);
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    if in_turn::has_acts(&self.chat) {
      self.between_inputs.restart();
      self.until_a_word_is_written.start();
    } else {
      self.until_a_word_is_written.stop();
    }
    let (chat, words, works) = (&self.chat, Words::of(ctx), self.works());
    let edits = chat.editing.with(|editing| {
      let editing = editing.as_ref()?;
      Some(match &editing.what {
        known::Edits::Earlier { .. } => Edits::Earlier,
        known::Edits::Waiting { .. } => Edits::Waiting,
        known::Edits::Sent { .. } => Edits::Sent,
        known::Edits::Planned { held, .. } => Edits::Planned(held.with(|held| held.was.times.clone())),
      })
    });
    let awaits_the_runner = chat
      .editing
      .with(|editing| editing.as_ref().is_some_and(|editing| editing.awaits_the_runner()));
    let permission = chat
      .asked
      .with(|all| all.iter().any(|a| matches!(a.question, Question::ToRun(_))))
      && self.agent_that_sums_up.get().is_none()
      && chat.lines.with(|lines| last_turn_is_over(lines));
    let state =
      self.state(permission || awaits_the_runner || edits == Some(Edits::Earlier) && (works || self.is_in_a_turn()));
    let draft = chat.in_box();
    let pictures = self.pictures.drawn(&words, &draft);
    let message = drawn::MessageBox {
      id: ID.into(),
      delivery: self.delivery(works, &edits),
      edits,
      text: draft.text,
      hint: self.hint(&words, works).to_string(),
      suggestion: self.suggestion(),
      sees_no_pictures: !pictures.is_empty() && state != State::NotYet && self.sees_no_pictures(),
      pictures,
      state,
      agent_works: works && !permission,
      focus: self.desk.places.message_box().clone(),
      caret: chat.caret.clone(),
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

fn goes_beside_a_picture(press: &Press) -> bool {
  match press {
    Press::Attach | Press::Pasted(_) | Press::Files(_) | Press::LooksFor(_) => true,
    Press::Stop | Press::TakeBack => true,
    Press::Send | Press::Steer | Press::SendLater(_) | Press::SendWithoutAccount | Press::SendWaiting => false,
    Press::StopsEditing | Press::DoesNotSend | Press::GoesBack(_) | Press::GoesForward(_) => false,
  }
}

impl MessageBox {
  fn delivery(&self, works: bool, edits: &Option<Edits>) -> drawn::Delivery {
    let chat = &self.chat;
    let card_has_enter = first(&chat.asked.get()).is_some();
    let by = chat.answers.get();
    let active = by
      .as_ref()
      .filter(|_| works && !matches!(edits, Some(Edits::Planned(_) | Edits::Earlier)));
    let compacting = self.agent_that_sums_up.get();
    let can_steer = !card_has_enter
      && compacting.is_none()
      && chat.takes_messages.get()
      && active.is_some_and(|by| {
        chat
          .sends_with()
          .and_then(|with| with.fixed().begun(&self.desk.known.settings().get()))
          .as_ref()
          == Some(by.as_ref())
      });
    let unread = chat.editing.with(|edit| {
      matches!(edit.as_deref().map(|edit| &edit.what),
      Some(known::Edits::Waiting { row, .. }) if row.goes == simpleharness_link::chat::Goes::Unread)
    });
    drawn::Delivery {
      queue_after: active
        .filter(|_| !unread)
        .map(|by| compacting.unwrap_or_else(|| by.agent.clone())),
      can_steer,
      card_has_enter,
    }
  }

  fn works(&self) -> bool {
    if self.desk.known.is_away() {
      return false;
    }
    let chat = &self.chat;
    let asked = chat.asked.get();
    let has_asked = asked.iter().any(|asked| !asked.asks_to_go_on());
    // Whether two chats go on is also asked where nobody works.
    let works_beside_it =
      self.is_turn_open.get() || self.agent_that_sums_up.get().is_some() || self.works_between_turns.get();
    let works = |listed: &Arc<Shown>| match listed.chat.now {
      Now::Idle => false,
      Now::Waiting => asked.is_empty() || works_beside_it,
      Now::Working => true,
    };
    has_asked || chat.listed.get().as_ref().is_some_and(works) || Queue::of(chat).with(Queue::message) == Message::Taken
  }

  fn suggestion(&self) -> Option<Arc<str>> {
    let is_on = self.is_suggesting.get();
    self
      .chat
      .suggestion
      .with(|suggestion| match suggestion.as_ref()?.stage {
        SuggestionStage::Words(ref words) if is_on => Some(words.as_str().into()),
        _ => None,
      })
  }

  fn is_in_a_turn(&self) -> bool {
    self.chat.is_at_work() && self.is_turn_open.get()
  }

  /// An earlier message cannot take the place of what an agent answers just now.
  fn state(&self, has_to_wait: bool) -> State {
    let chat = &self.chat;
    if chat.sending.get() || Queue::of(chat).with(Queue::message) == Message::OnItsWay {
      State::OnItsWay
    } else if Queue::of(chat).with(|queue| queue.is_on_its_way(&chat.in_box())) {
      State::AwaitsPictures
    } else if self.desk.known.is_away() {
      State::CannotSend
    } else if has_to_wait {
      State::NotYet
    } else if self.desk.known.has_no_account() {
      State::NoAccount
    } else if chat.goes_with().is_none() {
      State::CannotSend
    } else if chat.is_known_who_answers() {
      State::Ready
    } else if chat.opening.get() == Opening::Reading {
      State::NotYet
    } else {
      State::CannotSend
    }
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
    let asked = chat.asked.with(|asked| first(asked).or_else(|| first_in_a_page(asked)));
    let waits = match &asked {
      Some(asked) if asked.who.script.is_some() => {
        let is_of_the_person = asked.who.agent.starts_with('/');
        if let (Question::ToRun(_), true) = (&asked.question, is_of_the_person) {
          let run = asked.who.script.as_ref().map(|s| s.run);
          let text = chat.lines.with_untracked(|lines| {
            lines.iter().rev().find_map(|line| match &line.says {
              Says::Script(start) if Some(start.script.run) == run => Some(start.text.as_str().into()),
              _ => None,
            })
          });
          return text.unwrap_or_else(|| asked.who.agent.as_str().into());
        }
        let called = asked_by(words, chat, &asked.who).filter(|_| !is_of_the_person);
        let waits = called.unwrap_or_else(|| asked.who.agent.clone());
        return words.t_args("message_box.waits", [("agent", waits)]);
      }
      Some(asked) => {
        let waits = match asked.question {
          Question::InPage(_) => "message_box.waits_in_browser",
          _ => "message_box.waits",
        };
        match (&asked.question, name_of(chat, &asked.who)) {
          (_, Some(helper)) => return words.t_args(waits, [("agent", written_out(&helper))]),
          (Question::Choices(_) | Question::OfScript(_), None) => return words.t("message_box.answer_above"),
          (_, None) => Some(waits),
        }
      }
      None => chat
        .asked
        .with(|asked| {
          asked.iter().any(|asked| match asked.question {
            Question::NewChat(_) => true,
            Question::GoesOn(_) => self.is_turn_open.get(),
            _ => false,
          })
        })
        .then_some("message_box.waits"),
    };
    if waits.is_none()
      && let Some(name) = self.command_that_runs.get()
    {
      return words.t_args("message_box.runs", [("command", format!("/{name}"))]);
    }
    if waits.is_none()
      && let Some(helpers) = self.helpers_that_work_on.get()
    {
      return words.t_count("message_box.helpers_work", helpers);
    }
    if waits.is_none() && is_made_a_worktree(chat) {
      return words.t("message_box.makes_worktree");
    }
    let answers = || chat.answers.with(|by| by.as_ref().map(|by| by.agent.clone()));
    // Unknown only until the chat has been read.
    let Some(agent) = self.agent_that_sums_up.get().or_else(answers) else {
      return Arc::default();
    };
    words.t_args(waits.unwrap_or("message_box.works"), [("agent", agent)])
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
