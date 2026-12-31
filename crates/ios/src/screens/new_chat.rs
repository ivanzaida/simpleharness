use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row};
use lurq::core::Signal;
use lurq::layout::layout_kind::Justify;
use lurq::node::Element;
use simpleharness_link::approval::Mode;
use simpleharness_ui::i18n::Words;
use simpleharness_ui::theme::Shade;

use super::agent::{AgentSheet, Chosen, mode_row};
use crate::look::{GROUP, MARGIN, Size};
use crate::made_up::{Choice, Project};
use crate::parts::attach::{Attach, To, attached};
use crate::parts::buttons::prominent_if;
use crate::parts::card::Card;
use crate::parts::dictate::{Dictate, Heard};
use crate::parts::menu::{Choosing, ChoosingRow, Offer};
use crate::parts::rows::{INSET, ListRow, divided};
use crate::parts::sheet::{Inside, sheet};
use crate::parts::{ALL, field};
use crate::phone::{Draft, Phone};
use crate::stubs::Stub;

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

#[derive(Clone)]
struct Chat {
  phone: Phone,
  open: Signal<bool>,
  project: Signal<String>,
  computer: Signal<String>,
  choice: Signal<Choice>,
  mode: Signal<Mode>,
  agents: Signal<bool>,
  draft: Draft,
  is_focused: Signal<bool>,
  leaves_the_field: Signal<bool>,
  listens: Signal<bool>,
}

impl PartialEq for Chat {
  fn eq(&self, other: &Self) -> bool {
    self.phone == other.phone && self.project.id() == other.project.id()
  }
}

pub struct NewChatSheet(Chat);

impl Component for NewChatSheet {
  type Props = NewChat;

