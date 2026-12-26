// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Loads the built library into a JVM and runs `NativeCryptoTest.java` against it.
//! A missing JDK fails the test: the Java boundary must not go untested unnoticed.

use std::path::{Path, PathBuf};
use std::process::Command;
use traceweave_crypto::encoding::hex;
use traceweave_crypto::policy::purpose;
use traceweave_crypto::{KeyUsage, SigningKey};

fn library() -> PathBuf {
    // target/<profile>/deps/jvm-<hash> -> target/<profile>/
    let folder = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().to_path_buf();
    let name = format!("{}traceweave_crypto_jni{}", std::env::consts::DLL_PREFIX, std::env::consts::DLL_SUFFIX);
    // deps/ first: `cargo test` does not refresh the copy above it.
    [folder.join("deps").join(&name), folder.join(&name)].into_iter().find(|path| path.exists()).expect("cdylib was not built")
}

fn run(command: &mut Command) -> String {
    let output = command.output().unwrap_or_else(|error| panic!("{command:?}: {error}"));
    assert!(output.status.success(), "{}{}", String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    String::from_utf8(output.stdout).unwrap()
}

#[test]
fn java_and_rust_agree() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"));
    let classes = std::env::temp_dir().join(format!("tw-crypto-jni-{}", std::process::id()));
    std::fs::create_dir_all(&classes).unwrap();
    run(Command::new("javac").arg("-d").arg(&classes)
        .arg(root.join("java/com/inceptless/traceweave/crypto/NativeCrypto.java"))
        .arg(root.join("tests/NativeCryptoTest.java")));
    let owner = SigningKey::from_secret(KeyUsage::Approval, &SigningKey::generate_secret(KeyUsage::Approval).unwrap()).unwrap();
    let second = SigningKey::from_secret(KeyUsage::Approval, &SigningKey::generate_secret(KeyUsage::Approval).unwrap()).unwrap();
    let message = b"approve this computation";
    let signature = owner.sign(purpose::COMPUTE_APPROVAL, message).unwrap();
    let output = run(Command::new("java").arg("-Xcheck:jni").arg("-cp").arg(&classes).arg("NativeCryptoTest")
        .arg(library()).arg(hex(owner.public().encode())).arg(hex(message)).arg(hex(&signature)).arg(hex(second.public().encode())));
    std::fs::remove_dir_all(&classes).unwrap();
    assert!(output.trim_end().ends_with("ok"), "{output}");
}
