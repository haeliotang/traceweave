// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Entry points of `com.inceptless.traceweave.SyncTransport`; see section 6.2 of the contract.

use crate::discovery::{self, Announcement};
use crate::error::{Class, Error, Result};
use crate::listener::Refusals;
use crate::{pairing, sync, MAX_FRAME_BYTES};
use jni::objects::{JByteArray, JClass, JObject, JString, JValue};
use jni::sys::{jbyteArray, jint, jlong, jstring};
use jni::JNIEnv;
use std::cell::RefCell;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpListener};
use std::ptr::null_mut;
use std::time::{Duration, Instant};
use traceweave_crypto::sign::MAX_PUBLIC_KEY;
use traceweave_crypto::{KeyUsage, PublicKey, SigningKey};
use traceweave_crypto_jni::{bytes, device_key, guard};

/// One hour; a longer wait is a mistake in the caller.
const MAX_TIMEOUT_MS: jlong = 3_600_000;

thread_local! {
    /// Refusals of the last listening call on this thread, until Java takes them.
    static REFUSALS: RefCell<Refusals> = RefCell::default();
}

fn argument(text: impl Into<std::borrow::Cow<'static, str>>) -> Error {
    Error::new(Class::Argument, text)
}

fn java(error: jni::errors::Error) -> Error {
    argument(format!("Java call failed: {error}"))
}

/// `guard` throws `SecurityException`, unless an `IOException` is already pending.
fn entry<T>(env: &mut JNIEnv, fallback: T, body: impl FnOnce(&mut JNIEnv) -> Result<T>) -> T {
    guard(env, fallback, |env| {
        body(env).map_err(|error| {
            let message = error.to_string();
            if error.class.is_io() {
                let _ = env.throw_new("java/io/IOException", &message);
            }
            message
        })
    })
}

fn deadline(timeout_ms: jlong) -> Result<Instant> {
    if !(1..=MAX_TIMEOUT_MS).contains(&timeout_ms) {
        return Err(argument("the timeout is out of range"));
    }
    Ok(Instant::now() + Duration::from_millis(timeout_ms as u64))
}

fn port(port: jint) -> Result<u16> {
    u16::try_from(port).ok().filter(|port| *port != 0).ok_or(argument("the port is out of range"))
}

fn bind(number: jint) -> Result<TcpListener> {
    Ok(TcpListener::bind((Ipv4Addr::UNSPECIFIED, port(number)?))?)
}

fn address(env: &mut JNIEnv, host: &JString, number: jint) -> Result<SocketAddr> {
    if host.is_null() {
        return Err(argument("host is required"));
    }
    let host: String = env.get_string(host).map_err(java)?.into();
    let host: IpAddr = host.parse().map_err(|_| argument("host must be an IP address"))?;
    Ok(SocketAddr::new(host, port(number)?))
}

fn own_key(env: &mut JNIEnv, seed: &JByteArray, keystore_key: &JByteArray, signer: &JObject) -> Result<SigningKey> {
    device_key(env, seed, keystore_key, signer).map_err(|text| Error::new(Class::Key, text))
}

fn peer_key(env: &mut JNIEnv, encoded: &JByteArray) -> Result<PublicKey> {
    let encoded = bytes(env, encoded, MAX_PUBLIC_KEY, "peer key").map_err(argument)?;
    PublicKey::decode_for(&encoded, KeyUsage::Device).map_err(|error| argument(error.to_string()))
}

fn array(env: &mut JNIEnv, value: &[u8]) -> Result<jbyteArray> {
    env.byte_array_from_slice(value).map(|array| array.into_raw()).map_err(java)
}

fn text(env: &mut JNIEnv, value: &str) -> Result<jstring> {
    env.new_string(value).map(|value| value.into_raw()).map_err(java)
}

/// Call back into Java in a frame of its own, so that a long session holds no local references.
/// An exception there is cleared: its text may contain private data.
fn call_back<T>(env: &mut JNIEnv, body: impl FnOnce(&mut JNIEnv) -> std::result::Result<T, jni::errors::Error>) -> Option<T> {
    let result = env.with_local_frame(8, body);
    if env.exception_check().unwrap_or(false) {
        let _ = env.exception_clear();
        return None;
    }
    result.ok()
}

fn ask(env: &mut JNIEnv, prompt: &JObject, shown: &str, attempts_left: i32) -> Option<String> {
    call_back(env, |env| {
        let shown = JObject::from(env.new_string(shown)?);
        let signature = "(Ljava/lang/String;I)Ljava/lang/String;";
        let typed = env.call_method(prompt, "ask", signature, &[JValue::Object(&shown), JValue::Int(attempts_left)])?.l()?;
        if typed.is_null() {
            return Ok(None);
        }
        Ok(Some(env.get_string(&JString::from(typed))?.into()))
    })
    .flatten()
}

