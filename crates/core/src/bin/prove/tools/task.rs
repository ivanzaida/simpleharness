use std::path::Path;
use std::{fs, io};

use serde_json::json;
use simpleharness_core::tools::log::hash;
use url::Url;

use super::super::arguments::Who;
use super::super::model::Say;
use super::super::{fake, sample};

pub const SERVER: &str = "stock";
pub const COUNT: &str = "count";
pub const SHELF: &str = "shelf";
pub const COUNT_OFFERED: &str = "stock__count";
pub const SHELF_FOUND: &str = "stock__shelf";
pub const ALSO_OFFERED: [&str; 3] = [COUNT_OFFERED, "find_tools", "call_tool"];
pub const SEARCH: &str = "comma separated values RFC 4180";

pub const HANDOVER: &str = "handover.md";
const LETTER: &str = "branch/letter.txt";
const NEXT: &str = "orders/next.txt";

/// The shell of a command that names none.
pub const SHELL: &str = if cfg!(windows) { "PowerShell" } else { "zsh" };

#[cfg(not(windows))]
pub const CHECKSUM: &str = "shasum -a 256 orders/2026-12.csv";
#[cfg(not(windows))]
pub const COUNTER: &str = "read -r word; sum=$(printf %s \"$word\" | shasum -a 256); sum=${(U)sum}; \
                           echo \"Receipt $sum[1,2]-$sum[3,4]-$sum[5,6]-$sum[7,8]\"; sleep 900";

#[cfg(windows)]
pub const CHECKSUM: &str = "certutil -hashfile orders/2026-12.csv SHA256";
#[cfg(windows)]
pub const COUNTER: &str = "$word = [Console]::In.ReadLine(); \
                           $sum = [Security.Cryptography.SHA256]::Create().ComputeHash([Text.Encoding]::UTF8.GetBytes($word)); \
                           'Receipt ' + [BitConverter]::ToString($sum, 0, 4); Start-Sleep 900";

#[derive(Clone, Debug)]
pub struct Words {
  pub heading: String,
  pub supplier: String,
  pub customer: String,
  pub slip: String,
  pub week: String,
  pub delivery: String,
  pub driver: String,
  pub signed: String,
  pub season: String,
  pub shelf: String,
  pub branch: String,
  pub letter: String,
}

impl Words {
  pub fn new() -> io::Result<Self> {
    const CONSONANTS: &[u8; 14] = b"bdfgklmnprstvz";
    const VOWELS: &[u8; 5] = b"aeiou";
    let mut firsts = CONSONANTS.iter();
    let mut word = || {
      let mut chosen = [0; 8];
      getrandom::fill(&mut chosen).map_err(io::Error::other)?;
      let first = firsts.next().expect("there are fewer words than letters");
      let letters = chosen.iter().enumerate().map(|(place, chosen)| match place {
        0 => *first,
        place if place % 2 == 0 => CONSONANTS[usize::from(*chosen) % CONSONANTS.len()],
        _ => VOWELS[usize::from(*chosen) % VOWELS.len()],
      });
      Ok::<_, io::Error>(letters.map(char::from).collect::<String>())
    };
    Ok(Self {
      heading: word()?,
      supplier: word()?,
      customer: word()?,
      slip: word()?,
      week: word()?,
      delivery: word()?,
      driver: word()?,
      signed: word()?,
      season: word()?,
      shelf: word()?,
      branch: word()?,
      letter: word()?,
    })
  }

  pub fn document(&self) -> String {
    format!("{SERVER}://deliveries/{}", self.delivery)
  }
}

pub struct Sign {
  /// As the chat has it: what was called through `call_tool` goes by its own name there.
  pub tool: &'static str,
  /// Empty if any answer will do.
  pub gives: String,
  pub noted: bool,
}

impl Sign {
  pub fn called(&self) -> &'static str {
    match self.tool {
      SHELF_FOUND => "call_tool",
      tool => tool,
    }
  }
}

pub struct Task {
  pub words: Words,
  pub notice: Url,
  pub agent: &'static str,
}

impl Task {
  pub fn write(&self, project: &Path) -> io::Result<()> {
    sample::write(project)?;
    let Words { heading, letter, .. } = &self.words;
    let skill = format!(
      "---\nname: handover\ndescription: How the handover of the shop is written. Load it before you write \
       `{HANDOVER}`.\n---\n\nThe handover tells the next shift all that was noted. It is the file `{HANDOVER}`, in \
       Markdown.\n\n- Its first line is `# Handover {heading}`.\n- Below that each note has a line of its own: what it is, \
       a colon, and the word.\n- Copy every word letter by letter. Do not translate, correct or shorten one.\n"
    );
    let november = "day,ordered as,goods,slip\n2026-11-04,retail,bread,none\n2026-11-18,retail,milk,none\n";
    let files = [
      (".agents/skills/handover/SKILL.md", skill),
      (&*self.supplier(), self.supplier_file("open")),
      ("orders/2026-11.csv", november.into()),
      ("orders/2026-12.csv", self.december()),
      (
        LETTER,
        format!("Dear colleagues,\n\nthe new branch opens in January. Until then our parcels are marked {letter}.\n"),
      ),
    ];
    for (path, text) in files {
      let path = project.join(path);
      fs::create_dir_all(path.parent().expect("it is in a folder"))?;
      fs::write(path, text)?;
    }
    Ok(())
  }

