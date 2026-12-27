use lurq::components::Column;
use lurq::layout::quad::QuadContent;
use simpleharness_link::question::Picked;
use simpleharness_link::settings::Theme;
use simpleharness_ui::answers::Answers;
use simpleharness_ui::question::Answer;

use crate::support::Screen;

const LONG: &str = "The first line\nThe second line\nThe third line\nWhich should we keep?";
const SAID: &str = "New York, Boston, San Diego\nKeep the rest\nin a separate file\nfor later.";

fn card(theme: Theme) -> Screen {
  let mut screen = Screen::in_theme(theme, (420, 520), |_| {
    let picked = Picked {
      labels: vec!["New\nYork".into(), "Boston".into(), "San\r\n  Diego".into()],
      words: Some("Keep the rest\nin a separate file\nfor later.".into()),
    };
    let answers = [
      Answer::for_card(LONG, &picked),
      Answer::for_card("When?", &Picked::default()),
    ];
    Column::new()
      .child(Answers {
        id: "answers".into(),
        answers: answers.into(),
        closed: false,
      })
      .into()
  });
  screen.settle();
  screen
}

#[test]
fn answers_cut_only_the_question_and_keep_choices_above_the_multiline_note() {
  for theme in [Theme::Dark, Theme::Light] {
    let mut screen = card(theme);
    let pair = format!("{LONG} {SAID}");
    assert_eq!(screen.said("answers-0", "a11y_name").as_deref(), Some(pair.as_str()));
    assert_eq!(screen.label("answers-1"), "When? Not answered");
    assert!(!screen.is_there("answers-1-question"));
    let prompt = "answers-0-question";
    assert_eq!(screen.label(prompt), pair);
    let two = screen.bounds(prompt).height;
    assert!((38.0..=40.0).contains(&two), "{two}");
    let texts: Vec<_> = screen
      .painted()
      .into_iter()
      .filter_map(|quad| match quad.content {
        QuadContent::Text { text, .. } => Some(text.to_string()),
        _ => None,
      })
      .collect();
    assert!(texts.iter().any(|text| text.ends_with('…')), "{texts:?}");
    assert!(texts.iter().any(|text| text == SAID), "{texts:?}");
    screen.picture(&format!("answers-{theme:?}"));
    screen.key("Tab");
    assert_eq!(screen.focus().as_deref(), Some(prompt));
    screen.key("Enter");
    screen.settle();
    assert_eq!(screen.said(prompt, "a11y_expanded").as_deref(), Some("true"));
    assert!(screen.bounds(prompt).height >= 2.0 * two - 1.0);
    screen.click(prompt);
    screen.settle();
    assert_eq!(screen.bounds(prompt).height, two);
    assert_eq!(screen.said(prompt, "a11y_expanded").as_deref(), Some("false"));
    assert!(screen.shows(SAID));
  }
}
