use std::error::Error;
use std::io;

use reqwest::Error as RequestError;
use simpleharness_link::told;
use simpleharness_link::told::{Told, without_number};

pub fn why(who: &str, error: &(dyn Error + 'static)) -> Told {
  let words = words(error);
  tracing::warn!(who, error = words, "a server or an API was not reached");
  let known = layers(error).find_map(|error| {
    let kind = error.downcast_ref::<io::Error>().map(io::Error::kind);
    let is_late = error.downcast_ref().is_some_and(RequestError::is_timeout);
    let said = error.to_string();
    Some(match kind {
      _ if is_late => told!("connection.took_too_long"),
      // hyper and rustls keep the types of these to themselves.
      _ if said.starts_with("dns error") => told!("connection.unknown_name"),
      _ if said.starts_with("invalid peer certificate") => told!("connection.not_trusted"),
      _ if said == "connection closed before message completed" => told!("connection.broke_off"),
      Some(io::ErrorKind::NetworkUnreachable | io::ErrorKind::NetworkDown) => told!("connection.offline"),
      Some(io::ErrorKind::ConnectionRefused | io::ErrorKind::HostUnreachable) => told!("connection.nobody_answers"),
      Some(io::ErrorKind::TimedOut) => told!("connection.took_too_long"),
      Some(
        io::ErrorKind::BrokenPipe
        | io::ErrorKind::ConnectionAborted
        | io::ErrorKind::ConnectionReset
        | io::ErrorKind::UnexpectedEof,
      ) => told!("connection.broke_off"),
      _ => return None,
    })
  });
  known.unwrap_or_else(|| Told::said(without_number(&words)))
}

/// The error of a request itself only says "error sending request".
pub fn words(error: &(dyn Error + 'static)) -> String {
  let said = layers(error).last().unwrap_or(error).to_string();
  // An address can have a key in it.
  let said = said.split_once(" for url (").map_or(&*said, |(said, _)| said);
  said.trim_end_matches('.').to_owned()
}

fn layers<'a>(error: &'a (dyn Error + 'static)) -> impl Iterator<Item = &'a (dyn Error + 'static)> {
  std::iter::successors(Some(error), |&error| {
    // An error of the system leaves out the one that it holds, and names the source of that as its own.
    let held = error.downcast_ref::<io::Error>().and_then(io::Error::get_ref);
    held
      .map(|held| held as &(dyn Error + 'static))
      .or_else(|| error.source())
  })
}

#[cfg(test)]
mod tests {
  use std::sync::Arc;
  use std::time::Duration;

  use reqwest::dns::{Name, Resolve, Resolving};
  use reqwest::{Certificate, Client, ClientBuilder};
  use tokio::io::{AsyncReadExt, AsyncWriteExt};
  use tokio::net::{TcpListener, TcpSocket, TcpStream};
  use tokio_util::task::AbortOnDropHandle;

  use super::*;

  const FLIGHT: &[u8] = include_bytes!("../tests/all/recordings/tls-1.2-own-certificate.bin");

  struct Nowhere;

  impl Resolve for Nowhere {
    fn resolve(&self, _: Name) -> Resolving {
      Box::pin(async { Err(io::Error::from_raw_os_error(11001).into()) })
    }
  }

  async fn fails(client: ClientBuilder, address: &str) -> String {
    let client = client.no_proxy().build().unwrap();
    why("a server", &client.get(address).send().await.unwrap_err()).sentence
  }

  async fn serve<A>(answer: impl Fn(TcpStream) -> A + Send + Sync + 'static) -> (String, AbortOnDropHandle<()>)
  where
    A: Future<Output = ()> + Send + 'static,
  {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap().to_string();
    let serves = tokio::spawn(async move {
      loop {
        answer(listener.accept().await.unwrap().0).await;
      }
    });
    (address, AbortOnDropHandle::new(serves))
  }

  #[tokio::test]
  async fn reach_says_in_our_words_why_nobody_was_reached() {
    let port = TcpSocket::new_v4().unwrap();
    port.bind("127.0.0.1:0".parse().unwrap()).unwrap();
    let nobody = format!("http://{}", port.local_addr().unwrap());
    assert_eq!(fails(Client::builder(), &nobody).await, "nobody answers there");

    let client = Client::builder().dns_resolver(Arc::new(Nowhere));
    assert_eq!(
      fails(client, "http://mcp.example.com").await,
      "its name is not known. Check the address, and whether this computer is on the internet"
    );

    let (silent, _serves) = serve(async |mut stream| {
      let _ = stream.read_to_end(&mut Vec::new()).await;
    })
    .await;
    let client = Client::builder().timeout(Duration::from_millis(200));
    let said = fails(client, &format!("http://{silent}")).await;
    assert_eq!(said, "it took too long to answer");

    for begins in ["", "HTTP/1.1 200"] {
      let (gone, _serves) = serve(move |mut stream: TcpStream| async move {
        let _ = stream.read(&mut [0; 4096]).await;
        let _ = stream.write_all(begins.as_bytes()).await;
      })
      .await;
      let said = fails(Client::builder(), &format!("http://{gone}")).await;
      assert_eq!(said, "the connection broke off", "{begins:?}");
    }
  }

  #[tokio::test]
  async fn reach_says_that_a_certificate_is_not_trusted() {
    let (address, _serves) = serve(async |mut stream| {
      let _ = stream.read(&mut [0; 4096]).await;
      let _ = stream.write_all(FLIGHT).await;
      let _ = stream.read_to_end(&mut Vec::new()).await;
    })
    .await;
    let begins = FLIGHT.windows(2).position(|two| two == [0x30, 0x82]).unwrap();
    let length = u16::from_be_bytes([FLIGHT[begins + 2], FLIGHT[begins + 3]]);
    let certificate = &FLIGHT[begins..begins + 4 + usize::from(length)];
    // Windows would look for one that it does not know on the web. This one is for `localhost`, so only its name is wrong.
    let client = Client::builder().tls_certs_only([Certificate::from_der(certificate).unwrap()]);
    let said = fails(client, &format!("https://{address}")).await;
    assert_eq!(said, "its certificate is not trusted");
  }

  #[tokio::test]
  async fn reach_does_not_say_the_address_of_a_request() {
    let (address, _serves) = serve(async |mut stream| {
      let _ = stream.read(&mut [0; 4096]).await;
      let _ = stream
        .write_all(b"HTTP/1.1 404 Not Found\r\ncontent-length: 0\r\n\r\n")
        .await;
    })
    .await;
    let client = Client::builder().no_proxy().build().unwrap();
    let answer = client.get(format!("http://{address}/a-key")).send().await.unwrap();
    let error = answer.error_for_status().unwrap_err();
    assert!(error.to_string().contains("a-key"), "{error}");
    let said = "HTTP status client error (404 Not Found)";
    assert_eq!(
      (words(&error), why("a server", &error).sentence),
      (said.to_owned(), said.to_owned())
    );
  }

  #[test]
  fn empty_pc_a_network_that_is_down_is_named() {
    for kind in [io::ErrorKind::NetworkUnreachable, io::ErrorKind::NetworkDown] {
      assert_eq!(
        why("web_fetch", &io::Error::from(kind)).sentence,
        "no connection to the internet"
      );
    }
  }

  #[test]
  fn reach_leaves_out_the_number_of_any_other_error() {
    let error = io::Error::from_raw_os_error(5);
    assert!(words(&error).ends_with("(os error 5)"), "{error}");
    let said = why("a server", &io::Error::other(error)).sentence;
    assert!(!said.contains("os error") && !said.ends_with('.'), "{said}");
    assert!(words(&io::Error::from_raw_os_error(5)).starts_with(&said), "{said}");
    assert_eq!(
      why("a server", &io::Error::other("no such thing.")).sentence,
      "no such thing"
    );
  }
}
