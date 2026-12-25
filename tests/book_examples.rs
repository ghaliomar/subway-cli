//! The examples of the program's output in the book (`docs/src/`) and in `README.md`,
//! run again: each must still be exactly what `subway` prints, so the docs can't drift
//! from the program unnoticed.
//!
//! An example is a fenced block after an HTML comment that says how it was made, in
//! the format CONTRIBUTING.md describes ("Examples in the book"):
//!
//! ```markdown
//! <!-- example: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway union sq -->
//! ```
//!
//! or, for more than one command, a key on each line:
//!
//! ```markdown
//! <!-- example
//! setup: subway fav add home bedford av -l L -d up --walk 6
//! run: SUBWAY_FIXTURES=tests/fixtures SUBWAY_NOW=1794673435 subway home
//! -->
//! ```
//!
//! The test runs every example's commands with the test hooks, in a config directory of
//! its own, and compares what they print with the block, byte for byte, after the
//! substitutions the format allows. Examples marked `skip:` (a pseudo-terminal, `jq`, a
//! release download) aren't run; the test lists them. A failure names the file and the
//! line where the block first differs.
//!
//! When output changes on purpose, `SUBWAY_UPDATE_GOLDEN=1` rewrites the blocks from
//! what the program now prints, as it does the golden files (see `support/golden.rs`);
//! review the difference with `git diff` and commit it with the change.

#![cfg(feature = "test-hooks")]

#[path = "support/golden.rs"]
#[expect(
    dead_code,
    reason = "only `updating` is used here: the book's blocks aren't golden files"
)]
mod golden;

use std::io::{BufRead as _, BufReader};
use std::path::{Path, PathBuf};
use std::process::{Command, ExitStatus, Stdio};
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// The repository's root. Commands run here, so the fixture paths in the comments,
/// relative to it, work.
const ROOT: &str = env!("CARGO_MANIFEST_DIR");

/// How long one command may run before the test fails, rather than hang: a watch run
/// whose views don't come would run until killed.
const RUN_LIMIT: Duration = Duration::from_secs(120);

/// How the config file's path is shown, unless the comment's `path:` says otherwise.
const DEFAULT_PATH: &str = "~/.config/subway/config.toml";

/// One example: its comment, and the block after it.
struct Example {
    /// The file, relative to the root.
    file: String,
    /// The comment's first line, counting from 1.
    line: usize,
    /// What the comment says.
    spec: Spec,
    /// The block after the comment, if there's one.
    block: Option<Block>,
}

/// A fenced block's text.
struct Block {
    /// Its lines between the fences, without the comment's indent.
    lines: Vec<String>,
    /// The index in the file's lines of its first line after the opening fence.
    start: usize,
    /// The comment's indent, which the block's lines share.
    indent: String,
}

impl Block {
    /// The text the block holds: its lines, each ending with a newline.
    fn text(&self) -> String {
        self.lines.iter().flat_map(|line| [line, "\n"]).collect()
    }
}

/// What an example's comment says to do.
#[derive(Default)]
struct Spec {
    /// `env:` variables, for every command.
    env: Vec<(String, String)>,
    /// The config file's text, written before the first command: `config-file: above`
    /// or `config-line:` lines.
    config_file: Option<String>,
    /// `setup:` commands, run first, their output not shown.
    setup: Vec<CommandLine>,
    /// `run:` commands, whose output the block shows.
    runs: Vec<CommandLine>,
    /// `views:` how many views a watch run shows before it's stopped.
    views: Option<usize>,
    /// `shows:` what the block holds.
    shows: Shows,
    /// `prompt:` how the commands are shown.
    prompt: Prompt,
    /// `path:` how the config file's path is shown.
    path: Option<String>,
    /// `filter: jq .`: each line of output is JSON, shown as `jq .` lays it out.
    jq: bool,
    /// `tail:` only this many of the last lines of output are shown.
    tail: Option<usize>,
    /// `skip:` why the example isn't checked.
    skip: Option<String>,
}

impl Spec {
    /// Whether a run watches: those take longest, so they start first.
    fn watches(&self) -> bool {
        self.runs
            .iter()
            .any(|run| run.args.iter().any(|arg| arg == "-w" || arg == "--watch"))
    }
}

