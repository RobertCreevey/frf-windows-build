use crate::cli::Cli;
use crate::filters::{ExcludeSet, Filters};
use crate::matcher::Matcher;
use crate::output::Match;
use ignore::{WalkBuilder, WalkState};
use std::sync::Arc;

/// Configures and runs the parallel directory walk, sending every match
/// down `sender` as soon as it's found. Blocks until the entire walk is
/// complete. Returns once all worker threads have finished.
pub fn scan(cli: &Cli, sender: crossbeam_channel::Sender<Match>) -> anyhow::Result<()> {
    let roots = cli.search_roots();
    let matcher = Arc::new(Matcher::from_cli(cli)?);
    let filters = Arc::new(Filters::from_cli(cli)?);
    let exclude = Arc::new(ExcludeSet::from_patterns(&cli.exclude)?);
    let absolute = cli.absolute_path;
    let threads = cli.threads.unwrap_or_else(num_cpus::get).max(1);

    // WalkBuilder::new takes the first root; additional roots are added
    // with .add(). All roots are then walked concurrently by the same
    // thread pool.
    let mut builder = WalkBuilder::new(&roots[0]);
    for root in &roots[1..] {
        builder.add(root);
    }
    builder
        .hidden(!cli.effective_hidden())
        .ignore(!cli.effective_no_ignore())
        .git_ignore(!cli.effective_no_ignore())
        .git_global(!cli.effective_no_ignore())
        .git_exclude(!cli.effective_no_ignore())
        .follow_links(cli.follow_symlinks)
        .threads(threads);

    if let Some(depth) = cli.max_depth {
        // ignore's max_depth is 0-based from the root; frf's is 1-based
        // (root itself = depth 1) to match fd's convention.
        builder.max_depth(Some(depth));
    }

    // Pruning happens here, at the walk-filter stage, *before* the crate
    // descends into a directory. This is the single biggest performance
    // lever available: an excluded directory (e.g. `target`, `node_modules`,
    // `.git`) is never even opened, let alone recursed into.
    {
        let exclude = Arc::clone(&exclude);
        builder.filter_entry(move |entry| !exclude.is_excluded(entry));
    }

    let walker = builder.build_parallel();

    walker.run(|| {
        let sender = sender.clone();
        let matcher = Arc::clone(&matcher);
        let filters = Arc::clone(&filters);

        Box::new(move |result| {
            let entry = match result {
                Ok(entry) => entry,
                Err(err) => {
                    // Report the problem (e.g. permission denied, a search
                    // root that doesn't exist) without aborting the whole
                    // scan - other roots/entries may still succeed.
                    eprintln!("frf: warning: {err}");
                    return WalkState::Continue;
                }
            };

            // Depth 0 is the root itself; fd/frf don't report the search
            // root as a result.
            if entry.depth() == 0 {
                return WalkState::Continue;
            }

            if !filters.matches(&entry) {
                return WalkState::Continue;
            }

            if !matcher.is_match(entry.path()) {
                return WalkState::Continue;
            }

            let entry_type = match entry.file_type() {
                Some(ft) if ft.is_dir() => "directory",
                Some(ft) if ft.is_symlink() => "symlink",
                Some(ft) if ft.is_file() => "file",
                _ => "other",
            };

            let size = entry.metadata().ok().filter(|m| m.is_file()).map(|m| m.len());

            let path = if absolute {
                std::fs::canonicalize(entry.path()).unwrap_or_else(|_| entry.path().to_path_buf())
            } else {
                entry.path().to_path_buf()
            };

            // A send error only happens if the receiver (writer thread)
            // has already hung up, which we treat as "stop walking".
            if sender.send(Match { path, entry_type, size }).is_err() {
                return WalkState::Quit;
            }

            WalkState::Continue
        })
    });

    Ok(())
}
