use lurq::app::App;
use lurq::app::ctx::Ctx;
use lurq::app::theme::{IconGlyph, IconSvg, Theme, ThemeDefinition, TypographyStyle};
use lurq::app::window::Appearance;
use lurq::components::{Text, TextOverflow};
use lurq::layout::glass::Glass;
use lurq::layout::text_style::{FontWeight, TextStyle};
use lurq::node::color::Color;
use lurq::ui::{Icon, RichTextEditor, RichTextEditorPart as Part};
use simpleharness_link::settings;
use simpleharness_ui::theme::{Shade, Type, icon};

pub const MARGIN: f32 = 16.0;
pub const TOUCH: f32 = 44.0;
pub const BAR: f32 = 54.0;
pub const ROW: f32 = 52.0;
pub const BUBBLE: f32 = 20.0;
pub const GROUP: f32 = 26.0;
pub const SHEET: f32 = 38.0;
pub const PRESSED: f32 = 0.6;
pub const NOT_NOW: f32 = 0.5;
pub const WHITE: Color = Color::new(255, 255, 255, 255);
const WRAPPED: f32 = 1.3;
const CODE_WRAPPED: f32 = 1.5;

const SYMBOLS: &str = "lucide";
const SYMBOL: &[(&str, char)] = &[
  ("bell", '\u{e059}'),
  ("camera", '\u{e064}'),
  ("camera-off", '\u{e065}'),
  ("circle-help", '\u{e082}'),
  ("corner-up-left", '\u{e0a7}'),
  ("flashlight", '\u{e0d3}'),
  ("hand", '\u{e1d7}'),
  ("images", '\u{e5c4}'),
  ("loader", '\u{e109}'),
  ("message-square", '\u{e117}'),
  ("monitor", '\u{e11d}'),
  ("monitor-smartphone", '\u{e3a2}'),
  ("moon", '\u{e11e}'),
  ("qr-code", '\u{e1df}'),
  ("scan-face", '\u{e371}'),
  ("server", '\u{e153}'),
  ("server-off", '\u{e1ea}'),
  ("share", '\u{e155}'),
  ("shield-question", '\u{e40e}'),
];
/// The theme follows the iPhone by itself, and its one `codex` would keep the colour of the other look.
const LOGO: &[(&str, &str)] = &[
  ("codex-on-dark", include_str!("../../ui/logos/codex-white.svg")),
  ("codex-on-light", include_str!("../../ui/logos/codex-black.svg")),
];

/// Text styles of Apple at their usual sizes. The theme makes them larger with the size that is set on the iPhone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Size {
  LargeTitle,
  Title2,
  Title3,
  Body,
  BodyMedium,
  BodyStrong,
  Subhead,
  SubheadMedium,
  SubheadStrong,
  Footnote,
  Command,
  CommandSmall,
  Code,
}

impl Size {
  pub const ALL: [Self; 13] = [
    Self::LargeTitle,
    Self::Title2,
    Self::Title3,
    Self::Body,
    Self::BodyMedium,
    Self::BodyStrong,
    Self::Subhead,
    Self::SubheadMedium,
    Self::SubheadStrong,
    Self::Footnote,
    Self::Command,
    Self::CommandSmall,
    Self::Code,
  ];

  fn names(self) -> [&'static str; 2] {
    match self {
      Self::LargeTitle => ["phone-large-title", "phone-large-title-wrapped"],
      Self::Title2 => ["phone-title-2", "phone-title-2-wrapped"],
      Self::Title3 => ["phone-title-3", "phone-title-3-wrapped"],
      Self::Body => ["phone-body", "phone-body-wrapped"],
      Self::BodyMedium => ["phone-body-medium", "phone-body-medium-wrapped"],
      Self::BodyStrong => ["phone-body-strong", "phone-body-strong-wrapped"],
      Self::Subhead => ["phone-subhead", "phone-subhead-wrapped"],
      Self::SubheadMedium => ["phone-subhead-medium", "phone-subhead-medium-wrapped"],
      Self::SubheadStrong => ["phone-subhead-strong", "phone-subhead-strong-wrapped"],
      Self::Footnote => ["phone-footnote", "phone-footnote-wrapped"],
      Self::Command => ["phone-command", "phone-command-wrapped"],
      Self::CommandSmall => ["phone-command-small", "phone-command-small-wrapped"],
      Self::Code => ["phone-code", "phone-code-wrapped"],
    }
  }

  fn px(self) -> f32 {
    match self {
      Self::LargeTitle => 34.0,
      Self::Title2 => 22.0,
      Self::Title3 => 20.0,
      Self::Body | Self::BodyMedium | Self::BodyStrong => 17.0,
      Self::Command => 16.0,
      Self::Subhead | Self::SubheadMedium | Self::SubheadStrong => 15.0,
      Self::Footnote | Self::CommandSmall => 13.0,
      Self::Code => 12.0,
    }
  }

