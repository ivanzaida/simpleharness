use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::node::Element;
use lurq::router::Navigator;
use simpleharness_link::approval::Mode;
use simpleharness_link::phone::{Ask, Project, Reply, With};
use simpleharness_link::told::Told;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::signals::set;
use simpleharness_ui::theme::Shade;

use super::agent::{AgentSheet, Chosen, Moded, goes, mode_row, usual};
use crate::computer::{Computer, Reached};
use crate::frame::path_of;
use crate::live::{Draft, model_name};
use crate::look::{GROUP, MARGIN, Size};
use crate::parts::attach::{Attach, To, attached};
use crate::parts::buttons::prominent_if;
use crate::parts::card::Card;
use crate::parts::menu::{Choosing, ChoosingRow, Offer};
use crate::parts::rows::{INSET, ListRow, divided};
use crate::parts::sheet::{Inside, sheet};
use crate::parts::{ALL, field};
use crate::phone::{Everywhere, Phone};

const FIELD: f32 = 200.0;
const MENU: f32 = 280.0;

#[derive(Clone)]
pub struct NewChat {
  pub phone: Phone,
  pub open: Signal<bool>,
}

impl PartialEq for NewChat {
  fn eq(&self, other: &Self) -> bool {
    self.phone == other.phone && self.open.id() == other.open.id()
  }
}

/// By their ids.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Place {
  computer: String,
  project: String,
}

#[derive(Clone)]
struct Chat {
  phone: Phone,
  open: Signal<bool>,
  place: Signal<Option<Place>>,
  /// `None` as long as the person leaves it as it is, and so is `mode`.
  choice: Signal<Option<With>>,
  mode: Signal<Option<Mode>>,
  agents: Signal<bool>,
  draft: Draft,
  is_focused: Signal<bool>,
  leaves_the_field: Signal<bool>,
  begins: Signal<bool>,
  refused: Signal<Option<Told>>,
  moded: Moded,
}

impl PartialEq for Chat {
  fn eq(&self, other: &Self) -> bool {
    self.phone == other.phone && self.place.id() == other.place.id()
  }
}

pub struct NewChatSheet(Chat);

impl Component for NewChatSheet {
  type Props = NewChat;

  fn create(ctx: &mut Ctx) -> Self {
    let NewChat { phone, open } = ctx.props::<NewChat>().clone();
    let (place, mode) = (Signal::new(None), Signal::new(None));
    let moded = {
      let (of, at, chosen, takes) = (phone.clone(), place.clone(), mode.clone(), mode.clone());
      Moded {
        now: Arc::new(move || {
          let usual = || there(&of, &at).map(|(_, project)| project.mode).unwrap_or_default();
          chosen.get().unwrap_or_else(usual)
        }),
        takes: Arc::new(move |mode| takes.set(Some(mode))),
      }
    };
    let chat = Chat {
      phone,
      open,
      place,
      choice: Signal::new(None),
      mode,
      agents: Signal::new(false),
      draft: Draft::default(),
      is_focused: Signal::new(false),
      leaves_the_field: Signal::new(false),
      begins: Signal::new(false),
      refused: Signal::new(None),
      moded,
    };
    let own = chat.clone();
    ctx.on_effect(move || {
      if own.open.get() {
        own.opens();
      }
    });
    let own = chat.clone();
    ctx.on_effect(move || {
      // For the names of the models.
      if let (true, Some((computer, with))) = (own.open.get(), own.with()) {
        computer.models.with(|_| ());
        computer.wants_models(&with.account);
      }
    });
    Self(chat)
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = self.0.clone();
    let agents = chat.agents();
    let navigator = ctx.navigator();
    let sheet = sheet(ctx, chat.open.clone(), true, move |ctx| {
      let words = Words::of(ctx);
      if chat.leaves_the_field.get() {
        ctx.blur();
      }
      let is_writing = chat.is_focused.get() && ctx.window().safe_area.keyboard > 0.0;
      let mut parts = vec![match is_writing {
        true => chat.folded(&words),
        false => chat.choices(ctx, &words),
      }];
      parts.extend(chat.offline(&words));
      if let Some(why) = chat.refused.get() {
        let card = Card {
          id: "new-refused",
          says: &words.told(&why),
          shade: Shade::Attention,
          is_in_a_sheet: true,
        };
        parts.push(card.only_says());
      }
      parts.push(ctx.mount_keyed::<FirstMessage>("first", chat.clone()));
      parts.push(Row::new().flex(1.0).into());
      let may = Ready {
        chat: chat.clone(),
        navigator: navigator.clone(),
      };
      Inside {
        title: words.t("sheets.new_chat"),
        back: None,
        parts,
        last: ctx.mount_keyed::<Start>("start", may),
      }
    });
    Column::new().child(sheet).child(ctx.mount::<AgentSheet>(agents))
  }
}

