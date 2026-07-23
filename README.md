# frf — Fast Recursive Finder

A multi-threaded, real-time recursive file finder, written in Rust and modeled
on [`fd`](https://github.com/sharkdp/fd). Built specifically to be driven
from a Python app: results stream out as they're found (one JSON object per
line), so your Python process can react in real time instead of waiting for
the whole scan to finish.

## License

This project is licensed under the [MIT License](./LICENSE).

`frf` is derived from the architecture and ideas of [`fd`](https://github.com/sharkdp/fd),
which is dual-licensed under MIT OR Apache-2.0. This derivative adds custom
behavior, branding, and modifications while retaining the original open-source
intent. If you redistribute binaries, please keep the upstream license/attribution
intact.

## Why it's fast

- Uses the [`ignore`](https://docs.rs/ignore) crate — the same parallel,
  `.gitignore`-aware directory walker that powers `fd` and `ripgrep` — which
  spreads the walk across a work-stealing thread pool (`-j`/`--threads`,
  defaults to your logical CPU count).
- `--exclude` patterns are applied **during** the walk (`filter_entry`), so an
  excluded directory like `node_modules` or `target` is never opened or
  descended into, not just filtered out of the results afterward.
- Matches are streamed to a dedicated writer thread over a channel, so the
  many walker threads never contend for a lock on stdout — they hand off a
  result and immediately go back to scanning.
- Release build uses LTO, a single codegen unit, and `panic = "abort"` for
  maximum runtime speed.

On a synthetic test tree it correctly pruned excluded directories, and a
real-world scan of `/usr` (~99,000 entries) completed in ~3 seconds wall time
in this sandboxed container (mostly syscall/filesystem overhead — actual CPU
time used was well under half a second).

## Building it

This was built and tested in a sandboxed Linux container that only had Rust
1.75 available via `apt` (no internet access to `rustup` for a newer
toolchain). Because of that, `Cargo.toml` pins `clap`, `ignore`, and
`globset` to specific slightly-older versions to avoid a Cargo feature
(`edition2024`) that isn't stabilized until newer Cargo releases.

**On your own machine**, if you have a reasonably current Rust toolchain
(1.80+, e.g. via `rustup`), you can loosen those pins back to normal ranges
if you want the latest versions:

```toml
clap = { version = "4", features = ["derive"] }
ignore = "0.4"
globset = "0.4"
```

Either way, building is the standard Cargo workflow:

```bash
cd frf
cargo build --release
# binary is at target/release/frf  (target/release/frf.exe on Windows)
```

Rust binaries aren't portable across OSes, so build it on (or cross-compile
for) whatever platform your Python app will actually run on. The binary in
this delivery was compiled for Linux x86_64 — if your dev box is Windows,
just run `cargo build --release` there and you'll get `frf.exe`.

### Getting a Windows binary

A couple of options, depending on what's easiest for you:

1. **On a Windows machine with Rust installed:** just `cargo build --release`
   — no cross-compiling needed, you get a native `frf.exe`.
2. **Cross-compiling from Linux/macOS:**
   ```bash
   rustup target add x86_64-pc-windows-gnu
   sudo apt install gcc-mingw-w64-x86-64   # or your distro's equivalent
   cargo build --release --target x86_64-pc-windows-gnu
   ```
3. **Automatically, via CI:** this repo includes
   `.github/workflows/build.yml`, which builds native binaries for Linux,
   Windows, and macOS on every push (and can be triggered manually from the
   Actions tab). Push this project to a GitHub repo and check the Actions
   tab after the first push — each platform's binary shows up as a
   downloadable artifact on the workflow run, built and linked by that
   platform's own toolchain rather than cross-compiled.

## CLI reference

```
frf [OPTIONS] [PATTERN] [PATHS]...
```

| Flag | Description |
|---|---|
| `PATTERN` | Regex by default. Omit to match everything. |
| `PATHS...` / `-p, --path` | One or more search roots. Defaults to `.`. |
| `-e, --extension <EXT>` | Filter by extension (repeatable). |
| `-t, --type <TYPE>` | `file`, `directory`, `symlink`, `executable`, `empty` (repeatable). |
| `-H, --hidden` | Include hidden files/dirs. |
| `-I, --no-ignore` | Ignore `.gitignore`/`.ignore` rules. |
| `-u, --unrestricted` | Shortcut for `--hidden --no-ignore`. |
| `-L, --follow` | Follow symlinks. |
| `-a, --absolute-path` | Print absolute paths. |
| `--full-path` | Match pattern against the whole path, not just the filename. |
| `-F, --fixed-strings` | Literal substring match instead of regex. |
| `-g, --glob` | Glob syntax (`*.rs`) instead of regex. |
| `-s, --case-sensitive` / `-i, --ignore-case` | Override the smart-case default. |
| `-E, --exclude <GLOB>` | Prune matching paths/dirs during the walk (repeatable). |
| `-d, --max-depth <N>` / `--min-depth <N>` | Depth bounds. |
| `--min-size <SIZE>` / `--max-size <SIZE>` | e.g. `500K`, `10M`, `2G`. |
| `-j, --threads <N>` | Worker thread count (default: logical CPUs). |
| `--format plain\|json` | Output format. |
| `-0, --print0` | NUL-separated plain output (pairs with `xargs -0`). |
| `-q, --quiet` | Suppress per-match lines; print only the summary. |

**One ambiguity worth knowing**, inherited from real `fd`: if you give only
one positional argument, it's treated as the *pattern*, not a path —
`frf ../some/dir` searches `.` for files matching the regex `../some/dir`,
which won't match anything useful. Either use `-p`:

```bash
frf -e rs -p ../some/dir
```

or pass an explicit "match everything" pattern first:

```bash
frf . ../some/dir
```

### Examples

```bash
# All .rs and .py files under two directories, multi-threaded
frf -e rs -e py -p src -p tests

# Everything named like a config file, case-insensitive, skip build dirs
frf -i -E target -E node_modules -E .git 'config' .

# Files bigger than 10MB, JSON output for a script to consume
frf --format json --min-size 10M -t f .

# Search including hidden files and ignoring .gitignore entirely
frf -u '\.env' .
```

## Python integration (`frf_client.py`)

Drop `frf_client.py` and the `frf` binary in the same directory (or put
`frf`/`frf.exe` on `PATH`), then:

```python
from frf_client import Frf

finder = Frf()

# Real-time: each `match` is yielded the instant frf finds it, not after
# the whole scan finishes.
for match in finder.find(pattern=r"\.py$", paths=["."], hidden=False):
    print(match.path, match.entry_type, match.size)

# Or collect everything at once.
results = finder.find_all(pattern="config", paths=["/etc"], extensions=["json", "yaml"])
```

`Frf.find()` accepts the same options as the CLI as keyword arguments
(`extensions`, `types`, `hidden`, `no_ignore`, `unrestricted`,
`follow_symlinks`, `absolute_path`, `full_path`, `fixed_strings`, `glob`,
`case_sensitive`, `exclude`, `max_depth`, `min_depth`, `min_size`,
`max_size`, `threads`) — see the docstrings in `frf_client.py`.

Under the hood it runs `frf --format json ...` via `subprocess.Popen` with
line-buffered text mode, and reads `stdout` line by line as a generator —
that's what makes the results arrive in your Python code in real time
instead of all at once at the end. A non-zero exit code raises `FrfError`
with the tool's stderr message attached.

### Wiring it into a PyQt6 app

Since `Frf.find()` is a blocking generator, run it on a `QThread` (or via
`QProcess` directly if you'd rather stay fully async) and emit a Qt signal
per result so the UI stays responsive during a big scan:

```python
from PyQt6.QtCore import QThread, pyqtSignal
from frf_client import Frf, Match

class ScanWorker(QThread):
    result_found = pyqtSignal(object)   # emits a Match
    finished_scan = pyqtSignal(int)     # emits total count

    def __init__(self, pattern, paths, **kwargs):
        super().__init__()
        self.pattern, self.paths, self.kwargs = pattern, paths, kwargs

    def run(self):
        finder = Frf()
        count = 0
        for match in finder.find(self.pattern, self.paths, **self.kwargs):
            count += 1
            self.result_found.emit(match)
        self.finished_scan.emit(count)
```

## Not implemented (possible extensions)

- `--exec` (run a command per match) — fd's version does shell-style
  argument substitution (`{}`, `{.}`, `{/}`...) which is a fair bit of extra
  parsing logic; happy to add it if useful.
- `--changed-within` / `--changed-before` (mtime filters) — straightforward
  to add alongside the existing size filters if wanted.
- Colorized terminal output — left out since JSON/plain streaming to Python
  was the priority; easy to add behind a `--color` flag for standalone CLI use.
