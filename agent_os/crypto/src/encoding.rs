// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Strict byte encoding: big-endian lengths, explicit limits, no trailing bytes.

use crate::error::{CryptoError, Result};

#[derive(Default)]
pub struct Writer(Vec<u8>);

impl Writer {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn raw(mut self, bytes: &[u8]) -> Self {
        self.0.extend_from_slice(bytes);
        self
    }
    pub fn u8(self, value: u8) -> Self {
        self.raw(&[value])
    }
    pub fn u16(self, value: u16) -> Self {
        self.raw(&value.to_be_bytes())
    }
    pub fn u32(self, value: u32) -> Self {
        self.raw(&value.to_be_bytes())
    }
    pub fn u64(self, value: u64) -> Self {
        self.raw(&value.to_be_bytes())
    }
    pub fn i64(self, value: i64) -> Self {
        self.raw(&value.to_be_bytes())
    }
    /// A `u32` length, then the bytes.
    pub fn field(self, bytes: &[u8]) -> Self {
        let len = u32::try_from(bytes.len()).expect("a field is far below 4 GiB");
        self.u32(len).raw(bytes)
    }
    pub fn finish(self) -> Vec<u8> {
        self.0
    }
}

pub struct Reader<'a> {
    bytes: &'a [u8],
    what: &'static str,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8], what: &'static str) -> Self {
        Self { bytes, what }
    }
    pub fn raw(&mut self, len: usize) -> Result<&'a [u8]> {
        let (head, rest) = self.bytes.split_at_checked(len).ok_or(CryptoError::Malformed(self.what))?;
        self.bytes = rest;
        Ok(head)
    }
    pub fn array<const N: usize>(&mut self) -> Result<[u8; N]> {
        Ok(self.raw(N)?.try_into().expect("raw returned N bytes"))
    }
    pub fn u8(&mut self) -> Result<u8> {
        Ok(self.array::<1>()?[0])
    }
    pub fn u16(&mut self) -> Result<u16> {
        Ok(u16::from_be_bytes(self.array()?))
    }
    pub fn u32(&mut self) -> Result<u32> {
        Ok(u32::from_be_bytes(self.array()?))
    }
    pub fn u64(&mut self) -> Result<u64> {
        Ok(u64::from_be_bytes(self.array()?))
    }
    pub fn i64(&mut self) -> Result<i64> {
        Ok(i64::from_be_bytes(self.array()?))
    }
    /// A length-prefixed field of at most `max` bytes. The limit is checked before reading.
    pub fn field(&mut self, max: usize) -> Result<&'a [u8]> {
        let len = self.u32()? as usize;
        if len > max {
            return Err(CryptoError::TooLarge);
        }
        self.raw(len)
    }
    pub fn expect(&mut self, magic: &[u8]) -> Result<()> {
        if self.raw(magic.len())? == magic { Ok(()) } else { Err(CryptoError::Malformed(self.what)) }
    }
    pub fn remaining(&self) -> usize {
        self.bytes.len()
    }
    pub fn finish(self) -> Result<()> {
        if self.bytes.is_empty() { Ok(()) } else { Err(CryptoError::Malformed(self.what)) }
    }
}

pub fn hex(bytes: &[u8]) -> String {
    const DIGITS: &[u8; 16] = b"0123456789abcdef";
    let mut out = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        out.push(DIGITS[usize::from(byte >> 4)] as char);
        out.push(DIGITS[usize::from(byte & 15)] as char);
    }
    out
}

/// Lowercase only, so every value has one spelling.
pub fn unhex(text: &str) -> Result<Vec<u8>> {
    let digit = |byte: u8| match byte {
        b'0'..=b'9' => Ok(byte - b'0'),
        b'a'..=b'f' => Ok(byte - b'a' + 10),
        _ => Err(CryptoError::Malformed("hex")),
    };
    let bytes = text.as_bytes();
    if !bytes.len().is_multiple_of(2) {
        return Err(CryptoError::Malformed("hex"));
    }
    bytes.chunks_exact(2).map(|pair| Ok(digit(pair[0])? << 4 | digit(pair[1])?)).collect()
}
