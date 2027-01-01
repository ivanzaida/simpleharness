use serde::{Deserialize, Deserializer, Serialize};
use serde_json::Value;
use simpleharness_link::devices::Updating;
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
  /// On their own, for a computer from before there were phones would give them its runner.
  #[serde(default)]
  phones: Vec<Device>,
  #[serde(default)]
  gone: Vec<String>,
  #[serde(default, deserialize_with = "or_at_rest")]
  pub updating: Updating,
}

/// Of a version that says more than this one knows. The rest of its greeting still counts.
fn or_at_rest<'de, D: Deserializer<'de>>(from: D) -> Result<Updating, D::Error> {
  let value = Value::deserialize(from)?;
  Ok(Updating::deserialize(value).unwrap_or_default())
}

impl Hello {
  pub fn of(said: &Said, updating: Updating) -> Self {
    let (phones, devices) = said.devices.iter().cloned().partition(|device| device.is_phone);
    Self {
      name: said.name.clone(),
      devices,
      phones,
      gone: said.gone.clone(),
      updating,
    }
  }

  /// A phone adds and removes nobody else, so nobody would hear it.
  pub fn of_a_phone(said: &Said) -> Self {
    Self {
      name: said.name.clone(),
      devices: Vec::new(),
      phones: Vec::new(),
      gone: Vec::new(),
      updating: Updating::AtRest,
    }
  }

  /// For the one that is removed, which needs to know nothing more.
  pub fn farewell(id: &Id) -> Self {
    Self {
      name: String::new(),
      devices: Vec::new(),
      phones: Vec::new(),
      gone: vec![hex(id)],
      updating: Updating::AtRest,
    }
  }

  pub fn has_removed(&self, id: &Id) -> bool {
    self.gone.iter().any(|gone| id_of(gone).as_ref() == Some(id))
  }

  /// Changes the list here, and gives those that are gone.
  pub fn goes_into(self, from: Id, own: Id, said: &mut Said) -> Vec<Id> {
    if let Some(phone) = said.phone(&from) {
      if phone.name.is_empty() {
        phone.name = short(&self.name);
      }
      return Vec::new();
    }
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
    let computers = self.devices.iter().map(|device| (device, false));
    for (device, is_phone) in computers.chain(self.phones.iter().map(|device| (device, true))) {
      let Some(id) = device.id() else { continue };
      if let Some(known) = said.phone(&id).filter(|known| is_phone && known.named < device.named) {
        known.name = short(&device.name);
        known.named = device.named;
      }
      let is_gone = self.has_removed(&id) || said.gone.contains(&hex(&id));
      if id != own && !is_gone && said.device(&id).is_none() && said.devices.len() < MOST_DEVICES {
        said.devices.push(Device {
          name: short(&device.name),
          by: hex(&from),
          by_name: String::new(),
          since: now(),
          key: device.key.clone(),
          is_phone,
          named: device.named,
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
      ..Device::new(&public, false)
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
      phones: Vec::new(),
      gone,
      updating: Updating::AtRest,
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
  fn phone_changes_no_list_and_is_called_as_a_computer_has_named_it_last() {
    let ((phone, phone_id), (mini, mini_id), (tower, tower_id)) = (device("iPhone"), device("Mini"), device("Tower"));
    let own = device("Desk").1;
    let phone = Device {
      is_phone: true,
      ..phone
    };
    let mut said = said(&[&phone, &mini]);
    let gone = hello("Mine", &[&tower], vec![hex(&mini_id)]).goes_into(phone_id, own, &mut said);
    assert!(gone.is_empty() && said.device(&tower_id).is_none() && said.device(&mini_id).is_some());
    let named = |name: &str, named| Hello {
      phones: vec![Device {
        name: name.into(),
        named,
        ..phone.clone()
      }],
      ..hello("Mini", &[], Vec::new())
    };
    for (name, at, wanted) in [("Kim", 20, "Kim"), ("Old", 10, "Kim"), ("Kim's", 30, "Kim's")] {
      named(name, at).goes_into(mini_id, own, &mut said);
      assert_eq!(said.device(&phone_id).unwrap().name, wanted);
    }
  }

  #[test]
  fn phone_that_a_computer_tells_of_stays_one() {
    let ((phone, phone_id), (mini, mini_id), (_, own)) = (device("iPhone"), device("Mini"), device("Desk"));
    let mut said = said(&[&mini]);
    let tells = Hello {
      phones: vec![phone.clone()],
      ..hello("Mini", &[], Vec::new())
    };
    tells.goes_into(mini_id, own, &mut said);
    hello("Mini", &[&phone], Vec::new()).goes_into(mini_id, own, &mut said);
    assert!(said.device(&phone_id).unwrap().is_phone);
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
