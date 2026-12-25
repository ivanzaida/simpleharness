use url::{Host, Url};

/// `Url` writes a name with other letters than those of the keyboard as `xn--…`, so none that only looks like `localhost` is one.
pub fn is_on_this_pc(page: &Url) -> bool {
  match page.host() {
    Some(Host::Domain(name)) => {
      let name = name.strip_suffix('.').unwrap_or(name);
      name == "localhost" || name.ends_with(".localhost")
    }
    Some(Host::Ipv4(number)) => number.is_loopback() || number.is_unspecified(),
    Some(Host::Ipv6(number)) => {
      let as_v4 = number.to_ipv4_mapped();
      number.is_loopback() || number.is_unspecified() || as_v4.is_some_and(|number| number.is_loopback())
    }
    None => false,
  }
}

pub fn site(page: &Url) -> String {
  let host = page.host_str().unwrap_or_default();
  match page.port() {
    Some(port) => format!("{host}:{port}"),
    None => host.to_owned(),
  }
}

/// Who is said to sign in before the `@` is left out, for it can look like the site. What everybody on the way can read is
/// told from what is not.
pub fn address(page: &Url) -> String {
  let scheme = match page.scheme() {
    "https" => "",
    "http" if is_on_this_pc(page) => "",
    "http" => "http://",
    _ => return String::new(),
  };
  let path = match (page.path(), page.query(), page.fragment()) {
    ("/", None, None) => "",
    (path, ..) => path,
  };
  let query = page.query().map(|query| format!("?{query}")).unwrap_or_default();
  let place = page.fragment().map(|place| format!("#{place}")).unwrap_or_default();
  format!("{scheme}{}{path}{query}{place}", site(page))
}
