use std::sync::Arc;

use lurq::app::theme::{
  BorderSize, MarkdownBlockStyle, MarkdownFocusRing, MarkdownInlineStyle, MarkdownLinkState, MarkdownTextStyle,
  TextMarkStyle, ThemeDefinition, ThemeMarkdown, ThemeTextMarks,
};
use lurq::layout::text_style::{FontWeight, TextUnderline};
use lurq::node::border::Border;
use lurq::node::color::Color;
use lurq::node::padding::Padding;
use lurq::ui::{CodeBlock, FontFamily, PartStyle, Recipe, RichTextEditor, RichTextEditorPart as Part, TOOLTIP_DELAY};

use super::{CODE, Radius, SYMBOLS, Shade, Space, Type};
use crate::reply::block;

const NOTHING: Color = Color::new(0, 0, 0, 0);
pub const APART: Space = Space::Sm;
pub const SMALL: &str = "small";
/// lurq cuts a wider number: "44." in `Type::Body` and the gap behind it have just room.
const ROOM_FOR_A_NUMBER: f32 = 28.0;

/// lurq draws a document with the parts of its editor.
pub fn look(look: &mut ThemeDefinition) {
  look.ui.patch::<RichTextEditor>(document);
  look.ui.set_renderer::<CodeBlock>(Arc::new(block::drawn));
  marks(&mut look.text_marks);
  links(&mut look.markdown, look.border_sizes.get(BorderSize::Sm));
}

fn document(rules: Recipe) -> Recipe {
  let line = || Border::inside(BorderSize::Sm, Shade::Line);
  let heading = |of: Type| move |part: PartStyle| part.typography(of.wrapped()).padding_top(Space::Xs);
  let rules = rules
    .base(Part::Content, |part| {
      part
        .typography(Type::Body.wrapped())
        .line_height(super::LEADING)
        .foreground(Shade::Text)
        .gap(APART)
    })
    .base(Part::Heading1, heading(Type::Heading))
    .base(Part::Heading2, heading(Type::Title))
    .base(Part::Heading3, heading(Type::Strong))
    .base(Part::Heading4, heading(Type::Strong))
    .base(Part::Heading5, heading(Type::Strong))
    .base(Part::Heading6, |part| {
      heading(Type::Strong)(part).foreground(Shade::Soft)
    })
    .base(Part::Bullet, |part| part.gap(Space::Xs))
    .base(Part::BulletMark, |part| {
      part.width(Space::Xs.px()).foreground(Shade::Soft)
    })
    .base(Part::Ordered, |part| {
      part.padding_start(ROOM_FOR_A_NUMBER).gap(Space::Xs)
    })
    .base(Part::OrderedMark, |part| part.foreground(Shade::Soft))
    .base(Part::Checklist, |part| part.gap(Space::Xs))
    .base(Part::ChecklistChecked, |part| {
      part.gap(Space::Xs).foreground(Shade::Text)
    })
    .base(Part::ChecklistMark, |part| {
      part.border(Border::inside(BorderSize::Sm, Shade::Edge))
    })
    .base(Part::Quote, |part| {
      part.padding_start(Space::Md).foreground(Shade::Soft)
    })
    .base(Part::QuoteMark, |part| {
      part.width(Space::Xxs.px()).foreground(Shade::Edge)
    })
    .base(Part::Divider, |part| part.background(Shade::Line))
    .base(Part::Table, |part| part.border(line()).radius(Radius::Lg))
    .base(Part::TableHeader, |part| {
      part.weight(FontWeight::Medium).background(NOTHING).padding_y(Space::Sm)
    })
    .base(Part::TableCell, |part| {
      part.font_family(FontFamily::Sans).padding_y(Space::Sm)
    })
    .base(Part::TableStripe, |part| part.background(NOTHING))
    .state(SMALL, Part::Content, |part| {
      part.typography(Type::Label.wrapped()).gap(Space::Xs)
    })
    .state(SMALL, Part::Heading1, |part| part.typography(Type::Strong.wrapped()));
  let others = [
    Part::Heading2,
    Part::Heading3,
    Part::Heading4,
    Part::Heading5,
    Part::Heading6,
  ];
  others.into_iter().fold(rules, |rules, heading| {
    rules.state(SMALL, heading, |part| part.typography(Type::Name.wrapped()))
  })
}

fn marks(marks: &mut ThemeTextMarks) {
  let code = Type::Code.style();
  marks.bold.weight = Some(FontWeight::SemiBold);
  marks.code = TextMarkStyle {
    font_family: Some(CODE.into()),
    font_size_scale: Some(Type::Code.size() / Type::Body.size()),
    font_features: Some(code.font_features),
    background: Some(Shade::Raised.into()),
    background_radius: Radius::Sm.px(),
    padding: Space::Xs.px(),
    height_of_type: Some((1.25, Space::Xxs.px())),
    ..TextMarkStyle::default()
  };
}

/// The line is there at rest as well, for lurq gives a link under the pointer nothing but other colours.
pub fn link() -> MarkdownInlineStyle {
  MarkdownInlineStyle {
    text: MarkdownTextStyle {
      color: Some(Shade::Link.into()),
      underline: Some(TextUnderline {
        color: Some(NOTHING),
        ..TextUnderline::new()
      }),
      ..MarkdownTextStyle::default()
    },
  }
}

/// The letters of its font stand on the line, and a sign beside words in the middle of them.
pub fn sign() -> MarkdownInlineStyle {
  const LOWER: f32 = -0.13;
  MarkdownInlineStyle {
    text: MarkdownTextStyle {
      baseline_shift: Some(LOWER),
      color: Some(Shade::Soft.into()),
      font_family: Some(SYMBOLS.into()),
      ..MarkdownTextStyle::default()
    },
  }
}

fn links(look: &mut ThemeMarkdown, edge: f32) {
  for text in [&mut look.table_header.text, &mut look.table_cell.text] {
    text.font_size_scale = Some(Type::Label.size() / Type::Body.size());
    text.line_height = Some(Type::Label.wrapped_line() / Type::Label.size());
  }
  look.link_hovered = MarkdownLinkState::new().underline_color(Shade::Link);
  look.link_focused = MarkdownLinkState::new();
  look.link_focus_ring = Some(MarkdownFocusRing::new(2.0, Shade::Focus).radius(Radius::Sm.px()));
  look.link_tooltip_delay = TOOLTIP_DELAY;
  // It is given in lines already.
  look.link_tooltip_max_width = None;
  look.link_tooltip = MarkdownInlineStyle {
    text: MarkdownTextStyle {
      font_size: Some(Type::Caption.size()),
      // lurq has one look for all hints of links, whether they have one line or several.
      line_height: Some(Type::Caption.wrapped_line() / Type::Caption.size()),
      color: Some(Shade::Text.into()),
      ..MarkdownTextStyle::default()
    },
  };
  look.link_tooltip_box = MarkdownBlockStyle {
    background: Some(Shade::Raised.into()),
    border_color: Some(Shade::Edge.into()),
    border_width: Some(edge),
    radius: Some(Radius::Md.px()),
    padding: Some(Padding::symmetric(Space::Sm.px(), Space::Xs.px())),
  };
}
