//! textify — offline, std-only text cleaning, merging and statistics tool.
//!
//! The program works exclusively on local files: it never opens a network
//! connection, never deletes files and never spawns external commands.

use std::env;
use std::fs;
use std::io::{self, Read, Write};
use std::path::Path;
use std::process::ExitCode;

/// Semantic version taken from `Cargo.toml`.
pub const VERSION: &str = env!("CARGO_PKG_VERSION");

/// Default separator used when joining everything into one single line.
pub const DEFAULT_SEPARATOR: &str = " ";

const SHORT_USAGE: &str = "usage: textify [OPTIONS] <FILE>...";
const LONG_USAGE: &str = "\
textify — merge, clean and summarize plain text files (100% offline)

USAGE:
    textify [OPTIONS] <FILE>...
    textify --stats <FILE>...

INPUT:
    <FILE>...           One or more local text files. Use `-` to read stdin.
                        Non UTF-8 bytes are decoded lossily; a leading BOM is
                        stripped.

OUTPUT MODE:
    (default)           Every file is cleaned, then all lines are joined into
                        ONE single line separated by a single space.
    -n, --lines         Keep one cleaned line per input line instead of
                        joining everything into a single line.
    -1, --single-line   Explicitly select the default single-line mode.
    -o, --output <PATH> Write the result to PATH instead of stdout. An existing
                        file is never overwritten unless --force is given.
    -f, --force         Allow overwriting an existing --output file.
    -q, --quiet         Do not print the one-line summary on stderr.

CLEANING:
    --keep-blank        Keep blank / whitespace-only lines.
    --no-collapse       Do not collapse runs of inner whitespace to one space.
    --no-trim           Do not trim leading and trailing whitespace.
                        (Note: collapsing whitespace always trims line ends.)

STATISTICS:
    -s, --stats         Print a line/word/char/byte table per file plus a TOTAL
                        row instead of the merged text.

MISC:
    --separator <SEP>   Separator used by single-line mode (default: one
                        space). `\\n` and `\\t` are expanded.
    -h, --help          Show this help text.
    -V, --version       Show the version.
    --                  Treat every following argument as a file name.

EXAMPLES:
    textify a.txt b.txt                # both files on a single clean line
    textify --stats *.md              # statistics table for every markdown file
    textify -n -o clean.txt raw.txt   # keep line breaks, write to a new file
    cat a.txt | textify -             # read from stdin
";

/// All runtime options of the tool.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Options {
    pub files: Vec<String>,
    pub stats: bool,
    pub single_line: bool,
    pub separator: String,
    pub keep_blank: bool,
    pub no_collapse: bool,
    pub no_trim: bool,
    pub output: Option<String>,
    pub force: bool,
    pub quiet: bool,
    pub help: bool,
    pub version: bool,
}

impl Default for Options {
    fn default() -> Self {
        Options {
            files: Vec::new(),
            stats: false,
            single_line: true,
            separator: DEFAULT_SEPARATOR.to_string(),
            keep_blank: false,
            no_collapse: false,
            no_trim: false,
            output: None,
            force: false,
            quiet: false,
            help: false,
            version: false,
        }
    }
}

/// Line / word / character / byte counters.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Stats {
    pub lines: usize,
    pub words: usize,
    pub chars: usize,
    pub bytes: usize,
}

impl Stats {
    /// Add two counters together (used for the TOTAL row).
    pub fn plus(self, other: Stats) -> Stats {
        Stats {
            lines: self.lines + other.lines,
            words: self.words + other.words,
            chars: self.chars + other.chars,
            bytes: self.bytes + other.bytes,
        }
    }
}

