use serde::{Deserialize, Serialize};
use simpleharness_sealed::wire::Id;

use super::keeper::short;
use super::kept::{Device, Said, hex, id_of, now};

const MOST_DEVICES: usize = 50;
const MOST_GONE: usize = 1000;
/// Of those that this computer has never heard of, in one greeting.
const MOST_UNKNOWN: usize = 100;

/// So all computers come to have the same list.
#[derive(Serialize, Deserialize)]
pub struct Hello {
  name: String,
  #[serde(default)]
  devices: Vec<Device>,
  #[serde(default)]
  gone: Vec<String>,
}

impl Hello {
  pub fn of(said: &Said) -> Self {
    Self {
      name: said.name.clone(),
      devices: said.devices.clone(),
      gone: said.gone.clone(),
    }
  }

  /// For the one that is removed, which needs to know nothing more.
  pub fn farewell(id: &Id) -> Self {
    Self {
      name: String::new(),
      devices: Vec::new(),
      gone: vec![hex(id)],
    }
  }

  pub fn has_removed(&self, id: &Id) -> bool {
    self.gone.iter().any(|gone| id_of(gone).as_ref() == Some(id))
  }

  /// Changes the list here, and gives those that are gone.
  pub fn goes_into(self, from: Id, own: Id, said: &mut Said) -> Vec<Id> {
    let gone = self.gone.iter().filter_map(|gone| id_of(gone));
    let gone = gone.filter(|id| *id != own && !said.gone.contains(&hex(id)));
    let (known, mut unknown): (Vec<Id>, Vec<Id>) = gone.partition(|id| said.device(id).is_some());
    // A third one could still bring those that this computer has never heard of. There is only so much room for them, and a
    // device could fill it with made-up ones, so none of them stands in the way of one that is known. The last ones count most:
    // whoever has made some up was removed after that.
    let room = MOST_GONE.saturating_sub(said.gone.len()).min(MOST_UNKNOWN);
    let unknown = unknown.split_off(unknown.len().saturating_sub(room));
    let gone: Vec<Id> = known.into_iter().chain(unknown).collect();
    for id in &gone {
      said.removes(&hex(id));
    }
    for device in &self.devices {
      let Some(id) = device.id() else { continue };
      let is_gone = self.has_removed(&id) || said.gone.contains(&hex(&id));
      if id != own && !is_gone && said.device(&id).is_none() && said.devices.len() < MOST_DEVICES {
        said.devices.push(Device {
          name: short(&device.name),
          by: hex(&from),
          by_name: String::new(),
          since: now(),
          key: device.key.clone(),
        });
      }
    }
    let is_from = |device: &&mut Device| device.id() == Some(from);
    if let Some(device) = said.devices.iter_mut().find(is_from) {
      device.name = short(&self.name);
    }
    gone
  }
}

#[cfg(test)]
mod tests {
  use simpleharness_sealed::keys::Keys;

  use super::*;

  fn device(name: &str) -> (Device, Id) {
    let public = Keys::new().unwrap().public();
    let device = Device {
      name: name.into(),
      ..Device::new(&public)
    };
    (device, public.id())
  }

  fn said(devices: &[&Device]) -> Said {
    serde_json::from_value(serde_json::json!({
      "relay": "relay.kim.dev", "relay_key": "", "key": "", "name": "Desk", "lets_use": true, "devices": devices, "gone": [],
    }))
    .unwrap()
  }

  fn hello(name: &str, devices: &[&Device], gone: Vec<String>) -> Hello {
    Hello {
      name: name.into(),
      devices: devices.iter().copied().cloned().collect(),
      gone,
    }
  }

  #[test]
  fn made_up_ones_do_not_keep_a_device_from_being_removed() {
    let ((bad, bad_id), (mini, mini_id), (_, own)) = (device("Bad"), device("Mini"), device("Desk"));
    let mut said = said(&[&bad, &mini]);
    for round in 0..20_u32 {
      let made_up = (0..1000_u32).map(|n| format!("{round:016x}{n:016x}")).collect();
      hello("Bad", &[], made_up).goes_into(bad_id, own, &mut said);
    }
    assert_eq!(said.gone.len(), MOST_GONE);
    let gone = hello("Mini", &[], vec![hex(&bad_id)]).goes_into(mini_id, own, &mut said);
    assert_eq!(gone, [bad_id]);
    assert!(said.device(&bad_id).is_none());
    hello("Mini", &[&bad], Vec::new()).goes_into(mini_id, own, &mut said);
    assert!(said.device(&bad_id).is_none(), "nobody brings it back");
  }

  #[test]
  fn new_ones_come_with_their_names_and_a_device_names_only_itself() {
    let ((mini, mini_id), (tower, tower_id), (own_device, own)) = (device("Mini"), device("Tower"), device("Desk"));
    let mut said = said(&[&mini]);
    let gone = hello("Mini PC", &[&tower, &own_device], vec![hex(&own)]).goes_into(mini_id, own, &mut said);
    assert!(gone.is_empty() && said.device(&own).is_none());
    let renamed = Device {
      name: "Mine".into(),
      ..tower
    };
    hello("Mini PC", &[&renamed], Vec::new()).goes_into(mini_id, own, &mut said);
    let names = [mini_id, tower_id].map(|id| said.device(&id).unwrap().name.clone());
    assert_eq!(names, ["Mini PC", "Tower"]);
  }

  #[test]
  fn device_that_brought_another_one_is_called_as_it_is_now() {
    let ((bad, bad_id), (helper, helper_id), (_, own)) = (device("Bad"), device("Helper"), device("Desk"));
    let mut said = said(&[&bad]);
    let brought_by = |said: &Said| said.name_of_who_brought(said.device(&helper_id).unwrap());
    hello("Mini", &[&helper], Vec::new()).goes_into(bad_id, own, &mut said);
    assert_eq!(brought_by(&said), "Mini");
    hello("Laptop", &[], Vec::new()).goes_into(bad_id, own, &mut said);
    assert_eq!(brought_by(&said), "Laptop");
    said.removes(&hex(&bad_id));
    assert_eq!(brought_by(&said), "Laptop");
  }
}
