// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Loads the built library into a JVM and runs `java/SyncTransportTest.java` against it.
//! A missing JDK fails the test: the Java boundary must not go untested unnoticed.

use std::path::{Path, PathBuf};
use std::process::Command;

fn library() -> PathBuf {
    // target/<profile>/deps/jvm-<hash> -> target/<profile>/
    let folder = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().to_path_buf();
    let name = format!("{}traceweave_sync{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    [folder.join(&name), folder.join("deps").join(&name)].into_iter().find(|path| path.exists()).expect("cdylib was not built")
}

fn run(command: &mut Command) -> String {
    let output = command.output().unwrap_or_else(|error| panic!("{command:?}: {error}"));
    let text = format!("{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    assert!(output.status.success(), "{text}");
    text
}

#[test]
fn java_syncs_and_pairs_through_the_library() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let classes = std::env::temp_dir().join(format!("tw-sync-{}", std::process::id()));
    std::fs::create_dir_all(&classes).unwrap();
    run(Command::new("javac").arg("-d").arg(&classes)
        .arg(root.join("../crypto_jni/java/com/inceptless/traceweave/crypto/NativeCrypto.java"))
        .arg(root.join("tests/java/com/inceptless/traceweave/SyncTransport.java"))
        .arg(root.join("tests/java/SyncTransportTest.java")));
    let output = run(Command::new("java").arg("-Xcheck:jni").arg("-cp").arg(&classes).arg("SyncTransportTest").arg(library()));
    std::fs::remove_dir_all(&classes).unwrap();
    assert!(output.trim_end().ends_with("ok"), "{output}");
    assert!(!output.contains("WARNING in native method") && !output.contains("FATAL ERROR"), "{output}");
}
