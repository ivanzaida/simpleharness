use std::sync::Arc;
use std::time::Duration;

use lurq::app::component::Component;
use lurq::app::ctx::{Ctx, Interval};
use lurq::components::Column;
use lurq::core::Signal;
use lurq::layout::Alignment;
use lurq::node::Element;
use simpleharness_link::messages::ReplyPicture;
use simpleharness_link::turn::{Image, ToolAnswer};
use simpleharness_ui::controls::quiet;
use simpleharness_ui::copy::copy;
use simpleharness_ui::reply::{Pressed, Reply, ReplyPictures};
use simpleharness_ui::sent::{Sent, came_back, command as ran, script, sent};
use simpleharness_ui::theme::{Shade, Space};

use crate::pages::Page;
use crate::show::{all, component, note};

pub const PAGE: Page = Page::of("replies", "Replies", draw);

const CHAT: f32 = 720.0;
const BETWEEN: Duration = Duration::from_millis(50);
const PIECE: usize = 4;

const WORDS: &str = "All three tests pass and the fix is right.\n\nOne thing that was there before: a blank line inside a \
                     file goes to `parse_row`, which rejects it and stops the import. I haven’t changed that. See \
                     [the issue](https://github.com/example/ferry-times/issues/212), `src/csv.rs` and \
                     https://docs.rs/csv/latest.";

const SHAPES: &str = "# What has changed\n\nThe import reads **every** row now, *also* the last one, and \
~~skips~~ rejects what has no time.\n\n## In the parser\n\n- `next_row` ends at the end of the file\n- A quoted field \
can hold a line end:\n  - in the first row\n  - in every other one, however long the line is that says so and that goes \
on in a second row\n\n### Then\n\n1. Run the tests\n2. Import `ferries.csv` again\n\n- [x] Read the last row\n- [ ] \
Say which row is wrong\n\n> A blank line inside a file still stops the import.\n\n> [!WARNING]\n> The old rows stay where \
they are.\n\n| Test | Took | Result |\n|---|---:|\
---|\n| `quoted_line_end` | 4 ms | passed |\n| `last_row_without_line_end` | 11 ms | passed, see \
[the test](tests/csv_rows.rs:42) |\n\n---\n\nThat is all.[^1]\n\n[^1]: But for the \
tests of the other file.";

const AS_THE_MODELS_WRITE: &str = "These are the steps, *one\nafter the other*:\n1. Read `src/csv.rs`\nand what calls it\n\
2. Mend `next_row`\n  - the last row counts\n  - so does a quoted line end\n\n**Then, below a heading of its own**\n3. Run \
the tests\n   1. those of the parser\n   2. all others\n4. Import `ferries.csv` again\n---\nWhat it reads now:\nFile | Rows\n\
---|---:\n`ferries.csv` | 2**8\n`data/**/*.csv` | 1,204\n\n**Note:**the old rows stay, also those in `__init__` and \
those of **/*.bak.\n\n> It was slow until\n> 2024. Since then it is not:\n> 10. nine files take 4 ms\n>   - in the \
tests\n>   - in the app\n> 11. all take a second\n\n```\n1. In code nothing changes\n7. **Note:**it stays\n---\n```";

const CODE: &str = "Run this in the folder of the project:\n\n```sh\ncargo test --test csv_rows -- --nocapture \
quoted_line_end last_row_without_line_end blank_line_inside && git diff --stat\n```\n\nIt reads the rows with \
this:\n\n```rust\nfn next_row(&mut self) -> Option<Row> {\n  let line = self.lines.next()?;\n\n  \
Some(parse_row(line))\n}\n```\n\n1. In a list it stands under its words:\n\n   ```\n   ferries.csv\n   ```";

const LANGUAGES: &str = r#"```rust
/// Refuses a row whose time can't be read.
#[must_use]
pub fn parse_row(line: &str) -> Result<Row, ImportError> {
    let (route, leaves) = line.split_once(',').ok_or(ImportError::Short)?;
    let late = leaves.starts_with("24:") || leaves.len() > MOST;
    println!("{route} leaves at {leaves}");
    Ok(Row { route: route.to_owned(), late, seats: 1_200 })
}
```

```typescript
/* A row as the page shows it.
   The time is that of the pier. */
export async function rows(url: string): Promise<Row[]> {
  const answer = await fetch(`${url}/rows?day=${today()}`);
  if (!answer.ok) throw new Error("No timetable");
  return (await answer.text()).split(/\r?\n/g).map((line) => new Row(line, 1.5));
}
```

```python
@cached(maxsize=32)
def next_row(lines, blank=None):
    """The next row that isn't blank."""
    for number, line in enumerate(lines):
        if line.strip() != "":  # the header is gone by now
            return Row(number + 1, line)
    return blank
