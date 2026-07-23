use crate::cli::{Cli, EntryType};
use globset::{Glob, GlobSet, GlobSetBuilder};
use ignore::DirEntry;
use std::collections::HashSet;

/// Parse a human size string like "500K", "10M", "2G", "1024" (bytes) into bytes.
pub fn parse_size(input: &str) -> anyhow::Result<u64> {
    let s = input.trim();
    let (num_part, mult): (&str, u64) = if let Some(stripped) = s.strip_suffix(['k', 'K']) {
        (stripped, 1_000)
    } else if let Some(stripped) = s.strip_suffix(['m', 'M']) {
        (stripped, 1_000_000)
    } else if let Some(stripped) = s.strip_suffix(['g', 'G']) {
        (stripped, 1_000_000_000)
    } else if let Some(stripped) = s.strip_suffix(['b', 'B']) {
        (stripped, 1)
    } else {
        (s, 1)
    };
    let value: f64 = num_part
        .trim()
        .parse()
        .map_err(|_| anyhow::anyhow!("invalid size value '{input}' (try e.g. 500K, 10M, 2G)"))?;
    Ok((value * mult as f64).round() as u64)
}

/// Compiled set of exclude globs used to prune whole directory subtrees
/// during the walk itself (much cheaper than filtering results afterward).
pub struct ExcludeSet {
    set: GlobSet,
}

impl ExcludeSet {
    pub fn from_patterns(patterns: &[String]) -> anyhow::Result<Self> {
        let mut builder = GlobSetBuilder::new();
        for p in patterns {
            builder.add(
                Glob::new(p).map_err(|e| anyhow::anyhow!("invalid --exclude glob '{p}': {e}"))?,
            );
        }
        Ok(ExcludeSet { set: builder.build()? })
    }

    #[inline]
    pub fn is_excluded(&self, entry: &DirEntry) -> bool {
        if self.set.is_empty() {
            return false;
        }
        self.set.is_match(entry.path()) || entry.file_name().to_str().map_or(false, |name| self.set.is_match(name))
    }
}

/// All post-match filters bundled together (type, extension, size, depth).
/// Built once from the CLI args and then reused for every entry - cheap to
/// check, so order matters: cheapest/most-selective checks should run first
/// in `matches`.
pub struct Filters {
    types: HashSet<EntryType>,
    extensions: HashSet<String>,
    min_depth: usize,
    min_size: Option<u64>,
    max_size: Option<u64>,
}

impl Filters {
    pub fn from_cli(cli: &Cli) -> anyhow::Result<Self> {
        let min_size = cli.min_size.as_deref().map(parse_size).transpose()?;
        let max_size = cli.max_size.as_deref().map(parse_size).transpose()?;
        Ok(Filters {
            types: cli.types.iter().copied().collect(),
            extensions: cli.extensions.iter().map(|e| e.to_lowercase()).collect(),
            min_depth: cli.min_depth.unwrap_or(0),
            min_size,
            max_size,
        })
    }

    /// Returns true if the entry passes every active filter.
    pub fn matches(&self, entry: &DirEntry) -> bool {
        if entry.depth() < self.min_depth {
            return false;
        }

        if !self.extensions.is_empty() {
            let ext_ok = entry
                .path()
                .extension()
                .map(|e| self.extensions.contains(&e.to_string_lossy().to_lowercase()))
                .unwrap_or(false);
            if !ext_ok {
                return false;
            }
        }

        if !self.types.is_empty() && !self.type_matches(entry) {
            return false;
        }

        if self.min_size.is_some() || self.max_size.is_some() {
            let Ok(meta) = entry.metadata() else { return false };
            if !meta.is_file() {
                // Size filters only make sense for files.
                return false;
            }
            let len = meta.len();
            if let Some(min) = self.min_size {
                if len < min {
                    return false;
                }
            }
            if let Some(max) = self.max_size {
                if len > max {
                    return false;
                }
            }
        }

        true
    }

    fn type_matches(&self, entry: &DirEntry) -> bool {
        let Some(ft) = entry.file_type() else { return false };
        self.types.iter().any(|t| match t {
            EntryType::File => ft.is_file(),
            EntryType::Directory => ft.is_dir(),
            EntryType::Symlink => ft.is_symlink(),
            EntryType::Executable => is_executable(entry),
            EntryType::Empty => is_empty(entry),
        })
    }
}

#[cfg(unix)]
fn is_executable(entry: &DirEntry) -> bool {
    use std::os::unix::fs::PermissionsExt;
    entry
        .metadata()
        .map(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
        .unwrap_or(false)
}

#[cfg(not(unix))]
fn is_executable(_entry: &DirEntry) -> bool {
    false
}

fn is_empty(entry: &DirEntry) -> bool {
    match entry.file_type() {
        Some(ft) if ft.is_file() => entry.metadata().map(|m| m.len() == 0).unwrap_or(false),
        Some(ft) if ft.is_dir() => std::fs::read_dir(entry.path())
            .map(|mut it| it.next().is_none())
            .unwrap_or(false),
        _ => false,
    }
}
