//! The look of the window: the variables of the page `Foundations` in `designs/harness.pen`, as one theme of lurq that is
//! dark or light.
//!
//! Nobody writes a colour, a size of type, a distance or a corner down as a value. Each has the name it has in the design
//! and goes wherever lurq takes such a value: `Shade::Raised`, `Type::Label`, `Space::Md`, `Radius::Lg`.

mod controls;
mod dialogs;
mod menus;
mod text;

use std::sync::Arc;

use lurq::app::App;
use lurq::app::theme::{
  CodeScheme, ControlSize, IconGlyph, PaletteColor, RadiusSize, ShadowStyle, SpacingSize, ThemeDefinition,
  ThemePalette, TypographyStyle,
};
use lurq::app::window::Appearance;
use lurq::layout::text_style::{FontFeature, FontFeatures, FontWeight, GenericFamily, TextStyle};
use lurq::node::color::Color;
use lurq::node::padding::Padding;
use lurq::node::{BackgroundColor, BoxShadow, RadiusValue, SpacingValue, TextColor};
use simpleharness_link::settings::Theme;

/// The family of what is read.
const UI: &str = "Inter Variable";
/// The family of code, commands and paths.
const CODE: &str = "JetBrains Mono";
/// The family of the symbols.
const SYMBOLS: &str = "lucide";

/// The room between the lines of a text that wraps, as `leading` in the design.
const LEADING: f32 = 1.5;
/// How high a line of each family is by itself, which the design leaves as it is where nothing wraps.
const UI_LINE: f32 = 1.21;
const CODE_LINE: f32 = 1.32;

/// How visible stays what cannot be used right now.
pub const NOT_NOW: f32 = 0.45;

/// How high things are.
pub mod height {
  /// A button in the heading of a pane.
  pub const PANE_BUTTON: f32 = 24.0;
  /// A row in a card or a menu, and a small button.
  pub const ROW: f32 = 28.0;
  /// A row in the sidebar, and a button.
  pub const LINE: f32 = 32.0;
  /// A field, and a row in a pane.
  pub const FIELD: f32 = 36.0;
  pub const TITLE_BAR: f32 = 44.0;
}

/// A colour of the design.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shade {
  /// The window itself, the sidebar, fields and boxes with output.
  Frame,
  /// The chat, side panes, dialogs, and a row of the sidebar under the pointer.
  Panel,
  /// Cards, menus, the message box, a chosen row.
  Raised,
  /// Quiet buttons, and a row under the pointer on something raised.
  Raised2,
  /// Between things.
  Line,
  /// Around a field.
  Edge,
  Text,
  /// Text that stands back, and symbols.
  Soft,
  /// What opens something, and what is new.
  Link,
  /// What needs the person, or went wrong.
  Attention,
  Added,
  Removed,
  /// The main button, and what stands on it.
  Strong,
  OnStrong,
  OnStrongLine,
  AddedGround,
  RemovedGround,
  /// Over the page while a dialog is open.
  Scrim,
  Shadow,
  StrongHover,
  QuietHover,
  Focus,
  Selection,
}

impl Shade {
  pub const ALL: [Self; 23] = [
    Self::Frame,
    Self::Panel,
    Self::Raised,
    Self::Raised2,
    Self::Line,
    Self::Edge,
    Self::Text,
    Self::Soft,
    Self::Link,
    Self::Attention,
    Self::Added,
    Self::Removed,
    Self::Strong,
    Self::OnStrong,
    Self::OnStrongLine,
    Self::AddedGround,
    Self::RemovedGround,
    Self::Scrim,
    Self::Shadow,
    Self::StrongHover,
    Self::QuietHover,
    Self::Focus,
    Self::Selection,
  ];

