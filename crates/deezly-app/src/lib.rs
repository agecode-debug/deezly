//! Composition root and application services for Deezly (ADRs 0002 and 0003).
//!
//! Provider construction and registration live only here (ADR 0002); the
//! supervisor actor, playback orchestration, and command/event API arrive at M2.
