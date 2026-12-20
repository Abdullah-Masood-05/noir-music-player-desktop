//! The little HTTP that both lyrics services share.

use std::time::Duration;

/// How long any one lyrics request may take.
pub const TIMEOUT: Duration = Duration::from_secs(8);

/// What a request came back with, whatever the status.
pub struct Reply {
    pub status: u16,
    pub body: String,
}

/// An agent that only speaks HTTPS, follows no redirect and hands back error
/// statuses as replies, so a 404 or a 429 can be told apart from a network
/// failure.
pub fn agent(user_agent: &str) -> ureq::Agent {
    ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_global(Some(TIMEOUT))
        .timeout_connect(Some(Duration::from_secs(5)))
        .user_agent(user_agent)
        .build()
        .into()
}

/// The status and body of a response, or `None` when the request or the read
/// failed. `limit` caps the body in bytes.
pub fn reply(
    response: Result<ureq::http::Response<ureq::Body>, ureq::Error>,
    limit: u64,
) -> Option<Reply> {
    let mut response = response.ok()?;
    let status = response.status().as_u16();
    let body = response
        .body_mut()
        .with_config()
        .limit(limit)
        .read_to_string()
        .ok()?;
    Some(Reply { status, body })
}

/// What one request to a service amounted to.
#[derive(Debug, Clone, PartialEq)]
pub enum Fetch<T> {
    /// The service answered with something.
    Hit(T),
    /// The service answered cleanly that it has nothing.
    Miss,
    /// No answer worth trusting: no connection, a timeout, a rate limit, a
    /// server error or a reply that did not parse. Never cached.
    Failed,
}
