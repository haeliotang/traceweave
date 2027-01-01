// SPDX-FileCopyrightText: 2026 Inceptless <support@inceptless.com>
// SPDX-License-Identifier: AGPL-3.0-or-later

//! Discovery on the local network for pairing: a random name and a port, nothing else.
//!
//! What comes back is untrusted. It only says where to dial; pairing decides who is there.

use crate::error::{Class, Error, Result};
use mdns_sd::{IfKind, ServiceDaemon, ServiceEvent, ServiceInfo};
use std::collections::{BTreeMap, HashMap};
use std::net::Ipv4Addr;
use std::time::{Duration, Instant};
use traceweave_crypto::{encoding, random};

const SERVICE: &str = "_traceweave._tcp.local.";
const PREFIX: &str = "tw-";
const NAME_BYTES: usize = 8;
/// More candidates than this are noise or an attack.
const MAX_CANDIDATES: usize = 32;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Candidate {
    pub name: String,
    pub host: Ipv4Addr,
    pub port: u16,
}

fn failed<E>(_: E) -> Error {
    Error::new(Class::Network, "discovery is not available on this network")
}

fn daemon() -> Result<ServiceDaemon> {
    let daemon = ServiceDaemon::new().map_err(failed)?;
    // The listener is IPv4 only.
    daemon.disable_interface(IfKind::IPv6).map_err(failed)?;
    Ok(daemon)
}

/// Announced until dropped.
pub struct Announcement {
    daemon: ServiceDaemon,
    full_name: String,
    name: String,
}

impl Announcement {
    pub fn start(port: u16) -> Result<Self> {
        let name = format!("{PREFIX}{}", encoding::hex(&random::bytes::<NAME_BYTES>().map_err(Error::key)?));
        let info = ServiceInfo::new(SERVICE, &name, &format!("{name}.local."), "", port, None::<HashMap<String, String>>)
            .map_err(failed)?
            .enable_addr_auto();
        let full_name = info.get_fullname().to_string();
        let daemon = daemon()?;
        daemon.register(info).map_err(failed)?;
        Ok(Self { daemon, full_name, name })
    }

    pub fn name(&self) -> &str {
        &self.name
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        if let Ok(done) = self.daemon.unregister(&self.full_name) {
            let _ = done.recv_timeout(Duration::from_millis(300));
        }
        let _ = self.daemon.shutdown();
    }
}

/// Our own instance names only, so a name is always safe to show and to put in JSON.
fn instance(full_name: &str) -> Option<&str> {
    let name = full_name.strip_suffix(SERVICE)?.strip_suffix('.')?;
    let id = name.strip_prefix(PREFIX)?;
    (encoding::unhex(id).ok()?.len() == NAME_BYTES).then_some(name)
}

/// Collect phones that wait for pairing until `timeout` has passed.
pub fn discover(timeout: Duration) -> Result<Vec<Candidate>> {
    let deadline = Instant::now() + timeout;
    let daemon = daemon()?;
    let events = daemon.browse(SERVICE).map_err(failed)?;
    let mut found: BTreeMap<String, Candidate> = BTreeMap::new();
    while let Ok(event) = events.recv_timeout(deadline.saturating_duration_since(Instant::now())) {
        match event {
            ServiceEvent::ServiceResolved(info) => {
                let Some(name) = instance(info.get_fullname()) else { continue };
                let Some(host) = info.get_addresses_v4().into_iter().min() else { continue };
                if info.get_port() != 0 && (found.len() < MAX_CANDIDATES || found.contains_key(name)) {
                    found.insert(name.to_string(), Candidate { name: name.to_string(), host, port: info.get_port() });
                }
            }
            ServiceEvent::ServiceRemoved(_, full_name) => {
                if let Some(name) = instance(&full_name) {
                    found.remove(name);
                }
            }
            _ => {}
        }
    }
    let _ = daemon.shutdown();
    Ok(found.into_values().collect())
}

/// `[{"name":"tw-…","host":"192.0.2.7","port":1}]`; no value needs escaping.
pub fn to_json(candidates: &[Candidate]) -> String {
    let items: Vec<String> = candidates
        .iter()
        .map(|c| format!("{{\"name\":\"{}\",\"host\":\"{}\",\"port\":{}}}", c.name, c.host, c.port))
        .collect();
    format!("[{}]", items.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_our_own_kind_of_name_is_reported() {
        assert_eq!(instance("tw-00112233aabbccdd._traceweave._tcp.local."), Some("tw-00112233aabbccdd"));
        for bad in [
            "Alice's phone._traceweave._tcp.local.",
            "tw-00112233aabbccd._traceweave._tcp.local.",
            "tw-00112233AABBCCDD._traceweave._tcp.local.",
            "tw-0011\"}],[{\"aabb._traceweave._tcp.local.",
            "tw-00112233aabbccdd._other._tcp.local.",
        ] {
            assert_eq!(instance(bad), None, "{bad}");
        }
    }

    #[test]
    fn json_has_the_documented_form() {
        assert_eq!(to_json(&[]), "[]");
        let one = Candidate { name: "tw-00112233aabbccdd".into(), host: Ipv4Addr::new(192, 0, 2, 7), port: 47912 };
        assert_eq!(
            to_json(&[one.clone(), one]),
            "[{\"name\":\"tw-00112233aabbccdd\",\"host\":\"192.0.2.7\",\"port\":47912},\
             {\"name\":\"tw-00112233aabbccdd\",\"host\":\"192.0.2.7\",\"port\":47912}]"
        );
    }
}
