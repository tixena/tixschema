//! What a node script prints reaches its test whole. Node writes to a pipe over several turns of
//! its event loop, so a script that calls `process.exit` on the line after it prints is cut at
//! what the pipe held: every script here exits inside the callback of a write.

use super::runtime::ran;
use std::fs;
use std::path::{Path, PathBuf};

const RUNTIME_VAR: &str = "TIXSCHEMA_NODE";

/// More than a pipe holds, so one write cannot take the line.
const LINE_LENGTH: usize = 1_000_000;

const PRINTS_A_LONG_LINE: &str = r#"
console.log("x".repeat(LENGTH));
process.stdout.write("", () => process.exit(0));
"#;

/// Every Rust file under `at`.
fn sources(at: &Path, into: &mut Vec<PathBuf>) {
    for entry in fs::read_dir(at).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            sources(&path, into);
        } else if path.extension().is_some_and(|extension| extension == "rs") {
            into.push(path);
        } else {
            // Not Rust: a fixture a test reads.
        }
    }
}

#[test]
fn a_line_longer_than_a_pipe_is_read_whole() {
    let source = format!("const LENGTH = {LINE_LENGTH};{PRINTS_A_LONG_LINE}");
    let Some(wrote) = ran(
        "whole-output",
        RUNTIME_VAR,
        "node",
        "whole-output.mjs",
        &source,
    ) else {
        return;
    };
    assert_eq!(wrote.trim_end().len(), LINE_LENGTH);
}

#[test]
fn no_script_exits_on_the_line_after_it_prints() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests");
    let mut files = Vec::new();
    sources(&root, &mut files);
    let mut bare = Vec::new();
    for file in files {
        let text = fs::read_to_string(&file).unwrap();
        for (index, line) in text.lines().enumerate() {
            if line.trim() == "process.exit(0);" {
                bare.push(format!("{}:{}", file.display(), index + 1));
            }
        }
    }
    assert_eq!(
        bare,
        Vec::<String>::new(),
        "write the exit as `process.stdout.write(\"\", () => process.exit(0));`"
    );
}
