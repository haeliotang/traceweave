// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The release signing tool, run as a program with throwaway keys in temporary folders.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use traceweave_crypto::encoding::Writer;
use traceweave_crypto::policy::{purpose, KeyUsage};
use traceweave_crypto::{hash, SigningKey};

const PASSPHRASE: &str = "throwaway test passphrase";
const COMMIT: &str = "0123456789abcdef0123456789abcdef01234567";
const MANIFEST: &str = "RELEASE-MANIFEST.txt";
const SIGNATURE: &str = "RELEASE-MANIFEST.sig";

struct Folder(PathBuf);

impl Folder {
    fn new(name: &str) -> Self {
        let path = std::env::temp_dir().join(format!("tw-release-sign-{}-{name}", std::process::id()));
        let _ = fs::remove_dir_all(&path);
        fs::create_dir_all(path.join("release")).unwrap();
        fs::write(path.join("release/app.apk"), b"synthetic apk").unwrap();
        fs::write(path.join("release/SHA256SUMS"), b"synthetic sums").unwrap();
        Self(path)
    }
    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
    fn release(&self, name: &str) -> PathBuf {
        self.0.join("release").join(name)
    }
    fn text(&self, name: &str) -> String {
        self.path(name).to_str().unwrap().to_string()
    }
    fn keygen(&self) {
        let out = tool(&["keygen", "--key", &self.text("key"), "--public", &self.text("pub")], PASSPHRASE);
        assert_eq!(code(&out), 0, "{}", stderr(&out));
    }
    fn sign_with(&self, passphrase: &str) -> Output {
        tool(
            &["sign", "--key", &self.text("key"), "--dir", &self.text("release"), "--version", "1.2.3", "--commit", COMMIT],
            passphrase,
        )
    }
    fn sign(&self) {
        let out = self.sign_with(PASSPHRASE);
        assert_eq!(code(&out), 0, "{}", stderr(&out));
    }
    fn verify_as(&self, version: &str, commit: &str) -> Output {
        tool(
            &["verify", "--public", &self.text("pub"), "--dir", &self.text("release"), "--version", version, "--commit", commit],
            "",
        )
    }
    fn verify(&self) -> Output {
        self.verify_as("1.2.3", COMMIT)
    }
    fn refused(&self, reason: &str) {
        let out = self.verify();
        assert_eq!(code(&out), 1, "{}", stderr(&out));
        assert!(stderr(&out).contains(reason), "expected {reason:?} in {:?}", stderr(&out));
        assert!(out.stdout.is_empty());
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn tool(args: &[&str], passphrase: &str) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_traceweave-release-sign"))
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    // The tool may refuse before it reads; a closed pipe is fine then.
    let _ = writeln!(child.stdin.take().unwrap(), "{passphrase}");
    child.wait_with_output().unwrap()
}

fn code(out: &Output) -> i32 {
    out.status.code().unwrap()
}

fn stderr(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).into_owned()
}

/// Sign arbitrary manifest bytes with a real release key, to reach the checks behind the
/// signature check.
fn plant(folder: &Folder, manifest: &str) {
    let secret = SigningKey::generate_secret(KeyUsage::Release).unwrap();
    let key = SigningKey::from_secret(KeyUsage::Release, &secret).unwrap();
    let signature = key.sign(purpose::RELEASE_MANIFEST, manifest.as_bytes()).unwrap();
    fs::write(folder.path("pub"), key.public().to_hex()).unwrap();
    fs::write(folder.release(MANIFEST), manifest).unwrap();
    let file = Writer::new().raw(b"TWRS").u8(1).raw(key.public().id().as_bytes()).raw(&signature).finish();
    fs::write(folder.release(SIGNATURE), file).unwrap();
}

fn line(name: &str, content: &[u8]) -> String {
    format!("file {} {} {name}\n", traceweave_crypto::encoding::hex(&hash::sha256(content)), content.len())
}

fn header() -> String {
    format!("traceweave-release-manifest 1\nversion 1.2.3\ncommit {COMMIT}\n")
}

