use crate::cli::Cli;
use globset::{GlobBuilder, GlobMatcher};
use regex::{Regex, RegexBuilder};
use std::path::Path;

/// The three ways frf can test a candidate path against the user's pattern.
/// Kept as an enum (rather than a trait object) so matching stays on the
/// fast path with no dynamic dispatch overhead per entry.
enum Strategy {
    /// No pattern given - everything matches.
    MatchAll,
    Regex(Regex),
    Glob(GlobMatcher),
    /// Fixed-strings mode: plain substring search (respects case_sensitive).
    Substring { needle: String, case_sensitive: bool },
}

pub struct Matcher {
    strategy: Strategy,
    /// If true, match against the whole path; otherwise just the filename.
    full_path: bool,
}

impl Matcher {
    pub fn from_cli(cli: &Cli) -> anyhow::Result<Self> {
        let full_path = cli.full_path || cli.pattern.as_deref().map_or(false, |p| p.contains('/'));

        let pattern = match &cli.pattern {
            Some(p) if !p.is_empty() => p.as_str(),
            _ => return Ok(Matcher { strategy: Strategy::MatchAll, full_path }),
        };

        // Smart case: case-insensitive unless the pattern has an uppercase
        // letter, mirroring fd's default. Explicit flags always win.
        let case_sensitive = if cli.case_sensitive {
            true
        } else if cli.ignore_case {
            false
        } else {
            pattern.chars().any(|c| c.is_uppercase())
        };

        let strategy = if cli.fixed_strings {
            Strategy::Substring {
                needle: if case_sensitive { pattern.to_string() } else { pattern.to_lowercase() },
                case_sensitive,
            }
        } else if cli.glob {
            let glob = GlobBuilder::new(pattern)
                .case_insensitive(!case_sensitive)
                .build()
                .map_err(|e| anyhow::anyhow!("invalid glob pattern '{pattern}': {e}"))?;
            Strategy::Glob(glob.compile_matcher())
        } else {
            let regex = RegexBuilder::new(pattern)
                .case_insensitive(!case_sensitive)
                .build()
                .map_err(|e| anyhow::anyhow!("invalid regex pattern '{pattern}': {e}"))?;
            Strategy::Regex(regex)
        };

        Ok(Matcher { strategy, full_path })
    }

    /// Test a directory entry's path against the compiled pattern.
    #[inline]
    pub fn is_match(&self, path: &Path) -> bool {
        let candidate = if self.full_path {
            path.to_string_lossy()
        } else {
            path.file_name().map(|n| n.to_string_lossy()).unwrap_or_default()
        };

        match &self.strategy {
            Strategy::MatchAll => true,
            Strategy::Regex(re) => re.is_match(&candidate),
            Strategy::Glob(glob) => {
                if self.full_path {
                    glob.is_match(path)
                } else {
                    glob.is_match(candidate.as_ref())
                }
            }
            Strategy::Substring { needle, case_sensitive } => {
                if *case_sensitive {
                    candidate.contains(needle.as_str())
                } else {
                    candidate.to_lowercase().contains(needle.as_str())
                }
            }
        }
    }
}