  /// The name of its variable in the design, and its colour in the dark and in the light theme.
  fn variable(self) -> (&'static str, &'static str, &'static str) {
    match self {
      Self::Frame => ("frame", "#0E0E0D", "#F4F3EF"),
      Self::Panel => ("panel", "#191918", "#FCFCFA"),
      Self::Raised => ("raised", "#262624", "#EAE9E3"),
      Self::Raised2 => ("raised-2", "#32322F", "#DCDBD3"),
      Self::Line => ("line", "#2C2C2A", "#DEDDD5"),
      Self::Edge => ("edge", "#4A4A46", "#BDBCB2"),
      Self::Text => ("text", "#ECEBE6", "#1C1C1A"),
      Self::Soft => ("soft", "#A09F98", "#5E5D57"),
      Self::Link => ("link", "#74B3FF", "#1758AE"),
      Self::Attention => ("attention", "#E58F66", "#9C4315"),
      Self::Added => ("added", "#5CCB7D", "#1A6C34"),
      Self::Removed => ("removed", "#F27F73", "#A62F25"),
      Self::Strong => ("strong", "#ECEBE6", "#1C1C1A"),
      Self::OnStrong => ("on-strong", "#141413", "#FCFCFA"),
      Self::OnStrongLine => ("on-strong-line", "#14141340", "#FCFCFA40"),
      Self::AddedGround => ("added-ground", "#17291C", "#E0F2E4"),
      Self::RemovedGround => ("removed-ground", "#311B19", "#FBE5E2"),
      Self::Scrim => ("scrim", "#000000A6", "#1C1C1A59"),
      Self::Shadow => ("shadow", "#00000099", "#1C1C1A33"),
      Self::StrongHover => ("strong-hover", "#FFFFFF", "#3A3A37"),
      Self::QuietHover => ("quiet-hover", "#3D3D39", "#CFCEC5"),
      Self::Focus => ("focus", "#A09F98", "#5E5D57"),
      Self::Selection => ("selection", "#2A4768", "#C7DCF5"),
    }
  }

  /// What the design calls it.
  pub fn name(self) -> &'static str {
    self.variable().0
  }

  pub fn value(self, theme: Theme) -> Color {
    let (_, dark, light) = self.variable();
    Color::from_hex(match theme {
      Theme::Dark => dark,
      Theme::Light => light,
    })
  }

  /// The role that lurq's own controls know it by. Two of ours they have nothing like.
  fn role(self) -> PaletteColor {
    match self {
      Self::Frame => PaletteColor::Canvas,
      Self::Panel => PaletteColor::Background,
      Self::Raised => PaletteColor::Card,
      Self::Raised2 => PaletteColor::Secondary,
      Self::Line => PaletteColor::Border,
      Self::Edge => PaletteColor::Input,
      Self::Text => PaletteColor::Foreground,
      Self::Soft => PaletteColor::MutedForeground,
      Self::Link => PaletteColor::Info,
      Self::Attention => PaletteColor::Warning,
      Self::Added => PaletteColor::Success,
      Self::Removed => PaletteColor::Destructive,
      Self::Strong => PaletteColor::Primary,
      Self::OnStrong => PaletteColor::PrimaryForeground,
      Self::AddedGround => PaletteColor::SuccessMuted,
      Self::RemovedGround => PaletteColor::DestructiveMuted,
      Self::Scrim => PaletteColor::Scrim,
      Self::StrongHover => PaletteColor::PrimaryHover,
      Self::QuietHover => PaletteColor::SecondaryHover,
      Self::Focus => PaletteColor::Ring,
      Self::Selection => PaletteColor::Selection,
      Self::OnStrongLine | Self::Shadow => PaletteColor::Extra(Arc::from(self.name())),
    }
  }
}

impl From<Shade> for PaletteColor {
  fn from(shade: Shade) -> Self {
    shade.role()
  }
}

impl From<Shade> for BackgroundColor {
  fn from(shade: Shade) -> Self {
    shade.role().into()
  }
}

impl From<Shade> for TextColor {
  fn from(shade: Shade) -> Self {
    shade.role().into()
  }
}

/// A type of the design: how large, how strong, and in which family. As it is, it is for one line; what wraps takes
/// `Type::Label.wrapped()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
  /// The title of a page.
  Heading,
  /// The question over an empty chat: as large as a heading, not as strong.
  Large,
  /// The title of a dialog.
  Title,
  /// What is said and written, and the sidebar.
  Body,
  Strong,
  /// Rows, buttons, menus: most of the window.
  Label,
  /// The name in such a row.
  Name,
  Caption,
  Code,
  /// The letter of a server.
  Badge,
}

impl Type {
  pub const ALL: [Self; 10] = [
    Self::Heading,
    Self::Large,
    Self::Title,
    Self::Body,
    Self::Strong,
    Self::Label,
    Self::Name,
    Self::Caption,
    Self::Code,
    Self::Badge,
  ];