#[test]
fn a_release_is_signed_and_verified_and_every_change_is_refused() {
    let folder = Folder::new("round");
    folder.keygen();
    folder.sign();
    let out = folder.verify();
    assert_eq!(code(&out), 0, "{}", stderr(&out));

    // Another version or commit: an old release cannot be shown as a new one.
    assert_eq!(code(&folder.verify_as("1.2.4", COMMIT)), 1);
    assert_eq!(code(&folder.verify_as("1.2.3", &COMMIT.replace('0', "f"))), 1);

    let apk = folder.release("app.apk");
    fs::write(&apk, b"synthetic apK").unwrap();
    folder.refused("changed file: app.apk");
    fs::remove_file(&apk).unwrap();
    folder.refused("missing file: app.apk");
    fs::write(&apk, b"synthetic apk").unwrap();
    fs::write(folder.release("second.apk"), b"x").unwrap();
    folder.refused("not covered by the signature: second.apk");
    fs::remove_file(folder.release("second.apk")).unwrap();
    fs::create_dir(folder.release("folder")).unwrap();
    folder.refused("not a regular file");
    fs::remove_dir(folder.release("folder")).unwrap();

    let manifest = fs::read(folder.release(MANIFEST)).unwrap();
    let signature = fs::read(folder.release(SIGNATURE)).unwrap();
    let mut changed = manifest.clone();
    *changed.last_mut().unwrap() = b' ';
    fs::write(folder.release(MANIFEST), &changed).unwrap();
    folder.refused("signature does not verify");
    fs::write(folder.release(MANIFEST), &manifest).unwrap();

    // One flipped bit in the magic, version, key id, suite, each component, and the last byte.
    for position in [0, 4, 5, 53, 60, 55 + 3309, signature.len() - 1] {
        let mut changed = signature.clone();
        changed[position] ^= 1;
        fs::write(folder.release(SIGNATURE), &changed).unwrap();
        assert_eq!(code(&folder.verify()), 1, "byte {position}");
    }
    for changed in [&signature[..signature.len() - 1], &signature[..53], b"", &[&signature[..], &[0; 200]].concat()] {
        fs::write(folder.release(SIGNATURE), changed).unwrap();
        assert_eq!(code(&folder.verify()), 1);
    }
    fs::write(folder.release(SIGNATURE), &signature).unwrap();
    assert_eq!(code(&folder.verify()), 0);
}

#[test]
fn a_missing_key_or_signature_is_not_signed_and_never_success() {
    let folder = Folder::new("unsigned");
    let out = folder.verify();
    assert_eq!(code(&out), 3);
    assert!(stderr(&out).starts_with("NOT SIGNED: there is no release public key"));
    folder.keygen();
    let out = folder.verify();
    assert_eq!(code(&out), 3);
    assert!(stderr(&out).starts_with("NOT SIGNED: there is no RELEASE-MANIFEST.sig"));
    // A signature without its manifest is an error, not "unsigned".
    folder.sign();
    fs::remove_file(folder.release(MANIFEST)).unwrap();
    assert_eq!(code(&folder.verify()), 1);
}

#[test]
fn keys_are_checked() {
    let folder = Folder::new("keys");
    folder.keygen();
    folder.sign();
    // Another release key.
    let public = fs::read(folder.path("pub")).unwrap();
    let make = |usage| SigningKey::from_secret(usage, &SigningKey::generate_secret(usage).unwrap()).unwrap();
    fs::write(folder.path("pub"), make(KeyUsage::Release).public().to_hex()).unwrap();
    folder.refused("signed with another key");
    // A key of another usage, a broken key, an oversized file.
    fs::write(folder.path("pub"), make(KeyUsage::Device).public().to_hex()).unwrap();
    folder.refused("not a release key");
    fs::write(folder.path("pub"), &public[..public.len() - 3]).unwrap();
    folder.refused("release public key");
    fs::write(folder.path("pub"), vec![b'0'; 1 << 20]).unwrap();
    folder.refused("larger than the limit");
}

#[test]
fn the_private_key_file_is_sealed_private_and_never_replaced() {
    let folder = Folder::new("sealed");
    let weak = tool(&["keygen", "--key", &folder.text("key"), "--public", &folder.text("pub")], "short");
    assert_eq!(code(&weak), 1);
    assert!(!folder.path("key").exists() && !folder.path("pub").exists());

    folder.keygen();
    let sealed = fs::read(folder.path("key")).unwrap();
    assert!(sealed.starts_with(b"TWEV"));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(folder.path("key")).unwrap().permissions().mode() & 0o777, 0o600);
    }
    let again = tool(&["keygen", "--key", &folder.text("key"), "--public", &folder.text("other")], PASSPHRASE);
    assert_eq!(code(&again), 1);
    assert_eq!(fs::read(folder.path("key")).unwrap(), sealed);

    let wrong = folder.sign_with("another passphrase");
    assert_eq!(code(&wrong), 1);
    assert!(!stderr(&wrong).contains("another passphrase"));
    assert!(!folder.release(MANIFEST).exists() && !folder.release(SIGNATURE).exists(), "nothing is left behind");
    let mut changed = sealed.clone();
    *changed.last_mut().unwrap() ^= 1;
    fs::write(folder.path("key"), &changed).unwrap();
    assert_eq!(code(&folder.sign_with(PASSPHRASE)), 1);
    fs::write(folder.path("key"), &sealed).unwrap();
    folder.sign();
    let twice = folder.sign_with(PASSPHRASE);
    assert_eq!(code(&twice), 1, "an existing signature is not replaced");
}