/// What an example's block holds, from `shows:`.
#[derive(Default, PartialEq)]
enum Shows {
    /// Everything the commands wrote, stdout and stderr, in the order written.
    #[default]
    Output,
    /// Only stdout.
    Stdout,
    /// Only stderr.
    Stderr,
    /// The config file, after the commands.
    ConfigFile,
}

/// How an example's block shows each command, from `prompt:`.
#[derive(Default)]
enum Prompt {
    /// As `$ ` and the command, without its variables, as the comment writes it.
    #[default]
    Command,
    /// Not at all: the block is only output.
    None,
    /// As this line instead (one command only).
    Text(String),
}

/// A command in a comment: `NAME=value` variables, then `subway` and its arguments.
struct CommandLine {
    /// The variables before `subway`.
    env: Vec<(String, String)>,
    /// The arguments after `subway`.
    args: Vec<String>,
    /// The command as written, from `subway` on.
    text: String,
}

/// The book's Markdown files and the README, relative to the root.
fn markdown_files() -> Vec<String> {
    /// Adds the Markdown files under `dir` to `files`.
    fn walk(dir: &Path, files: &mut Vec<String>) {
        for entry in std::fs::read_dir(dir).unwrap() {
            let path = entry.unwrap().path();
            if path.is_dir() {
                walk(&path, files);
            } else if path.extension().is_some_and(|extension| extension == "md") {
                let relative = path.strip_prefix(ROOT).unwrap();
                files.push(relative.to_string_lossy().replace('\\', "/"));
            }
        }
    }
    let mut files = vec!["README.md".to_owned()];
    walk(&Path::new(ROOT).join("docs/src"), &mut files);
    files.sort();
    files
}

/// The examples in `file`, or what's wrong with one, as `file:line: message`.
fn examples_in(file: &str) -> Result<Vec<Example>, String> {
    // Git may check Markdown out with Windows line endings.
    let text = std::fs::read_to_string(Path::new(ROOT).join(file))
        .unwrap()
        .replace("\r\n", "\n");
    let lines: Vec<&str> = text.lines().collect();
    let mut examples = Vec::new();
    // The last TOML block so far, for `config-file: above`.
    let mut last_toml = None;
    let mut i = 0;
    while i < lines.len() {
        let line = lines[i];
        let trimmed = line.trim_start();
        let indent = &line[..line.len() - trimmed.len()];
        let at = |message: String| format!("{file}:{}: {message}", i + 1);
        if trimmed.starts_with("```") {
            let block = read_block(&lines, i, indent).map_err(at)?;
            if trimmed == "```toml" {
                last_toml = Some(block.text());
            }
            i = block.start + block.lines.len() + 1;
        } else if trimmed.starts_with("<!-- example") {
            let (pairs, end) = read_comment(&lines, i).map_err(at)?;
            let spec = parse_spec(&pairs, last_toml.as_deref()).map_err(at)?;
            let fence = lines.get(end + 1).filter(|next| {
                next.strip_prefix(indent)
                    .is_some_and(|next| next.starts_with("```"))
            });
            let block = match fence {
                Some(fence) => {
                    let block = read_block(&lines, end + 1, indent).map_err(at)?;
                    if fence.trim_start() == "```toml" {
                        last_toml = Some(block.text());
                    }
                    Some(block)
                }
                None => None,
            };
            examples.push(Example {
                file: file.to_owned(),
                line: i + 1,
                spec,
                block,
            });
            i = examples
                .last()
                .and_then(|example| example.block.as_ref())
                .map_or(end + 1, |block| block.start + block.lines.len() + 1);
        } else if line.contains("<!-- example") {
            return Err(at("an example's comment must start its line".to_owned()));
        } else {
            i += 1;
        }
    }
    Ok(examples)
}

/// The fenced block whose opening fence is `lines[open]`, indented by `indent`.
fn read_block(lines: &[&str], open: usize, indent: &str) -> Result<Block, String> {
    let start = open + 1;
    let length = lines[start..]
        .iter()
        .position(|line| line.trim() == "```")
        .ok_or("a block without its closing fence")?;
    let lines = lines[start..start + length]
        .iter()
        .map(|line| {
            line.strip_prefix(indent)
                .unwrap_or(line.trim_start())
                .to_owned()
        })
        .collect();
    Ok(Block {
        lines,
        start,
        indent: indent.to_owned(),
    })
}

