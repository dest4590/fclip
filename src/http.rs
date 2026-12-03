#![allow(dead_code)]
//! Web requests (update check, Discord, Steam art, share links) made by fclip itself,
//! so it doesn't need curl on the system.

use std::fmt;
use std::time::Duration;

const USER_AGENT: &str = concat!("fclip/", env!("CARGO_PKG_VERSION"));

#[derive(Debug)]
pub enum Error {
    /// The server answered with this HTTP status.
    Status(u16),
    /// No answer: offline, DNS, TLS, timeout, or a local file problem.
    Network(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::Status(code) => write!(f, "the server answered {}", code),
            Error::Network(e) => f.write_str(e),
        }
    }
}

impl From<ureq::Error> for Error {
    fn from(e: ureq::Error) -> Self {
        match e {
            ureq::Error::StatusCode(code) => Error::Status(code),
            other => Error::Network(other.to_string()),
        }
    }
}

impl From<std::io::Error> for Error {
    fn from(e: std::io::Error) -> Self {
        Error::Network(e.to_string())
    }
}

fn agent(timeout_secs: u64) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_connect(Some(Duration::from_secs(timeout_secs.min(10))))
        .timeout_global(Some(Duration::from_secs(timeout_secs)))
        .user_agent(USER_AGENT)
        .build()
        .into()
}

/// GET returning parsed JSON; the `query` pairs are URL-encoded.
pub fn get_json(
    url: &str,
    query: &[(&str, &str)],
    timeout_secs: u64,
) -> Result<serde_json::Value, Error> {
    let mut req = agent(timeout_secs).get(url);
    for (k, v) in query {
        req = req.query(k, v);
    }
    let text = req.call()?.body_mut().read_to_string()?;
    serde_json::from_str(&text).map_err(|e| Error::Network(e.to_string()))
}