  fn weight(self) -> FontWeight {
    match self {
      Self::LargeTitle | Self::Title2 | Self::Title3 | Self::BodyStrong | Self::SubheadStrong => FontWeight::SemiBold,
      Self::BodyMedium | Self::SubheadMedium => FontWeight::Medium,
      Self::Body | Self::Subhead | Self::Footnote | Self::Command | Self::CommandSmall | Self::Code => {
        FontWeight::Normal
      }
    }
  }

  fn of_the_desktop(self) -> Type {
    match self {
      Self::Command | Self::CommandSmall | Self::Code => Type::Code,
      _ => Type::Body,
    }
  }

  fn styles(self) -> [TextStyle; 2] {
    let like = self.of_the_desktop();
    let line = TextStyle {
      font_size: self.px(),
      line_height: (like.line() / like.size() * self.px()).round() / self.px(),
      weight: self.weight(),
      ..like.style()
    };
    let wrapped = TextStyle {
      line_height: if self == Self::Code { CODE_WRAPPED } else { WRAPPED },
      ..line.clone()
    };
    [line, wrapped]
  }

  pub fn wrapped(self) -> TypographyStyle {
    TypographyStyle::extra(self.names()[1])
  }
}

impl From<Size> for TypographyStyle {
  fn from(size: Size) -> Self {
    Self::extra(size.names()[0])
  }
}

pub fn install(app: &App) {
  let mut look = simpleharness_ui::theme::definition();
  for size in Size::ALL {
    for (name, style) in size.names().into_iter().zip(size.styles()) {
      look.typography.set(TypographyStyle::extra(name), style);
    }
  }
  for (name, glyph) in SYMBOL {
    look.icons.set(*name, IconGlyph::new(SYMBOLS, *glyph));
  }
  for (name, logo) in LOGO {
    look.icons.set_svg(*name, IconSvg::colored(*logo));
  }
  replies(&mut look);
  app.theme().apply(look);
}

fn replies(look: &mut ThemeDefinition) {
  const APART: f32 = 12.0;
  look.ui.patch::<RichTextEditor>(|rules| {
    let headings = [
      (Part::Heading1, Size::Title2),
      (Part::Heading2, Size::Title3),
      (Part::Heading3, Size::BodyStrong),
      (Part::Heading4, Size::BodyStrong),
      (Part::Heading5, Size::BodyStrong),
      (Part::Heading6, Size::BodyStrong),
    ];
    let rules = rules
      .base(Part::Content, |part| part.typography(Size::Body.wrapped()).gap(APART))
      .base(Part::TableHeader, |part| part.typography(Size::SubheadMedium.wrapped()))
      .base(Part::TableCell, |part| part.typography(Size::Subhead.wrapped()));
    headings.into_iter().fold(rules, |rules, (heading, size)| {
      rules.base(heading, move |part| part.typography(size.wrapped()))
    })
  });
  let code = Size::Command.px() / Size::Body.px();
  look.text_marks.code.font_size_scale = Some(code);
}

/// `None` follows the iPhone.
pub fn shows_in(look: &Theme, theme: Option<settings::Theme>) {
  look.set_preferred_appearance(theme.map(|theme| match theme {
    settings::Theme::Light => Appearance::Light,
    settings::Theme::Dark => Appearance::Dark,
  }));
}

pub fn line(text: &str, size: Size, shade: Shade) -> Text {
  Text::new(text).variant(size).color(shade)
}

pub fn short_line(text: &str, size: Size, shade: Shade) -> Text {
  line(text, size, shade)
    .text_overflow(TextOverflow::Elipsis)
    .min_width(0.0)
    .flex_shrink(1.0)
}

pub fn wrapped(text: &str, size: Size, shade: Shade) -> Text {
  Text::new(text).variant(size.wrapped()).color(shade)
}

#[expect(clippy::disallowed_methods, reason = "the name is looked up here")]
#[track_caller]
pub fn symbol(name: &'static str) -> Icon {
  let is_own = SYMBOL
    .iter()
    .map(|(name, _)| *name)
    .chain(LOGO.iter().map(|(name, _)| *name))
    .any(|own| own == name);
  if is_own { Icon::new(name) } else { icon(name) }
}

pub fn is_dark(ctx: &Ctx) -> bool {
  ctx.theme().appearance() == Appearance::Dark
}

/// `None` if the person wants nothing to show through.
pub fn glass(ctx: &Ctx) -> Option<Glass> {
  let tint = match is_dark(ctx) {
    true => Color::from_hex("#3A3A37A6"),
    false => Color::from_hex("#FFFFFFB3"),
  };
  (!ctx.window().system.reduce_transparency).then(|| Glass::regular().tint(tint))
}
