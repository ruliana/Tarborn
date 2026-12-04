//! Every tuning number lives in `sim.ron` or a rules file in `assets/`, never in the code.
//!
//! This scans the simulation's source for decimal literals other than 0.0
//! and 1.0. Room fixtures (`fixtures.rs`, copies of the room files) and unit
//! test modules are exempt. A literal that is genuinely maths, not tuning (a
//! midpoint's 0.5, the 2 in sqrt(2gh), a float epsilon), is allowed on a
//! line, or right under a line, that says why with a `// math:` comment; a
//! fixed engine constant (the tick rate) says so with `// fixed:`.

use std::path::PathBuf;

/// Decimal literals in `code` (comments already removed), as written.
fn decimal_literals(code: &str) -> Vec<String> {
    let bytes = code.as_bytes();
    let mut found = Vec::new();
    let mut i = 0;
    let mut in_string = false;
    while i < bytes.len() {
        let c = bytes[i];
        if c == b'"' && (i == 0 || bytes[i - 1] != b'\\') {
            in_string = !in_string;
            i += 1;
            continue;
        }
        let starts_word = i == 0
            || !(bytes[i - 1].is_ascii_alphanumeric()
                || bytes[i - 1] == b'_'
                || bytes[i - 1] == b'.');
        if in_string || !c.is_ascii_digit() || !starts_word {
            i += 1;
            continue;
        }
        let start = i;
        while i < bytes.len()
            && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
        {
            // Stop before a method call on an integer, like `2.min(x)`.
            if bytes[i] == b'.' && !bytes.get(i + 1).is_some_and(|b| b.is_ascii_digit()) {
                break;
            }
            // An exponent's sign belongs to the literal: `1e-4`.
            if bytes[i] == b'e' && matches!(bytes.get(i + 1), Some(b'-' | b'+')) {
                i += 1;
            }
            i += 1;
        }
        let literal = &code[start..i];
        let is_decimal =
            literal.contains('.') || (literal.contains('e') && !literal.starts_with("0x"));
        if is_decimal {
            found.push(
                literal
                    .trim_end_matches("_f32")
                    .trim_end_matches("f32")
                    .to_string(),
            );
        }
    }
    found
}

fn allowed(literal: &str) -> bool {
    matches!(literal.parse::<f64>(), Ok(v) if v == 0.0 || v == 1.0)
}

/// Every `.rs` file under `dir`, including nested modules.
fn rust_files(dir: &std::path::Path, found: &mut Vec<PathBuf>) {
    for entry in std::fs::read_dir(dir).unwrap() {
        let path = entry.unwrap().path();
        if path.is_dir() {
            rust_files(&path, found);
        } else if path.extension().is_some_and(|x| x == "rs") {
            found.push(path);
        }
    }
}

#[test]
fn simulation_code_has_no_tuning_numbers() {
    let src = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src");
    let mut problems = Vec::new();
    let mut files = Vec::new();
    rust_files(&src, &mut files);
    // Fixtures and the testkit's rooms are layout, and the testkit's
    // tolerances are test tooling: neither is game tuning.
    files.retain(|p| {
        p.file_name().is_some_and(|n| n != "fixtures.rs")
            && !p.components().any(|c| c.as_os_str() == "testkit")
    });
    files.sort();
    for path in files {
        let text = std::fs::read_to_string(&path).unwrap();
        let mut math_above = false;
        for (n, line) in text.lines().enumerate() {
            if line.trim_start().starts_with("#[cfg(test)]") {
                break;
            }
            let (code, comment) = match line.find("//") {
                Some(at) => (&line[..at], &line[at..]),
                None => (line, ""),
            };
            let math_here = comment.contains("math:") || comment.contains("fixed:");
            if !(math_here || math_above) {
                for literal in decimal_literals(code) {
                    if !allowed(&literal) {
                        problems.push(format!(
                            "{}:{}: {literal} in `{}`",
                            path.file_name().unwrap().to_string_lossy(),
                            n + 1,
                            line.trim()
                        ));
                    }
                }
            }
            math_above = math_here && code.trim().is_empty();
        }
    }
    assert!(
        problems.is_empty(),
        "tuning numbers belong in sim.ron or a rules file in assets/ (or mark real maths with `// math:`):\n{}",
        problems.join("\n")
    );
}

#[test]
fn the_scanner_finds_literals() {
    assert_eq!(
        decimal_literals("a * 0.4 + b.x - 12.5e-3"),
        ["0.4", "12.5e-3"]
    );
    assert_eq!(decimal_literals("v2.x + x0.5 + 3"), Vec::<String>::new());
    assert_eq!(decimal_literals("\"1.5\" + 2.0"), ["2.0"]);
}
