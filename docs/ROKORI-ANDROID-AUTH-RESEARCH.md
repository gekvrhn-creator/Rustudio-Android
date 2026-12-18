# Rokori Android authentication research

Status: static APK/source inspection only. No account credentials, cookies, or live authenticated requests were used.

## What was inspected

The uploaded Android package decompiles to package `com.rokori.client`, version `2.742.1059`. Its manifest and Java/Kotlin sources identify it as a Roblox-derived Android client configured for the Rokori web/API domains. This is useful implementation evidence, but it is not the Rustudio source and does not by itself document Rokori Studio's account API.

## Confirmed from the Android client

- Its runtime base web host is configured as `www.rokori.com`.
- Its URL builder derives service hosts from the Rokori domain, including `apis.`, `users.`, `auth.`, `economy.`, and `billing.`.
- Its authenticated-user URL is built as `https://users.<configured-domain>/v1/users/authenticated`.
- Its login and signup pages are built under the configured web host at `captcha/app/login` and `captcha/app/signup`, with a hybrid-return-token query parameter.
- Its native cookie-storage component migrates cookies from the app's WebView at `https://www.rokori.com`, stores the `.ROBLOSECURITY` cookie in app-private SharedPreferences, and can populate the app's WebView cookie jar for the configured domain.
- The client also synchronizes cookies with its native engine.

These findings describe the mobile client's internal compatibility/session plumbing. The cookie name alone does not establish that it is the same credential type or login contract used by Rokori Studio.

## What this does NOT prove

- It does not reveal a verified public OAuth client ID, redirect URI, or supported Studio login callback.
- It does not prove that a browser sign-in completed in Chrome will automatically sign Rustudio in.
- It does not prove that Rustudio can safely reuse the mobile client's internal cookie store.
- It does not justify changing Rustudio's existing Roblox service URLs by blindly replacing hostnames.

## Rustudio integration gap

The current Rustudio account crate is still Roblox-specific in important places: it validates sessions against `users.roblox.com/v1/users/authenticated`, and its quick-login flow calls Roblox sign-in endpoints. The Android account panel currently opens `https://www.rokori.com/welcome` but correctly remains in a "Not connected" state.

Rustudio's Android launcher is a `NativeActivity`; the current Java activity does not provide an embedded WebView login bridge. A normal external-browser login also has a separate cookie store from an app's WebView, so the app must not assume it can read the browser's session cookie.

## Safe next steps

1. Obtain the official Rokori Studio/mobile auth contract or confirmation from the Rokori maintainers: supported login URL, callback mechanism, session validation endpoint, and API host requirements.
2. Keep the existing browser button honest until that contract is known.
3. Implement a one-time authorization-code/deep-link flow if the service supports it; validate state and use PKCE where supported. Do not copy browser cookies or ask users to paste session tokens.
4. Add a Rokori-specific account backend behind a distinct configuration, with tests for signed-out, successful sign-in, expired session, and sign-out.
5. Build and test on Android only after the actual callback and endpoint contract is verified.

## Evidence references

- Decompiled manifest: `resources/AndroidManifest.xml` (package and version).
- Decompiled config adapter: `sources/batch-13/cj/c.java` (sets `www.rokori.com` as the configured base host).
- Decompiled URL builder: `sources/batch-17/p001sg/y0.java` (domain-derived service hosts and login/signup/authenticated-user URLs).
- Decompiled cookie store: `sources/batch-18/wk/e.java` (WebView-to-native cookie migration and app-private persistence).
- Rustudio account implementation: `crates/rustudio-account/src/session.rs`, `quick_login.rs`.
- Rustudio Android activity/manifest: `crates/rustudio-android/java/.../RustudioActivity.java`, `crates/rustudio-android/manifest.yaml`.


## Implementation progress (2026-12-18)

A first isolated Rust identity-validation module now exists at
`crates/rustudio-account/src/rokori.rs` and is exported from the account crate.
It uses the statically observed Rokori authenticated-user URL, sends the session
cookie only in the HTTPS Cookie header, parses the account profile, and returns
generic errors that do not include the credential. Unit tests cover the endpoint
and profile shape.

This is intentionally not wired into the account UI or the existing Roblox
`Session` type. Browser-to-app session acquisition, secure Rokori-specific
persistence/rotation, and Rokori-compatible asset/cloud endpoints remain
separate work. The module has not yet been compiled or run in CI; the focused
workflow is present on the feature branch but GitHub has not reported a run.


### Separate validated-session storage

The account crate now has a distinct `rokori-session-cookie` keyring slot.
`rokori::connect` validates the cookie against the Rokori identity endpoint
before storing it; `restore` reloads and revalidates it; `disconnect` clears
only that slot. On Android this uses the repository's existing Android
Keystore-backed keyring implementation. It does not overwrite or delete the
existing Roblox account credential.

This is session persistence after a credential has been obtained. It does not
solve browser-to-app credential handoff. No browser cookie scraping, password
collection, or invented callback is used.


### Deep-link / browser-return inspection

The decompiled Android manifest was checked for every declared `VIEW` intent
filter and data scheme. It registers Roblox game/share web links and the
`roblox`, `robloxmobile`, and `robloxglobal` schemes. It does not declare a
Rokori-specific callback URI or a Rokori-hosted verified app link.

The login URL builder includes `hybrid-return-token=1` on its app login/signup
pages, but the inspected manifest and activity do not establish how an external
third-party app is meant to receive that token. Therefore Rustudio must not
register a guessed callback or treat simply returning from the browser as a
successful sign-in. The missing browser handoff remains a blocker pending an
officially documented redirect/deep-link contract or maintainer-provided
integration details.


The identity validator also checks `Set-Cookie` on the fixed HTTPS
`users.rokori.com` response for a replacement `.ROBLOSECURITY` value. A
replacement is persisted to the separate Rokori keyring slot after successful
identity validation, including on restore/refresh. Other cookie names are
ignored. This behavior is implemented but still awaits compilation and live
validation against a real Rokori account.


### Unit-test coverage added

The identity module now has focused tests for the two important untrusted-data boundaries:
- Profile JSON must match the mobile client's `id`, `name`, and `displayName` shape.
- `Set-Cookie` rotation parsing ignores unrelated cookies and accepts only
  `.ROBLOSECURITY`; the cookie's Debug representation remains redacted.

These tests are part of `cargo test -p rustudio-account rokori::tests` in the
focused workflow. They have been authored but are not yet reported as passing:
GitHub has not returned a workflow run for the branch push, so compile/test
status remains unverified.


### CI compile milestone (2026-12-18)

GitHub Actions run 50278793295 reached and completed the
`cargo check --locked -p rustudio-account` step successfully on the backend
changes present when that run started. The focused `cargo test --locked
-p rustudio-account rokori::tests` step was still running at the time of this
note. Later cookie-header and profile-edge-case commits were pushed while that
run was in progress and are not covered by its completed compile step.
A fresh run for those latest commits is still required before treating the
current branch as verified.


The identity validator uses Rustudio's existing session agent, which is
configured with `http_status_as_error(false)`; therefore HTTP 401/403/other
statuses arrive as ordinary responses and are mapped to credential-safe
messages by the identity response parser. The parser is now isolated and has
deterministic tests for 401, 403, 503, and a valid profile response. The
previous note about ureq's default status behavior did not account for this
agent configuration and has been corrected.
