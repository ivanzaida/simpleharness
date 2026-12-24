use lurq::app::theme::{CodeScheme, CodeStyle, ThemeDefinition};
use lurq::code::{lookup_names, token};

use super::Shade;

/// Whatever is not here, such as a name, a key, an operator or a bracket, has the colour of the text.
const SHADES: [(&str, Shade); 19] = [
  (token::KEYWORD, Shade::CodeKeyword),
  (token::VARIABLE_BUILTIN, Shade::CodeKeyword),
  (token::STRING, Shade::CodeString),
  (token::REGEX, Shade::CodeString),
  (token::NUMBER, Shade::CodeNumber),
  (token::CONSTANT, Shade::CodeNumber),
  (token::ATTRIBUTE, Shade::CodeNumber),
  (token::FUNCTION, Shade::CodeFunction),
  (token::TAG, Shade::CodeFunction),
  (token::TYPE, Shade::CodeType),
  (token::NAMESPACE, Shade::CodeType),
  (token::COMMENT, Shade::Soft),
  (token::MARKUP_HEADING, Shade::CodeKeyword),
  (token::MARKUP_BOLD, Shade::CodeType),
  (token::MARKUP_ITALIC, Shade::CodeType),
  (token::MARKUP_CODE, Shade::CodeString),
  (token::MARKUP_LINK, Shade::CodeFunction),
  (token::MARKUP_LIST, Shade::CodeNumber),
  (token::MARKUP_QUOTE, Shade::Soft),
];

pub(crate) fn shade_of(token: &str) -> Option<Shade> {
  let shade = |name: &str| SHADES.iter().find(|(of, _)| *of == name).map(|(_, shade)| *shade);
  lookup_names(token).find_map(shade)
}

pub fn look(look: &mut ThemeDefinition) {
  look.code = SHADES.iter().fold(CodeScheme::new(), |scheme, (token, shade)| {
    scheme.style(*token, CodeStyle::new().foreground(*shade))
  });
}
