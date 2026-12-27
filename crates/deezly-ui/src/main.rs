//! Deezly — native macOS music client.
//!
//! M1 skeleton: the binary exists so the workspace and the bundle script can be
//! exercised; the egui interface and macOS integration arrive in M4 (ADR 0004).

#[allow(
    clippy::missing_const_for_fn,
    reason = "the binary entry point cannot be const; the body is empty until M4"
)]
fn main() {
    // Intentionally empty until M4. Production code must not panic (REQ-802).
}
