use crate::cli::OutputFormat;
use serde::Serialize;
use std::io::{self, StdoutLock, Write};
use std::path::PathBuf;

/// A single match, sent from a worker thread to the writer thread.
/// Kept intentionally small/cheap to construct since one of these is
/// created per matching entry.
#[derive(Serialize)]
pub struct Match {
    pub path: PathBuf,
    #[serde(rename = "type")]
    pub entry_type: &'static str,
    pub size: Option<u64>,
}

/// Runs on a single dedicated thread and owns stdout for the duration of
/// the scan. Worker threads never touch stdout directly - they send
/// `Match` values down a channel instead. This avoids lock contention
/// between many walker threads and guarantees each printed line is
/// never interleaved/garbled, while still printing as soon as each
/// result arrives (true real-time streaming).
pub fn run_writer(
    receiver: crossbeam_channel::Receiver<Match>,
    format: OutputFormat,
    print0: bool,
    quiet: bool,
) -> u64 {
    let stdout = io::stdout();
    let mut lock: StdoutLock = stdout.lock();
    let mut count: u64 = 0;

    for m in receiver.iter() {
        count += 1;
        if quiet {
            continue;
        }
        match format {
            OutputFormat::Plain => {
                let _ = write!(lock, "{}", m.path.display());
                let _ = if print0 { lock.write_all(b"\0") } else { lock.write_all(b"\n") };
            }
            OutputFormat::Json => {
                if let Ok(line) = serde_json::to_string(&m) {
                    let _ = writeln!(lock, "{line}");
                }
            }
        }
        // Flush after every line so a Python subprocess reading the pipe
        // sees each result immediately instead of waiting for a buffer
        // to fill up.
        let _ = lock.flush();
    }

    count
}
