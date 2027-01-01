// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Discovery over the real network interfaces of this machine.

use std::time::Duration;
use traceweave_sync::discovery::{discover, Announcement};

/// Run by hand (`cargo test --test discovery -- --ignored`): it needs an interface with
/// multicast and sends packets to the local network, which a build machine may not allow.
#[test]
#[ignore = "needs a network with multicast"]
fn a_waiting_phone_is_found_and_disappears() {
    let first = Announcement::start(47_912).unwrap();
    let second = Announcement::start(47_913).unwrap();
    assert_ne!(first.name(), second.name());
    let found = discover(Duration::from_secs(4)).unwrap();
    for (announcement, port) in [(&first, 47_912), (&second, 47_913)] {
        let candidate = found.iter().find(|candidate| candidate.name == announcement.name()).expect("not found");
        assert_eq!(candidate.port, port);
    }
    let name = first.name().to_string();
    drop(first);
    assert!(discover(Duration::from_secs(3)).unwrap().iter().all(|candidate| candidate.name != name));
}
