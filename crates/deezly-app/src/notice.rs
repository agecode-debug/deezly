//! Unofficial notice text required by REQ-211 and ADR 0015.
//!
//! The visible onboarding and About screens arrive with the interface at M4
//! (decision M3-R1). This constant fixes the exact wording now so the screens
//! and the tests share one source.

/// Prominent notice shown before the first sign-in and on the About screen.
///
/// Wording fixed verbatim by ADR 0015 ("Notice and branding").
pub const UNOFFICIAL_NOTICE: &str = "Deezly is an unofficial client. It is not affiliated with, endorsed by, or sponsored by Deezer. It plays music using your own paid Deezer account.";