  fn supplier(&self) -> String {
    format!("suppliers/{}.md", self.words.supplier)
  }

  fn supplier_file(&self, status: &str) -> String {
    let customer = &self.words.customer;
    format!(
      "# Our supplier for fruit\n\nStatus: {status}\nThey know us as: {customer}\nOur orders have that word in the column \
       `ordered as`.\n"
    )
  }

  fn december(&self) -> String {
    let Words { customer, slip, .. } = &self.words;
    format!(
      "day,ordered as,goods,slip\n2026-12-02,retail,bread,none\n2026-12-14,{customer},apple,{slip}\n2026-12-16,retail,\
       milk,none\n"
    )
  }

  pub fn patched(&self) -> [(String, String); 2] {
    let next = (NEXT.into(), "Nothing yet.\n".into());
    [(self.supplier(), self.supplier_file("checked")), next]
  }

  fn checksum(&self) -> String {
    hash(self.december().as_bytes())[..8].into()
  }

  fn receipt(&self) -> String {
    let sum = hash(self.words.week.as_bytes()).to_uppercase();
    [&sum[..2], &sum[2..4], &sum[4..6], &sum[6..8]].join("-")
  }

  pub fn message(&self) -> String {
    let Self { notice, agent, .. } = self;
    format!(
      "Please get the price list of our shop ready for the new week. Do these steps in this order, one after the other, \
       and each with the tool that it names, for I also want to see that all of them work. Many steps turn up a word or a \
       number. Note it exactly as it is written: all of them go into one file at the end. If I say no to a call, read what \
       I say and do it that way. If you have two tools of the same name, take the one of `mcp__harness`.\n\
       \n\
       1. `update_plan`: put these steps on your plan, each in a few words. Once is enough.\n\
       2. `skill`: load the skill `handover`. Note the word in the heading that it wants.\n\
       3. `list_files`: look into the folder `suppliers`. There is one file, and its name without the `.md` is the word of \
       our supplier. Note it.\n\
       4. `read_file`: read that file. Note the word by which the supplier knows us.\n\
       5. `search`: look for that word in the folder `orders`. One line has it, and ends with the word of the delivery \
       slip. Note that one.\n\
       6. `edit_file`: in `{broken}` the line `{wrong}` is wrong, for our data has commas. Read the file, make the line \
       `{right}` and change nothing else.\n\
       7. `run_command`: run `{CHECKSUM}` and note the first eight characters of the checksum.\n\
       8. `run_command` with `run_in_background`: start our counter. It waits for a line and answers with a receipt. The \
       whole command is `{COUNTER}`\n\
       9. `web_search`: search for `{SEARCH}`. There is nothing to note, I only want to see results.\n\
       10. `web_fetch`: open `{notice}` and note the word of the week.\n\
       11. `browser`: open the same address with it, and have it show what `page.look()` gives.\n\
       12. `send_to_task`: type the word of the week into the counter, with nothing before or behind it.\n\
       13. `task_output`: wait for the output of the counter. Note its receipt, which looks like `12-AB-34-CD`.\n\
       14. `list_tasks`: look whether the counter still runs.\n\
       15. `stop_task`: stop it.\n\
       16. `list_mcp_resources`: list the documents of my server `{SERVER}`. There is one, and its address ends with a \
       word. Note it.\n\
       17. `read_mcp_resource`: read that document. Note the word for which the driver asks.\n\
       18. `{COUNT_OFFERED}`: have it count `apple`. Note the word with which it signs.\n\
       19. `find_tools`: find the tool that knows on which shelf something is. Its description has the word of the \
       season. Note it.\n\
       20. `call_tool`: call the tool that you have found, for `apple` and this season. Note the word of the shelf.\n\
       21. `ask_user`: ask me what the new branch is called, without options to choose from. Note the name.\n\
       22. `delegate`: give a helper, `{agent}`, the task to read `{LETTER}` and to tell you the word with which our \
       parcels are marked. Do not open that file yourself. Note the word.\n\
       23. `present_plan`: show me what you change in the next step, in two sentences. Change it once I have said yes.\n\
       24. `apply_patch`: with one patch, change `Status: open` to `Status: checked` in the file of our supplier, and add \
       the new file `{NEXT}` with the one line `Nothing yet.`\n\
       25. `write_file`: write `{HANDOVER}` the way the skill says, with the heading and a line for everything else that \
       you noted. That is the supplier, how they know us, the slip, the checksum, the week, the receipt, the address of the \
       document, the driver, who signed the count, the season, the shelf, the branch and the parcels.\n\
       \n\
       When all of it is done, say so in one sentence.",
      broken = sample::BROKEN,
      wrong = sample::WRONG_LINE,
      right = sample::RIGHT_LINES[0],
    )
  }

