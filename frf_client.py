"""
frf_client.py - Python wrapper around the `frf` Rust binary.

frf streams one JSON object per line to stdout as it finds each match, so
this module reads the subprocess's stdout line-by-line and yields results
to the caller in real time, instead of waiting for the whole scan to
finish. Progress/summary information goes to stderr in the Rust tool, so
stdout stays clean and easy to parse.

Typical usage
-------------
    from frf_client import Frf

    finder = Frf()  # looks for the `frf` binary on PATH by default

    # Real-time iteration - each `match` is available the instant frf finds it.
    for match in finder.find(pattern=r"\\.py$", paths=["."]):
        print(match.path, match.size)

    # Or just collect everything into a list.
    results = list(finder.find(pattern="config", paths=["/etc"], extensions=["json", "yaml"]))
"""

from __future__ import annotations

import json
import shutil
import subprocess
from dataclasses import dataclass
from pathlib import Path
from typing import Iterable, Iterator, Optional, Sequence, Union


class FrfNotFoundError(RuntimeError):
    """Raised when the frf binary can't be located."""


class FrfError(RuntimeError):
    """Raised when frf exits with a non-zero status."""


@dataclass(frozen=True)
class Match:
    """A single result from a scan."""

    path: Path
    entry_type: str  # "file" | "directory" | "symlink" | "other"
    size: Optional[int]  # bytes, only populated for files

    @classmethod
    def _from_json(cls, line: str) -> "Match":
        data = json.loads(line)
        return cls(path=Path(data["path"]), entry_type=data["type"], size=data.get("size"))


class Frf:
    """Thin, real-time subprocess wrapper around the `frf` CLI tool."""

    def __init__(self, binary: Optional[Union[str, Path]] = None):
        """
        Parameters
        ----------
        binary:
            Path to the frf executable. If omitted, looks for `frf`
            (or `frf.exe` on Windows) next to this file first, then
            falls back to searching PATH.
        """
        self.binary = str(self._resolve_binary(binary))

    @staticmethod
    def _resolve_binary(binary: Optional[Union[str, Path]]) -> Path:
        if binary is not None:
            path = Path(binary)
            if not path.exists():
                raise FrfNotFoundError(f"frf binary not found at {path}")
            return path

        # Look next to this script first (handy when bundling frf alongside
        # a packaged Python app), then fall back to PATH.
        here = Path(__file__).resolve().parent
        for candidate in (here / "frf", here / "frf.exe"):
            if candidate.exists():
                return candidate

        found = shutil.which("frf")
        if found:
            return Path(found)

        raise FrfNotFoundError(
            "Could not locate the frf binary. Pass an explicit path via "
            "Frf(binary=...), place it next to frf_client.py, or add it to PATH."
        )

    def _build_args(
        self,
        pattern: Optional[str],
        paths: Sequence[Union[str, Path]],
        *,
        extensions: Sequence[str] = (),
        types: Sequence[str] = (),
        hidden: bool = False,
        no_ignore: bool = False,
        unrestricted: bool = False,
        follow_symlinks: bool = False,
        absolute_path: bool = False,
        full_path: bool = False,
        fixed_strings: bool = False,
        glob: bool = False,
        case_sensitive: Optional[bool] = None,
        exclude: Sequence[str] = (),
        max_depth: Optional[int] = None,
        min_depth: Optional[int] = None,
        min_size: Optional[str] = None,
        max_size: Optional[str] = None,
        threads: Optional[int] = None,
    ) -> list[str]:
        args: list[str] = [self.binary, "--format", "json"]

        for ext in extensions:
            args += ["-e", ext]
        for t in types:
            args += ["-t", t]
        if hidden:
            args.append("--hidden")
        if no_ignore:
            args.append("--no-ignore")
        if unrestricted:
            args.append("--unrestricted")
        if follow_symlinks:
            args.append("--follow")
        if absolute_path:
            args.append("--absolute-path")
        if full_path:
            args.append("--full-path")
        if fixed_strings:
            args.append("--fixed-strings")
        if glob:
            args.append("--glob")
        if case_sensitive is True:
            args.append("--case-sensitive")
        elif case_sensitive is False:
            args.append("--ignore-case")
        for pattern_ex in exclude:
            args += ["-E", pattern_ex]
        if max_depth is not None:
            args += ["--max-depth", str(max_depth)]
        if min_depth is not None:
            args += ["--min-depth", str(min_depth)]
        if min_size is not None:
            args += ["--min-size", min_size]
        if max_size is not None:
            args += ["--max-size", max_size]
        if threads is not None:
            args += ["--threads", str(threads)]

        if pattern is not None:
            args.append(pattern)
        args += [str(p) for p in paths]

        return args

    def find(
        self,
        pattern: Optional[str] = None,
        paths: Sequence[Union[str, Path]] = (".",),
        **kwargs,
    ) -> Iterator[Match]:
        """
        Run a scan and yield `Match` objects in real time as frf finds
        them - the generator produces each result the moment its JSON
        line arrives on the pipe, it does not wait for the scan to finish.

        Any of the keyword arguments accepted by `_build_args` can be
        passed through, e.g. extensions=["py"], hidden=True, max_depth=3.
        """
        args = self._build_args(pattern, paths, **kwargs)

        # bufsize=1 + text=True gives us line-buffered text mode, so each
        # readline() call returns as soon as a line is available instead
        # of waiting for a large internal buffer to fill.
        process = subprocess.Popen(
            args,
            stdout=subprocess.PIPE,
            stderr=subprocess.PIPE,
            text=True,
            bufsize=1,
        )

        assert process.stdout is not None
        try:
            for line in process.stdout:
                line = line.strip()
                if not line:
                    continue
                yield Match._from_json(line)
        finally:
            process.stdout.close()
            return_code = process.wait()
            stderr_output = process.stderr.read() if process.stderr else ""
            if process.stderr:
                process.stderr.close()
            if return_code != 0:
                raise FrfError(f"frf exited with code {return_code}: {stderr_output.strip()}")

    def find_all(self, pattern: Optional[str] = None, paths: Sequence[Union[str, Path]] = (".",), **kwargs) -> list[Match]:
        """Convenience wrapper that collects every result before returning."""
        return list(self.find(pattern, paths, **kwargs))


if __name__ == "__main__":
    # Small demo: real-time scan of the current directory for Python files.
    finder = Frf()
    print("Searching for *.py files, streaming results as they arrive:\n")
    count = 0
    for m in finder.find(pattern=r"\.py$", paths=["."], hidden=False):
        count += 1
        size_str = f"{m.size} bytes" if m.size is not None else ""
        print(f"  [{m.entry_type}] {m.path} {size_str}")
    print(f"\n{count} matches.")
