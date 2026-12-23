use std::iter;
use std::sync::{PoisonError, RwLock, RwLockReadGuard};

use serde::Deserialize;
use serde_json::json;

use super::ToolDefinition;
use super::path::shortened;
use super::text::arguments;
use super::tool::{Act, Call, Plan, Tool};
use crate::skills::{Entry, Found, LeftOut};

const NAME: &str = "skill";
const PURPOSE: &str = "Loads a skill: instructions for one kind of task, made by the user or for this project. If a \
                       skill in the list fits your task, or the user names one, load it before you begin and follow \
                       it. The answer has its text, and the folder with the files it speaks of.";
/// In bytes. Claude Code 2.1.312 cuts a description after 4,096 characters without a word, and Codex 0.164.0 drops
/// what the arguments say if that is long. So the list is in the description, and this short.
const MOST_DESCRIBED: usize = 4000;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Arguments {
  skill: String,
}

pub struct Skill(RwLock<Offered>);

struct Offered {
  skills: Vec<Entry>,
  list: String,
  left_out: Vec<LeftOut>,
}

impl Offered {
  fn of(found: Found) -> Self {
    let Found { skills, left_out } = found;
    Self {
      list: list(&skills, MOST_DESCRIBED - PURPOSE.len() - 2),
      skills,
      left_out,
    }
  }
}

impl Skill {
  pub fn new(found: Found) -> Self {
    Self(RwLock::new(Offered::of(found)))
  }

  pub fn offer(&self, found: Found) {
    let mut offered = self.0.write().unwrap_or_else(PoisonError::into_inner);
    for one in &found.left_out {
      if !offered.left_out.iter().any(|other| other.is_same(one)) {
        one.log();
      }
    }
    *offered = Offered::of(found);
  }

  fn offered(&self) -> RwLockReadGuard<'_, Offered> {
    self.0.read().unwrap_or_else(PoisonError::into_inner)
  }
}

impl Tool for Skill {
  fn definition(&self) -> ToolDefinition {
    ToolDefinition {
      name: NAME.into(),
      description: format!("{PURPOSE}\n\n{}", self.offered().list),
      parameters: json!({
        "type": "object",
        "properties": {
          "skill": {"type": "string", "description": "The name of the skill."},
        },
        "required": ["skill"],
        "additionalProperties": false,
      }),
    }
  }

  fn plan(&self, call: &Call) -> Result<Plan, String> {
    let Arguments { skill: name } = arguments(call.arguments)?;
    let offered = self.offered();
    let is_meant = |skill: &&Entry| skill.name.to_lowercase() == name.to_lowercase();
    let Some(skill) = offered.skills.iter().find(is_meant).cloned() else {
      let left_out = offered.left_out.iter().find(|one| one.is_called(&name));
      let why = left_out.map(|one| format!("{} ", one.told())).unwrap_or_default();
      return Err(format!(
        "There is no skill `{}`. {why}{}",
        shortened(&name),
        offered.list
      ));
    };
    Ok(Plan {
      needs: Vec::new(),
      act: Act::look(move |_| skill.load().map(Into::into)),
    })
  }
}

fn list(skills: &[Entry], most: usize) -> String {
  let skills: Vec<_> = skills.iter().filter(|skill| !skill.by_name_only).collect();
  if skills.is_empty() {
    return "There are no skills to choose from now.".into();
  }
  let list = |longest: usize| {
    let lines: String = skills.iter().map(|skill| line(skill, longest)).collect();
    format!("The skills are:{lines}")
  };
  let shorter = |longest: &usize| (*longest > 0).then(|| longest * 7 / 8);
  let mut whole = iter::successors(Some(most), shorter).map(list);
  if let Some(whole) = whole.find(|list| list.len() <= most) {
    return whole;
  }
  let mut names = list(0);
  let end = names[..names.floor_char_boundary(most - 60)].rfind('\n').unwrap_or(0);
  let shown = names[..end].matches('\n').count();
  names.truncate(end);
  format!("{names}\n[{} more have no room here.]", skills.len() - shown)
}

fn line(skill: &Entry, longest: usize) -> String {
  let Entry { name, description, .. } = skill;
  if longest == 0 {
    return format!("\n- {name}");
  }
  if description.len() <= longest {
    return format!("\n- {name}: {description}");
  }
  format!(
    "\n- {name}: {}...",
    description[..description.floor_char_boundary(longest)].trim_end()
  )
}