fn there(phone: &Phone, place: &Signal<Option<Place>>) -> Option<(Computer, Project)> {
  let Place { computer, project } = place.get()?;
  let computer = phone.computer(&computer)?;
  let project = computer.project(&project)?;
  Some((computer, project))
}

impl Chat {
  /// What was written stays from the last time, and with it where it was meant for.
  fn opens(&self) {
    set(&self.refused, None);
    let is_there = |place: &Place| {
      let computer = self
        .phone
        .computers
        .with_untracked(|all| all.iter().find(|of| of.id == place.computer).cloned());
      computer.is_some_and(|computer| {
        computer
          .projects
          .with_untracked(|all| all.iter().any(|project| project.id == place.project))
      })
    };
    let stays = self.draft.message().is_some() && self.place.get_untracked().as_ref().is_some_and(is_there);
    if !stays {
      self.choice.set(None);
      self.mode.set(None);
      self.place.set(self.first());
    }
  }

  /// Where something was done last on a computer that can begin one.
  fn first(&self) -> Option<Place> {
    let computers = self.phone.computers.get_untracked();
    let there = computers
      .iter()
      .filter(|of| of.reached.get_untracked() == Reached::There);
    let mut newest: Option<(u64, Place)> = None;
    for computer in there.clone() {
      for chat in computer.chats.get_untracked().values() {
        let is_newer = newest.as_ref().is_none_or(|(changed, _)| chat.changed > *changed);
        let is_listed = || {
          computer
            .projects
            .with_untracked(|all| all.iter().any(|of| of.id == chat.project))
        };
        if is_newer && is_listed() {
          let place = Place {
            computer: computer.id.clone(),
            project: chat.project.clone(),
          };
          newest = Some((chat.changed, place));
        }
      }
    }
    let any = || {
      there.chain(computers.iter()).find_map(|computer| {
        let project = computer
          .projects
          .with_untracked(|all| all.first().map(|of| of.id.clone()))?;
        Some(Place {
          computer: computer.id.clone(),
          project,
        })
      })
    };
    newest.map(|(_, place)| place).or_else(any)
  }

  fn there(&self) -> Option<(Computer, Project)> {
    there(&self.phone, &self.place)
  }

  fn with(&self) -> Option<(Computer, With)> {
    let (computer, project) = self.there()?;
    let accounts = computer.accounts.get();
    let can = |with: &With| {
      accounts
        .iter()
        .any(|account| account.id == with.account && goes(account))
    };
    let with = self.choice.get().or_else(|| {
      let last = computer.last.get();
      let mut all = project.begins_with.iter().chain(last.iter());
      let first = || accounts.iter().find(|account| goes(account)).or(accounts.first());
      all.find(|with| can(with)).cloned().or_else(|| first().map(usual))
    })?;
    Some((computer, with))
  }

  fn agents(&self) -> Chosen {
    let (at, now, takes) = (self.clone(), self.clone(), self.choice.clone());
    Chosen {
      open: self.agents.clone(),
      computer: Arc::new(move || at.there().map(|(computer, _)| computer)),
      now: Arc::new(move || now.with().map(|(_, with)| with)),
      takes: Arc::new(move |with| takes.set(Some(with))),
      mode: None,
    }
  }

  fn goes_to(&self, (computer, project): &(Computer, Project)) {
    let place = Place {
      computer: computer.id.clone(),
      project: project.id.clone(),
    };
    let is_same = |now: &Option<Place>| now.as_ref().is_some_and(|now| now.computer == place.computer);
    if !self.place.with_untracked(is_same) {
      self.choice.set(None);
    }
    self.mode.set(None);
    self.place.set(Some(place));
  }