#[test]
fn a_signed_manifest_must_still_be_strict() {
    let folder = Folder::new("strict");
    let (sums, apk) = (line("SHA256SUMS", b"synthetic sums"), line("app.apk", b"synthetic apk"));
    let good = format!("{}{sums}{apk}", header());
    plant(&folder, &good);
    assert_eq!(code(&folder.verify()), 0, "the helper writes the same format");

    let long = format!("file {} 1 {}\n", "0".repeat(64), "a".repeat(129));
    let cases = [
        (format!("{}{apk}{sums}", header()), "not sorted"),
        (format!("{good}{}", line("../app.apk", b"x")), "not allowed"),
        (format!("{good}{}", line("sub/app.apk", b"x")), "not allowed"),
        (format!("{good}{}", line("/etc/passwd", b"x")), "not allowed"),
        (format!("{good}{}", line("..", b"x")), "not allowed"),
        (format!("{good}{}", line("b\\c", b"x")), "not allowed"),
        (format!("{good}{long}"), "not allowed"),
        (format!("{good}{apk}"), "duplicate"),
        (format!("{}{}{sums}{apk}", header(), line("APP.APK", b"x")), "duplicate"),
        (format!("{good}{}", line("release-manifest.sig", b"x")), "reserved"),
        (good.replace("manifest 1\n", "manifest 2\n"), "unknown release manifest version"),
        (good.replace("\nversion", "\r\nversion"), "canonical"),
        (good.trim_end().to_string(), "canonical"),
        (good.replace(" 13 app", " 013 app"), "canonical"),
        (good.replace(" 13 app", " +13 app"), "canonical"),
        (format!("{good}\n"), "malformed"),
        (good.replace(COMMIT, "0123456"), "full lowercase hash"),
        (good.replace(COMMIT, &COMMIT.to_uppercase()), "full lowercase hash"),
        (header(), "1 to 256 files"),
    ];
    for (manifest, reason) in cases {
        plant(&folder, &manifest);
        folder.refused(reason);
    }
}

#[cfg(unix)]
#[test]
fn links_are_not_followed() {
    let folder = Folder::new("links");
    folder.keygen();
    fs::write(folder.path("outside"), b"synthetic apk").unwrap();
    fs::remove_file(folder.release("app.apk")).unwrap();
    std::os::unix::fs::symlink(folder.path("outside"), folder.release("app.apk")).unwrap();
    assert_eq!(code(&folder.sign_with(PASSPHRASE)), 1);
    fs::remove_file(folder.release("app.apk")).unwrap();
    fs::write(folder.release("app.apk"), b"synthetic apk").unwrap();
    folder.sign();
    fs::remove_file(folder.release("app.apk")).unwrap();
    std::os::unix::fs::symlink(folder.path("outside"), folder.release("app.apk")).unwrap();
    folder.refused("not a regular file");
}

#[test]
fn a_passphrase_is_never_an_argument_and_input_is_bounded() {
    let folder = Folder::new("argv");
    let secret = "typed in the wrong place";
    let out = tool(&["keygen", "--key", &folder.text("key"), "--public", &folder.text("pub"), "--passphrase", secret], "");
    assert_eq!(code(&out), 2);
    assert!(!stderr(&out).contains(secret));
    let out = tool(&["keygen", "--key", &folder.text("key"), "--public", &folder.text("pub")], &"a".repeat(5000));
    assert_eq!(code(&out), 1);
    assert!(!Path::new(&folder.path("key")).exists());
    for args in [&[][..], &["sign"], &["verify", "--dir"], &["verify", "--dir", "a", "--dir", "b"], &["other"]] {
        assert_eq!(code(&tool(args, "")), 2);
    }
}
