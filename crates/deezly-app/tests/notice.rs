//! REQ-211: the unofficial notice text matches ADR 0015 verbatim.

use deezly_app::notice::UNOFFICIAL_NOTICE;

#[test]
fn unofficial_notice_matches_adr_0015_verbatim() {
    assert_eq!(
        UNOFFICIAL_NOTICE,
        "Deezly is an unofficial client. It is not affiliated with, endorsed by, or sponsored by Deezer. It plays music using your own paid Deezer account."
    );
}
