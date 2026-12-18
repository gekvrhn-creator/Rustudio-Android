//! Rokori identity validation, kept separate from Rustudio's Roblox account backend.
//!
//! The Android client statically identifies this endpoint as its authenticated-user
//! URL. This module is deliberately small: it validates identity only. It does not
//! claim to implement browser sign-in, session acquisition, or the rest of the
//! Rokori Studio API.

use std::io::Read;

use serde::{Deserialize, Serialize};
use ureq::ResponseExt;

use crate::session::{session_agent, Cookie};
use crate::{Error, Result};

/// Identity endpoint observed in the Rokori Android client's URL builder.
pub const AUTHENTICATED_URL: &str =
    "https://users.rokori.com/v1/users/authenticated";

/// Official web sign-in entry point used by the Rustudio account panel.
pub const SIGN_IN_URL: &str = "https://www.rokori.com/welcome";

const ORIGIN: &str = "https://www.rokori.com";
const REFERER: &str = "https://www.rokori.com/";

/// Public profile returned by the authenticated-user endpoint.
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct Profile {
    pub id: u64,
    pub name: String,
    #[serde(rename = "displayName")]
    pub display_name: String,
}

impl Profile {
    pub fn display(&self) -> String {
        if self.display_name.is_empty() || self.display_name == self.name {
            format!("@{}", self.name)
        } else {
            format!("{} (@{})", self.display_name, self.name)
        }
    }
}

/// Validate a Rokori session cookie against Rokori's identity service.
///
/// The cookie value is never included in an error or debug representation.
/// This function does not acquire a cookie: callers must obtain one through
/// an official, supported sign-in handoff before invoking it.
pub fn validate(cookie: &Cookie) -> Result<Profile> {
    let agent = session_agent();
    let cookie_header = cookie.header();
    let mut response = agent
        .get(AUTHENTICATED_URL)
        .header("Cookie", &cookie_header)
        .header("Accept", "application/json")
        .header("Origin", ORIGIN)
        .header("Referer", REFERER)
        .call()
        .map_err(|_| Error::new("could not reach Rokori's account service"))?;

    let status = response.status().as_u16();
    let mut body = String::new();
    response
        .body_mut()
        .with_config()
        .limit(1 << 20)
        .read_to_string(&mut body)
        .map_err(|_| Error::new("could not read Rokori's account response"))?;

    if status != 200 {
        return Err(match status {
            401 => Error::new("Rokori session is signed out or expired (HTTP 401)"),
            403 => Error::new("Rokori refused the session check (HTTP 403)"),
            _ => Error::new(format!("Rokori session check failed (HTTP {status})")),
        });
    }

    serde_json::from_str::<Profile>(&body)
        .map_err(|_| Error::new("Rokori returned an unexpected account profile"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn identity_endpoint_uses_rokori_users_host() {
        assert_eq!(
            AUTHENTICATED_URL,
            "https://users.rokori.com/v1/users/authenticated"
        );
    }

    #[test]
    fn profile_accepts_the_mobile_clients_identity_shape() {
        let p: Profile = serde_json::from_str(
            r#"{"id":42,"name":"Example","displayName":"Example User"}"#,
        )
        .unwrap();
        assert_eq!(p.id, 42);
        assert_eq!(p.name, "Example");
        assert_eq!(p.display_name, "Example User");
        assert_eq!(p.display(), "Example User (@Example)");
    }
}
