//! How two texts differ, line by line. What is expected of the samples is what git 2.56 says of them.

use std::ops::Range;
use std::time::{Duration, Instant};

use simpleharness_link::changes::Lines;
use simpleharness_link::diff::{Change, Comparison, compare};

/// Checks the changes, by their lines before and after, and that the counts fit to them.
#[track_caller]
fn differ(before: &str, after: &str, expected: &[(Range<usize>, Range<usize>)]) {
  let count = |lines: &Range<usize>| lines.len() as u64;
  let expected = Comparison {
    changes: expected
      .iter()
      .cloned()
      .map(|(before, after)| Change { before, after })
      .collect(),
    lines: Lines {
      added: expected.iter().map(|(_, after)| count(after)).sum(),
      removed: expected.iter().map(|(before, _)| count(before)).sum(),
    },
  };
  assert_eq!(compare(before, after), expected);
  holds(before, after);
}

/// Whatever comes out: what lies around the changes is the same in both texts, and no change is empty or touches the one
/// before it.
#[track_caller]
fn holds(before: &str, after: &str) {
  let lines = |text| str::split_inclusive(text, '\n').collect::<Vec<_>>();
  let (old, new) = (lines(before), lines(after));
  let mut reached = (0, 0);
  for (number, Change { before, after }) in compare(before, after).changes.into_iter().enumerate() {
    let between = &old[reached.0..before.start];
    assert_eq!(between, &new[reached.1..after.start], "{old:?} {new:?}");
    assert!(number == 0 || !between.is_empty(), "{old:?} {new:?}");
    assert!(!before.is_empty() || !after.is_empty(), "{old:?} {new:?}");
    reached = (before.end, after.end);
  }
  assert_eq!(old[reached.0..], new[reached.1..], "{old:?} {new:?}");
}

#[test]
fn diff_names_the_lines_that_were_added_removed_and_replaced() {
  differ("one\ntwo\nthree\n", "one\n2\nthree\n", &[(1..2, 1..2)]);
  differ(
    "a\nb\nc\nd\ne\nf\ng\n",
    "b\nc\nD\ne\nx\ny\nf\n",
    &[(0..1, 0..0), (3..4, 2..3), (5..5, 4..6), (6..7, 7..7)],
  );
  differ("a\nb\n", "a\nb\n", &[]);
}

#[test]
fn diff_of_a_file_that_is_new_or_gone_has_all_its_lines() {
  differ("", "a\nb\n", &[(0..0, 0..2)]);
  differ("a\nb\n", "", &[(0..2, 0..0)]);
  differ("", "", &[]);
}

#[test]
fn diff_counts_the_end_of_a_line_to_it() {
  differ("a\nb", "a\nb\n", &[(1..2, 1..2)]);
  differ("a\nb\n", "a\r\nb\n", &[(0..1, 0..1)]);
}

/// The first `}` in the new text could be the old one, and there would be a change above and another one below it.
#[test]
fn diff_is_not_cut_in_two_by_a_bracket() {
  let before = "fn a() {\n  if x {\n    one();\n  }\n  two();\n}\n";
  let after = "fn a() {\n  if x {\n    one();\n    three();\n  }\n  if y {\n    four();\n  }\n  two();\n}\n";
  differ(before, after, &[(3..3, 3..7)]);
}

#[test]
fn diff_has_a_function_from_its_first_line_to_its_last() {
  let function = |name: &str| format!("/// It is {name}.\nfn {name}() {{\n  {name}s();\n}}\n\n");
  let [a, b, c] = ["a", "b", "c"].map(function);
  let (both, all) = (format!("{a}{c}"), format!("{a}{b}{c}"));
  differ(&both, &all, &[(5..5, 5..10)]);
  differ(&all, &both, &[(5..10, 5..5)]);
}

/// Of a few lines, so that much is the same and much of it in more than one place.
#[test]
fn diff_leaves_out_nothing_that_differs() {
  let mut random = 88_172_645_463_325_252_u64;
  let mut below = |end: u64| {
    random ^= random << 13;
    random ^= random >> 7;
    random ^= random << 17;
    random % end
  };
  for _ in 0..20_000 {
    let kinds = 1 + below(6);
    let mut text = || {
      let lines = (0..below(14)).map(|_| ["\n", "}\n", "  }\n", "  a\n", "\tb\n", "c"][below(kinds) as usize]);
      lines.collect::<String>()
    };
    holds(&text(), &text());
  }
}

/// About a megabyte.
fn large(line: impl Fn(usize) -> String) -> String {
  let mut text = String::new();
  for number in 0.. {
    if text.len() >= 1 << 20 {
      break;
    }
    text += &line(number);
  }
  text
}

#[track_caller]
fn takes_no_more_than_a_second(before: &str, after: &str) -> Comparison {
  let begun = Instant::now();
  let comparison = compare(before, after);
  let took = begun.elapsed();
  println!("{took:?}");
  assert!(took < Duration::from_secs(1), "{took:?}");
  comparison
}

#[test]
fn diff_of_large_texts_with_nothing_in_common_is_quick() {
  let text = |name: &'static str| large(move |number| format!("  let {name}_{number} = compute({number});\n"));
  let comparison = takes_no_more_than_a_second(&text("old"), &text("new"));
  assert_eq!(comparison.changes.len(), 1);
  let text = |name: &'static str| large(move |number| format!("{name}{number:x}\n"));
  takes_no_more_than_a_second(&text("a"), &text("b"));
}

/// Without care imara-diff looks from each bracket back to the beginning.
#[test]
fn diff_of_large_texts_with_nothing_but_brackets_in_common_is_quick() {
  let text = |name: &'static str| {
    large(move |number| match number % 4 {
      0 => "}\n".into(),
      1 => "\n".into(),
      _ => format!("  let {name}_{number} = compute({number});\n"),
    })
  };
  let (old, new) = (text("old"), text("new"));
  let comparison = takes_no_more_than_a_second(&old, &new);
  assert_eq!(comparison.changes.len(), 1);
  holds(&old, &new);
  // What is the same elsewhere is still found.
  let same = large(|number| format!("  same({number});\n"));
  let (old, new) = (format!("{old}{same}x\n"), format!("{new}{same}y\n"));
  assert_eq!(compare(&old, &new).changes.len(), 2);
}

#[test]
fn diff_of_a_long_list_of_the_same_few_lines_finds_single_ones() {
  let mut lines: Vec<_> = (0..5000)
    .map(|number| format!("{},\n", number * number / 7 % 10))
    .collect();
  let before = lines.concat();
  (lines[100], lines[4900]) = ("x\n".into(), "y\n".into());
  differ(
    &before,
    &lines.concat(),
    &[(100..101, 100..101), (4900..4901, 4900..4901)],
  );
}
