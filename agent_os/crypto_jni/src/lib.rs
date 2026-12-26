// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Java entry points for `com.inceptless.traceweave.crypto.NativeCrypto`.
//!
//! Every failure throws; nothing returns an empty or partial value. Java holds the P-256 half of
//! a device key in the Android Keystore and signs through [`JavaEcdsa`]; it passes the ML-DSA
//! seed, which it keeps wrapped by a Keystore AES key, for the duration of one call.

use jni::objects::{GlobalRef, JByteArray, JClass, JObject, JValue};
use jni::sys::{jboolean, jbyteArray, jint, JNI_FALSE, JNI_TRUE};
use jni::{JNIEnv, JavaVM};
use traceweave_crypto::envelope::{self, Unlock};
use traceweave_crypto::policy::purpose;
use traceweave_crypto::{CryptoError, EcdsaBackend, KeyUsage, PublicKey, Purpose, SigningKey};
use zeroize::Zeroizing;

/// Largest message accepted from Java for one signature check.
const MAX_MESSAGE: usize = 1 << 20;

/// The P-256 half of a key, held by the Android Keystore.
pub struct JavaEcdsa {
    vm: JavaVM,
    signer: GlobalRef,
    public_key: Vec<u8>,
}

impl JavaEcdsa {
    pub fn new(env: &mut JNIEnv, signer: &JObject, public_key: Vec<u8>) -> Result<Self, String> {
        if signer.is_null() {
            return Err("a signer is required".into());
        }
        Ok(Self {
            vm: env.get_java_vm().map_err(|error| error.to_string())?,
            signer: env.new_global_ref(signer).map_err(|error| error.to_string())?,
            public_key,
        })
    }
}

impl EcdsaBackend for JavaEcdsa {
    fn public_key(&self) -> Result<Vec<u8>, CryptoError> {
        Ok(self.public_key.clone())
    }

    fn sign(&self, message: &[u8]) -> Result<Vec<u8>, CryptoError> {
        let failed = |what: String| CryptoError::Backend(what);
        let mut env = self.vm.attach_current_thread().map_err(|error| failed(error.to_string()))?;
        let mut run = || -> jni::errors::Result<Vec<u8>> {
            let message = env.byte_array_from_slice(message)?;
            let result = env.call_method(&self.signer, "sign", "([B)[B", &[JValue::Object(&message)])?.l()?;
            env.convert_byte_array(JByteArray::from(result))
        };
        let result = run();
        if result.is_err() && env.exception_check().unwrap_or(false) {
            // The Java error may name the key; only the fact that it failed goes on.
            let _ = env.exception_clear();
        }
        result.map_err(|_| failed("the device key store refused to sign".into()))
    }
}

pub fn bytes(env: &mut JNIEnv, array: &JByteArray, max: usize, what: &str) -> Result<Vec<u8>, String> {
    if array.is_null() {
        return Err(format!("{what} is required"));
    }
    let len = env.get_array_length(array).map_err(|error| error.to_string())?;
    if len as usize > max {
        return Err(format!("{what} is too large"));
    }
    env.convert_byte_array(array).map_err(|error| error.to_string())
}

/// Build the device key from its two halves.
pub fn device_key(env: &mut JNIEnv, seed: &JByteArray, p256: &JByteArray, signer: &JObject) -> Result<SigningKey, String> {
    let seed = Zeroizing::new(bytes(env, seed, 32, "seed")?);
    let seed: Zeroizing<[u8; 32]> =
        Zeroizing::new(seed.as_slice().try_into().map_err(|_| "seed must be 32 bytes".to_string())?);
    let p256 = bytes(env, p256, 65, "P-256 public key")?;
    let backend = JavaEcdsa::new(env, signer, p256)?;
    SigningKey::from_backend(KeyUsage::Device, seed.as_slice(), Box::new(backend)).map_err(|error| error.to_string())
}

/// Java names a purpose by number; anything else is refused. Device signatures are not here:
/// only the sync library makes them, over its own channel.
fn approval(purpose: jint) -> Result<Purpose, String> {
    match purpose {
        1 => Ok(purpose::PROOF_APPROVAL),
        2 => Ok(purpose::COMPUTE_APPROVAL),
        _ => Err("unknown purpose".into()),
    }
}

/// Run `body`; on an error or a panic throw `java.lang.SecurityException` and return `fallback`.
pub fn guard<T>(env: &mut JNIEnv, fallback: T, body: impl FnOnce(&mut JNIEnv) -> Result<T, String>) -> T {
    let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| body(env)));
    let message = match result {
        Ok(Ok(value)) => return value,
        Ok(Err(message)) => message,
        Err(_) => "internal error".to_string(),
    };
    if !env.exception_check().unwrap_or(false) {
        let _ = env.throw_new("java/lang/SecurityException", message);
    }
    fallback
}

fn array(env: &mut JNIEnv, value: &[u8]) -> Result<jbyteArray, String> {
    env.byte_array_from_slice(value).map(|array| array.into_raw()).map_err(|error| error.to_string())
}

