# textify
[![Sponsor](https://img.shields.io/badge/Sponsor-KastamonuAyisi-ff69b4?logo=github&style=flat-square)](https://github.com/sponsors/KastamonuAyisi) [![License: MIT](https://img.shields.io/badge/License-MIT-yellow.svg)](https://opensource.org/licenses/MIT)

**Merge, clean and summarize plain text files — on a single line or line by line.**

`textify` is a small, dependency-free Rust command line tool that takes one or more
text files, removes noisy whitespace and blank lines, reports word / character / line
statistics and can merge many files into one clean output.

It is **100% offline and local**: it makes no network requests, deletes no files and
runs no external commands. It only reads the files you pass in and writes the result
to stdout or to the output path you choose.

## What it does

- Collapses runs of spaces/tabs inside a line to a single space and trims line ends.
- Drops blank (or whitespace-only) lines — optionally keeps them with `--keep-blank`.
- Joins every cleaned line of every input file into **one single line** (default),
  or keeps line breaks with `--lines`.
- Accepts many files at once (globs are expanded by your shell).
- Prints a fixed-width statistics table (lines, words, chars, bytes) with `--stats`,
  with a per-file row and a `TOTAL` row.
- Reads from stdin with `-` and writes to a file with `--output` (it refuses to
  overwrite an existing file unless `--force` is given).
- Tolerates non UTF-8 input (lossy decoding) and strips a leading UTF-8 BOM.
- Built purely on the Rust standard library — zero third-party dependencies.

## Installation

### With Cargo (recommended)

```sh
# from a local clone / extracted folder
cargo install --path .

# or directly from a git repository
cargo install --git https://github.com/<your-user>/textify.git
```

This installs the `textify` binary into `~/.cargo/bin`.

### From source with git clone

```sh
git clone https://github.com/<your-user>/textify.git
cd textify
cargo build --release
# binary is at ./target/release/textify
./target/release/textify --help
```

## Usage

```
textify [OPTIONS] <FILE>...
```

### Examples

```sh
# Merge two files into one clean single line
textify a.txt b.txt

# Statistics for every markdown file (lines, words, chars, bytes)
textify --stats *.md

# Keep one cleaned line per input line, write to a new file
textify --lines --output clean.txt raw.txt

# Join files with a custom separator
textify --separator " | " a.txt b.txt

# Collapse everything into one line with no separator at all
textify --separator "" a.txt b.txt

# Drop blank lines but keep the original inner spacing
textify --no-collapse a.txt

# Keep blank lines as-is, only trim line ends
textify --no-collapse --keep-blank a.txt

# Read from stdin
cat notes.txt | textify -

# Overwrite an existing output file
textify -o clean.txt --force raw.txt
```

### Options

| Option | Description |
| --- | --- |
| `-s`, `--stats` | Print a lines / words / chars / bytes table per file plus `TOTAL` instead of the merged text. |
| `-n`, `--lines` | Keep one cleaned line per input line instead of joining into one line. |
| `-1`, `--single-line` | Explicitly select the default single-line mode. |
| `-o`, `--output <PATH>` | Write the result to `PATH` instead of stdout. |
| `-f`, `--force` | Allow overwriting an existing `--output` file. |
| `-q`, `--quiet` | Do not print the one-line summary on stderr. |
| `--keep-blank` | Keep blank / whitespace-only lines. |
| `--no-collapse` | Do not collapse inner whitespace runs. |
| `--no-trim` | Do not trim leading and trailing whitespace. |
| `--separator <SEP>` | Separator for single-line mode (default: one space). `\n` and `\t` are expanded. |
| `--` | Treat all following arguments as file names. |
| `-h`, `--help` | Show help. |
| `-V`, `--version` | Show version. |

Text is read as UTF-8; invalid byte sequences are replaced lossily and a leading BOM
is removed. Statistics are computed on the cleaned text.

## Exit codes

| Code | Meaning |
| --- | --- |
| `0` | Success |
| `1` | Input/output error (missing file, write error, refusing to overwrite) |
| `2` | Invalid command line (unknown option, missing value, no input files) |

## Development

```sh
cargo test              # run the unit tests
cargo build --release   # optimized build at target/release/textify
```

## License

MIT License — see [LICENSE](LICENSE).

This tool is **free and open source**. There is no paid tier and nothing is locked
behind a paywall. If it saves you time and you would like to support its development,
a **voluntary donation** via [GitHub Sponsors](https://github.com/sponsors) is very
welcome — but it is entirely optional and never required to use `textify`.