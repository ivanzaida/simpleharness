pub(crate) mod code;
mod controls;
mod dialogs;
mod icon;
mod menus;
pub(crate) mod terminal;
pub(crate) mod text;

use std::sync::Arc;

use lurq::app::App;
use lurq::app::theme::{
  ControlSize, IconGlyph, IconSvg, PaletteColor, RadiusSize, ShadowStyle, SpacingSize, ThemeBreakpoints,
  ThemeDefinition, ThemePalette, TypographyStyle,
};
use lurq::app::window::Appearance;
use lurq::components::Text;
use lurq::layout::text_style::{FontFeature, FontFeatures, FontWeight, GenericFamily, TextStyle};
use lurq::node::color::Color;
use lurq::node::padding::Padding;
use lurq::node::{BackgroundColor, BoxShadow, RadiusValue, SpacingValue, TextColor};
use simpleharness_link::settings::Theme;

pub(crate) use self::icon::has_symbol;
pub use self::icon::{icon, leave_unknown_symbols_empty};
use crate::{marks, motion, to_the_end};

const UI: &str = "Inter Variable";
const CODE: &str = "JetBrains Mono";
const SYMBOLS: &str = "lucide";

const LEADING: f32 = 1.5;
/// How high the lines of the two fonts are by themselves, which the design leaves as it is where nothing wraps, but for a
/// whole number of pixels: with a part of one all that stands below is smeared over two rows of them.
const UI_LINE: f32 = 1.21;
const CODE_LINE: f32 = 1.32;

pub const NOT_NOW: f32 = 0.45;