fn handle(env: &mut JNIEnv, handler: &JObject, request: &[u8]) -> Result<Vec<u8>> {
    call_back(env, |env| {
        let request = env.byte_array_from_slice(request)?;
        let response = env.call_method(handler, "handle", "([B)[B", &[JValue::Object(&request)])?.l()?;
        Ok(bytes(env, &JByteArray::from(response), MAX_FRAME_BYTES, "response").ok())
    })
    .flatten()
    .ok_or(Error::new(Class::Handler, "this device did not answer the request"))
}

/// Run a listening call and keep its refusals for `nativeRejections`, also when it fails.
fn listening<T>(body: impl FnOnce(&mut Refusals) -> Result<T>) -> Result<T> {
    let mut refusals = Refusals::default();
    REFUSALS.take();
    let result = body(&mut refusals);
    REFUSALS.set(refusals);
    result
}

#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_SyncTransport_nativeDiscover(
    mut env: JNIEnv,
    _: JClass,
    timeout_ms: jlong,
) -> jstring {
    entry(&mut env, null_mut(), |env| {
        let left = deadline(timeout_ms)?.saturating_duration_since(Instant::now());
        let found = discovery::discover(left)?;
        text(env, &discovery::to_json(&found))
    })
}

#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_SyncTransport_nativeRejections(mut env: JNIEnv, _: JClass) -> jstring {
    entry(&mut env, null_mut(), |env| text(env, &REFUSALS.take().to_json()))
}

#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_SyncTransport_nativeServe(
    mut env: JNIEnv,
    _: JClass,
    seed: JByteArray,
    keystore_key: JByteArray,
    signer: JObject,
    port: jint,
    peer_public_key: JByteArray,
    handler: JObject,
    timeout_ms: jlong,
) -> jint {
    entry(&mut env, 0, |env| {
        listening(|refusals| {
            let deadline = deadline(timeout_ms)?;
            if handler.is_null() {
                return Err(argument("a handler is required"));
            }
            let peer = peer_key(env, &peer_public_key)?;
            let key = own_key(env, &seed, &keystore_key, &signer)?;
            let count = sync::serve(&key, &peer, &bind(port)?, deadline, refusals, |request| handle(env, &handler, &request))?;
            Ok(count as jint)
        })
    })
}

#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_SyncTransport_nativeDial(
    mut env: JNIEnv,
    _: JClass,
    seed: JByteArray,
    keystore_key: JByteArray,
    signer: JObject,
    host: JString,
    port: jint,
    peer_public_key: JByteArray,
    request: JByteArray,
    timeout_ms: jlong,
) -> jbyteArray {
    entry(&mut env, null_mut(), |env| {
        let deadline = deadline(timeout_ms)?;
        let address = address(env, &host, port)?;
        let peer = peer_key(env, &peer_public_key)?;
        let request = bytes(env, &request, MAX_FRAME_BYTES, "request").map_err(|text| Error::new(Class::Limit, text))?;
        let key = own_key(env, &seed, &keystore_key, &signer)?;
        let mut session = sync::Session::dial(&key, &peer, address, deadline)?;
        let response = session.request(&request)?;
        session.close();
        array(env, &response)
    })
}

#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_SyncTransport_nativePairServe(
    mut env: JNIEnv,
    _: JClass,
    seed: JByteArray,
    keystore_key: JByteArray,
    signer: JObject,
    port: jint,
    prompt: JObject,
    timeout_ms: jlong,
) -> jbyteArray {
    entry(&mut env, null_mut(), |env| {
        let peer = listening(|refusals| {
            let deadline = deadline(timeout_ms)?;
            if prompt.is_null() {
                return Err(argument("a prompt is required"));
            }
            let key = own_key(env, &seed, &keystore_key, &signer)?;
            let listener = bind(port)?;
            // Without discovery the user can still type the address, so this is not fatal, but
            // the app is told.
            let announcement = Announcement::start(listener.local_addr()?.port());
            if announcement.is_err() {
                refusals.add("announce");
            }
            pairing::serve(&key, &listener, deadline, refusals, &mut |shown, left| ask(env, &prompt, shown, left))
        })?;
        array(env, peer.encode())
    })
}

#[no_mangle]
pub extern "system" fn Java_com_inceptless_traceweave_SyncTransport_nativePairDial(
    mut env: JNIEnv,
    _: JClass,
    seed: JByteArray,
    keystore_key: JByteArray,
    signer: JObject,
    host: JString,
    port: jint,
    prompt: JObject,
    timeout_ms: jlong,
) -> jbyteArray {
    entry(&mut env, null_mut(), |env| {
        let deadline = deadline(timeout_ms)?;
        let address = address(env, &host, port)?;
        if prompt.is_null() {
            return Err(argument("a prompt is required"));
        }
        let key = own_key(env, &seed, &keystore_key, &signer)?;
        let peer = pairing::dial(&key, address, deadline, &mut |shown, left| ask(env, &prompt, shown, left))?;
        array(env, peer.encode())
    })
}
