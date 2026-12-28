use std::path::PathBuf;
use std::sync::{Arc, Mutex};

use lurq_browser::{Dialog, Fault, Reply, Request, Rules, SignIn};
use simpleharness::web::system::asks::Asking;
use simpleharness_ui::browser::{Given, Question};

use crate::support::stage::lock;

type Answered<T> = Arc<Mutex<Option<Option<T>>>>;

fn reply<T: Send + 'static>() -> (Answered<T>, Reply<T>) {
  let answered = Answered::default();
  let hears = answered.clone();
  (answered, Reply::new(move |given| *lock(&hears) = Some(given)))
}

fn wants_a_name(asks: &Asking, address: &str, realm: &str) -> Answered<SignIn> {
  let (answered, reply) = reply();
  let wants = Request::SignIn {
    address: address.to_owned(),
    realm: realm.to_owned(),
    reply,
  };
  assert!(asks.takes(wants, None).is_none());
  answered
}

fn offers_a_file(asks: &Asking) -> Answered<PathBuf> {
  let (answered, reply) = reply();
  let offers = Request::Download {
    address: "http://localhost:8080/file".to_owned(),
    suggested: PathBuf::from("timetable-2027.pdf"),
    size: None,
    reply,
  };
  assert!(asks.takes(offers, None).is_none());
  answered
}

fn confirms(asks: &Asking) -> Answered<String> {
  let (answered, reply) = reply();
  let confirms = Request::Dialog {
    address: "http://localhost:8080/".to_owned(),
    kind: Dialog::Confirm,
    text: "Delete it?".to_owned(),
    suggested: String::new(),
    reply,
  };
  assert!(asks.takes(confirms, None).is_none());
  answered
}

fn shows_a_certificate(asks: &Asking, issued_by: &str) -> Answered<()> {
  let (answered, reply) = reply();
  let shows = Request::BadCertificate {
    address: "localhost:8443".to_owned(),
    fault: Fault::Untrusted,
    issued_to: "localhost".to_owned(),
    issued_by: issued_by.to_owned(),
    reply,
  };
  assert!(asks.takes(shows, None).is_none());
  answered
}

#[test]
fn browser_asks_once_about_a_certificate_that_each_connection_shows() {
  let asks = Asking::new(Rules::default());
  let own = || asks.asks().get_untracked().map(|asked| asked.number);
  let (first, second) = (shows_a_certificate(&asks, "a"), shows_a_certificate(&asks, "a"));
  asks.answers(own().unwrap(), Given::No, false);
  assert_eq!((&*lock(&first), &*lock(&second)), (&Some(None), &Some(None)));
  assert_eq!(own(), None);
  assert_eq!(*lock(&shows_a_certificate(&asks, "a")), Some(None));
  assert_eq!(own(), None, "what was refused is not asked again by itself");

  let another = shows_a_certificate(&asks, "b");
  assert!(
    lock(&another).is_none() && own().is_some(),
    "another one is another question"
  );
  asks.answers(own().unwrap(), Given::No, false);

  asks.goes_somewhere();
  let (first, second) = (shows_a_certificate(&asks, "b"), shows_a_certificate(&asks, "b"));
  asks.answers(own().unwrap(), Given::Yes, false);
  assert_eq!((&*lock(&first), &*lock(&second)), (&Some(Some(())), &Some(Some(()))));
}

#[test]
fn browser_asks_for_a_name_for_each_site_by_itself() {
  let asks = Asking::new(Rules::default());
  let all: Vec<_> = [
    (
      "https://harbour-office.example/staff",
      "Staff",
      "harbour-office.example",
    ),
    ("https://harbour-office.example/staff/berths?month=1", "Staff", ""),
    (
      "https://harbour-office.example/captains",
      "Captains",
      "harbour-office.example",
    ),
    (
      "https://harbour-office.example:8443/staff",
      "Staff",
      "harbour-office.example:8443",
    ),
    ("http://harbour-office.example/staff", "Staff", "harbour-office.example"),
    ("http://localhost:3000/", "", "localhost:3000"),
    ("http://localhost:8080/", "", "localhost:8080"),
    ("http://localhost:8080/import", "", ""),
  ]
  .into_iter()
  .map(|(address, realm, site)| (wants_a_name(&asks, address, realm), site))
  .collect();
  let answered = |among: &[(Answered<SignIn>, &str)]| {
    let names = among
      .iter()
      .map(|(answered, _)| lock(answered).clone().map(|given| given.map(|given| given.user)));
    names.collect::<Vec<_>>()
  };
  let mut from = 0;
  while from < all.len() {
    let own = 1 + all[from + 1..].iter().take_while(|(_, site)| site.is_empty()).count();
    let asked = asks.asks().get_untracked().expect("each asks in a box of its own");
    assert_eq!((&*asked.site, &asked.asks), (all[from].1, &Question::SignIn));
    let name = format!("kim {from}");
    let given = Given::SignIn {
      name: name.clone(),
      password: "ferry".to_owned(),
    };
    assert!(!asks.answers(asked.number, given, false));
    assert_eq!(answered(&all[from..from + own]), vec![Some(Some(name)); own]);
    assert!(
      answered(&all[from + own..]).iter().all(Option::is_none),
      "{}",
      all[from].1
    );
    from += own;
  }
  assert_eq!(asks.asks().get_untracked(), None);
}

#[test]
fn browser_offers_a_file_only_as_long_as_it_can_be_saved() {
  let asks = Asking::new(Rules::default());
  type Goes = fn(&Asking);
  let goes: [(&str, Goes); 2] = [("it is sent away", Asking::is_left), ("it has fallen", Asking::is_over)];
  for (name, goes) in goes {
    let file = offers_a_file(&asks);
    asks.is_another_page();
    assert!(
      asks.saves().get_untracked().is_some() && lock(&file).is_none(),
      "it went on by itself"
    );
    goes(&asks);
    assert_eq!(asks.saves().get_untracked(), None, "{name}");
    assert_eq!(*lock(&file), Some(None), "{name}");
  }
}

#[test]
fn browser_asks_nothing_for_a_page_that_is_left_until_it_stays() {
  let asks = Asking::new(Rules::default());
  let before = confirms(&asks);
  asks.is_left();
  let meanwhile = confirms(&asks);
  assert_eq!(
    [&before, &meanwhile].map(|answered| lock(answered).clone()),
    [Some(None), Some(None)]
  );
  assert_eq!(asks.asks().get_untracked(), None);
  asks.has_come_or_stays();
  let after = confirms(&asks);
  let asked = asks.asks().get_untracked().expect("it asks again");
  asks.answers(asked.number, Given::Yes, false);
  assert_eq!(*lock(&after), Some(Some(String::new())));
}