/// The `key: value` pairs of the example comment starting at `lines[first]`, and the
/// index of its last line.
fn read_comment(lines: &[&str], first: usize) -> Result<(Vec<(String, String)>, usize), String> {
    let line = lines[first].trim();
    if let Some(command) = line
        .strip_prefix("<!-- example: ")
        .and_then(|rest| rest.strip_suffix(" -->"))
    {
        return Ok((vec![("run".to_owned(), command.to_owned())], first));
    }
    if line != "<!-- example" {
        return Err(
            "an example's comment is `<!-- example: <command> -->` on one line, or \
             `<!-- example` alone with a `key: value` on each line after it, then `-->`"
                .to_owned(),
        );
    }
    let mut pairs = Vec::new();
    for (i, line) in lines.iter().enumerate().skip(first + 1) {
        let line = line.trim();
        if line == "-->" {
            return Ok((pairs, i));
        }
        let (key, value) = line
            .split_once(": ")
            .ok_or_else(|| format!("line {} isn't `key: value`: {line}", i + 1))?;
        pairs.push((key.to_owned(), value.to_owned()));
    }
    Err("the comment doesn't end with `-->` on a line of its own".to_owned())
}

/// The spec the `key: value` pairs give. `toml` is the last TOML block above, for
/// `config-file: above`.
fn parse_spec(pairs: &[(String, String)], toml: Option<&str>) -> Result<Spec, String> {
    let mut spec = Spec {
        skip: pairs
            .iter()
            .find(|(key, _)| key == "skip")
            .map(|(_, reason)| reason.clone()),
        ..Spec::default()
    };
    for (key, value) in pairs {
        // A skipped example's values are for people to read; only its keys are checked.
        let skipped = spec.skip.is_some();
        match key.as_str() {
            "skip" | "note" => {}
            _ if skipped && KEYS.contains(&key.as_str()) => {}
            "env" => {
                for (_, word) in words(value)? {
                    let (name, value) = word
                        .split_once('=')
                        .filter(|_| is_assignment(&word))
                        .ok_or_else(|| format!("`env: {value}` isn't `NAME=value ...`"))?;
                    spec.env.push((name.to_owned(), value.to_owned()));
                }
            }
            "config-file" if value == "above" => {
                let toml = toml.ok_or("`config-file: above`, but there's no TOML block above")?;
                spec.config_file = Some(toml.to_owned());
            }
            "config-line" => {
                let file = spec.config_file.get_or_insert_with(String::new);
                file.push_str(value);
                file.push('\n');
            }
            "setup" => spec.setup.push(command_line(value)?),
            "run" => spec.runs.push(command_line(value)?),
            "views" => {
                let views = value.parse().ok().filter(|&views| views > 0);
                spec.views = Some(views.ok_or("`views:` takes a number, 1 or more")?);
            }
            "shows" => {
                spec.shows = match value.as_str() {
                    "output" => Shows::Output,
                    "stdout" => Shows::Stdout,
                    "stderr" => Shows::Stderr,
                    "config-file" => Shows::ConfigFile,
                    _ => {
                        return Err(format!(
                            "`shows: {value}`: use output, stdout, stderr or config-file"
                        ));
                    }
                }
            }
            "prompt" if value == "none" => spec.prompt = Prompt::None,
            "prompt" => spec.prompt = Prompt::Text(value.clone()),
            "path" => spec.path = Some(value.clone()),
            "filter" if value == "jq ." => spec.jq = true,
            "tail" => spec.tail = Some(value.parse().map_err(|_| "`tail:` takes a number")?),
            _ => {
                return Err(format!(
                    "`{key}: {value}` isn't one of the format's keys and values"
                ));
            }
        }
    }
    if spec.skip.is_none() {
        if spec.runs.is_empty() {
            return Err("an example needs a `run:` command, or `skip:` and why".to_owned());
        }
        if matches!(spec.prompt, Prompt::Text(_)) && spec.runs.len() > 1 {
            return Err("`prompt:` with a line of its own needs a single `run:`".to_owned());
        }
    }
    Ok(spec)
}

