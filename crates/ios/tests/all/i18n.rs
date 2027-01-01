use simpleharness_ios::start::TEXTS;
use simpleharness_ui::i18n::check::Crate;

#[test]
fn i18n_has_every_text_of_the_phone_and_none_too_many() {
  let faults = Crate::read("ios", &TEXTS).faults();
  assert!(faults.is_empty(), "\n{}", faults.join("\n"));
}