pub mod height {
  pub const PANE_BUTTON: f32 = 24.0;
  pub const ROW: f32 = 28.0;
  pub const LINE: f32 = 32.0;
  pub const FIELD: f32 = 36.0;
  pub const TITLE_BAR: f32 = 44.0;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Shade {
  Frame,
  Panel,
  Raised,
  Raised2,
  Line,
  Edge,
  Text,
  Soft,
  Link,
  Attention,
  Added,
  Removed,
  CodeKeyword,
  CodeString,
  CodeNumber,
  CodeFunction,
  CodeType,
  Strong,
  OnStrong,
  OnStrongLine,
  AddedGround,
  RemovedGround,
  Scrim,
  Shadow,
  StrongHover,
  QuietHover,
  Focus,
  Selection,
}

impl Shade {
  pub const ALL: [Self; 28] = [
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
    Self::CodeKeyword,
    Self::CodeString,
    Self::CodeNumber,
    Self::CodeFunction,
    Self::CodeType,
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
      Self::CodeKeyword => ("code-keyword", "#B9A5E0", "#6A4BB0"),
      Self::CodeString => ("code-string", "#B2CB8F", "#5F6A14"),
      Self::CodeNumber => ("code-number", "#DCB380", "#7A5010"),
      Self::CodeFunction => ("code-function", "#9FC7E8", "#456294"),
      Self::CodeType => ("code-type", "#78C5BD", "#0F706C"),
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
      Self::OnStrongLine
      | Self::Shadow
      | Self::CodeKeyword
      | Self::CodeString
      | Self::CodeNumber
      | Self::CodeFunction
      | Self::CodeType => PaletteColor::Extra(Arc::from(self.name())),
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

/// The design has no colour for it.
pub(crate) fn pointed_in_pane() -> PaletteColor {
  PaletteColor::extra("pointed-in-pane")
}

/// For one line only: a text that wraps takes `.wrapped()`.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Type {
  Heading,
  Large,
  Title,
  Body,
  Strong,
  Label,
  Name,
  Caption,
  Code,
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

  pub fn line(self) -> f32 {
    let of_the_font = match self {
      Self::Code => CODE_LINE,
      _ => UI_LINE,
    };
    (of_the_font * self.size()).round()
  }

  pub fn wrapped_line(self) -> f32 {
    (LEADING * self.size()).ceil()
  }

  fn weight(self) -> FontWeight {
    match self {
      Self::Heading | Self::Title => FontWeight::SemiBold,
      Self::Large | Self::Strong | Self::Name | Self::Badge => FontWeight::Medium,
      Self::Body | Self::Label | Self::Caption | Self::Code => FontWeight::Normal,
    }
  }

  pub fn style(self) -> TextStyle {
    let style = TextStyle {
      font_size: self.size(),
      line_height: self.line() / self.size(),
      weight: self.weight(),
      ..TextStyle::default()
    };
    match self {
      Self::Code => TextStyle {
        font_family: CODE.into(),
        // The font draws "->" and "!=" as one sign each. A command has to look like what it is.
        font_features: FontFeatures::new([FontFeature::disable(*b"liga"), FontFeature::disable(*b"calt")]),
        ..style
      },
      _ => TextStyle {
        font_family: UI.into(),
        ..style
      },
    }
  }

  fn wrapped_style(self) -> TextStyle {
    TextStyle {
      line_height: self.wrapped_line() / self.size(),
      ..self.style()
    }
  }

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

/// For a text that counts: with digits of other widths all behind it would move with each second.
pub(crate) fn even_digits(text: Text) -> Text {
  text.font_features(EVEN_DIGITS)
}

pub(crate) fn with_even_digits(of: Type) -> TextStyle {
  TextStyle {
    font_features: FontFeatures::new(EVEN_DIGITS),
    ..of.style()
  }
}

const EVEN_DIGITS: [FontFeature; 1] = [FontFeature::enable(*b"tnum")];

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Radius {
  Sm,
  Md,
  Lg,
  Xl,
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

const SYMBOL: &[(&str, char)] = &[
  ("archive", '\u{e041}'),
  ("archive-restore", '\u{e2cd}'),
  ("arrow-down", '\u{e042}'),
  ("arrow-left", '\u{e048}'),
  ("arrow-right", '\u{e049}'),
  ("arrow-up", '\u{e04a}'),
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
  ("circle-arrow-up", '\u{e07b}'),
  ("circle-check", '\u{e226}'),
  ("circle-dashed", '\u{e4b0}'),
  ("circle-dot", '\u{e345}'),
  ("circle-pause", '\u{e07f}'),
  ("circle-user", '\u{e461}'),
  ("clock", '\u{e087}'),
  ("copy", '\u{e09e}'),
  ("corner-left-up", '\u{e0a4}'),
  ("download", '\u{e0b2}'),
  ("ellipsis", '\u{e0b6}'),
  ("external-link", '\u{e0b9}'),
  ("eye", '\u{e0ba}'),
  ("eye-off", '\u{e0bb}'),
  ("file", '\u{e0c0}'),
  ("file-code", '\u{e0c3}'),
  ("file-diff", '\u{e317}'),
  ("file-text", '\u{e0cc}'),
  ("fold-vertical", '\u{e43c}'),
  ("folder", '\u{e0d7}'),
  ("folder-plus", '\u{e0d9}'),
  ("folders", '\u{e33f}'),
  ("gauge", '\u{e1bf}'),
  ("git-branch", '\u{e0e2}'),
  ("globe", '\u{e0e8}'),
  ("hard-drive", '\u{e0ed}'),
  ("history", '\u{e1f5}'),
  ("house", '\u{e0f5}'),
  ("image", '\u{e0f6}'),
  ("image-off", '\u{e1c0}'),
  ("key-round", '\u{e4a3}'),
  ("keyboard", '\u{e284}'),
  ("layout-list", '\u{e1d9}'),
  ("list-checks", '\u{e1d0}'),
  ("list-filter", '\u{e460}'),
  ("loader-circle", '\u{e10a}'),
  ("lock", '\u{e10b}'),
  ("lock-open", '\u{e10c}'),
  ("log-out", '\u{e10e}'),
  ("maximize-2", '\u{e113}'),
  ("messages-square", '\u{e40d}'),
  ("minimize-2", '\u{e11b}'),
  ("minus", '\u{e11c}'),
  ("monitor", '\u{e11d}'),
  ("monitor-off", '\u{e1dc}'),
  ("monitor-smartphone", '\u{e3a2}'),
  ("move", '\u{e121}'),
  ("panel-left", '\u{e12a}'),
  ("panel-right", '\u{e431}'),
  ("pause", '\u{e12e}'),
  ("pencil", '\u{e1f9}'),
  ("plug", '\u{e37f}'),
  ("plus", '\u{e13d}'),
  ("refresh-cw", '\u{e145}'),
  ("rotate-ccw", '\u{e148}'),
  ("rotate-cw", '\u{e149}'),
  ("scan-search", '\u{e537}'),
  ("search", '\u{e151}'),
  ("settings", '\u{e154}'),
  ("settings-2", '\u{e245}'),
  ("shield", '\u{e158}'),
  ("sparkles", '\u{e412}'),
  ("split", '\u{e440}'),
  ("square", '\u{e167}'),
  ("square-check", '\u{e559}'),
  ("square-pen", '\u{e172}'),
  ("square-terminal", '\u{e20a}'),
  ("sticky-note", '\u{e303}'),
  ("target", '\u{e180}'),
  ("terminal", '\u{e181}'),
  ("trash-2", '\u{e18e}'),
  ("triangle-alert", '\u{e193}'),
  ("user", '\u{e19f}'),
  ("users", '\u{e1a4}'),
  ("wrench", '\u{e1b1}'),
  ("x", '\u{e1b2}'),
  ("zoom-in", '\u{e1b6}'),
];

/// The names by which lurq's own controls ask for some of them.
const SAME_SYMBOL: &[(&str, char)] = &[
  ("alert-circle", '\u{e077}'),
  ("close", '\u{e1b2}'),
  ("eyedropper", '\u{e13b}'),
  ("help-circle", '\u{e082}'),
  ("info", '\u{e0f9}'),
  ("more-horizontal", '\u{e0b6}'),
  ("refresh", '\u{e145}'),
  ("spinner", '\u{e10a}'),
  ("warning", '\u{e193}'),
];

const LOGO: &[(&str, &str)] = &[
  ("claude", include_str!("../logos/claude.svg")),
  ("deepseek", include_str!("../logos/deepseek.svg")),
];

const CODEX: &str = "codex";

fn codex(theme: Theme) -> IconSvg {
  IconSvg::colored(match theme {
    Theme::Dark => include_str!("../logos/codex-white.svg"),
    Theme::Light => include_str!("../logos/codex-black.svg"),
  })
}

pub(crate) fn letter(symbol: &str) -> char {
  let known = SYMBOL.iter().find(|(name, _)| *name == symbol);
  known.map(|(_, letter)| *letter).expect("it is a symbol of ours")
}

pub fn symbols() -> impl Iterator<Item = &'static str> {
  let logos = LOGO.iter().map(|(name, _)| *name);
  SYMBOL.iter().map(|(name, _)| *name).chain(logos).chain([CODEX])
}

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
  // Nothing of ours looks at them, and with each that the width of the window crosses lurq renders all of its components.
  look.breakpoints = ThemeBreakpoints {
    sm: 0.0,
    md: 0.0,
    lg: 0.0,
    xl: 0.0,
  };
  for (name, glyph) in SYMBOL.iter().chain(SAME_SYMBOL) {
    look.icons.set(*name, IconGlyph::new(SYMBOLS, *glyph));
  }
  for (name, logo) in LOGO {
    look.icons.set_svg(*name, IconSvg::colored(*logo));
  }
  look.icons.set_svg(CODEX, codex(Theme::default()));
  motion::look(&mut look);
  controls::look(&mut look);
  menus::look(&mut look);
  dialogs::look(&mut look);
  text::look(&mut look);
  code::look(&mut look);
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
  terminal::look(&mut palette, theme);
  palette.set(pointed_in_pane(), Shade::Raised.value(theme).with_opacity(0.5));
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
    types.set(of.wrapped(), of.wrapped_style());
  }
  let same = [
    (TypographyStyle::Button, Type::Name.style()),
    (TypographyStyle::FieldLabel, Type::Name.style()),
    (TypographyStyle::Link, Type::Body.style()),
    (TypographyStyle::Description, Type::Label.wrapped_style()),
    (TypographyStyle::Prose, Type::Body.wrapped_style()),
    (TypographyStyle::Article, Type::Body.wrapped_style()),
  ];
  for (role, style) in same {
    types.set(role, style);
  }
}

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
  for keyframes in [menus::grows()]
    .into_iter()
    .chain(marks::keyframes())
    .chain([to_the_end::keyframes()])
    .chain(motion::keyframes())
  {
    app.theme().set_keyframes(keyframes);
  }
  app.theme().set_reduce_fades(true);
  show(app.theme(), Theme::default());
}

pub fn show(look: &lurq::app::theme::Theme, theme: Theme) {
  let appearance = Some(match theme {
    Theme::Dark => Appearance::Dark,
    Theme::Light => Appearance::Light,
  });
  // An icon that is set renders all that show one, even if it is the same as before.
  if look.preferred_appearance() != appearance {
    look.set_icon_svg(CODEX, codex(theme));
    look.set_preferred_appearance(appearance);
  }
}