/// Parse command line arguments (without the program name).
pub fn parse_args(args: &[String]) -> Result<Options, String> {
    let mut opts = Options::default();
    let mut index = 0usize;
    let mut end_of_options = false;

    while index < args.len() {
        let arg = &args[index];

        if end_of_options {
            opts.files.push(arg.clone());
            index += 1;
            continue;
        }
        if arg == "--" {
            end_of_options = true;
            index += 1;
            continue;
        }
        if arg == "-" || !arg.starts_with('-') {
            opts.files.push(arg.clone());
            index += 1;
            continue;
        }

        // Support both `--flag value` and `--flag=value` for long options.
        let (key, inline) = match arg.split_once('=') {
            Some((k, v)) if arg.starts_with("--") => (k, Some(v.to_string())),
            _ => (arg.as_str(), None),
        };

        if inline.is_some() && !matches!(key, "--output" | "--separator" | "--sep") {
            return Err(format!("option `{key}` does not take a value"));
        }

        match key {
            "-h" | "--help" => opts.help = true,
            "-V" | "--version" => opts.version = true,
            "-s" | "--stats" => opts.stats = true,
            "-n" | "--lines" | "--keep-lines" => opts.single_line = false,
            "-1" | "--single-line" | "--one-line" => opts.single_line = true,
            "--keep-blank" | "--keep-empty" => opts.keep_blank = true,
            "--no-collapse" => opts.no_collapse = true,
            "--no-trim" => opts.no_trim = true,
            "-q" | "--quiet" => opts.quiet = true,
            "-f" | "--force" => opts.force = true,
            "-o" | "--output" => {
                let value = match inline {
                    Some(v) => v,
                    None => {
                        index += 1;
                        args.get(index)
                            .cloned()
                            .ok_or_else(|| format!("option `{key}` requires a value"))?
                    }
                };
                opts.output = Some(value);
            }
            "--separator" | "--sep" => {
                let value = match inline {
                    Some(v) => v,
                    None => {
                        index += 1;
                        args.get(index)
                            .cloned()
                            .ok_or_else(|| format!("option `{key}` requires a value"))?
                    }
                };
                opts.separator = unescape(&value);
            }
            other => return Err(format!("unknown option `{other}`")),
        }
        index += 1;
    }

    Ok(opts)
}