  /// The words go away only once the chat is there.
  fn starts(&self, navigator: Option<Navigator>) {
    let (Some((computer, with)), Some((_, project))) = (self.with(), self.there()) else {
      return;
    };
    let Some(message) = self.draft.message().filter(|_| !self.begins.get_untracked()) else {
      return;
    };
    self.begins.set(true);
    set(&self.refused, None);
    let ask = Ask::Begin {
      project: project.id,
      mode: (self.moded.now)(),
      message,
      with,
    };
    let own = self.clone();
    self.phone.around().spawn(async move {
      match computer.ask(ask).await {
        Ok(Reply::Begun { chat }) => {
          own.draft.clears();
          let is_seen = own.open.get_untracked();
          own.open.set(false);
          if let Some(navigator) = navigator.filter(|_| is_seen) {
            navigator.push(path_of(&computer.id, chat));
          }
        }
        Ok(_) => own.open.set(false),
        Err(why) => own.refused.set(Some(why)),
      }
      own.begins.set(false);
    });
  }

  fn agent_says(&self) -> String {
    let Some((computer, with)) = self.with() else {
      return String::new();
    };
    let of_agent = || computer.account(&with.account).map(|account| account.agent_name);
    model_name(&computer, &with).or_else(of_agent).unwrap_or_default()
  }

  fn choices(&self, ctx: &mut Ctx, words: &Words) -> Element {
    let has_many = self.phone.computers.with(|all| all.len()) > 1;
    let projects = self.phone.projects();
    let now = self.there();
    let name = now
      .as_ref()
      .map(|(_, project)| project.name.clone())
      .unwrap_or_default();
    let chosen = projects.iter().position(|of| of.name == name);
    let folders = chosen.map(|at| projects[at].on.clone()).unwrap_or_default();
    let of_project = |project: &Everywhere| {
      let mut names: Vec<String> = project.on.iter().map(|(computer, _)| computer.name.get()).collect();
      names.dedup();
      match &names[..] {
        _ if !has_many => Offer::plain(&*project.name),
        [first, second] => {
          let both = words.t_args("sheets.and", [("first", &**first), ("second", &**second)]);
          Offer::with(&*project.name, both)
        }
        names => Offer::with(&*project.name, names.join(", ")),
      }
    };
    let row = Choosing {
      id: "new-project",
      symbol: "folder",
      says: words.t("sheets.project"),
      value: name.as_str().into(),
      is_wrong: false,
      width: MENU,
      offers: projects.iter().map(of_project).collect(),
      chosen,
      picks: {
        let own = self.clone();
        Arc::new(move |number| {
          let on = &projects[number].on;
          let now = own.place.get_untracked().map(|place| place.computer);
          let same = on.iter().find(|(computer, _)| Some(&computer.id) == now.as_ref());
          let is_there = |(computer, _): &&(Computer, Project)| computer.reached.get_untracked() == Reached::There;
          if let Some(place) = same.or_else(|| on.iter().find(is_there)).or(on.first()) {
            own.goes_to(place);
          }
        })
      },
    };
    let mut rows = vec![ctx.mount_keyed::<ChoosingRow>("project", row)];
    if folders.len() > 1 {
      rows.extend(now.map(|now| self.computer(ctx, words, &now, folders)));
    }
    let agents = self.agents.clone();
    let agent = ListRow {
      id: "new-agent",
      symbol: Some("bot"),
      says: &words.t("sheets.agent"),
      value: Some(&self.agent_says()),
      ends_with: Some("chevron-right"),
      shade: Shade::Text,
    };
    rows.push(agent.row(move || agents.set(true)));
    rows.push(mode_row(ctx, words, "new-mode", &self.moded));
    divided(Shade::Raised2, INSET, rows)
  }

  fn computer(
    &self,
    ctx: &mut Ctx,
    words: &Words,
    (computer, project): &(Computer, Project),
    folders: Vec<(Computer, Project)>,
  ) -> Element {
    let is_offline = computer.is_away();
    let name = computer.name.get();
    let value = match is_offline {
      true => words.t_args("sheets.is_offline", [("computer", &*name)]),
      false => name.into(),
    };
    let offers = folders.iter().map(|(computer, project)| {
      let says: Arc<str> = match (computer.is_away(), &project.branch) {
        (true, _) => words.t("sheets.offline"),
        (false, Some(branch)) => words.t_args("sheets.on_branch", [("branch", &**branch)]),
        (false, None) => project.id.as_str().into(),
      };
      Offer::with(computer.name.get(), says)
    });
    let row = Choosing {
      id: "new-computer",
      symbol: "monitor",
      says: words.t("sheets.computer"),
      value,
      is_wrong: is_offline,
      width: MENU,
      offers: offers.collect(),
      chosen: folders
        .iter()
        .position(|(of, at)| of == computer && at.id == project.id),
      picks: {
        let own = self.clone();
        Arc::new(move |number| own.goes_to(&folders[number]))
      },
    };
    ctx.mount_keyed::<ChoosingRow>("computer", row)
  }