  fn create(ctx: &mut Ctx) -> Self {
    let NewChat { phone, open } = ctx.props::<NewChat>().clone();
    let new = &phone.world.new;
    Self(Chat {
      project: Signal::new(new.project.clone()),
      computer: Signal::new(new.computer.clone()),
      choice: Signal::new(phone.world.used_last[0].clone()),
      mode: Signal::new(new.mode),
      agents: Signal::new(false),
      draft: Draft {
        text: Signal::new(String::new()),
        pictures: Signal::new(Vec::new()),
        changes: Signal::new(None),
      },
      is_focused: Signal::new(false),
      leaves_the_field: Signal::new(false),
      listens: Signal::new(false),
      phone,
      open,
    })
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let chat = self.0.clone();
    let agents = Chosen {
      phone: chat.phone.clone(),
      open: chat.agents.clone(),
      choice: chat.choice.clone(),
      mode: None,
    };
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
      let offline = chat.phone.offline_since(&chat.computer.get());
      parts.extend(offline.as_ref().map(|_| chat.offline(&words)));
      parts.push(ctx.mount_keyed::<FirstMessage>("first", chat.clone()));
      parts.push(Row::new().flex(1.0).into());
      let (starts, navigator) = (chat.clone(), navigator.clone());
      let may = Ready {
        chat: chat.clone(),
        is_online: offline.is_none(),
        starts: Arc::new(move || {
          let opens = starts.starts();
          if let Some(navigator) = &navigator {
            navigator.push(format!("/chat/{opens}"));
          }
        }),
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

impl Chat {
  fn starts(&self) -> String {
    Stub::NewChatStart.stands_in();
    let opens = self.phone.world.new.opens.clone();
    let live = self.phone.live(&opens);
    let Draft { text, pictures, .. } = &self.draft;
    live.draft.text.set(text.get_untracked());
    live.draft.pictures.set(pictures.get_untracked());
    live.choice.set(self.choice.get_untracked());
    live.mode.set(self.mode.get_untracked());
    live.begins_with_the_draft();
    live.is_listed.set(true);
    text.set(String::new());
    pictures.set(Vec::new());
    self.listens.set(false);
    self.open.set(false);
    opens
  }

  fn choices(&self, ctx: &mut Ctx, words: &Words) -> Element {
    let world = &self.phone.world;
    let project = self.project.get();
    let has_many = world.computers.len() > 1;
    let of_project = |project: &Project| {
      let names: Vec<&str> = project.on.iter().map(|folder| &*folder.computer).collect();
      match &names[..] {
        _ if !has_many => Offer::plain(&*project.name),
        [first, second] => {
          let both = words.t_args("sheets.and", [("first", *first), ("second", *second)]);
          Offer::with(&*project.name, both)
        }
        names => Offer::with(&*project.name, names.join(", ")),
      }
    };
    let own = self.clone();
    let projects = ctx.mount_keyed::<ChoosingRow>(
      "project",
      Choosing {
        id: "new-project",
        symbol: "folder",
        says: words.t("sheets.project"),
        value: Arc::from(&*project),
        is_wrong: false,
        width: MENU,
        offers: world.projects.iter().map(of_project).collect(),
        chosen: world.projects.iter().position(|of| of.name == project),
        picks: Arc::new(move |number| {
          let picked = &own.phone.world.projects[number];
          let computer = own.computer.get_untracked();
          if !picked.on.iter().any(|folder| folder.computer == computer) {
            own.computer.set(picked.on[0].computer.clone());
          }
          own.project.set(picked.name.clone());
        }),
      },
    );
    let mut rows = vec![projects];
    let folders = world.project(&project).map(|project| project.on.clone());
    let folders = folders.unwrap_or_default();
    if folders.len() > 1 {
      let computer = self.computer.get();
      let is_offline = self.phone.offline_since(&computer).is_some();
      let value = match is_offline {
        true => words.t_args("sheets.is_offline", [("computer", &*computer)]),
        false => Arc::from(&*computer),
      };
      let picks = self.computer.clone();
      let offers = folders.iter().map(|folder| {
        let says = match self.phone.offline_since(&folder.computer) {
          Some(since) => words.t_args("sheets.offline_since", [("time", &*since)]),
          None => Arc::from(&*folder.says),
        };
        Offer::with(&*folder.computer, says)
      });
      let row = Choosing {
        id: "new-computer",
        symbol: "monitor",
        says: words.t("sheets.computer"),
        value,
        is_wrong: is_offline,
        width: MENU,
        offers: offers.collect(),
        chosen: folders.iter().position(|folder| folder.computer == computer),
        picks: Arc::new(move |number| picks.set(folders[number].computer.clone())),
      };
      rows.push(ctx.mount_keyed::<ChoosingRow>("computer", row));
    }
    let agents = self.agents.clone();
    let agent = ListRow {
      id: "new-agent",
      symbol: Some("bot"),
      says: &words.t("sheets.agent"),
      value: Some(&self.choice.get().model),
      ends_with: Some("chevron-right"),
      shade: Shade::Text,
    };
    rows.push(agent.row(move || agents.set(true)));
    rows.push(mode_row(ctx, words, "new-mode", &self.mode));
    divided(Shade::Raised2, INSET, rows)
  }

  fn folded(&self, words: &Words) -> Element {
    let (project, computer) = (self.project.get(), self.computer.get());
    let says = match self.phone.world.computers.len() {
      1 => Arc::from(&*project),
      _ => words.t_args("sheets.project_on", [("project", &*project), ("computer", &*computer)]),
    };
    let row = ListRow {
      id: "choices",
      symbol: Some("folder"),
      says: &says,
      value: Some(&self.choice.get().model),
      ends_with: Some("chevron-down"),
      shade: Shade::Text,
    };
    let leaves = self.leaves_the_field.clone();
    let row = row.row(move || leaves.set(true));
    divided(Shade::Raised2, INSET, [row])
  }

  fn offline(&self, words: &Words) -> Element {
    let computer = self.computer.get();
    let other = self.phone.first_online(&self.project.get());
    let of = [("computer", &*computer)];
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
    match other {
      Some(other) => {
        let (label, computer) = (
          words.t_args("sheets.use_computer", [("computer", &*other)]),
          self.computer.clone(),
        );
        card.offers("use-other", &label, move || computer.set(other.clone()))
      }
      None => card.only_says(),
    }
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
    let text = chat.draft.text.clone();
    let field = field(ctx, "first-message", text.clone(), &hint, Size::Body.wrapped())
      .multiline()
      .size(ALL, ALL)
      .on_focus(move || {
        stays.set(false);
        focused.set(true);
      })
      .on_blur(move || left.set(false));
    let attach = To {
      pictures: chat.draft.pictures.clone(),
      can_be_sent: true,
    };
    let dictate = Heard {
      text,
      listens: chat.listens.clone(),
      hears: chat.phone.world.dictated.clone(),
    };
    let tools = Row::new()
      .width(ALL)
      .justify(Justify::SpaceBetween)
      .child(ctx.mount_keyed::<Attach>("attach", attach))
      .child(ctx.mount_keyed::<Dictate>("dictate", dictate));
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
      .with_children(attached(&words, &chat.draft.pictures))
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
  is_online: bool,
  starts: Arc<dyn Fn() + Send + Sync>,
}

impl PartialEq for Ready {
  fn eq(&self, other: &Self) -> bool {
    self.chat == other.chat && self.is_online == other.is_online && Arc::ptr_eq(&self.starts, &other.starts)
  }
}

struct Start;

impl Component for Start {
  type Props = Ready;

  fn create(_ctx: &mut Ctx) -> Self {
    Self
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Ready {
      chat,
      is_online,
      starts,
    } = ctx.props::<Ready>().clone();
    let is_written = chat.draft.text.with(|text| !text.trim().is_empty());
    let says = Words::of(ctx).t("sheets.start");
    prominent_if(is_online && is_written, "start-chat", &says, move || starts())
  }
}
