// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Length-prefixed framing with per-frame and per-session limits.

use crate::error::{Class, Error, Result};
use crate::{MAX_FRAME_BYTES, MAX_SESSION_BYTES, MAX_SESSION_FRAMES};

fn too_large(text: &'static str) -> Error {
    Error::new(Class::Limit, text)
}

/// The 4-byte big-endian length that precedes a payload.
pub fn header(len: usize) -> Result<[u8; 4]> {
    if len > MAX_FRAME_BYTES {
        return Err(too_large("the message is larger than 1 MiB"));
    }
    Ok((len as u32).to_be_bytes())
}

/// The announced payload length, checked before anything is allocated.
pub fn declared_len(header: [u8; 4], max: usize) -> Result<usize> {
    let len = u32::from_be_bytes(header) as usize;
    if len > max.min(MAX_FRAME_BYTES) {
        return Err(too_large("the other device sent an oversized message"));
    }
    Ok(len)
}

/// Tracks the bytes and frames consumed by one session.
#[derive(Debug, Default)]
pub struct SessionBudget {
    bytes: usize,
    frames: usize,
}

impl SessionBudget {
    pub fn new() -> Self {
        Self::default()
    }

    /// Account for one frame, sent or received, before it is allocated or written.
    pub fn accept(&mut self, payload_len: usize) -> Result<()> {
        if self.frames >= MAX_SESSION_FRAMES || self.bytes.saturating_add(payload_len) > MAX_SESSION_BYTES {
            return Err(too_large("the session is larger than allowed"));
        }
        self.frames += 1;
        self.bytes += payload_len;
        Ok(())
    }

    pub fn bytes(&self) -> usize {
        self.bytes
    }

    pub fn frames(&self) -> usize {
        self.frames
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn limit<T: std::fmt::Debug>(result: Result<T>) {
        assert_eq!(result.unwrap_err().class, Class::Limit);
    }

    #[test]
    fn the_length_round_trips() {
        for len in [0, 5, MAX_FRAME_BYTES] {
            assert_eq!(declared_len(header(len).unwrap(), MAX_FRAME_BYTES), Ok(len));
        }
    }

    #[test]
    fn oversized_frames_are_refused_on_both_sides() {
        limit(header(MAX_FRAME_BYTES + 1));
        limit(declared_len((MAX_FRAME_BYTES as u32 + 1).to_be_bytes(), usize::MAX));
        limit(declared_len([0xff; 4], MAX_FRAME_BYTES));
        limit(declared_len(header(49).unwrap(), 48));
    }

    #[test]
    fn enforces_the_session_byte_budget() {
        let mut budget = SessionBudget::new();
        for _ in 0..8 {
            budget.accept(MAX_FRAME_BYTES).unwrap();
        }
        assert_eq!(budget.bytes(), MAX_SESSION_BYTES);
        limit(budget.accept(1));
        limit(budget.accept(usize::MAX));
    }

    #[test]
    fn enforces_the_session_frame_budget() {
        let mut budget = SessionBudget::new();
        for _ in 0..MAX_SESSION_FRAMES {
            budget.accept(0).unwrap();
        }
        assert_eq!(budget.frames(), MAX_SESSION_FRAMES);
        limit(budget.accept(0));
    }
}
