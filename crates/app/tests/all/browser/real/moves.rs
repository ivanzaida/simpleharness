use super::*;

impl Window<'_> {
  #[track_caller]
  fn is_offered_the_timetable(&mut self, address: &str) {
    self.goes_to(&format!("{address}/fares"), "Fares");
    self.goes_to(&format!("{address}/asks"), "Import");
    self.taps_in_this_tab((100.0, 496.0), "a file is offered", |screen| {
      screen.shows("timetable-2027.pdf")
    });
  }
}

#[test]
fn browser_real_page_asks_again_after_a_move_within_it() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  let moves = format!("{}/moves", site.address());
  window.goes_to(&moves, "Moves");
  let mut asked = 0;
  let mut asks = |window: &mut Window<'_>, after: &str| {
    window.rests();
    // Here the page works on another thread than the window, and could ask before the press has led the keyboard to it.
    window.presses_once((300.0, 80.0), "the page has the keyboard", |screen| {
      front(screen).is_some()
    });
    let is_there =
      |screen: &mut Screen<'_>| screen.shows("Delete it?") && screen.focus().as_deref() == Some("browser-asks-main");
    window.presses_once((50.0, 80.0), &format!("it asks after {after}"), is_there);
    window.screen.key("Enter");
    asked += 1;
    window.is_called(&format!("Deletes true {asked}"));
  };
  asks(&mut window, "nothing");
  let loaded = site.asked().iter().filter(|asked| asked.contains("/moves")).count();
  let can_go = |screen: &Screen<'_>| {
    let page = front(screen).unwrap();
    (
      page.can_go_back().get_untracked(),
      page.can_go_forward().get_untracked(),
    )
  };
  for (name, y) in [("a step of its script", 20.0), ("a step in a frame", 140.0)] {
    window.taps_in_this_tab((50.0, y), name, |screen| can_go(screen).0);
    window.screen.click("browser-back");
    window.until("it is back", |screen| can_go(screen) == (false, true));
    asks(&mut window, &format!("the way back from {name}"));
    window.screen.click("browser-forward");
    window.until("it is there again", |screen| can_go(screen) == (true, false));
    asks(&mut window, &format!("the way to {name}"));
    window.screen.click("browser-back");
    window.until("it is back", |screen| !can_go(screen).0);
  }
  for place in ["#today", "#tomorrow"] {
    window.screen.click("browser-address");
    window.screen.key("Ctrl+A");
    window.screen.write(&format!("{moves}{place}"));
    window.screen.key("Enter");
    asks(&mut window, place);
  }
  let again = site.asked().iter().filter(|asked| asked.contains("/moves")).count();
  assert_eq!(again, loaded, "it was one page all the time");
  window.ends();
}

#[test]
fn browser_real_page_takes_the_file_with_it_that_it_offers() {
  let _one = one_at_a_time();
  let (stage, site, folder) = (super::super::stage(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  let address = site.address();
  for way in ["reload", "back", "address", "place", "fall"] {
    // There `lurq_browser` 0.90 takes the page to be where the file is, and asks for the file again.
    if IS_A_MAC && way == "reload" {
      continue;
    }
    window.is_offered_the_timetable(&address);
    match way {
      "reload" => window.loads_again_by("button"),
      "back" => window.screen.click("browser-back"),
      "fall" => system::has_the_pages_fall(folder.path()),
      _ => {
        window.screen.click("browser-address");
        window.screen.key("Ctrl+A");
        let to = if way == "place" { "asks#top" } else { "looks" };
        window.screen.write(&format!("{address}/{to}"));
        window.screen.key("Enter");
      }
    }
    window.until(&format!("nothing is offered after {way}"), |screen| {
      !screen.shows("timetable-2027.pdf")
    });
  }

  let gone = Site::new().address();
  window.screen.click("browser-address");
  window.screen.key("Ctrl+A");
  window.screen.write(&format!("{address}/offers?{gone}"));
  window.screen.key("Enter");
  window.until("it has gone on by itself", |screen| {
    screen.shows("timetable-2027.pdf") && screen.shows(&format!("{gone} does not answer"))
  });
  for _ in 0..3 {
    window.screen.wait(super::super::TRIES_AGAIN);
    window.rests();
    assert!(window.screen.shows("timetable-2027.pdf"), "it can still be saved");
  }
  window.ends();
}

#[test]
fn browser_real_page_is_given_a_name_only_for_the_site_that_was_shown() {
  let _one = one_at_a_time();
  let (stage, site, other, folder) = (super::super::stage(), Site::new(), Site::new(), Folder::new());
  let browser = folder.browser(&stage);
  let mut window = Window::on(&stage, &browser);
  window.goes_to(&format!("{}/two?{}", site.address(), other.address()), "Two");
  let asks = |address: &str| format!("{address} wants a name and a password");
  let mut sites = [site.address(), other.address()];
  window.until("one of them asks", |screen| {
    sites.iter().any(|site| screen.shows(&asks(site)))
  });
  window.rests();
  if window.screen.shows(&asks(&sites[1])) {
    sites.reverse();
  }
  window.screen.click("browser-asks-name");
  window.screen.write("kim");
  window.screen.key("Tab");
  window.screen.write("ferry");
  window.screen.key("Enter");
  window.until("the other one asks for itself", |screen| screen.shows(&asks(&sites[1])));
  assert_eq!(window.screen.value("browser-asks-name"), "");
  window.ends();
}
