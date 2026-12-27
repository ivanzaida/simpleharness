use std::net::SocketAddr;

use axum::http::Response;
use reqwest::{Client, header, redirect};
use tokio::task::spawn_blocking;
use url::Url;

use super::{Fetched, LARGEST_FILE, Read, fault, is_text, markdown, not_there, picture, picture_at, short};
use crate::browser::{PageError, is_same_site};

pub(super) async fn fetch(url: &Url, sockets: &[SocketAddr]) -> Result<Fetched, String> {
  let host = url.host_str().expect("an HTTP address has a host");
  // Pin the addresses checked by the browser gate, including through an upgrade to HTTPS.
  let client = Client::builder()
    .no_proxy()
    .redirect(redirect::Policy::none())
    .resolve_to_addrs(host, sockets)
    .build()
    .map_err(|_| "The web client could not be prepared.")?;
  let mut at = url.clone();
  for _ in 0..=10 {
    let mut response = client.get(at.clone()).send().await.map_err(|error| {
      if error.is_timeout() {
        return format!("{} took too long to answer.", short(&at));
      }
      let why = crate::reach::why("web_fetch", &error.without_url());
      if why.key == "connection.offline" {
        return why.whole().sentence;
      }
      format!(
        "Could not reach {host}. {} Check the address and the internet connection, then try again.",
        why.whole().sentence
      )
    })?;
    let status = response.status();
    if matches!(status.as_u16(), 301 | 302 | 303 | 307 | 308) {
      let location = response.headers().get(header::LOCATION).and_then(|s| s.to_str().ok());
      let to = location
        .and_then(|s| at.join(s).ok())
        .ok_or("The page gave no valid address to follow.")?;
      if !to.username().is_empty() || to.password().is_some() {
        return Err("The page led to an address containing a sign-in. It was not followed.".into());
      }
      if !is_same_site(&at, &to) {
        return Err(not_there(url, &PageError::Elsewhere(Box::new(to))));
      }
      at = to;
      continue;
    }
    if !status.is_success() {
      return Err(fault(url, status.as_u16()));
    }
    let kind = response
      .headers()
      .get(header::CONTENT_TYPE)
      .and_then(|s| s.to_str().ok())
      .unwrap_or_default()
      .split(';')
      .next()
      .unwrap_or_default()
      .trim()
      .to_ascii_lowercase();
    let mut bytes = Vec::new();
    while let Some(chunk) = response
      .chunk()
      .await
      .map_err(|_| "The connection broke off while reading the page. Try again.")?
    {
      if chunk.len() > LARGEST_FILE - bytes.len() {
        return Err("The page is larger than 16 MB.".into());
      }
      bytes.extend_from_slice(&chunk);
    }
    if picture::is_one(&bytes) {
      return picture_at(url, bytes, false).await;
    }
    let html = matches!(kind.as_str(), "text/html" | "application/xhtml+xml");
    if !(html
      || kind.is_empty()
      || kind.starts_with("text/")
      || kind == "application/json"
      || kind.ends_with("+json")
      || kind.ends_with("+xml")
      || kind == "application/xml")
    {
      return Err("Only pages, text and pictures can be read here.".into());
    }
    // Give reqwest's charset and BOM decoder only the bytes that passed the size limit.
    let fallback = if std::str::from_utf8(&bytes).is_ok() {
      "utf-8"
    } else {
      "windows-1252"
    };
    let mut limited = Response::new(bytes);
    if let Some(kind) = response.headers_mut().remove(header::CONTENT_TYPE) {
      limited.headers_mut().insert(header::CONTENT_TYPE, kind);
    }
    let mut text = reqwest::Response::from(limited)
      .text_with_charset(fallback)
      .await
      .map_err(|_| "The page could not be read.")?;
    if !is_text(text.as_bytes()) {
      return Err("Only pages, text and pictures can be read here.".into());
    }
    if html {
      if text.len() > 12 * 1024 * 1024 {
        return Err("The page is larger than 12 MB.".into());
      }
      text = spawn_blocking(move || markdown::markdown(&text))
        .await
        .map_err(|_| "The page could not be read.")?;
    }
    if text.trim().is_empty() {
      return Err(
        "The page has no text without a browser. It may need Microsoft Edge or Google Chrome to run its scripts."
          .into(),
      );
    }
    return Ok(Fetched::Text(Read {
      address: short(url),
      text,
      named: String::new(),
      notes: vec!["Read without a browser. Scripts did not run.".into()],
    }));
  }
  Err(PageError::Circles(host.into()).to_string())
}