/// `byte[] devicePublicKey(byte[] seed, byte[] p256, EcdsaSigner signer)`: the encoded hybrid key.
#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_crypto_NativeCrypto_devicePublicKey(
    mut env: JNIEnv,
    _: JClass,
    seed: JByteArray,
    p256: JByteArray,
    signer: JObject,
) -> jbyteArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let key = device_key(env, &seed, &p256, &signer)?;
        array(env, key.public().encode())
    })
}

/// `byte[] keyId(byte[] publicKey)`: 48 bytes; also checks that the key is an allowed device key.
#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_crypto_NativeCrypto_deviceKeyId(
    mut env: JNIEnv,
    _: JClass,
    public_key: JByteArray,
) -> jbyteArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let encoded = bytes(env, &public_key, traceweave_crypto::sign::MAX_PUBLIC_KEY, "public key")?;
        let key = PublicKey::decode_for(&encoded, KeyUsage::Device).map_err(|error| error.to_string())?;
        array(env, key.id().as_bytes())
    })
}

/// `boolean distinctOwners(byte[] first, byte[] second)`: false if the two approval keys share a
/// component. A key that is not an approval key throws.
#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_crypto_NativeCrypto_distinctOwners(
    mut env: JNIEnv,
    _: JClass,
    first: JByteArray,
    second: JByteArray,
) -> jboolean {
    guard(&mut env, JNI_FALSE, |env| {
        let mut owner = |array: &JByteArray| -> Result<PublicKey, String> {
            let encoded = bytes(env, array, traceweave_crypto::sign::MAX_PUBLIC_KEY, "owner key")?;
            PublicKey::decode_for(&encoded, KeyUsage::Approval).map_err(|error| error.to_string())
        };
        let (first, second) = (owner(&first)?, owner(&second)?);
        let shared = first.components().iter().zip(second.components()).any(|(a, b)| **a == *b);
        Ok(if shared { JNI_FALSE } else { JNI_TRUE })
    })
}

/// `boolean verifyApproval(int purpose, byte[] publicKey, byte[] message, byte[] signature)`.
/// False means the signature is wrong; a malformed key or an unknown purpose throws.
#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_crypto_NativeCrypto_verifyApproval(
    mut env: JNIEnv,
    _: JClass,
    purpose: jint,
    public_key: JByteArray,
    message: JByteArray,
    signature: JByteArray,
) -> jboolean {
    guard(&mut env, JNI_FALSE, |env| {
        let purpose = approval(purpose)?;
        let encoded = bytes(env, &public_key, traceweave_crypto::sign::MAX_PUBLIC_KEY, "public key")?;
        let key = PublicKey::decode_for(&encoded, KeyUsage::Approval).map_err(|error| error.to_string())?;
        let message = bytes(env, &message, MAX_MESSAGE, "message")?;
        let signature = bytes(env, &signature, traceweave_crypto::sign::MAX_SIGNATURE, "signature")?;
        Ok(if key.verify(purpose, &message, &signature).is_ok() { JNI_TRUE } else { JNI_FALSE })
    })
}

fn archive(
    mut env: JNIEnv,
    passphrase: JByteArray,
    context: JByteArray,
    content: JByteArray,
    run: impl FnOnce(&str, &[u8], &[u8]) -> Result<Zeroizing<Vec<u8>>, CryptoError>,
) -> jbyteArray {
    guard(&mut env, std::ptr::null_mut(), |env| {
        let passphrase = Zeroizing::new(bytes(env, &passphrase, 4_096, "passphrase")?);
        let passphrase = std::str::from_utf8(&passphrase).map_err(|_| "passphrase must be UTF-8".to_string())?;
        let context = bytes(env, &context, 256, "context")?;
        let content = Zeroizing::new(bytes(env, &content, envelope::MAX_CONTENT + 4_096, "content")?);
        let result = run(passphrase, &context, &content).map_err(|error| error.to_string())?;
        array(env, &result)
    })
}

/// `byte[] sealArchive(byte[] passphraseUtf8, byte[] context, byte[] content)`.
#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_crypto_NativeCrypto_sealArchive(
    env: JNIEnv,
    _: JClass,
    passphrase: JByteArray,
    context: JByteArray,
    content: JByteArray,
) -> jbyteArray {
    archive(env, passphrase, context, content, |passphrase, context, content| {
        let unlock = Unlock::Passphrase(passphrase);
        envelope::seal(unlock, purpose::SEALED_ARCHIVE, context, content).map(Zeroizing::new)
    })
}

/// `byte[] openArchive(byte[] passphraseUtf8, byte[] context, byte[] envelope)`.
#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_crypto_NativeCrypto_openArchive(
    env: JNIEnv,
    _: JClass,
    passphrase: JByteArray,
    context: JByteArray,
    sealed: JByteArray,
) -> jbyteArray {
    archive(env, passphrase, context, sealed, |passphrase, context, sealed| {
        let unlock = Unlock::Passphrase(passphrase);
        envelope::unseal(unlock, purpose::SEALED_ARCHIVE, context, sealed)
    })
}
