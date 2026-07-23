use clap::{Parser, ValueEnum};
use std::path::PathBuf;

/// Output format for matches.
#[derive(Copy, Clone, Debug, PartialEq, Eq, ValueEnum)]
pub enum OutputFormat {
    /// One path per line (or NUL-separated with --print0).
    Plain,
    /// One JSON object per line - easy to parse from Python in real time.
    Json,
}

/// Which entry types to include. Mirrors fd's -t/--type.
#[derive(Copy, Clone, Debug, PartialEq, Eq, std::hash::Hash, ValueEnum)]
pub enum EntryType {
    #[value(alias = "f")]
    File,
    #[value(alias = "d")]
    Directory,
    #[value(alias = "l")]
    Symlink,
    #[value(alias = "x")]
    Executable,
    #[value(alias = "e")]
    Empty,
}

/// frf - Fast Recursive Finder
///
/// A multi-threaded, real-time recursive file finder, modeled on `fd`.
/// The pattern is matched against filenames by default (regex syntax);
/// use --glob for shell-style globs or --full-path to match the whole path.
#[derive(Parser, Debug)]
#[command(name = "frf", version, about, long_about = None)]
pub struct Cli {
    /// Search pattern. Regex by default (use --glob or --fixed-strings to
    /// change matching mode). Omit to match every entry.
    pub pattern: Option<String>,

    /// One or more root directories to search. Defaults to the current
    /// directory. Can also be given positionally after the pattern.
    #[arg(short = 'p', long = "path", value_name = "PATH")]
    pub explicit_paths: Vec<PathBuf>,

    /// Positional root directories (e.g. `frf pattern dir1 dir2`).
    #[arg(value_name = "PATHS")]
    pub trailing_paths: Vec<PathBuf>,

    /// Filter by file extension, e.g. -e rs -e toml. Case-insensitive.
    #[arg(short = 'e', long = "extension", value_name = "EXT")]
    pub extensions: Vec<String>,

    /// Filter by entry type: file, directory, symlink, executable, empty.
    #[arg(short = 't', long = "type", value_name = "TYPE")]
    pub types: Vec<EntryType>,

    /// Include hidden files and directories in the search.
    #[arg(short = 'H', long = "hidden")]
    pub hidden: bool,

    /// Don't respect .gitignore / .ignore / global git excludes.
    #[arg(short = 'I', long = "no-ignore")]
    pub no_ignore: bool,

    /// Shortcut for --hidden --no-ignore (search absolutely everything).
    #[arg(short = 'u', long = "unrestricted")]
    pub unrestricted: bool,

    /// Follow symbolic links while walking.
    #[arg(short = 'L', long = "follow")]
    pub follow_symlinks: bool,

    /// Print absolute paths instead of paths relative to the search root.
    #[arg(short = 'a', long = "absolute-path")]
    pub absolute_path: bool,

    /// Match the pattern against the full path, not just the filename.
    #[arg(long = "full-path")]
    pub full_path: bool,

    /// Treat the pattern as a literal substring instead of a regex.
    #[arg(short = 'F', long = "fixed-strings")]
    pub fixed_strings: bool,

    /// Use glob syntax (e.g. `*.rs`) instead of regex for the pattern.
    #[arg(short = 'g', long = "glob")]
    pub glob: bool,

    /// Force case-sensitive matching.
    #[arg(short = 's', long = "case-sensitive", conflicts_with = "ignore_case")]
    pub case_sensitive: bool,

    /// Force case-insensitive matching.
    #[arg(short = 'i', long = "ignore-case")]
    pub ignore_case: bool,

    /// Exclude entries matching this glob (can be repeated). Whole
    /// directory subtrees are pruned early for speed, not just filtered
    /// out of the output.
    #[arg(short = 'E', long = "exclude", value_name = "GLOB")]
    pub exclude: Vec<String>,

    /// Maximum directory depth to descend (root = depth 1).
    #[arg(short = 'd', long = "max-depth", value_name = "N")]
    pub max_depth: Option<usize>,

    /// Minimum directory depth before results are reported.
    #[arg(long = "min-depth", value_name = "N")]
    pub min_depth: Option<usize>,

    /// Only include files at least this size, e.g. --min-size 1M
    #[arg(long = "min-size", value_name = "SIZE")]
    pub min_size: Option<String>,

    /// Only include files at most this size, e.g. --max-size 500K
    #[arg(long = "max-size", value_name = "SIZE")]
    pub max_size: Option<String>,

    /// Number of worker threads. Defaults to the number of logical CPUs.
    #[arg(short = 'j', long = "threads", value_name = "N")]
    pub threads: Option<usize>,

    /// Output format.
    #[arg(long = "format", value_enum, default_value_t = OutputFormat::Plain)]
    pub format: OutputFormat,

    /// Separate plain-text results with NUL instead of newline
    /// (safe for filenames containing newlines, pairs well with xargs -0).
    #[arg(short = '0', long = "print0")]
    pub print0: bool,

    /// Suppress per-match output; only print the final summary.
    #[arg(short = 'q', long = "quiet")]
    pub quiet: bool,
}

impl Cli {
    /// Merge --path and trailing positional paths, defaulting to ".".
    pub fn search_roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = self
            .explicit_paths
            .iter()
            .cloned()
            .chain(self.trailing_paths.iter().cloned())
            .collect();
        if roots.is_empty() {
            roots.push(PathBuf::from("."));
        }
        roots
    }

    pub fn effective_hidden(&self) -> bool {
        self.hidden || self.unrestricted
    }

    pub fn effective_no_ignore(&self) -> bool {
        self.no_ignore || self.unrestricted
    }
}