/// The keys an example's comment can have.
const KEYS: &[&str] = &[
    "env",
    "config-file",
    "config-line",
    "setup",
    "run",
    "views",
    "shows",
    "prompt",
    "path",
    "filter",
    "tail",
    "skip",
    "note",
];

/// `text`, a command in a comment, read.
fn command_line(text: &str) -> Result<CommandLine, String> {
    let mut words = words(text)?.into_iter().peekable();
    let mut env = Vec::new();
    while let Some((_, word)) = words.next_if(|(_, word)| is_assignment(word)) {
        let (name, value) = word.split_once('=').unwrap();
        env.push((name.to_owned(), value.to_owned()));
    }
    match words.next() {
        Some((start, word)) if word == "subway" => Ok(CommandLine {
            env,
            args: words.map(|(_, word)| word).collect(),
            text: text[start..].to_owned(),
        }),
        _ => Err(format!(
            "`{text}` isn't `NAME=value ... subway <arguments>`"
        )),
    }
}

/// Whether `word` sets a variable, as `COLUMNS=40` does.
fn is_assignment(word: &str) -> bool {
    word.split_once('=').is_some_and(|(name, _)| {
        name.starts_with(|c: char| c.is_ascii_uppercase())
            && name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '_')
    })
}

/// The words of `text`, each with where it starts, split and unquoted as a POSIX shell
/// does: `'...'`, `"..."` (with `\"` and `\\`), `$'...'` (with `\uXXXX`, `\n`, `\'` and
/// `\\`) and `\` before a character.
fn words(text: &str) -> Result<Vec<(usize, String)>, String> {
    let mut words = Vec::new();
    let mut chars = text.char_indices().peekable();
    let mut word: Option<(usize, String)> = None;
    while let Some((i, c)) = chars.next() {
        if c.is_whitespace() {
            words.extend(word.take());
            continue;
        }
        let current = &mut word.get_or_insert_with(|| (i, String::new())).1;
        let unclosed = || format!("`{text}` has an unclosed quote");
        match c {
            '\'' => loop {
                match chars.next().ok_or_else(unclosed)? {
                    (_, '\'') => break,
                    (_, c) => current.push(c),
                }
            },
            '"' => loop {
                match chars.next().ok_or_else(unclosed)? {
                    (_, '"') => break,
                    (_, '\\') if chars.peek().is_some_and(|&(_, c)| c == '"' || c == '\\') => {
                        current.push(chars.next().unwrap().1);
                    }
                    (_, c) => current.push(c),
                }
            },
            '$' if chars.next_if(|&(_, c)| c == '\'').is_some() => loop {
                match chars.next().ok_or_else(unclosed)? {
                    (_, '\'') => break,
                    (_, '\\') => match chars.next().ok_or_else(unclosed)?.1 {
                        'n' => current.push('\n'),
                        'u' => {
                            let hex: String = (0..4)
                                .filter_map(|_| chars.next())
                                .map(|(_, c)| c)
                                .collect();
                            let code = u32::from_str_radix(&hex, 16).ok().and_then(char::from_u32);
                            current
                                .push(code.ok_or_else(|| format!("`{text}`: a bad \\u escape"))?);
                        }
                        c => current.push(c),
                    },
                    (_, c) => current.push(c),
                }
            },
            '\\' => current.push(
                chars
                    .next()
                    .ok_or_else(|| format!("`{text}` ends with \\"))?
                    .1,
            ),
            c => current.push(c),
        }
    }
    words.extend(word);
    Ok(words)
}