```

```json
{
  "route": "B1",
  "stops": ["Pier 4", "Old town"],
  "seats": 240,
  "runs": true,
  "ends": null
}
```

```sh
# Imports every file of today
for file in data/2026/12/*.csv; do
  cargo run --release -- import "$file" --day "$(date +%F)" || exit 1
done
```

```timetable
let nobody = "knows this language"; // 1 colour
```"#;

const STRANGE: &str = "`Vec<String>` and Vec<String>, <div class=\"row\"> and <!-- a note -->\n\n![Timetable](timetable.png)\n![A map of the \
harbour](https://example.com/map.png?seen=secret)\n\nThis command hides something: `rm notes\u{202e}txt.exe`\n\nSet $HOME, then run `$HOME/bin/import`, for **$5** or **$9**.\n\nIt goes \
nowhere: [settings](ms-settings:privacy), and one of a file: [the parser](src/csv.rs:12)";

const LONG: &str = "https://example.com/ferries/timetables/2026/12/23/departures-and-arrivals/harbour/of/the/old/\
town/pier/number/twelve/and/a/half/with/everything/that/goes/there/on/a/day/on/which/the/wind/is/calm/and/the/sea/is/\
flat/and/nobody/is/late?direction=outbound&passengers=2\n\nمرحبا بالعالم، هذا سطر من النص العربي مع `code` في \
وسطه.\n\n| A | B | C | D | E | F |\n|---|---|---|---|---|---|\n| departures_and_arrivals_of_the_day | \
departures_and_arrivals_of_the_day | three | four | five | six |";

const GROWS: &str = "I have looked at **both** places that read the file.\n\n| Place | What it does |\n|---|---|\n| \
`parse_row` | Rejects a *blank* line |\n| `next_row` | Reads on after it, see [the docs](https://docs.rs/csv) |\n\nThis \
is what I would write:\n\n```rust\nfn next_row(&mut self) -> Option<Row> {\n  let line = self.lines.by_ref().find(|line| \
!line.is_empty())?;\n  Some(parse_row(line))\n}\n```\n\n1. It **skips** what is blank\n2. It counts it, so that the \
number of a row stays right\n\nShall I?";

const ISSUE: &str = r#"{"owner":"example","repo":"ferry-times","title":"Import stops at a blank line","body":"A blank line inside a CSV file goes to parse_row, which rejects it and stops the whole import."}"#;

const ANSWER: &str = r#"{"number":212,"state":"open","url":"https://github.com/example/ferry-times/issues/212"}"#;

const SCRIPT: &str = "await page.setViewportSize({ width: 390, height: 560 });\nawait page.goto(\"http://localhost:8080\");\n\
await page.screenshot();";

const SHOWN: &str = "The page is at http://localhost:8080/\nTitle: Ferry times";

fn draw(_: &mut Ctx) -> Element {
  let tells = |id: &'static str, text: &'static str| Element::component_keyed::<Tells>(id, Told { id, text });
  let command = "cargo test --test csv_rows";
  all([
    component("reply::Reply")
      .within(CHAT, "Words", tells("reply-words", WORDS))
      .within(CHAT, "Grows while one looks", Element::component::<Grows>(()))
      .within(CHAT, "All that it can be made of", tells("reply-shapes", SHAPES))
      .within(
        CHAT,
        "As the models write it, which strict Markdown reads in another way",
        tells("reply-as-the-models-write", AS_THE_MODELS_WRITE),
      )
      .within(
        CHAT,
        "Code, which is copied as it stands here",
        tells("reply-code", CODE),
      )
      .within(
        CHAT,
        "Code in the colours of its language, the last in one that is not known",
        tells("reply-languages", LANGUAGES),
      )
      .within(
        CHAT,
        "Tags, a picture, a hidden character, dollars, links that go nowhere",
        tells("reply-strange", STRANGE),
      )
      .within(
        CHAT,
        "Long words, another direction, a wide table",
        tells("reply-long", LONG),
      ),
    component("sent::sent")
      .within(CHAT, "Both", sent("sent-both", issue(Some(answer(ANSWER.to_owned())))))
      .within(CHAT, "Awaited", sent("sent-awaited", issue(None)))
      .within(CHAT, "Long, and cut by the runner", sent("sent-long", listing()))
      .within(CHAT, "Pictures", sent("sent-pictures", pictures()))
      .within(
        CHAT,
        "Nothing",
        sent("sent-nothing", of("{}", Some(answer(String::new())))),
      ),
    component("sent::script").within(CHAT, "What an agent did in the browser", script("script", SCRIPT)),
    component("sent::command")
      .within(CHAT, "What an agent has run", ran("ran", "cargo clippy --workspace"))
      .within(
        CHAT,
        "Several lines",
        ran("ran-lines", "cd crates/import\ncargo test --test csv_rows"),
      ),
    component("sent::came_back").within(
      CHAT,
      "What a script has shown",
      came_back("came-back", &answer(SHOWN.to_owned())),
    ),
    component("copy::copy").on(Shade::Frame).state(
      "Says so for two seconds once pressed",
      copy("copy-command", command.into()),
    ),
  ])
}

fn of(sent: &str, back: Option<ToolAnswer>) -> Sent {
  Sent {
    sent: Arc::new(sent.parse().expect("it stands here as JSON")),
    back: back.map(Arc::new),
  }
}

fn answer(text: String) -> ToolAnswer {
  ToolAnswer {
    text,
    images: Vec::new(),
    failed: false,
  }
}

fn issue(back: Option<ToolAnswer>) -> Sent {
  of(ISSUE, back)
}

fn listing() -> Sent {
  let files: String = (1..=40).fold(String::new(), |files, number| {
    files + &format!("data/2026/12/ferries-{number:02}.csv\n")
  });
  let cut = "[This is the first 100 KB of 195 KB. The rest is not shown; ask for less at once.]";
  of(
    r#"{"path":"data","pattern":"**/*.csv"}"#,
    Some(answer(format!("{files}\n{cut}"))),
  )
}

