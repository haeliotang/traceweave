// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The recorded H1 commit must be the commit Cargo actually builds.

use std::path::Path;

use traceweave_weave_import::{HYPHAWEAVE_REPOSITORY, HYPHAWEAVE_REV};

/// The `source` line of the `hyphaweave-verify` package in a Cargo.lock.
pub fn locked_source(lock: &str) -> String {
    let mut sources = lock
        .split("\n[[package]]\n")
        .filter(|package| package.starts_with("name = \"hyphaweave-verify\"\n"))
        .filter_map(|package| {
            package
                .lines()
                .find_map(|line| line.strip_prefix("source = \""))
                .map(|rest| rest.trim_end_matches('"').to_string())
        });
    let source = sources
        .next()
        .expect("hyphaweave-verify is locked from a source");
    assert!(sources.next().is_none(), "hyphaweave-verify locked twice");
    source
}

#[test]
fn recorded_rev_is_the_locked_rev() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let lock = std::fs::read_to_string(manifest_dir.join("Cargo.lock")).unwrap();
    let source = locked_source(&lock);
    assert_eq!(
        source,
        format!("git+{HYPHAWEAVE_REPOSITORY}?rev={HYPHAWEAVE_REV}#{HYPHAWEAVE_REV}"),
        "Cargo.lock pins a different H1 commit than HYPHAWEAVE_REV"
    );
    assert_eq!(HYPHAWEAVE_REV.len(), 40);
    assert!(HYPHAWEAVE_REV
        .bytes()
        .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
    let manifest = std::fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap();
    assert!(
        manifest.contains(&format!(
            "git = \"{HYPHAWEAVE_REPOSITORY}\", rev = \"{HYPHAWEAVE_REV}\""
        )),
        "Cargo.toml names a different H1 commit than HYPHAWEAVE_REV"
    );
}
