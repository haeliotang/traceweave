// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! The retired containers still open, against values made with other implementations.
//! Whole old files are read in `agent_os/node/tests/migrate.rs`.

use traceweave_crypto::encoding::unhex;
use traceweave_crypto::legacy::{open, LegacyFormat};
use traceweave_crypto::CryptoError;

const SALT: &[u8; 16] = b"0123456789abcdef";
const NONCE: &[u8; 12] = b"nonce-123456";

#[test]
fn opens_a_foreign_ciphertext_and_nothing_else() {
    let vectors = [
        (LegacyFormat::Twpn1, "4c6e7ef4d8c7d8002e98553e56155539b36975945fd126"),
        (LegacyFormat::Twpn2, "5f490431cc10a32e039189fa39fd441318e97d78f8e788"),
        (LegacyFormat::Twph2, "0ca712cd62cad86bd2148a33e38edb610db7788a3229f2"),
        (LegacyFormat::Twph3, "5f490431cc10a32e039189fa39fd441318e97d78f8e788"),
        (LegacyFormat::Taos, "0ca712cd62cad86bd2148a33e38edb610db7788a3229f2"),
    ];
    for (format, sealed) in vectors {
        let sealed = unhex(sealed).unwrap();
        let read = |passphrase: &str, aad: &[u8], bytes: &[u8]| open(format, passphrase, SALT, NONCE, aad, bytes);
        assert_eq!(read("old secret", b"header", &sealed).unwrap().as_slice(), b"content", "{format:?}");
        assert_eq!(read("Old secret", b"header", &sealed), Err(CryptoError::WrongKey));
        assert_eq!(read("old secret", b"Header", &sealed), Err(CryptoError::WrongKey));
        assert_eq!(read("old secret", b"header", &sealed[..sealed.len() - 1]), Err(CryptoError::WrongKey));
        assert_eq!(read("old secret", b"header", b""), Err(CryptoError::WrongKey));
    }
}