fn pictures() -> Sent {
  let picture = Image {
    media_type: "image/png".to_owned(),
    bytes: Arc::new([]),
  };
  let back = ToolAnswer {
    images: vec![picture.clone(), picture],
    ..answer(String::new())
  };
  of(r#"{"path":"timetable.pdf","pages":"3-4"}"#, Some(back))
}

#[derive(Clone, PartialEq)]
struct Told {
  id: &'static str,
  text: &'static str,
}

struct Tells {
  pressed: Signal<Option<Pressed>>,
  on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
}

impl Component for Tells {
  type Props = Told;

  fn create(ctx: &mut Ctx) -> Self {
    let pressed = ctx.signal(None);
    let on_press = {
      let pressed = pressed.clone();
      Arc::new(move |on| pressed.set(Some(on)))
    };
    let got = |address: &str, show: bool| match address.starts_with("https:") && !show {
      true => ReplyPicture::Ask("example.com".into()),
      false => ReplyPicture::Loaded(Image {
        media_type: "image/png".into(),
        bytes: include_bytes!("../../../../designs/pictures/timetable-page-after.png")
          .as_slice()
          .into(),
      }),
    };
    ctx.provide(ReplyPictures {
      known: Arc::new(move |address| Some(got(address, false))),
      load: Arc::new(move |address, show, response| {
        response.set(Some(got(&address, show)));
        Box::new(())
      }),
      open: Arc::new(|_, _, _| {}),
      link: on_press.clone(),
    });
    Self { pressed, on_press }
  }

  fn render(&self, ctx: &mut Ctx) -> impl Into<Element> {
    let Told { id, text } = ctx.props::<Told>().clone();
    let told = self.pressed.get().map(|pressed| match pressed {
      Pressed::Page(page) => note(&format!("Pressed: the page {page}")),
      Pressed::PageBeside(page) => note(&format!("Pressed: the page {page}, for the side pane")),
      Pressed::File(path) => note(&format!("Pressed: the file {path}")),
    });
    Column::new()
      .spacing(Space::Md)
      .child(Reply {
        id: id.into(),
        text: text.into(),
        grows: false,
        on_press: self.on_press.clone(),
      })
      .with_children(told)
  }
}

struct Grows {
  written: Signal<usize>,
  writes: Interval,
  on_press: Arc<dyn Fn(Pressed) + Send + Sync>,
}

impl Component for Grows {
  type Props = ();

  fn create(ctx: &mut Ctx) -> Self {
    let written = ctx.signal(GROWS.len() / 3);
    let writes = {
      let written = written.clone();
      ctx.create_interval(BETWEEN, move || {
        written.update(|written| *written = GROWS.ceil_char_boundary(*written + PIECE));
      })
    };
    Self {
      written,
      writes,
      on_press: Arc::new(|_| {}),
    }
  }

  fn render(&self, _: &mut Ctx) -> impl Into<Element> {
    let written = self.written.get();
    let grows = written < GROWS.len();
    if !grows {
      self.writes.stop();
    }
    let again = {
      let (written, writes) = (self.written.clone(), self.writes.clone());
      quiet("Write it again").id("reply-again").on_click(move |_| {
        written.set(0);
        writes.restart();
      })
    };
    Column::new()
      .spacing(Space::Md)
      .align_items(Alignment::Start)
      .child(Reply {
        id: "reply-grows".into(),
        text: GROWS[..written].into(),
        grows,
        on_press: self.on_press.clone(),
      })
      .child(again)
  }
}