/// The block `example` should have now, from running its commands; or why they
/// couldn't be run.
fn output_now(example: &Example) -> Result<String, String> {
    let spec = &example.spec;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("subway").join("config.toml");
    if let Some(text) = &spec.config_file {
        std::fs::create_dir_all(config.parent().unwrap()).unwrap();
        std::fs::write(&config, text).unwrap();
    }
    for setup in &spec.setup {
        let (output, status) = run(spec, setup, dir.path())?;
        if !status.is_some_and(|status| status.success()) {
            return Err(format!("`setup: {}` failed:\n{output}", setup.text));
        }
    }
    let shown_path = spec.path.as_deref().unwrap_or(DEFAULT_PATH);
    let mut block = String::new();
    for command in &spec.runs {
        let (mut output, _) = run(spec, command, dir.path())?;
        // The config file's path, also as a JSON string escapes it (on Windows).
        let path = config.display().to_string();
        output = output
            .replace(&path, shown_path)
            .replace(&path.replace('\\', "\\\\"), shown_path);
        if spec.jq {
            output = output.lines().map(jq_dot).collect();
        }
        if let Some(count) = spec.tail {
            let lines: Vec<&str> = output.lines().collect();
            output = lines[lines.len().saturating_sub(count)..]
                .iter()
                .flat_map(|line| [line, "\n"])
                .collect();
        }
        let prompt = match &spec.prompt {
            Prompt::Command => Some(format!("$ {}", command.text)),
            Prompt::Text(line) => Some(line.clone()),
            Prompt::None => None,
        };
        if let Some(prompt) = prompt {
            block.push_str(&prompt);
            block.push('\n');
        }
        block.push_str(&output);
    }
    if spec.shows == Shows::ConfigFile {
        block =
            std::fs::read_to_string(&config).map_err(|error| format!("no config file: {error}"))?;
    }
    Ok(block)
}

/// Runs `command` of `spec` with the config directory `dir`; what it wrote, as `spec`
/// shows it, and how it ended (`None` if it was stopped after its views).
fn run(
    spec: &Spec,
    command: &CommandLine,
    dir: &Path,
) -> Result<(String, Option<ExitStatus>), String> {
    let mut process = Command::new(env!("CARGO_BIN_EXE_subway"));
    process
        .args(&command.args)
        .current_dir(ROOT)
        // Never the real config: HOME too, in case XDG_CONFIG_HOME were ignored.
        .env("HOME", dir)
        .env("XDG_CONFIG_HOME", dir)
        .env("APPDATA", dir)
        // Never the network: without fixtures of its own, an example's feeds are
        // read from a directory without any.
        .env("SUBWAY_FIXTURES", dir)
        .env_remove("SUBWAY_NOW")
        .env("COLUMNS", "80")
        .env("NO_COLOR", "1")
        .env_remove("COLORTERM")
        .env_remove("CLICOLOR")
        .env_remove("CLICOLOR_FORCE");
    for (name, value) in spec.env.iter().chain(&command.env) {
        if name == "SUBWAY_FIXTURES" {
            // Written with `:` as on Unix; Windows separates them with `;`.
            process.env(name, std::env::join_paths(value.split(':')).unwrap());
        } else {
            process.env(name, value);
        }
    }
    // Both streams into one pipe, so they interleave as on a terminal.
    let (reader, writer) = std::io::pipe().unwrap();
    match spec.shows {
        Shows::Stdout => process.stdout(writer).stderr(Stdio::null()),
        Shows::Stderr => process.stdout(Stdio::null()).stderr(writer),
        _ => process.stdout(writer.try_clone().unwrap()).stderr(writer),
    };
    let mut child = process.spawn().unwrap();
    // The pipe ends when the program's copies of it close, not this one's.
    drop(process);
    let (send, lines) = mpsc::channel();
    std::thread::spawn(move || {
        let mut reader = BufReader::new(reader);
        let mut line = Vec::new();
        while reader
            .read_until(b'\n', &mut line)
            .is_ok_and(|read| read > 0)
        {
            if send
                .send(String::from_utf8_lossy(&line).into_owned())
                .is_err()
            {
                break;
            }
            line.clear();
        }
    });
    let json = command.args.iter().any(|arg| arg == "--json");
    let deadline = Instant::now() + RUN_LIMIT;
    let mut output = String::new();
    loop {
        match lines.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
            Ok(line) => output.push_str(&line),
            Err(RecvTimeoutError::Disconnected) => break,
            Err(RecvTimeoutError::Timeout) => {
                let _ = child.kill();
                let _ = child.wait();
                return Err(format!(
                    "`{}` didn't end within {RUN_LIMIT:?}:\n{output}",
                    command.text
                ));
            }
        }
        if let Some(end) = spec
            .views
            .and_then(|views| end_of_views(&output, views, json))
        {
            let _ = child.kill();
            let _ = child.wait();
            output.truncate(end);
            return Ok((output, None));
        }
    }
    let status = child.wait().unwrap();
    if let Some(views) = spec.views {
        return Err(format!(
            "`{}` ended before its {views} views, with {status}:\n{output}",
            command.text
        ));
    }
    Ok((output, Some(status)))
}

