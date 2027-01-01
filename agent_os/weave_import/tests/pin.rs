// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The recorded verifier commits must be the commits Cargo actually builds.

use std::path::Path;

use traceweave_weave_import::{HYPHAWEAVE_2_REV, HYPHAWEAVE_REPOSITORY, HYPHAWEAVE_REV};

/// Version and `source` of each `hyphaweave-verify` package in a Cargo.lock.
fn locked_sources(lock: &str) -> Vec<(String, String)> {
    let field = |package: &str, name: &str| {
        package
            .lines()
            .find_map(|line| line.strip_prefix(&format!("{name} = \"")))
            .map(|rest| rest.trim_end_matches('"').to_string())
            .expect("a locked package has a version and a source")
    };
    lock.split("\n[[package]]\n")
        .filter(|package| package.starts_with("name = \"hyphaweave-verify\"\n"))
        .map(|package| (field(package, "version"), field(package, "source")))
        .collect()
}

#[test]
fn recorded_revs_are_the_locked_revs() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let manifest = std::fs::read_to_string(manifest_dir.join("Cargo.toml")).unwrap();
    let wanted = [("1.0.2", HYPHAWEAVE_REV), ("2.0.0", HYPHAWEAVE_2_REV)];
    // The node has its own lock file and builds the same two.
    for lock in ["Cargo.lock", "../node/Cargo.lock"] {
        let lock = std::fs::read_to_string(manifest_dir.join(lock)).unwrap();
        assert_eq!(
            locked_sources(&lock),
            wanted.map(|(version, rev)| (
                version.to_string(),
                format!("git+{HYPHAWEAVE_REPOSITORY}?rev={rev}#{rev}")
            ))
        );
    }
    for (version, rev) in wanted {
        assert_eq!(rev.len(), 40);
        assert!(rev
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()));
        assert!(manifest.contains(&format!(
            "git = \"{HYPHAWEAVE_REPOSITORY}\", rev = \"{rev}\", version = \"{version}\""
        )));
    }
}