  /// How large it is, in pixels.
  pub fn size(self) -> f32 {
    match self {
      Self::Heading | Self::Large => 22.0,
      Self::Title => 16.0,
      Self::Body | Self::Strong => 14.0,
      Self::Label | Self::Name => 13.0,
      Self::Caption | Self::Code => 12.0,
      Self::Badge => 10.0,
    }
  }

  fn weight(self) -> FontWeight {
    match self {
      Self::Heading | Self::Title => FontWeight::SemiBold,
      Self::Large | Self::Strong | Self::Name | Self::Badge => FontWeight::Medium,
      Self::Body | Self::Label | Self::Caption | Self::Code => FontWeight::Normal,
    }
  }

  /// All of it, for a text that is put together of several.
  pub fn style(self) -> TextStyle {
    let style = TextStyle {
      font_size: self.size(),
      weight: self.weight(),
      ..TextStyle::default()
    };
    match self {
      Self::Code => TextStyle {
        font_family: CODE.into(),
        line_height: CODE_LINE,
        // The font draws "->" and "!=" as one sign each. A command has to look like what it is.
        font_features: FontFeatures::new([FontFeature::disable(*b"liga"), FontFeature::disable(*b"calt")]),
        ..style
      },
      _ => TextStyle {
        font_family: UI.into(),
        line_height: UI_LINE,
        ..style
      },
    }
  }

  /// The same for a text that wraps: with room between its lines.
  pub fn wrapped(self) -> TypographyStyle {
    TypographyStyle::extra(self.wrapped_name())
  }

  fn wrapped_name(self) -> &'static str {
    match self {
      Self::Heading => "heading-wrapped",
      Self::Large => "large-wrapped",
      Self::Title => "title-wrapped",
      Self::Body => "body-wrapped",
      Self::Strong => "strong-wrapped",
      Self::Label => "label-wrapped",
      Self::Name => "name-wrapped",
      Self::Caption => "caption-wrapped",
      Self::Code => "code-wrapped",
      Self::Badge => "badge-wrapped",
    }
  }
}

impl From<Type> for TypographyStyle {
  fn from(of: Type) -> Self {
    match of {
      Type::Heading => Self::Heading,
      Type::Title => Self::Title,
      Type::Body => Self::Body,
      Type::Label => Self::Label,
      Type::Caption => Self::Caption,
      Type::Code => Self::Mono,
      Type::Large => Self::extra("large"),
      Type::Strong => Self::extra("strong"),
      Type::Name => Self::extra("name"),
      Type::Badge => Self::extra("badge"),
    }
  }
}

/// A distance of the design.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Space {
  Xxs,
  Xs,
  Sm,
  Md,
  Lg,
  Xl,
  Section,
}

impl Space {
  pub const ALL: [Self; 7] = [
    Self::Xxs,
    Self::Xs,
    Self::Sm,
    Self::Md,
    Self::Lg,
    Self::Xl,
    Self::Section,
  ];

  /// For what has to be reckoned with.
  pub const fn px(self) -> f32 {
    match self {
      Self::Xxs => 2.0,
      Self::Xs => 4.0,
      Self::Sm => 8.0,
      Self::Md => 12.0,
      Self::Lg => 16.0,
      Self::Xl => 24.0,
      Self::Section => 32.0,
    }
  }
}

impl From<Space> for SpacingSize {
  fn from(space: Space) -> Self {
    match space {
      Space::Xxs => Self::extra("2xs"),
      Space::Xs => Self::Xs,
      Space::Sm => Self::Sm,
      Space::Md => Self::Md,
      Space::Lg => Self::Lg,
      Space::Xl => Self::Xl,
      Space::Section => Self::Section,
    }
  }
}

impl From<Space> for SpacingValue {
  fn from(space: Space) -> Self {
    SpacingSize::from(space).into()
  }
}

impl From<Space> for Padding {
  fn from(space: Space) -> Self {
    SpacingSize::from(space).into()
  }
}

/// How round a corner of the design is.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Radius {
  /// Marks.
  Sm,
  /// Small buttons, and rows in a menu.
  Md,
  /// Buttons, fields, rows.
  Lg,
  /// Cards, menus, panes.
  Xl,
  /// Dialogs and the message box.
  Xxl,
  Full,
}

impl Radius {
  pub const ALL: [Self; 6] = [Self::Sm, Self::Md, Self::Lg, Self::Xl, Self::Xxl, Self::Full];

