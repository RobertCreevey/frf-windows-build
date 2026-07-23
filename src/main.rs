mod cli;
mod filters;
mod matcher;
mod output;
mod walker;

use clap::Parser;
use cli::Cli;
use std::process::ExitCode;
use std::time::Instant;

fn main() -> ExitCode {
    let cli = Cli::parse();

    if let Err(e) = run(&cli) {
        eprintln!("frf: error: {e}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

fn run(cli: &Cli) -> anyhow::Result<()> {
    let started = Instant::now();

    // Unbounded channel: worker threads should never block on a full
    // buffer waiting for the writer, since disk I/O is the bottleneck,
    // not stdout. Memory use stays bounded in practice because the
    // writer drains it in real time as fast as terminals/pipes accept it.
    let (sender, receiver) = crossbeam_channel::unbounded::<output::Match>();

    let format = cli.format;
    let print0 = cli.print0;
    let quiet = cli.quiet;

    // The writer owns stdout and prints each match as it arrives. Running
    // it on its own thread means the walker threads never wait on I/O.
    let writer_handle =
        std::thread::spawn(move || output::run_writer(receiver, format, print0, quiet));

    // Blocks until every root has been fully walked.
    walker::scan(cli, sender)?;

    // Dropping the last sender (above, when scan() returns and its local
    // `sender` clones go out of scope) closes the channel, so the writer's
    // `for m in receiver.iter()` loop ends and the thread returns.
    let total = writer_handle.join().map_err(|_| anyhow::anyhow!("writer thread panicked"))?;

    let elapsed = started.elapsed();
    eprintln!("frf: {total} match{} in {:.3}s", if total == 1 { "" } else { "es" }, elapsed.as_secs_f64());

    Ok(())
}
