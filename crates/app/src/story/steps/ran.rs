use crate::story::steps::tested::{Tested, tested};

pub struct Ran {
  pub how: How,
  pub after: Option<u64>,
  pub tested: Option<Tested>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum How {
  Ended { code: i32, left_running: Option<u32> },
  Began { task: u32 },
  WentOn { task: u32 },
  Stopped,
  Unknown,
}

impl Ran {
  /// By the sentences with which `run_command` answers. The list of commands knows it better, but forgets old ones.
  pub fn read(answer: &str) -> Self {
    let (said, printed) = answer.split_once("\n\n").unwrap_or((answer, ""));
    let task = || {
      let (_, rest) = said.split_once(" as task ")?;
      let end = rest.find(|letter: char| !letter.is_ascii_digit()).unwrap_or(rest.len());
      rest[..end].parse().ok()
    };
    let code = || {
      let code = said.strip_prefix("Exit code ")?.split(' ').next()?;
      code.parse().ok()
    };
    let how = if let Some(code) = code() {
      How::Ended {
        code,
        left_running: task(),
      }
    } else if said.starts_with("The user stopped it") {
      How::Stopped
    } else if said.starts_with("It runs in the background") {
      task().map_or(How::Unknown, |task| How::Began { task })
    } else if said.starts_with("It is still running") {
      task().map_or(How::Unknown, |task| How::WentOn { task })
    } else {
      How::Unknown
    };
    Self {
      how,
      after: said.split_once(" after ").and_then(|(_, time)| millis(time)),
      tested: tested(printed),
    }
  }

  pub fn printed(answer: &str) -> Option<&str> {
    answer.split_once("\n\n").map(|(_, printed)| printed)
  }

  pub fn task(&self) -> Option<u32> {
    match self.how {
      How::Began { task } | How::WentOn { task } => Some(task),
      How::Ended { left_running, .. } => left_running,
      How::Stopped | How::Unknown => None,
    }
  }

  pub fn is_in_background(&self) -> bool {
    matches!(self.how, How::Began { .. } | How::WentOn { .. })
  }
}

fn millis(time: &str) -> Option<u64> {
  let mut words = time.split_whitespace();
  let mut sum = None;
  while let (Some(number), Some(unit)) = (words.next(), words.next()) {
    let (whole, tenth) = number.split_once('.').unwrap_or((number, "0"));
    let (Ok(whole), Ok(tenth)) = (whole.parse::<u64>(), tenth.parse::<u64>()) else {
      break;
    };
    let seconds = match unit.trim_end_matches(['.', ',']) {
      "s" => 1,
      "min" => 60,
      "h" => 3600,
      _ => break,
    };
    let so_far: u64 = sum.unwrap_or_default();
    let more = whole.saturating_mul(seconds * 1000).saturating_add(tenth.min(9) * 100);
    sum = Some(so_far.saturating_add(more));
    if unit.ends_with(['.', ',']) {
      break;
    }
  }
  sum
}
