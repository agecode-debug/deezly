# Security Policy

## Supported versions

Deezly has no released version yet. Security fixes are applied on `main`; supported versions will be listed here at the first release.

## Reporting a vulnerability

Report vulnerabilities privately through GitHub private vulnerability reporting: open the repository's **Security** tab and select **Report a vulnerability**. This creates a private report visible only to you and the maintainer.

If private reporting is unavailable, contact the maintainer on GitHub (@agecode-debug) and ask for a private channel before sharing details. Do not open a public issue for a vulnerability, and never paste credentials, session cookies (ARL), decryption keys, or signed media URLs into an issue, discussion, or pull request.

Please include:

- the affected commit or version;
- a description of the vulnerability and its impact;
- reproduction steps using synthetic data only;
- a suggested fix, if you have one.

## Scope

In scope: the Rust source and app bundle, credential handling (Keychain only), log redaction, provider request handling and rate limiting, dependency and CI configuration, and release artifacts.

Out of scope: Deezer's own services, reports that require a real Deezer account credential (use the fake provider), and social engineering.

## Disclosure

Please allow time to investigate and release a fix before public disclosure. No fixed response time is promised.
