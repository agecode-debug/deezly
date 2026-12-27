## What and why

<!-- What changes, and why. Link the issue if one exists. -->

## References

- Requirement: `REQ-xxx` or "none"
- ADR: `ADR xxxx` or "none"

## Verification

- [ ] `cargo fmt --all --check`
- [ ] `cargo clippy --workspace --all-targets --all-features --locked -- -D warnings`
- [ ] `cargo nextest run --workspace --all-features --locked --profile ci`
- [ ] `cargo test --workspace --doc --locked`
- [ ] `RUSTDOCFLAGS="-D warnings" cargo doc --workspace --no-deps --locked`
- [ ] `cargo deny --locked check`
- [ ] `gitleaks git --config .gitleaks.toml --redact --no-banner`
- [ ] Commits are signed off (`git commit -s`) and the title is a Conventional Commit
- [ ] No secret, credential, or personal data; every new dependency is justified (role, license, maintenance)

## Scope and compliance

- [ ] Inside `SPEC.md`; Deezer guardrails (REQ-206 to REQ-211) unchanged, or the change is described above
