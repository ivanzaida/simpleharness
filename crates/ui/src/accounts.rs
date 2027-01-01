use std::sync::Arc;

use lurq::app::component::Component;
use lurq::app::ctx::Ctx;
use lurq::components::{Column, Row, Text, TextOverflow};
use lurq::core::{ElementRef, Ref, Signal};
use lurq::layout::Alignment;
use lurq::layout::layout_kind::ShrinkLimit;
use lurq::layout::text_style::TextAlign;
use lurq::node::Element;
use lurq::node::border::Border;
use lurq::node::dimension::Dimension;
use lurq::ui::{Button, ButtonSize, Styled};
use simpleharness_link::visible::written_out;

use crate::controls::{ON, Rename, icon_button_in_list, menu_button, plain, quiet, spinner, symbol, tip};
use crate::i18n::Words;
use crate::keys::Keys;
use crate::menu::Handle;
use crate::motion::{come_and_go, unfolds};
use crate::rows::cut;
use crate::theme::{Radius, Shade, Space, Type, height};
use crate::words::{self, in_one_line};

const ALL: Dimension = Dimension::Pct(100.0);
const SYMBOL: f32 = 16.0;
pub(crate) const NAMES_BEGIN: f32 = Space::Lg.px() + SYMBOL + Space::Sm.px();
pub(crate) const NAME: f32 = 128.0;
pub(crate) const LEAST_NAME: f32 = 64.0;
const STATE: f32 = 264.0;
const LEAST_STATE: f32 = 72.0;
const MODEL: f32 = 112.0;
const LEAST_MODEL: f32 = 64.0;
const FIELD: f32 = 240.0;
const LEAST_FIELD: f32 = 120.0;
const LEAST_REASON: f32 = 140.0;
const AROUND_THE_SYMBOL: f32 = (height::ROW - SYMBOL) / 2.0;
const FIRST_NOTE: f32 = 460.0;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Said {
  text: String,
  tone: Tone,
  under_the_pointer: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Tone {
  Quiet,
  Trouble,
  Waits,
}

impl Said {
  pub fn quiet(text: impl Into<String>) -> Self {
    Self::new(text, Tone::Quiet)
  }

  pub fn trouble(text: impl Into<String>) -> Self {
    Self::new(text, Tone::Trouble)
  }

  pub fn waits(text: impl Into<String>) -> Self {
    Self::new(text, Tone::Waits)
  }

  fn new(text: impl Into<String>, tone: Tone) -> Self {
    Self {
      text: text.into(),
      tone,
      under_the_pointer: None,
    }
  }

  pub fn under_the_pointer(mut self, more: impl Into<String>) -> Self {
    self.under_the_pointer = Some(more.into());
    self
  }

  pub(crate) fn shown(&self) -> Row {
    Row::new()
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .min_width(0.0)
      .flex_shrink(1.0)
      .with_children((self.tone == Tone::Waits).then(spinner))
      .child(Element::component::<SaidText>(self.clone()))
  }

  pub(crate) fn wrapped(&self, ctx: &mut Ctx) -> Row {
    let text = Text::new(&in_one_line(&self.text))
      .variant(Type::Label.wrapped())
      .color(self.tone.shade())
      .min_width(0.0)
      .flex_shrink(1.0);
    let text = Row::new().min_width(0.0).flex_shrink(1.0).child(text);
    let text = match self.under_the_pointer.as_deref().map(in_one_line) {
      Some(more) => tip(&more).mount(ctx, text),
      None => text.into(),
    };
    Row::new()
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .min_width(0.0)
      .with_children((self.tone == Tone::Waits).then(spinner))
      .child(text)
  }

  pub(crate) fn text(&self) -> String {
    in_one_line(&self.text)
  }
}

impl Tone {
  fn shade(self) -> Shade {
    match self {
      Self::Trouble => Shade::Attention,
      Self::Quiet | Self::Waits => Shade::Soft,
    }
  }
}

struct SaidText {
  text: ElementRef,
}

impl Component for SaidText {
  type Props = Said;

  fn create(_: &mut Ctx) -> Self {
    Self {
      text: ElementRef::new(),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let said = ctx.props::<Said>().clone();
    let shown = in_one_line(&said.text);
    let text = Text::new(&shown)
      .variant(Type::Label)
      .color(said.tone.shade())
      .nowrap()
      .text_overflow(TextOverflow::Elipsis)
      .min_width(0.0)
      .flex_shrink(1.0)
      .ref_element(self.text.clone());
    let whole = match said.under_the_pointer.as_deref().map(in_one_line) {
      Some(more) => tip(&format!("{shown}\n{more}")).hint(&more),
      None => tip(&shown),
    };
    let row = Row::new().min_width(0.0).flex_shrink(1.0).child(text);
    whole.when_cut(&self.text).mount(ctx, row)
  }
}

/// A button that becomes another one would leave the focus it has to nothing.
pub(crate) struct Becomes<T> {
  pub(crate) at: ElementRef,
  last: Ref<Option<T>>,
}

impl<T: Copy + PartialEq> Becomes<T> {
  pub(crate) fn new() -> Self {
    Self {
      at: ElementRef::new(),
      last: Ref::new(None),
    }
  }

  pub(crate) fn hands_on_the_focus(&self, ctx: &Ctx, now: Option<T>, else_to: &ElementRef) {
    let next = if now.is_some() { &self.at } else { else_to };
    let last = self.last.get();
    self.last.set(now);
    // What the pointer has pressed shows no focus, and lurq tells only the button itself that it has it.
    let has_focus = [self.at.focus_signal(), self.at.focus_visible_within_signal()];
    if last.is_some() && last != now && has_focus.iter().any(Signal::get_untracked) {
      ctx.focus(next);
    }
  }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Help {
  HowToInstall,
  HowToUpdate,
  /// On another computer, which does it by itself.
  Install,
  Update,
  SignIn,
  Cancel,
  AddAccount,
  AddKey,
  ReplaceKey,
  AddMoney,
  Edit,
}

impl Help {
  fn names(self) -> Names {
    let (id, label, whose) = match self {
      Self::HowToUpdate => ("how-to-update", "common.how_to_update", "common.of.how_to_update"),
      Self::HowToInstall => ("how-to-install", "common.how_to_install", "common.of.how_to_install"),
      Self::Install => ("install", "common.install", "common.of.install"),
      Self::Update => ("update", "common.update", "common.of.update"),
      Self::SignIn => ("sign-in", "common.sign_in", "common.of.sign_in"),
      Self::Cancel => ("cancel", "common.cancel", "common.of.cancel"),
      Self::AddAccount => ("add-account", "common.add_account", "common.of.add_account"),
      Self::AddKey => ("add-key", "common.add_key", "common.of.add_key"),
      Self::ReplaceKey => ("replace-key", "common.replace_key", "common.of.replace_key"),
      Self::AddMoney => ("add-money", "common.add_money", "common.of.add_money"),
      Self::Edit => ("edit", "common.edit", "common.of.edit"),
    };
    Names { id, label, whose }
  }

  pub(crate) fn button(self, ctx: &mut Ctx, of: &Of, is_busy: bool, at: &ElementRef, on_press: &OnPress) -> Row {
    let (words, on_press) = (Words::of(ctx), on_press.clone());
    let Names { id, label, whose } = self.names();
    let (id, label) = (format!("{id}-{}", of.id), words.t(label));
    let button = match self {
      Self::Edit => plain(&label),
      _ => quiet(&label),
    };
    let button = button
      .size(ButtonSize::Sm)
      .id(&*id)
      .ref_element(at.clone())
      .describe("a11y_name", words.t_args(whose, [("name", &*of.name)]))
      .loading(is_busy)
      .on_click(Keys::of(ctx).presses().once(&id, move || on_press(self)));
    // In a line without room lurq cuts the words of a button along with the names.
    Row::new().flex_shrink(0.0).child(button)
  }
}

struct Names {
  id: &'static str,
  label: &'static str,
  whose: &'static str,
}

pub(crate) struct Of<'o> {
  pub id: &'o str,
  pub name: Arc<str>,
}

type OnPress = Arc<dyn Fn(Help) + Send + Sync>;

/// What is pressed has an id that ends with this one, `sign-in-codex` for `codex`.
#[derive(Clone)]
pub struct AgentHeading {
  pub id: Arc<str>,
  pub agent: String,
  pub said: Option<Said>,
  pub helps: Option<Help>,
  pub is_busy: bool,
  pub refused: Option<String>,
  /// Made once, in `create`: a new one in each `render` would render the heading each time.
  pub on_press: Arc<dyn Fn(Help) + Send + Sync>,
}

impl PartialEq for AgentHeading {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.agent, &self.said) == (&other.id, &other.agent, &other.said)
      && (self.helps, self.is_busy, &self.refused) == (other.helps, other.is_busy, &other.refused)
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<AgentHeading> for Element {
  fn from(heading: AgentHeading) -> Self {
    Element::component_keyed::<Heading>(heading.id.clone(), heading)
  }
}

struct Heading {
  helps: Becomes<Help>,
}

impl Component for Heading {
  type Props = AgentHeading;

  fn create(_: &mut Ctx) -> Self {
    Self { helps: Becomes::new() }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let heading = ctx.props::<AgentHeading>().clone();
    self.helps.hands_on_the_focus(ctx, heading.helps, &self.helps.at);
    let name = in_one_line(&heading.agent);
    let of = Of {
      id: &heading.id,
      name: name.as_str().into(),
    };
    let button = heading
      .helps
      .map(|help| help.button(ctx, &of, heading.is_busy, &self.helps.at, &heading.on_press));
    let line = Row::new()
      .width(ALL)
      .height(height::FIELD)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .padding_horizontal(Space::Lg)
      .child(symbol(words::agent_symbol(&heading.agent)).color(Shade::Text))
      .child(
        Row::new()
          .min_width(0.0)
          .flex_shrink(1.0)
          .shrink_order(1)
          .child(cut(&name, Type::Strong)),
      )
      .with_children(heading.said.map(|said| {
        let said = said.shown();
        said.shrink_limit(ShrinkLimit::ContentOr(LEAST_STATE))
      }))
      .child(Row::new().flex(1.0))
      .with_children(button);
    Column::new()
      .id(&*heading.id)
      .width(ALL)
      .describe("a11y_role", "group")
      .describe("a11y_name", name)
      .child(line)
      .child(unfolds("refused", heading.refused.as_deref().map(refused_below)))
  }
}

/// What is pressed has an id that ends with this one, `options-account-7` for `account-7`.
#[derive(Clone)]
pub struct AccountRow {
  pub id: Arc<str>,
  pub agent: String,
  pub name: String,
  pub said: Option<Said>,
  pub helps: Option<Help>,
  pub is_busy: bool,
  pub model: Option<(String, Handle)>,
  pub options: Handle,
  /// How wide the field is and that its refusal stands beside it is up to the row.
  pub renames: Option<Rename>,
  pub refused: Option<String>,
  /// Made once, in `create`: a new one in each `render` would render the row each time.
  pub on_press: Arc<dyn Fn(Help) + Send + Sync>,
}

impl PartialEq for AccountRow {
  fn eq(&self, other: &Self) -> bool {
    (&self.id, &self.agent, &self.name, &self.said) == (&other.id, &other.agent, &other.name, &other.said)
      && (self.helps, self.is_busy, &self.refused) == (other.helps, other.is_busy, &other.refused)
      && self.model == other.model
      && self.options == other.options
      && self.renames == other.renames
      && Arc::ptr_eq(&self.on_press, &other.on_press)
  }
}

impl From<AccountRow> for Element {
  fn from(account: AccountRow) -> Self {
    Element::component_keyed::<Account>(account.id.clone(), account)
  }
}

struct Account {
  row: ElementRef,
  helps: Becomes<Help>,
  options: ElementRef,
  is_renamed: Ref<bool>,
}

impl Component for Account {
  type Props = AccountRow;

  fn create(_: &mut Ctx) -> Self {
    Self {
      row: ElementRef::new(),
      helps: Becomes::new(),
      options: ElementRef::new(),
      is_renamed: Ref::new(false),
    }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let account = ctx.props::<AccountRow>().clone();
    self.keeps_the_focus(ctx, account.renames.is_some());
    self.helps.hands_on_the_focus(ctx, account.helps, &self.options);
    let (words, name) = (Words::of(ctx), in_one_line(&account.name));
    let whole = [("agent", in_one_line(&account.agent)), ("account", name.clone())];
    let of = Of {
      id: &account.id,
      name: words.t_args("common.account_of_agent", whole),
    };
    let refused_name = account.renames.as_ref().and_then(|field| field.refused.clone());
    let begins = match account.renames {
      Some(_) => NAMES_BEGIN - Space::Xs.px(),
      None => NAMES_BEGIN,
    };
    let (named, state) = match account.renames {
      Some(field) => (renamed(field), reason(refused_name.as_deref())),
      None => (
        Row::new()
          .width(NAME)
          .min_width(LEAST_NAME)
          .flex_shrink(1.0)
          .shrink_order(2)
          .shrink_limit(ShrinkLimit::Content)
          .shrink_then(5, ShrinkLimit::MinSize)
          .child(
            Row::new()
              .min_width(0.0)
              .flex_shrink(1.0)
              .shrink_limit(ShrinkLimit::ContentOr(NAME))
              .shrink_then(1, ShrinkLimit::MinSize)
              .child(cut(&name, Type::Body)),
          ),
        Row::new()
          .flex(1.0)
          .min_width(LEAST_STATE)
          .shrink_order(1)
          .shrink_limit(ShrinkLimit::ContentOr(STATE))
          .shrink_then(4, ShrinkLimit::MinSize)
          .with_children(account.said.map(|said| said.shown())),
      ),
    };
    let mut line = Row::new()
      .flex(1.0)
      .min_width(0.0)
      .spacing(Space::Sm)
      .align_items(Alignment::Center)
      .child(named)
      .child(state);
    if refused_name.is_none() {
      let button = account
        .helps
        .map(|help| help.button(ctx, &of, account.is_busy, &self.helps.at, &account.on_press));
      let model = account.model.map(|(model, handle)| {
        let button = handle.on(menu_button(&in_one_line(&model)));
        let button = button
          .size(ButtonSize::Sm)
          .tooltip_when_cut(true)
          .id(format!("model-{}", account.id));
        Row::new()
          .min_width(LEAST_MODEL)
          .flex_shrink(1.0)
          .shrink_order(3)
          .shrink_limit(ShrinkLimit::ContentOr(MODEL))
          .shrink_then(6, ShrinkLimit::MinSize)
          .child(button)
      });
      line = line.with_children(button).with_children(model);
    }
    let options = icon_button_in_list("ellipsis", &words.t("accounts.more"))
      .describe("a11y_name", words.t_args("common.of.more", [("name", &*of.name)]))
      .state(ON, account.options.is_open());
    let options = account
      .options
      .on(options)
      .id(format!("options-{}", account.id))
      .mount(ctx);
    let row = Row::new()
      .width(ALL)
      .min_height(height::FIELD)
      .spacing(Space::Sm.px() - AROUND_THE_SYMBOL)
      .align_items(Alignment::Center)
      .padding_left(begins)
      .padding_right(Space::Lg.px() - AROUND_THE_SYMBOL)
      .padding_vertical(Space::Xs)
      .child(line)
      .child(Row::new().ref_element(self.options.clone()).child(options));
    Column::new()
      .id(&*account.id)
      .ref_element(self.row.clone())
      .width(ALL)
      .describe("a11y_role", "group")
      .describe("a11y_name", name)
      .child(row)
      .child(unfolds("refused", account.refused.as_deref().map(refused_below)))
  }
}

impl Account {
  /// With the field goes the focus that is in it, but whoever has pressed something else has it there by now.
  fn keeps_the_focus(&self, ctx: &Ctx, is_renamed: bool) {
    let was_renamed = self.is_renamed.get();
    self.is_renamed.set(is_renamed);
    if was_renamed && !is_renamed && self.row.focus_visible_within_signal().get_untracked() {
      ctx.focus_visible(&self.options);
    }
  }
}

fn renamed(field: Rename) -> Row {
  let field = Rename {
    width: FIELD,
    beside: true,
    ..field
  };
  Row::new()
    .width(FIELD)
    .min_width(LEAST_FIELD)
    .flex_shrink(1.0)
    .child(field)
}

fn reason(refused: Option<&str>) -> Row {
  match refused {
    Some(why) => Row::new()
      .flex_full(1.0, 0.0, Some(LEAST_REASON))
      .child(Column::new().flex(1.0).min_width(0.0).child(sentence(why))),
    None => Row::new().flex(1.0),
  }
}

fn sentence(why: &str) -> Text {
  Text::new(&written_out(why))
    .variant(Type::Label.wrapped())
    .color(Shade::Attention)
}

pub(crate) fn refused_below(why: &str) -> Element {
  Column::new()
    .width(ALL)
    .padding_left(NAMES_BEGIN)
    .padding_right(Space::Lg)
    .padding_bottom(Space::Sm)
    .child(sentence(why))
    .into()
}

pub struct Keyed<Agent> {
  pub key: Arc<str>,
  pub agent: Agent,
}

pub fn card(agents: impl IntoIterator<Item = Keyed<impl Into<Element>>>) -> Column {
  lined(agents.into_iter().map(|Keyed { key, agent }| {
    let group = Column::new().padding_vertical(Space::Sm).child(agent);
    (key, group)
  }))
}

pub fn first_start_heading(title: &str, note: &str, button: Button, refused: Option<&str>) -> Column {
  let note = Text::new(note)
    .variant(Type::Body.wrapped())
    .color(Shade::Soft)
    .text_align(TextAlign::Center)
    .max_width(FIRST_NOTE);
  let title = Text::new(title).variant(Type::Large).text_align(TextAlign::Center);
  Column::new()
    .width(ALL)
    .spacing(Space::Lg)
    .align_items(Alignment::Center)
    .child(title)
    .child(note)
    .child(button)
    .with_children(refused.map(|why| sentence(why).text_align(TextAlign::Center)))
}

pub fn first_start_card(agents: impl IntoIterator<Item = Keyed<impl Into<Element>>>) -> Column {
  lined(agents.into_iter().map(|Keyed { key, agent }| {
    let line = Column::new().padding_vertical(Space::Xs).child(agent);
    (key, line)
  }))
}

pub(crate) fn lined(groups: impl IntoIterator<Item = (Arc<str>, Column)>) -> Column {
  let groups = groups.into_iter().enumerate().map(|(at, (key, group))| {
    let group = group.width(ALL);
    let group = match at {
      0 => group,
      _ => group.border_top(Border::inside(1.0, Shade::Line)),
    };
    (key, group)
  });
  Column::new()
    .width(ALL)
    .rounded(Radius::Xl)
    .background(Shade::Raised)
    .child(come_and_go("lines").rows(groups))
}
