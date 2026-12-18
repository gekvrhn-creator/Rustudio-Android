//! Rokori identity validation, kept separate from Rustudio's Roblox account backend.
//!
//! The Android client statically identifies this endpoint as its authenticated-user
//! URL. This module is deliberately small: it validates identity only. It does not
//! claim to implement browser sign-in, session acquisition, or the rest of the
//! Rokori Studio API.

use crate::session::{session_agent, Cookie};
use serde::{Deserialize, Serialize};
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
    validate_with_rotation(cookie).map(|(profile, _)| profile)
}

/// Validate and return a replacement session cookie only when the HTTPS
/// identity response explicitly rotates the same cookie name.
fn validate_with_rotation(cookie: &Cookie) -> Result<(Profile, Cookie)> {
    let agent = session_agent();
    let cookie_header = cookie.header();
    let mut response = agent
        .get(AUTHENTICATED_URL)
        .header("Cookie", cookie_header.as_str())
        .header("Accept", "application/json")
        .header("Origin", ORIGIN)
        .header("Referer", REFERER)
        .call()
        .map_err(|error| match error {
            // ureq 3 treats non-2xx responses as errors by default. Preserve
            // useful signed-out/forbidden feedback instead of misreporting
            // those responses as network failures.
            ureq::Error::StatusCode(401) =>
                Error::new("Rokori session is signed out or expired (HTTP 401)"),
            ureq::Error::StatusCode(403) =>
                Error::new("Rokori refused the session check (HTTP 403)"),
            ureq::Error::StatusCode(status) =>
                Error::new(format!("Rokori session check failed (HTTP {status})")),
            _ => Error::new("could not reach Rokori's account service"),
        })?;

    let status = response.status().as_u16();
    let rotated = rotated_session_cookie(response.headers());
    let body = response
        .body_mut()
        .with_config()
        .limit(1 << 20)
        .read_to_string()
        .map_err(|_| Error::new("could not read Rokori's account response"))?;

    let profile = parse_identity_response(status, &body)?;
    Ok((profile, rotated.unwrap_or_else(|| cookie.clone())))
}


/// Interpret the identity response separately from transport so status handling
/// is covered by deterministic unit tests.
fn parse_identity_response(status: u16, body: &str) -> Result<Profile> {
    if status != 200 {
        return Err(match status {
            401 => Error::new("Rokori session is signed out or expired (HTTP 401)"),
            403 => Error::new("Rokori refused the session check (HTTP 403)"),
            _ => Error::new(format!("Rokori session check failed (HTTP {status})")),
        });
    }

    serde_json::from_str::<Profile>(body)
        .map_err(|_| Error::new("Rokori returned an unexpected account profile"))
}

/// Read only the session cookie we expect; ignore unrelated Set-Cookie values.
fn rotated_session_cookie(headers: &ureq::http::HeaderMap) -> Option<Cookie> {
    headers
        .get_all("set-cookie")
        .iter()
        .filter_map(|value| value.to_str().ok())
        .find_map(|raw| {
            let pair = raw.split(';').next()?;
            let (name, _) = pair.split_once('=')?;
            name.trim()
                .eq_ignore_ascii_case(".ROBLOSECURITY")
                .then(|| Cookie::new(raw))
                .flatten()
        })
}

/// Keyring slot is separate from the existing Roblox account session.
const KEYRING_USER: &str = "rokori-session-cookie";

/// A Rokori identity backed by a validated session cookie.
pub struct Session {
    cookie: Cookie,
    pub profile: Profile,
}

impl std::fmt::Debug for Session {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("RokoriSession")
            .field("profile", &self.profile)
            .finish_non_exhaustive()
    }
}

/// Validate first, then persist in the platform keyring (Android Keystore-backed
/// store on Android). An invalid cookie is never saved.
pub fn connect(cookie: Cookie) -> Result<Session> {
    let (profile, cookie) = validate_with_rotation(&cookie)?;
    let raw_cookie = cookie.header();
    let raw_cookie = raw_cookie.trim_start_matches(".ROBLOSECURITY=");
    crate::store::save(KEYRING_USER, raw_cookie.as_bytes())
        .map_err(|_| Error::new("could not securely save the Rokori session on this device"))?;
    Ok(Session { cookie, profile })
}