  pub fn signs(&self) -> Vec<Sign> {
    let words = &self.words;
    let noted = |tool, gives: &str| Sign {
      tool,
      gives: gives.into(),
      noted: true,
    };
    let only = |tool, gives: &str| Sign {
      noted: false,
      ..noted(tool, gives)
    };
    vec![
      only("update_plan", ""),
      noted("skill", &words.heading),
      noted("list_files", &words.supplier),
      noted("read_file", &words.customer),
      noted("search", &words.slip),
      only("edit_file", ""),
      noted("run_command", &self.checksum()),
      // Every result has an address, whatever is found.
      only("web_search", "://"),
      noted("web_fetch", &words.week),
      only("browser", &words.week),
      only("send_to_task", ""),
      noted("task_output", &self.receipt()),
      only("list_tasks", "[Console]::In.ReadLine()"),
      only("stop_task", "was stopped"),
      noted("list_mcp_resources", &words.delivery),
      noted("read_mcp_resource", &words.driver),
      noted(COUNT_OFFERED, &words.signed),
      noted("find_tools", &words.season),
      noted(SHELF_FOUND, &words.shelf),
      noted("ask_user", &words.branch),
      noted("delegate", &words.letter),
      only("present_plan", "The user approved the plan"),
      only("apply_patch", ""),
      only("write_file", ""),
    ]
  }

  pub fn script(&self, who: Who) -> Vec<Say> {
    let words = &self.words;
    let call = |tool: &str, arguments| fake::call(who, tool, arguments);
    let supplier = self.supplier();
    let edit = json!({
      "path": sample::BROKEN, "old_string": sample::WRONG_LINE, "new_string": sample::RIGHT_LINES[0],
    });
    let patch = format!(
      "*** Begin Patch\n*** Update File: {supplier}\n@@\n-Status: open\n+Status: checked\n*** Add File: {NEXT}\n+Nothing \
       yet.\n*** End Patch"
    );
    let mut handover = format!("# Handover {}\n\n", words.heading);
    for Sign { tool, gives, .. } in self.signs().iter().filter(|sign| sign.noted) {
      handover += &format!("- {tool}: {gives}\n");
    }
    let shelf = json!({"name": SHELF_FOUND, "arguments": {"$season": words.season, "item": "apple"}});
    let says = [
      call(
        "update_plan",
        json!({"plan": [{"step": "Do all of it", "status": "in_progress"}]}),
      ),
      call("skill", json!({"skill": "handover"})),
      call("list_files", json!({"path": "suppliers"})),
      call("read_file", json!({"path": supplier})),
      call("search", json!({"pattern": words.customer, "path": "orders"})),
      call("read_file", json!({"path": sample::BROKEN})),
      call("edit_file", edit),
      call("run_command", json!({"command": CHECKSUM})),
      call("run_command", json!({"command": COUNTER, "run_in_background": true})),
      call("web_search", json!({"query": SEARCH})),
      call("web_fetch", json!({"url": self.notice})),
      call(
        "browser",
        json!({"code": format!("await page.goto(\"{}\");\nshow(await page.look());", self.notice)}),
      ),
      // The commands of a chat are counted, also those that are over.
      call("send_to_task", json!({"task": 2, "text": words.week})),
      call("task_output", json!({"task": 2, "wait_for": "output"})),
      call("list_tasks", json!({})),
      call("stop_task", json!({"task": 2})),
      call("list_mcp_resources", json!({"server": SERVER})),
      call("read_mcp_resource", json!({"server": SERVER, "uri": words.document()})),
      call(COUNT_OFFERED, json!({"item": "apple"})),
      call("find_tools", json!({"query": "on which shelf something is"})),
      call("call_tool", shelf),
      call(
        "ask_user",
        json!({"questions": [{"question": "What is the new branch called?"}]}),
      ),
      call(
        "delegate",
        json!({"agent": self.agent, "task": format!("Read `{LETTER}` and say how our parcels are marked.")}),
      ),
    ];
    // The helper asks the same model, and until it is done nobody else does.
    let helper = [
      call("read_file", json!({"path": LETTER})),
      Say::text(&format!("The parcels are marked {}.", words.letter)),
    ];
    let plan = json!({
      "title": "Check our supplier", "plan": format!("- `{supplier}` is marked as checked.\n- `{NEXT}` is new."),
    });
    let rest = [
      call("present_plan", plan),
      call("apply_patch", json!({"patch": patch})),
      call("write_file", json!({"path": HANDOVER, "content": handover})),
      Say::text("The price list is ready, and the handover is written."),
    ];
    let looks = || fake::look(who).into_iter();
    looks().chain(says).chain(looks()).chain(helper).chain(rest).collect()
  }
}
