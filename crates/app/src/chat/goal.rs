use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::core::{Memo, Signal};
use lurq::node::Element;
use simpleharness_link::commands::Command;
use simpleharness_link::goal::{By, Checked, Goal, OfGoal, Run, State, Why};
use simpleharness_link::messages::{Ask, Reply};
use simpleharness_link::visible::written_out;
use simpleharness_ui::goal::{GoalLine, Judged, OnPress, Press, Stands, Worked};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::words::slash;

use crate::chat::comes::{WasOpen, comes};
use crate::chat::message_box::just_put::is_put;
use crate::desk::Desk;
use crate::errand::Errand;
use crate::known::OpenChat;
use crate::story::Outcome;
use crate::story::steps::goal::of_command;

const ID: &str = "goal";

#[derive(Clone, PartialEq)]
pub struct GoalOfChatProps {
  pub chat: OpenChat,
}

pub struct GoalOfChat {
  desk: Desk,
  commands: Signal<Arc<[Run]>>,
  can_change: Memo<bool>,
  on_press: OnPress,
  was_open: WasOpen,
}

impl Component for GoalOfChat {
  type Props = GoalOfChatProps;

  fn create(ctx: &mut Ctx) -> Self {
    let (desk, chat) = (Desk::of(ctx), ctx.props::<GoalOfChatProps>().chat.clone());
    let commands = ctx.signal(Arc::default());
    // No memo of `in_box`: while a message is edited it is another draft.
    let can_change = {
      let chat = chat.clone();
      ctx.memo(move || {
        let is_editing = chat.editing.with(Option::is_some);
        let is_empty = chat.draft.text.with(|text| text.trim().is_empty());
        let has_pictures = chat.draft.pictures.with(|pictures| !pictures.is_empty());
        !is_editing && is_empty && !has_pictures
      })
    };
    let on_press = {
      let (desk, commands, looks) = (desk.clone(), commands.clone(), Errand::default());
      Arc::new(move |press| {
        let does = match press {
          Press::LooksForCommands => return looks_for_commands(&desk, &chat, &looks, &commands),
          Press::Change => return changes(&desk, &chat),
          Press::Pause => OfGoal::Pause,
          Press::GoOn => match chat.sends_with() {
            Some(with) => OfGoal::GoOn(with.fixed()),
            None => return,
          },
          Press::CheckWith(check) => OfGoal::CheckWith(check),
          Press::End => {
            desk.places.to_message_box();
            OfGoal::End
          }
        };
        chat.change_goal(does);
      })
    };
    Self {
      desk,
      commands,
      can_change,
      on_press,
      was_open: WasOpen::default(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<GoalOfChatProps>().chat.clone();
    let moves = self.was_open.moves(&chat);
    let Some(goal) = chat.goal.get() else {
      return comes("line", None, moves);
    };
    let asks = goal.state.is_at_work() && chat.asked.with(|asked| asked.iter().any(|asked| asked.in_chat()));
    let stands = match asks {
      true => Stands::WaitsForYou,
      false => self.stands(&Words::of(ctx), &goal),
    };
    let line = GoalLine {
      id: ID.into(),
      condition: goal.condition.clone(),
      stands,
      check: goal.check.clone(),
      commands: self.commands.get(),
      can_change: self.can_change.get(),
      on_press: self.on_press.clone(),
    };
    comes("line", Some(line.into()), moves)
  }
}

impl GoalOfChat {
  fn stands(&self, words: &Words, goal: &Goal) -> Stands {
    let time = Worked {
      before: goal.worked,
      since: goal.since,
    };
    match &goal.state {
      State::AtWork => Stands::AtWork {
        time,
        said: goal.last.as_ref().and_then(|last| said(words, last)),
      },
      State::WaitsForOthers => Stands::WaitsForOthers { time },
      State::Checking => Stands::Checking,
      State::Paused => Stands::Paused,
      State::Reached => Stands::Reached {
        after: goal.worked,
        judged: goal.last.as_ref().and_then(judged),
      },
      State::StandsStill(why) => Stands::StandsStill {
        why: self.why(words, why),
        can_go_on: !self.desk.known.is_away() && !self.is_at_limit(why),
      },
    }
  }

  fn is_at_limit(&self, why: &Why) -> bool {
    let clock = &self.desk.clock;
    matches!(why, Why::AtLimit { until: Some(until), .. } if *until > clock.by_the_minute())
  }

  fn why(&self, words: &Words, why: &Why) -> Arc<str> {
    match why {
      Why::NoProgress => words.t("goal.no_progress"),
      Why::WantsPlan => words.t("goal.wants_plan"),
      Why::Interrupted => words.t("goal.interrupted"),
      Why::CannotCheck(told) | Why::Failed(told) => words.told(told),
      Why::AtLimit { account, until } => {
        let settings = self.desk.known.settings().get();
        let account = match settings.account(account) {
          Some(own) => words.t_args(
            "common.account_of_agent",
            [
              ("agent", written_out(own.agent.name())),
              ("account", written_out(&own.name)),
            ],
          ),
          None => words.t("goal.its_account"),
        };
        match until.filter(|_| self.is_at_limit(why)) {
          Some(until) => {
            let clock = &self.desk.clock;
            let until = words.until(until, clock.by_the_minute(), &clock.zone());
            words.t_args("goal.at_limit_until", [("account", account), ("until", until)])
          }
          None => words.t_args("goal.was_at_limit", [("account", account)]),
        }
      }
    }
  }
}

fn said(words: &Words, last: &Checked) -> Option<Arc<str>> {
  let By::Command { code, .. } = &last.by else {
    return (!last.holds).then(|| words.t("goal.does_not_hold"));
  };
  of_command(&last.said, *code)
    .into_iter()
    .find_map(|outcome| match outcome {
      Outcome::TestsFailed(many) => Some(words.t_count("goal.tests_fail", many)),
      Outcome::Exit { .. } => Some(outcome.says(words)),
      _ => None,
    })
}

fn judged(last: &Checked) -> Option<Judged> {
  match &last.by {
    By::Command { .. } => None,
    By::Model { name, tokens } => Some(Judged {
      model: name.clone(),
      tokens: *tokens,
    }),
  }
}

fn looks_for_commands(desk: &Desk, chat: &OpenChat, looks: &Errand, commands: &Signal<Arc<[Run]>>) {
  let Some(number) = chat.number.get_untracked() else {
    return;
  };
  let commands = commands.clone();
  looks.ask(desk, Ask::CommandsThatRan(number), move |reply| {
    if let Reply::CommandsThatRan(ran) = reply {
      set(&commands, ran.into());
    }
  });
}

pub fn changes(desk: &Desk, chat: &OpenChat) {
  let Some(goal) = chat.goal.get_untracked() else {
    return;
  };
  is_put(&desk.clock, chat);
  let text = format!("{}{} {}", slash::SIGN, Command::Goal.name(), goal.condition);
  set(&chat.in_box_untracked().text, text);
  desk.places.to_message_box();
}