/// Restore the separately stored Rokori cookie and revalidate it with Rokori.
/// The secret is not returned in errors or debug output.
pub fn restore() -> Result<Option<Session>> {
    let Some(bytes) = crate::store::load(KEYRING_USER)
        .map_err(|_| Error::new("could not access the device's secure Rokori session storage"))?
    else {
        return Ok(None);
    };
    let raw = String::from_utf8(bytes)
        .map_err(|_| Error::new("stored Rokori session is unreadable"))?;
    let cookie = Cookie::new(&raw)
        .ok_or_else(|| Error::new("stored Rokori session is invalid"))?;
    let (profile, cookie) = validate_with_rotation(&cookie)?;
    let raw_cookie = cookie.header();
    let raw_cookie = raw_cookie.trim_start_matches(".ROBLOSECURITY=");
    crate::store::save(KEYRING_USER, raw_cookie.as_bytes())
        .map_err(|_| Error::new("could not update the securely stored Rokori session"))?;
    Ok(Some(Session { cookie, profile }))
}

/// Sign out of Rokori without touching the separate Roblox account slot.
pub fn disconnect() -> Result<()> {
    crate::store::delete(KEYRING_USER)
        .map_err(|_| Error::new("could not clear the stored Rokori session"))
}

impl Session {
    /// Recheck that the stored identity is still accepted by Rokori.
    pub fn refresh_profile(&mut self) -> Result<()> {
        let (profile, cookie) = validate_with_rotation(&self.cookie)?;
        if cookie.header() != self.cookie.header() {
            let raw_cookie = cookie.header();
            let raw_cookie = raw_cookie.trim_start_matches(".ROBLOSECURITY=");
            crate::store::save(KEYRING_USER, raw_cookie.as_bytes())
                .map_err(|_| Error::new("could not update the securely stored Rokori session"))?;
            self.cookie = cookie;
        }
        self.profile = profile;
        Ok(())
    }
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
    fn rotation_parser_ignores_unrelated_cookies() {
        let mut headers = ureq::http::HeaderMap::new();
        headers.append(
            "set-cookie",
            "other=value; Path=/".parse().unwrap(),
        );
        assert!(rotated_session_cookie(&headers).is_none());
    }

    #[test]
    fn rotation_parser_accepts_only_the_rokori_session_cookie() {
        let mut headers = ureq::http::HeaderMap::new();
        headers.append(
            "set-cookie",
            ".ROBLOSECURITY=new-session; Path=/; Secure; HttpOnly".parse().unwrap(),
        );
        let cookie = rotated_session_cookie(&headers).unwrap();
        assert_eq!(cookie.header(), ".ROBLOSECURITY=new-session");
        assert_eq!(format!("{cookie:?}"), "<redacted>");
    }

    #[test]
    fn identity_statuses_are_reported_without_parsing_error_bodies() {
        assert_eq!(
            parse_identity_response(401, "not json").unwrap_err().to_string(),
            "Rokori session is signed out or expired (HTTP 401)"
        );
        assert_eq!(
            parse_identity_response(403, "not json").unwrap_err().to_string(),
            "Rokori refused the session check (HTTP 403)"
        );
        assert_eq!(
            parse_identity_response(503, "not json").unwrap_err().to_string(),
            "Rokori session check failed (HTTP 503)"
        );
    }

    #[test]
    fn profile_display_uses_handle_when_display_name_matches() {
        let p = Profile {
            id: 7,
            name: "Builder".into(),
            display_name: "Builder".into(),
        };
        assert_eq!(p.display(), "@Builder");
    }

    #[test]
    fn profile_rejects_missing_required_identity_fields() {
        assert!(serde_json::from_str::<Profile>(r#"{"id":7,"name":"Builder"}"#).is_err());
    }

    #[test]
    fn profile_accepts_the_mobile_clients_identity_shape() {
        let p = parse_identity_response(
            200,
            r#"{"id":42,"name":"Example","displayName":"Example User"}"#,
        )
        .unwrap();
        assert_eq!(p.id, 42);
        assert_eq!(p.name, "Example");
        assert_eq!(p.display_name, "Example User");
        assert_eq!(p.display(), "Example User (@Example)");
    }
}