/// Where the first `views` views of watch mode's `output` end, once they're all there
/// (`None` before). In JSON each view is a line. Otherwise views are separated by a
/// blank line, and since a view has blank lines of its own, each is known by its first
/// line, the only one that ends with a time to the second: the views end at the blank
/// line before the next one's.
fn end_of_views(output: &str, views: usize, json: bool) -> Option<usize> {
    let mut start = 0;
    let mut seen = 0;
    for line in output.split_inclusive('\n') {
        let end = start + line.len();
        if json && line.ends_with('\n') {
            seen += 1;
            if seen == views {
                return Some(end);
            }
        }
        let is_time = |word: &str| word.len() == 8 && word.matches(':').count() == 2;
        if !json && line.ends_with('\n') && line.trim_end().rsplit(' ').next().is_some_and(is_time)
        {
            seen += 1;
            if seen == views + 1 {
                // Less the blank line before it.
                return Some(start - 1);
            }
        }
        start = end;
    }
    None
}

/// `line`, compact JSON, laid out as `jq .` does: two spaces of indent, one value per
/// line, and empty arrays and objects as `[]` and `{}`; with a newline at the end.
fn jq_dot(line: &str) -> String {
    let mut out = String::new();
    let mut depth = 0;
    let mut in_string = false;
    let mut escaped = false;
    let mut chars = line.chars().peekable();
    let newline = |out: &mut String, depth: usize| {
        out.push('\n');
        out.push_str(&"  ".repeat(depth));
    };
    while let Some(c) = chars.next() {
        if in_string {
            out.push(c);
            match c {
                _ if escaped => escaped = false,
                '\\' => escaped = true,
                '"' => in_string = false,
                _ => {}
            }
            continue;
        }
        match c {
            '"' => {
                in_string = true;
                out.push(c);
            }
            '{' | '[' => {
                out.push(c);
                let close = if c == '{' { '}' } else { ']' };
                if let Some(close) = chars.next_if_eq(&close) {
                    out.push(close);
                } else {
                    depth += 1;
                    newline(&mut out, depth);
                }
            }
            '}' | ']' => {
                depth -= 1;
                newline(&mut out, depth);
                out.push(c);
            }
            ',' => {
                out.push(c);
                newline(&mut out, depth);
            }
            ':' => out.push_str(": "),
            c => out.push(c),
        }
    }
    out.push('\n');
    out
}

/// Why `actual` isn't `example`'s block, naming the file and line where they first
/// differ.
fn difference(example: &Example, block: &Block, actual: &str) -> String {
    let expected: Vec<&str> = block.lines.iter().map(String::as_str).collect();
    let actual_lines: Vec<&str> = actual.lines().collect();
    // The first line that differs; past the end, if only the last newline does.
    let last = expected.len().max(actual_lines.len());
    let first = (0..last)
        .find(|&i| expected.get(i) != actual_lines.get(i))
        .unwrap_or(last);
    let shown =
        |line: Option<&&str>| line.map_or("(no line)".to_owned(), |line| format!("{line:?}"));
    format!(
        "{}:{}: the example (comment at line {}) differs from the program's output:\n  \
         book: {}\n  now:  {}\nThe program now prints:\n{actual}",
        example.file,
        block.start + first + 1,
        example.line,
        shown(expected.get(first)),
        shown(actual_lines.get(first)),
    )
}

