//! Sanitized check transcript for the isolated Deezer probe. Every printed
//! line is built from whitelisted, non-secret values; the recorder never
//! receives an ARL, a token, a key or a signed URL.

/// Accumulates PASS / FAIL / FINDING / GAP lines and the final result.
pub struct Recorder {
    failures: usize,
    findings: usize,
    gaps: usize,
}

impl Recorder {
    /// Creates an empty recorder.
    pub const fn new() -> Self {
        Self {
            failures: 0,
            findings: 0,
            gaps: 0,
        }
    }

    /// Prints a section header.
    pub fn section(&self, title: &str) {
        println!("\n## {title}");
    }

    /// Records a passed check.
    pub fn ok(&self, item: &str, details: &str) {
        println!("CHECK | {item} | PASS | {}", sanitize(details));
    }

    /// Records a failed check.
    pub fn fail(&mut self, item: &str, details: &str) {
        self.failures += 1;
        println!("CHECK | {item} | FAIL | {}", sanitize(details));
    }

    /// Records a guardrail or surface finding that stops M3 (R3, R12).
    pub fn finding(&mut self, item: &str, details: &str) {
        self.findings += 1;
        println!("FINDING | {item} | {}", sanitize(details));
    }

    /// Records a coverage gap (read-only mode, unavailable capability, etc.).
    pub fn gap(&mut self, item: &str, details: &str) {
        self.gaps += 1;
        println!("GAP | {item} | {}", sanitize(details));
    }

    /// Prints a neutral observation.
    pub fn info(&self, item: &str, details: &str) {
        println!("INFO | {item} | {}", sanitize(details));
    }

    /// Number of findings.
    pub const fn findings(&self) -> usize {
        self.findings
    }

    /// Prints the final result line and returns true on success.
    pub fn finish(&mut self) -> bool {
        let passed = self.failures == 0 && self.findings == 0;
        println!(
            "\nRESULT | {} | failures={} findings={} gaps={}",
            if passed { "PASS" } else { "FAIL" },
            self.failures,
            self.findings,
            self.gaps
        );
        passed
    }
}

/// Limits a detail string to printable ASCII without breaking columns.
pub fn sanitize(text: &str) -> String {
    let cleaned: String = text
        .chars()
        .filter(|character| character.is_ascii_graphic() || *character == ' ')
        .map(|character| if character == '|' { '/' } else { character })
        .take(400)
        .collect();
    if cleaned.is_empty() {
        "-".to_string()
    } else {
        cleaned
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sanitize_strips_controls_and_replaces_column_separator() {
        assert_eq!(sanitize("a|b\n\tc"), "a/bc");
        assert_eq!(sanitize("plain detail"), "plain detail");
        assert_eq!(sanitize("é"), "-");
        assert_eq!(sanitize(""), "-");
        assert_eq!(sanitize(&"x".repeat(500)).len(), 400);
    }
}