  pub const fn px(self) -> f32 {
    match self {
      Self::Sm => 4.0,
      Self::Md => 6.0,
      Self::Lg => 8.0,
      Self::Xl => 12.0,
      Self::Xxl => 16.0,
      Self::Full => 999.0,
    }
  }
}

impl From<Radius> for RadiusSize {
  fn from(radius: Radius) -> Self {
    match radius {
      Radius::Sm => Self::Sm,
      Radius::Md => Self::Md,
      Radius::Lg => Self::Lg,
      Radius::Xl => Self::Xl,
      Radius::Xxl => Self::extra("2xl"),
      Radius::Full => Self::Full,
    }
  }
}

impl From<Radius> for RadiusValue {
  fn from(radius: Radius) -> Self {
    RadiusSize::from(radius).into()
  }
}

/// The symbols: their names in the design, and where they are in the font.
const SYMBOL: &[(&str, char)] = &[
  ("archive", '\u{e041}'),
  ("arrow-down", '\u{e042}'),
  ("arrow-left", '\u{e048}'),
  ("arrow-right", '\u{e049}'),
  ("arrow-up", '\u{e04a}'),
  ("asterisk", '\u{e1ef}'),
  ("bot", '\u{e1bb}'),
  ("check", '\u{e06c}'),
  ("chevron-down", '\u{e06d}'),
  ("chevron-left", '\u{e06e}'),
  ("chevron-right", '\u{e06f}'),
  ("chevron-up", '\u{e070}'),
  ("chevrons-right", '\u{e073}'),
  ("chevrons-up-down", '\u{e211}'),
  ("circle", '\u{e076}'),
  ("circle-alert", '\u{e077}'),
  ("circle-dashed", '\u{e4b0}'),
  ("circle-dot", '\u{e345}'),
  ("circle-user", '\u{e461}'),
  ("copy", '\u{e09e}'),
  ("ellipsis", '\u{e0b6}'),
  ("eye", '\u{e0ba}'),
  ("eye-off", '\u{e0bb}'),
  ("file", '\u{e0c0}'),
  ("file-code", '\u{e0c3}'),
  ("file-diff", '\u{e317}'),
  ("file-text", '\u{e0cc}'),
  ("folder", '\u{e0d7}'),
  ("folders", '\u{e33f}'),
  ("git-branch", '\u{e0e2}'),
  ("globe", '\u{e0e8}'),
  ("hexagon", '\u{e0f3}'),
  ("image", '\u{e0f6}'),
  ("image-off", '\u{e1c0}'),
  ("list-filter", '\u{e460}'),
  ("loader-circle", '\u{e10a}'),
  ("lock", '\u{e10b}'),
  ("lock-open", '\u{e10c}'),
  ("maximize-2", '\u{e113}'),
  ("minimize-2", '\u{e11b}'),
  ("minus", '\u{e11c}'),
  ("panel-left", '\u{e12a}'),
  ("panel-right", '\u{e431}'),
  ("pencil", '\u{e1f9}'),
  ("pin", '\u{e259}'),
  ("pin-off", '\u{e2b6}'),
  ("plug", '\u{e37f}'),
  ("plus", '\u{e13d}'),
  ("search", '\u{e151}'),
  ("settings", '\u{e154}'),
  ("settings-2", '\u{e245}'),
  ("square", '\u{e167}'),
  ("square-check", '\u{e559}'),
  ("square-pen", '\u{e172}'),
  ("square-terminal", '\u{e20a}'),
  ("sticky-note", '\u{e303}'),
  ("trash-2", '\u{e18e}'),
  ("triangle-alert", '\u{e193}'),
  ("waves", '\u{e283}'),
  ("wrench", '\u{e1b1}'),
  ("x", '\u{e1b2}'),
  // As lurq's own controls call the same.
  ("alert-circle", '\u{e077}'),
  ("close", '\u{e1b2}'),
  ("more-horizontal", '\u{e0b6}'),
  ("spinner", '\u{e10a}'),
  ("warning", '\u{e193}'),
];