/// Every example in the book and the README matches what the program prints now.
#[test]
fn the_books_examples_match_the_program() {
    let mut examples = Vec::new();
    let mut problems = Vec::new();
    for file in markdown_files() {
        match examples_in(&file) {
            Ok(found) => examples.extend(found),
            Err(problem) => problems.push(problem),
        }
    }
    let (skipped, mut checked): (Vec<Example>, Vec<Example>) = examples
        .into_iter()
        .partition(|example| example.spec.skip.is_some());
    for example in &checked {
        if example.block.is_none() {
            problems.push(format!(
                "{}:{}: no block after the example's comment",
                example.file, example.line
            ));
        }
    }
    checked.retain(|example| example.block.is_some());
    checked.sort_by_key(|example| !example.spec.watches());

    // Several at once: a thread for each watch run, which mostly waits between views,
    // and one for each core for the rest.
    let next = AtomicUsize::new(0);
    let results = Mutex::new(Vec::new());
    let watches = checked
        .iter()
        .filter(|example| example.spec.watches())
        .count();
    let threads = watches + std::thread::available_parallelism().map_or(4, usize::from);
    std::thread::scope(|scope| {
        for _ in 0..threads {
            scope.spawn(|| {
                while let Some(example) = checked.get(next.fetch_add(1, Ordering::SeqCst)) {
                    let result = output_now(example);
                    results.lock().unwrap().push((example, result));
                }
            });
        }
    });
    let mut results = results.into_inner().unwrap();
    results.sort_by_key(|(example, _)| (example.file.clone(), example.line));

    let mut rewrites: Vec<(&Example, String)> = Vec::new();
    for (example, result) in results {
        let block = example.block.as_ref().unwrap();
        match result {
            Ok(actual) if actual == block.text() => {}
            Ok(actual) if golden::updating() => rewrites.push((example, actual)),
            Ok(actual) => problems.push(difference(example, block, &actual)),
            Err(error) => problems.push(format!("{}:{}: {error}", example.file, example.line)),
        }
    }
    rewrite(&rewrites);

    eprintln!(
        "{} examples checked, {} skipped:",
        checked.len(),
        skipped.len()
    );
    for example in &skipped {
        let reason = example.spec.skip.as_deref().unwrap_or_default();
        eprintln!("  {}:{}: {reason}", example.file, example.line);
    }
    assert!(problems.is_empty(), "\n{}", problems.join("\n\n"));
}

/// Replaces each example's block with the output it now has.
fn rewrite(rewrites: &[(&Example, String)]) {
    let mut files: Vec<&str> = rewrites
        .iter()
        .map(|(example, _)| example.file.as_str())
        .collect();
    files.dedup();
    for file in files {
        let path = PathBuf::from(ROOT).join(file);
        let text = std::fs::read_to_string(&path)
            .unwrap()
            .replace("\r\n", "\n");
        let mut lines: Vec<String> = text.lines().map(str::to_owned).collect();
        // From the last, so the earlier blocks' lines stay where they are.
        for (example, actual) in rewrites
            .iter()
            .rev()
            .filter(|(example, _)| example.file == file)
        {
            let block = example.block.as_ref().unwrap();
            let new = actual.lines().map(|line| {
                if line.is_empty() {
                    String::new()
                } else {
                    format!("{}{line}", block.indent)
                }
            });
            lines.splice(block.start..block.start + block.lines.len(), new);
        }
        std::fs::write(&path, lines.join("\n") + "\n").unwrap();
    }
}

/// Words are split and unquoted as a shell would.
#[test]
fn words_are_split_as_a_shell_does() {
    let words: Vec<String> = words(r#"fav add 'union sq' "a \"b\"" $'ho\u200bme' '' a\ b"#)
        .unwrap()
        .into_iter()
        .map(|(_, word)| word)
        .collect();
    assert_eq!(
        words,
        [
            "fav",
            "add",
            "union sq",
            "a \"b\"",
            "ho\u{200b}me",
            "",
            "a b"
        ]
    );
}

/// Compact JSON is laid out as `jq .` lays it out.
#[test]
fn json_is_laid_out_as_jq_does() {
    assert_eq!(
        jq_dot(r#"{"a":[1,{"b":"x,y:[z]"}],"c":[],"d":{},"e":"\"q\""}"#),
        "{\n  \"a\": [\n    1,\n    {\n      \"b\": \"x,y:[z]\"\n    }\n  ],\n  \"c\": [],\n  \
         \"d\": {},\n  \"e\": \"\\\"q\\\"\"\n}\n"
    );
}