/// Expand the tiny set of escape sequences accepted on the command line.
pub fn unescape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    let mut chars = value.chars();
    while let Some(c) = chars.next() {
        if c == '\\' {
            match chars.next() {
                Some('n') => out.push('\n'),
                Some('t') => out.push('\t'),
                Some('r') => out.push('\r'),
                Some('\\') => out.push('\\'),
                Some(other) => {
                    out.push('\\');
                    out.push(other);
                }
                None => out.push('\\'),
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Clean a single line: optionally collapse inner whitespace and trim.
pub fn clean_line(line: &str, no_collapse: bool, no_trim: bool) -> String {
    if no_collapse {
        if no_trim {
            line.to_string()
        } else {
            line.trim().to_string()
        }
    } else {
        // `split_whitespace` collapses runs and drops the line ends.
        line.split_whitespace().collect::<Vec<_>>().join(" ")
    }
}

/// Clean a whole document, dropping blank lines unless asked to keep them.
pub fn clean_lines(input: &str, opts: &Options) -> Vec<String> {
    let mut out = Vec::new();
    for raw in input.lines() {
        let cleaned = clean_line(raw, opts.no_collapse, opts.no_trim);
        if cleaned.trim().is_empty() && !opts.keep_blank {
            continue;
        }
        out.push(cleaned);
    }
    out
}

/// Merge cleaned lines either into one single line or as newline separated text.
pub fn merge_lines(lines: &[String], single_line: bool, separator: &str) -> String {
    if single_line {
        let parts: Vec<&str> = lines
            .iter()
            .map(|l| l.as_str())
            .filter(|l| !l.trim().is_empty())
            .collect();
        parts.join(separator)
    } else {
        lines.join("\n")
    }
}

/// Count lines, words, characters and bytes of already cleaned lines.
pub fn stats_of(lines: &[String]) -> Stats {
    Stats {
        lines: lines.len(),
        words: lines.iter().map(|l| l.split_whitespace().count()).sum(),
        chars: lines.iter().map(|l| l.chars().count()).sum(),
        bytes: lines.iter().map(|l| l.len()).sum(),
    }
}

fn pad_right(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        format!("{}{}", text, " ".repeat(width - len))
    }
}

fn pad_left(text: &str, width: usize) -> String {
    let len = text.chars().count();
    if len >= width {
        text.to_string()
    } else {
        format!("{}{}", " ".repeat(width - len), text)
    }
}

/// Render a fixed-width statistics table including a TOTAL row.
pub fn format_stats(rows: &[(String, Stats)], total: Stats) -> String {
    const NUM_WIDTH: usize = 9;
    let name_width = rows
        .iter()
        .map(|(name, _)| name.chars().count())
        .chain(std::iter::once("TOTAL".len()))
        .max()
        .unwrap_or(5)
        .max("FILE".len());

    let mut out = String::new();
    out.push_str(&pad_right("FILE", name_width));
    for header in ["LINES", "WORDS", "CHARS", "BYTES"] {
        out.push_str("  ");
        out.push_str(&pad_left(header, NUM_WIDTH));
    }
    out.push('\n');

    let mut push_row = |name: &str, stats: &Stats| {
        out.push_str(&pad_right(name, name_width));
        for value in [stats.lines, stats.words, stats.chars, stats.bytes] {
            out.push_str("  ");
            out.push_str(&pad_left(&value.to_string(), NUM_WIDTH));
        }
        out.push('\n');
    };

    for (name, stats) in rows {
        push_row(name, stats);
    }
    push_row("TOTAL", &total);
    out
}

/// Decode raw bytes into text: strip a UTF-8 BOM, tolerate invalid UTF-8.
pub fn decode_text(bytes: &[u8]) -> String {
    let bytes = bytes.strip_prefix(&[0xEF, 0xBB, 0xBF]).unwrap_or(bytes);
    match std::str::from_utf8(bytes) {
        Ok(text) => text.to_string(),
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

fn read_input(name: &str) -> Result<String, String> {
    if name == "-" {
        let mut buffer = Vec::new();
        io::stdin()
            .read_to_end(&mut buffer)
            .map_err(|e| format!("cannot read stdin: {e}"))?;
        Ok(decode_text(&buffer))
    } else {
        let bytes = fs::read(name).map_err(|e| format!("cannot read `{name}`: {e}"))?;
        Ok(decode_text(&bytes))
    }
}

fn write_out(opts: &Options, text: &str) -> Result<(), String> {
    match &opts.output {
        Some(path) => {
            let target = Path::new(path);
            if opts.force {
                return fs::write(target, text)
                    .map_err(|e| format!("cannot write `{path}`: {e}"));
            }
            // Atomically reserve a new directory entry. Unlike exists() followed by
            // write(), create_new(true) also rejects dangling symlinks and a file
            // created by another process before this one opens the output.
            let mut file = fs::OpenOptions::new()
                .write(true)
                .create_new(true)
                .open(target)
                .map_err(|e| {
                    if e.kind() == io::ErrorKind::AlreadyExists {
                        format!("output file `{path}` already exists; pass --force to overwrite")
                    } else {
                        format!("cannot write `{path}`: {e}")
                    }
                })?;
            file.write_all(text.as_bytes())
                .map_err(|e| format!("cannot write `{path}`: {e}"))
        }
        None => {
            let stdout = io::stdout();
            let mut handle = stdout.lock();
            handle
                .write_all(text.as_bytes())
                .and_then(|_| handle.flush())
                .map_err(|e| format!("cannot write to stdout: {e}"))
        }
    }
}

fn run(opts: &Options) -> Result<(), String> {
    let mut all_lines: Vec<String> = Vec::new();
    let mut rows: Vec<(String, Stats)> = Vec::new();
    let mut total = Stats::default();

    for name in &opts.files {
        let content = read_input(name)?;
        let cleaned = clean_lines(&content, opts);
        let file_stats = stats_of(&cleaned);
        total = total.plus(file_stats);
        rows.push((name.clone(), file_stats));
        all_lines.extend(cleaned);
    }

    if opts.stats {
        let table = format_stats(&rows, total);
        write_out(opts, &table)?;
        return Ok(());
    }

    let merged = merge_lines(&all_lines, opts.single_line, &opts.separator);
    let mut text = merged;
    if !text.is_empty() && !text.ends_with('\n') {
        text.push('\n');
    }
    write_out(opts, &text)?;

    if !opts.quiet {
        eprintln!(
            "textify: {} file(s), {} line(s), {} word(s), {} char(s), {} byte(s)",
            rows.len(),
            total.lines,
            total.words,
            total.chars,
            total.bytes
        );
    }
    Ok(())
}

fn main() -> ExitCode {
    let args: Vec<String> = env::args().skip(1).collect();

    let opts = match parse_args(&args) {
        Ok(opts) => opts,
        Err(message) => {
            eprintln!("textify: {message}");
            eprintln!("{SHORT_USAGE}");
            return ExitCode::from(2);
        }
    };

    if opts.help {
        print!("{LONG_USAGE}");
        return ExitCode::SUCCESS;
    }
    if opts.version {
        println!("textify {VERSION}");
        return ExitCode::SUCCESS;
    }
    if opts.files.is_empty() {
        eprintln!("textify: no input files given");
        eprintln!("{SHORT_USAGE}");
        eprintln!("try `textify --help` for more information");
        return ExitCode::from(2);
    }

    match run(&opts) {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            eprintln!("textify: {message}");
            ExitCode::from(1)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opts(args: &[&str]) -> Options {
        let owned: Vec<String> = args.iter().map(|s| s.to_string()).collect();
        parse_args(&owned).expect("arguments should parse")
    }

    #[test]
    fn clean_line_collapses_whitespace_and_trims() {
        assert_eq!(clean_line("   hello    world\t !  ", false, false), "hello world !");
        assert_eq!(clean_line("", false, false), "");
        assert_eq!(clean_line(" \t ", false, false), "");
    }

    #[test]
    fn clean_line_respects_no_collapse_and_no_trim() {
        assert_eq!(clean_line("  a   b  ", true, false), "a   b");
        assert_eq!(clean_line("  a   b  ", true, true), "  a   b  ");
    }

    #[test]
    fn clean_lines_drops_blank_lines_by_default() {
        let input = "  first   line \n\n   \n second\t\tline\n";
        let lines = clean_lines(input, &Options::default());
        assert_eq!(lines, vec!["first line".to_string(), "second line".to_string()]);
    }

    #[test]
    fn clean_lines_keeps_blank_lines_when_requested() {
        let input = "a\n\n\nb\n";
        let lines = clean_lines(input, &opts(&["--keep-blank", "x.txt"]));
        assert_eq!(lines, vec!["a".to_string(), String::new(), String::new(), "b".to_string()]);
    }

    #[test]
    fn clean_lines_handles_crlf_input() {
        let lines = clean_lines("alpha\r\nbeta\r\n", &Options::default());
        assert_eq!(lines, vec!["alpha".to_string(), "beta".to_string()]);
    }

    #[test]
    fn merge_lines_single_line_joins_with_separator() {
        let lines = vec!["a".to_string(), String::new(), "b".to_string(), "c".to_string()];
        assert_eq!(merge_lines(&lines, true, " "), "a b c");
        assert_eq!(merge_lines(&lines, true, " | "), "a | b | c");
        assert_eq!(merge_lines(&lines, true, ""), "abc");
    }

    #[test]
    fn merge_lines_multi_line_keeps_line_breaks() {
        let lines = vec!["a".to_string(), "b".to_string()];
        assert_eq!(merge_lines(&lines, false, " "), "a\nb");
        assert_eq!(merge_lines(&[], true, " "), "");
    }

    #[test]
    fn stats_of_counts_lines_words_chars_and_bytes() {
        let lines = vec!["one two".to_string(), "three".to_string(), String::new()];
        let stats = stats_of(&lines);
        assert_eq!(stats.lines, 3);
        assert_eq!(stats.words, 3);
        assert_eq!(stats.chars, 7 + 5);
        assert_eq!(stats.bytes, 12);

        let total = stats.plus(Stats { lines: 1, words: 2, chars: 4, bytes: 4 });
        assert_eq!(total, Stats { lines: 4, words: 5, chars: 16, bytes: 16 });
    }

    #[test]
    fn parse_args_collects_files_and_flags() {
        let parsed = opts(&["--stats", "a.txt", "b.txt", "-q"]);
        assert!(parsed.stats);
        assert!(parsed.quiet);
        assert!(parsed.single_line);
        assert_eq!(parsed.files, vec!["a.txt".to_string(), "b.txt".to_string()]);
    }

    #[test]
    fn parse_args_handles_values_and_escapes() {
        let parsed = opts(&["-n", "--separator=\\n", "--output", "out.txt", "--force", "in.txt"]);
        assert!(!parsed.single_line);
        assert_eq!(parsed.separator, "\n");
        assert_eq!(parsed.output, Some("out.txt".to_string()));
        assert!(parsed.force);
        assert_eq!(parsed.files, vec!["in.txt".to_string()]);
    }

    #[test]
    fn parse_args_handles_double_dash_and_stdin() {
        let parsed = opts(&["--", "-weird.txt", "-"]);
        assert_eq!(parsed.files, vec!["-weird.txt".to_string(), "-".to_string()]);
    }

    #[test]
    fn parse_args_rejects_unknown_option_and_missing_value() {
        let unknown = parse_args(&["--nope".to_string()]);
        assert!(unknown.is_err());
        let missing = parse_args(&["--output".to_string()]);
        assert!(missing.is_err());
    }

    #[test]
    fn parse_args_rejects_inline_values_for_boolean_flags() {
        for flag in [
            "--force",
            "--quiet",
            "--help",
            "--version",
            "--stats",
            "--lines",
            "--keep-lines",
            "--single-line",
            "--one-line",
            "--keep-blank",
            "--keep-empty",
            "--no-collapse",
            "--no-trim",
        ] {
            for value in ["false", "0", ""] {
                let argument = format!("{flag}={value}");
                assert!(
                    parse_args(&[argument.clone(), "in.txt".to_string()]).is_err(),
                    "unexpectedly accepted {argument}"
                );
            }
        }
    }

    #[test]
    fn parse_args_keeps_bare_flags_and_inline_value_options() {
        let parsed = opts(&[
            "--force",
            "--quiet",
            "--output=out.txt",
            "--separator=",
            "in.txt",
        ]);
        assert!(parsed.force && parsed.quiet);
        assert_eq!(parsed.output.as_deref(), Some("out.txt"));
        assert_eq!(parsed.separator, "");
        assert_eq!(parsed.files, vec!["in.txt".to_string()]);

        let alias = opts(&["--sep= | ", "in.txt"]);
        assert_eq!(alias.separator, " | ");
        assert!(!alias.force);
    }

    #[test]
    fn decode_text_strips_bom_and_recovers_invalid_utf8() {
        assert_eq!(decode_text(&[0xEF, 0xBB, 0xBF, b'h', b'i']), "hi");
        let lossy = decode_text(&[b'o', b'k', 0xFF]);
        assert!(lossy.starts_with("ok"));
    }

    #[test]
    fn format_stats_contains_header_and_total_row() {
        let rows = vec![("a.txt".to_string(), Stats { lines: 1, words: 2, chars: 3, bytes: 4 })];
        let total = rows[0].1;
        let table = format_stats(&rows, total);
        let lines: Vec<&str> = table.lines().collect();
        assert_eq!(lines.len(), 3);
        assert!(lines[0].contains("FILE") && lines[0].contains("BYTES"));
        assert!(lines[1].starts_with("a.txt"));
        assert!(lines[2].starts_with("TOTAL"));
    }
}