/// The look as one value of lurq.
pub fn definition() -> ThemeDefinition {
  let mut look = ThemeDefinition::neutral();
  look.light = palette(Theme::Light);
  look.dark = Some(palette(Theme::Dark));
  types(&mut look);
  for space in Space::ALL {
    look.spacing.set(space, space.px());
  }
  for radius in Radius::ALL {
    look.radii.set(radius, radius.px());
  }
  let sizes = [
    (ControlSize::Sm, height::ROW),
    (ControlSize::Md, height::LINE),
    (ControlSize::Lg, height::FIELD),
  ];
  for (size, height) in sizes {
    look.control_sizes.set(size, height);
  }
  let shadow: Arc<[BoxShadow]> = Arc::new([BoxShadow::new(0.0, 8.0, 24.0, Shade::Shadow)]);
  look.shadows.set(ShadowStyle::Sm, []);
  look.shadows.set(ShadowStyle::Md, shadow.clone());
  look.shadows.set(ShadowStyle::Lg, shadow);
  look.opacities.disabled = NOT_NOW;
  // The design has no colours for the syntax of code.
  look.code = CodeScheme::new();
  for (name, glyph) in SYMBOL {
    look.icons.set(*name, IconGlyph::new(SYMBOLS, *glyph));
  }
  controls::look(&mut look);
  menus::look(&mut look);
  dialogs::look(&mut look);
  text::look(&mut look);
  look
}

fn palette(theme: Theme) -> ThemePalette {
  let mut palette = match theme {
    Theme::Dark => ThemePalette::dark(),
    Theme::Light => ThemePalette::light(),
  };
  for shade in Shade::ALL {
    palette.set(shade, shade.value(theme));
  }
  // What lurq tells apart and the design doesn't.
  let same = [
    (PaletteColor::CardForeground, Shade::Text),
    (PaletteColor::Popover, Shade::Raised),
    (PaletteColor::PopoverForeground, Shade::Text),
    (PaletteColor::SecondaryForeground, Shade::Text),
    (PaletteColor::Muted, Shade::Raised2),
    (PaletteColor::Highlight, Shade::Raised2),
    (PaletteColor::HighlightForeground, Shade::Text),
    (PaletteColor::DestructiveForeground, Shade::OnStrong),
    (PaletteColor::DestructiveHover, Shade::Removed),
    (PaletteColor::WarningMuted, Shade::Raised),
    (PaletteColor::InfoMuted, Shade::Raised),
    (PaletteColor::Bar, Shade::Frame),
  ];
  for (role, shade) in same {
    palette.set(role, shade.value(theme));
  }
  palette
}

fn types(look: &mut ThemeDefinition) {
  let types = &mut look.typography;
  types.set_sans(UI);
  types.set_mono(CODE);
  for of in Type::ALL {
    types.set(of, of.style());
    let wrapped = TextStyle {
      line_height: LEADING,
      ..of.style()
    };
    types.set(of.wrapped(), wrapped);
  }
  let wrapped = |of: Type| TextStyle {
    line_height: LEADING,
    ..of.style()
  };
  let same = [
    (TypographyStyle::Button, Type::Name.style()),
    (TypographyStyle::FieldLabel, Type::Name.style()),
    (TypographyStyle::Link, Type::Body.style()),
    (TypographyStyle::Description, wrapped(Type::Label)),
    (TypographyStyle::Prose, wrapped(Type::Body)),
    (TypographyStyle::Article, wrapped(Type::Body)),
  ];
  for (role, style) in same {
    types.set(role, style);
  }
}

/// Gives an app the look, its fonts and its symbols.
pub fn install(app: &mut App) {
  let fonts = [
    include_bytes!("../fonts/inter/InterVariable.ttf").to_vec(),
    include_bytes!("../fonts/inter/InterVariable-Italic.ttf").to_vec(),
    include_bytes!("../fonts/jetbrains-mono/JetBrainsMono.ttf").to_vec(),
    include_bytes!("../fonts/lucide/lucide.ttf").to_vec(),
  ];
  app.install_fonts(fonts, [] as [(&str, &str); 0]);
  app.set_generic_family(GenericFamily::SansSerif, UI);
  app.set_generic_family(GenericFamily::Monospace, CODE);
  app.theme().apply(definition());
  show(app.theme(), Theme::default());
}

/// Dark or light, at once and everywhere, whatever the system prefers.
pub fn show(look: &lurq::app::theme::Theme, theme: Theme) {
  look.set_preferred_appearance(Some(match theme {
    Theme::Dark => Appearance::Dark,
    Theme::Light => Appearance::Light,
  }));
}
