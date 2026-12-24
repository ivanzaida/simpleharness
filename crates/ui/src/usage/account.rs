use std::sync::{Arc, LazyLock};

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::layout::Alignment;
use lurq::node::Element;
use lurq::node::dimension::Dimension;

use super::Allowance;
use super::line::{Line, Shows, Widths};
use crate::accounts::{AgentHeading, Becomes, Help, LEAST_NAME, NAME, NAMES_BEGIN, Of, Said};
use crate::bar::Bar;
use crate::clock::Clock;
use crate::i18n::Words;
use crate::rows::cut;
use crate::theme::{Space, Type, height};
use crate::words::in_one_line;

const ALL: Dimension = Dimension::Pct(100.0);

/// What is pressed has an id that ends with this one, `add-money-account-7` for `account-7`.
#[derive(Clone)]
pub struct AccountUsage {
  pub id: Arc<str>,
  pub agent: String,
  pub name: String,
  pub says: Says,
  pub helps: Option<Help>,
  pub is_busy: bool,
  /// Made once, in `create`: a new one in each `render` would render the account each time.
  pub on_press: Arc<dyn Fn(Help) + Send + Sync>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Says {
  Asks,
  Nothing(Said),
  Numbers {
    allowances: Arc<[Allowance]>,
    not_answered: Option<NotAnswered>,
  },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NotAnswered {
  pub why: String,
  pub numbers_from: u64,
}

impl PartialEq for AccountUsage {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.agent, &self.name, &self.says) == (&other.id, &other.agent, &other.name, &other.says)
      && (self.helps, self.is_busy) == (other.helps, other.is_busy)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<AccountUsage> for Element {
  fn from(account: AccountUsage) -> Self {
    Element::component_keyed::<Account>(account.id.clone(), account)
  }
}

static PRESSES_NOTHING: LazyLock<Arc<dyn Fn(Help) + Send + Sync>> = LazyLock::new(|| Arc::new(|_| {}));

pub fn heading(id: &str, agent: &str) -> Element {
  let heading = AgentHeading {
    id: id.into(),
    agent: agent.to_owned(),
    said: None,
    helps: None,
    is_busy: false,
    refused: None,
    on_press: PRESSES_NOTHING.clone(),
  };
  heading.into()
}

struct Account {
  clock: Clock,
  helps: Becomes<Help>,
}

impl Component for Account {
  type Props = AccountUsage;

  fn create(ctx: &mut Ctx) -> Self {
    Self {
      clock: Clock::of(ctx),
      helps: Becomes::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let account = ctx.props::<AccountUsage>().clone();
    self.helps.hands_on_the_focus(ctx, account.helps, &self.helps.at);
    let (words, name) = (Words::of(ctx), in_one_line(&account.name));
    let whole = [("agent", in_one_line(&account.agent)), ("account", name.clone())];
    let of = Of {
      id: &account.id,
      name: words.t_args("common.account_of_agent", whole),
    };
    let button = account
      .helps
      .map(|help| help.button(ctx, &of, account.is_busy, &self.helps.at, &account.on_press));
    let mut lines = self.lines(ctx, &words, &account);
    let helped = match account.helps {
      Some(Help::AddMoney) => lines.iter().position(|line| line.is_balance),
      _ => lines.iter().position(|line| line.of.is_none()),
    };
    if let Some(line) = lines.get_mut(helped.unwrap_or(0)) {
      line.button = button;
    }
    let widths = Widths::of(ctx, &words, &lines);
    let lines = lines.into_iter().enumerate().map(|(at, line)| {
      let id = format!("{}-{at}", account.id);
      line.drawn(&words, &name, &widths).id(id)
    });
    let named = Row::new()
      .width(NAME)
      .min_width(LEAST_NAME)
      .flex_shrink(1.0)
      .min_height(height::ROW)
      .align_items(Alignment::Center)
      .child(cut(&name, Type::Body));
    let lines = Column::new()
      .flex_full(1.0, 1.0, Some(widths.whole()))
      .min_width(0.0)
      .shrink_order(1)
      .with_children(lines);
    Row::new()
      .id(&*account.id)
      .width(ALL)
      .spacing(Space::Sm)
      .align_items(Alignment::Start)
      .padding_left(NAMES_BEGIN)
      .padding_right(Space::Lg)
      .padding_vertical(Space::Xs)
      .describe("a11y_role", "group")
      .describe("a11y_name", name)
      .child(named)
      .child(lines)
  }
}

impl Account {
  fn lines(&self, ctx: &mut Ctx, words: &Words, account: &AccountUsage) -> Vec<Line> {
    let (allowances, not_answered) = match &account.says {
      Says::Asks => {
        let asks = words.t_args("usage.asks", [("agent", in_one_line(&account.agent))]);
        return vec![Line::saying(ctx, &Said::waits(&*asks))];
      }
      Says::Nothing(said) => return vec![Line::saying(ctx, said)],
      Says::Numbers {
        allowances,
        not_answered,
      } => (allowances, not_answered),
    };
    let now = self.clock.by_the_minute();
    let mut lines: Vec<Line> = allowances
      .iter()
      .enumerate()
      .map(|(at, allowance)| self.line(words, format!("bar-{}-{at}", account.id), allowance, now))
      .collect();
    if lines.is_empty() {
      lines.push(Line::saying(ctx, &Said::quiet(&*words.t("usage.not_known"))));
    }
    lines.extend(not_answered.as_ref().map(|before| {
      let says = words.not_answered(&before.why, before.numbers_from, now, &self.clock.zone());
      Line::saying(ctx, &Said::quiet(&*says))
    }));
    lines
  }

  fn line(&self, words: &Words, bar: String, allowance: &Allowance, now: u64) -> Line {
    let (of, is_short, used) = (
      words.allowance(allowance),
      allowance.is_short(now),
      allowance.percent_used(),
    );
    let says = match used {
      Some(_) => words.percent_used(used),
      None => words.used_or_left(allowance),
    };
    let more = match allowance {
      Allowance::Limit(limit) => limit.resets_at.map(|at| match used {
        Some(100) if at > now => words.back(at, now, &self.clock.zone()),
        _ => words.resets(at, now, &self.clock.zone()),
      }),
      Allowance::ExtraUsage(extra) => used.map(|_| words.left_of(extra)),
      Allowance::Balance(_) | Allowance::Credits(_) => None,
    };
    let shows = match (allowance, used) {
      (_, Some(percent)) => Shows::Share(Bar {
        id: bar,
        of: of.clone(),
        percent,
        says: says.clone(),
        is_short,
      }),
      (Allowance::Limit(_), None) => Shows::NotKnown,
      _ => Shows::Amount,
    };
    Line {
      of: Some(of),
      says,
      more,
      is_short,
      shows,
      is_balance: matches!(allowance, Allowance::Balance(_)),
      button: None,
    }
  }
}
