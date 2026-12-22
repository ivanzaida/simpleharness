//! What rmcp 3.16.0 asks at the beginning of a sign-in to a server on this computer: where to sign in, and to register us
//! there.
//!
//! Its own client would do so through a proxy, where one is set. For a server elsewhere that is right, and rmcp's client
//! stays: it looks at the addresses behind the names as well, so that nobody out there sends us to what is in here. A server
//! on this computer gets to all of that by itself, so here the names are enough, which rmcp checks with any client. It then
//! takes no provider that is written as an address of the private network, such as `https://10.0.0.9`: only its own client
//! can be told to.

use axum::http::Response;
use reqwest::{Request, redirect};
use rmcp::transport::auth::{OAuthHttpClient, OAuthHttpClientFuture, OAuthHttpRedirectPolicy, OAuthHttpRequest};

use super::provider::{client, whole};
use crate::here::is_here;

const MOST_REDIRECTS: usize = 10;

/// Each request goes the way that is right for its own address: the provider may be on the web, and need the proxy.
pub struct Requests;

impl OAuthHttpClient for Requests {
  fn execute(&self, asked: OAuthHttpRequest) -> OAuthHttpClientFuture<'_> {
    Box::pin(async move {
      let request = Request::try_from(asked.request)?;
      let redirects = match asked.redirect_policy {
        OAuthHttpRedirectPolicy::Follow => follow(is_here(request.url())),
        // rmcp looks at them itself.
        _ => redirect::Policy::none(),
      };
      let response = client(request.url(), redirects)?.execute(request).await?;
      let (status, headers) = (response.status(), response.headers().clone());
      let mut answer = Response::new(whole(response).await?);
      *answer.status_mut() = status;
      *answer.headers_mut() = headers;
      Ok(answer)
    })
  }
}

/// Follows as long as the way stays the same, past the proxy or not: the client that goes one way cannot go the other.
fn follow(from_here: bool) -> redirect::Policy {
  redirect::Policy::custom(move |attempt| {
    match is_here(attempt.url()) == from_here && attempt.previous().len() <= MOST_REDIRECTS {
      true => attempt.follow(),
      false => attempt.stop(),
    }
  })
}