  fn folded(&self, words: &Words) -> Element {
    let (computer, project) = self
      .there()
      .map(|(of, at)| (of.name.get(), at.name))
      .unwrap_or_default();
    let says = match self.phone.computers.with(|all| all.len()) {
      1 => project.into(),
      _ => words.t_args("sheets.project_on", [("project", &*project), ("computer", &*computer)]),
    };
    let row = ListRow {
      id: "choices",
      symbol: Some("folder"),
      says: &says,
      value: Some(&self.agent_says()),
      ends_with: Some("chevron-down"),
      shade: Shade::Text,
    };
    let leaves = self.leaves_the_field.clone();
    let row = row.row(move || leaves.set(true));
    divided(Shade::Raised2, INSET, [row])
  }

  fn offline(&self, words: &Words) -> Option<Element> {
    let (computer, project) = self.there()?;
    if !computer.is_away() {
      return None;
    }
    let projects = self.phone.projects();
    let same = projects.into_iter().find(|of| of.name == project.name);
    let mut on = same.into_iter().flat_map(|of| of.on);
    let other = on.find(|(computer, _)| computer.is_there());
    let name = computer.name.get();
    let of = [("computer", &*name)];
    let says = match other {
      Some(_) => words.t_args("sheets.cannot_begin_there", of),
      None => words.t_args("sheets.cannot_begin_anywhere", of),
    };
    let card = Card {
      id: "new-offline",
      says: &says,
      shade: Shade::Attention,
      is_in_a_sheet: true,
    };
    let Some(other) = other else {
      return Some(card.only_says());
    };
    let label = words.t_args("sheets.use_computer", [("computer", &*other.0.name.get())]);
    let own = self.clone();
    Some(card.offers("use-other", &label, move || own.goes_to(&other)))
  }
}

struct FirstMessage;

impl Component for FirstMessage {
  type Props = Chat;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = ctx.props::<Chat>().clone();
    let words = Words::of(ctx);
    let hint = words.t("sheets.what");
    let (focused, left) = (chat.is_focused.clone(), chat.is_focused.clone());
    let stays = chat.leaves_the_field.clone();
    let field = field(
      ctx,
      "first-message",
      chat.draft.text.clone(),
      &hint,
      Size::Body.wrapped(),
    )
    .multiline()
    .size(ALL, ALL)
    .on_focus(move || {
      stays.set(false);
      focused.set(true);
    })
    .on_blur(move || left.set(false));
    let attach = To {
      around: chat.phone.around().clone(),
      draft: chat.draft.clone(),
      can_be_sent: true,
    };
    let tools = Row::new().width(ALL).child(ctx.mount_keyed::<Attach>("attach", attach));
    let words_of_it = Column::new()
      .width(ALL)
      .flex(1.0)
      .min_height(0.0)
      .padding_horizontal(12.0)
      .child(field);
    let whole = Column::new()
      .width(ALL)
      .padding_top(MARGIN)
      .padding_horizontal(4.0)
      .padding_bottom(4.0)
      .rounded(GROUP)
      .background(Shade::Raised2)
      .with_children(attached(&words, &chat.draft))
      .child(words_of_it)
      .child(tools);
    match ctx.window().safe_area.keyboard > 0.0 {
      true => whole.flex(1.0).min_height(0.0),
      false => whole.height(FIELD),
    }
  }
}

#[derive(Clone)]
struct Ready {
  chat: Chat,
  navigator: Option<Navigator>,
}

impl PartialEq for Ready {
  fn eq(&self, other: &Self) -> bool {
    self.chat == other.chat
  }
}

struct Start;

impl Component for Start {
  type Props = Ready;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Ready { chat, navigator } = ctx.props::<Ready>().clone();
    let has_words = chat.draft.text.with(|text| !text.trim().is_empty());
    let has_pictures = chat.draft.pictures.with(|pictures| !pictures.is_empty());
    let can = chat.with().is_some_and(|(computer, _)| !computer.is_away()) && !chat.begins.get();
    let says = Words::of(ctx).t("sheets.start");
    prominent_if(can && (has_words || has_pictures), "start-chat", &says, move || {
      chat.starts(navigator.clone());
    })
  }
}
