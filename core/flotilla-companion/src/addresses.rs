//! Where a phone can reach this machine, and the Bonjour announcement.

use std::collections::HashMap;
use std::net::IpAddr;

use flotilla_core::runtime::{CommandSpec, locate_executable, run_command};
use mdns_sd::{ServiceDaemon, ServiceInfo};
use serde::Serialize;
use serde_json::Value;

const SERVICE: &str = "_flotilla-comp._tcp.local.";

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum Path {
    Lan,
    Tailscale,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct Candidate {
    pub kind: &'static str,
    pub host: String,
    pub port: u16,
}

fn classify(interface: &str, address: IpAddr) -> Option<Path> {
    // Container and VM bridges are only reachable from this machine.
    if ["docker", "br-", "veth", "virbr", "podman", "lxc", "cni"].iter().any(|prefix| interface.starts_with(prefix)) {
        return None;
    }
    match address {
        IpAddr::V4(v4) if v4.is_loopback() || v4.is_link_local() => None,
        // 100.64.0.0/10 is carrier-grade NAT space, which Tailscale uses.
        IpAddr::V4(v4) if v4.octets()[0] == 100 && (64..128).contains(&v4.octets()[1]) => Some(Path::Tailscale),
        IpAddr::V4(_) => Some(Path::Lan),
        // Other IPv6 addresses need a scope id a QR code can't carry.
        IpAddr::V6(v6) => (v6.segments()[..3] == [0xfd7a, 0x115c, 0xa1e0]).then_some(Path::Tailscale),
    }
}

/// LAN first, then Tailscale; IPv4 before IPv6.
pub fn current() -> Vec<(Path, IpAddr)> {
    let mut addresses: Vec<_> = if_addrs::get_if_addrs()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|interface| Some((classify(&interface.name, interface.ip())?, interface.ip())))
        .collect();
    addresses.sort();
    addresses.dedup();
    addresses
}

/// The MagicDNS name. A stopped Tailscale still reports one, which would send
/// the phone down a path that can't work.
pub fn tailscale_name() -> Option<String> {
    let output = run_command(
        CommandSpec {
            executable: locate_executable("tailscale".into(), None, None, vec![])?,
            arguments: vec!["status".into(), "--json".into()],
            working_directory: None,
            environment_overrides: HashMap::new(),
            removed_environment_keys: vec![],
            stdin: None,
            timeout_ms: Some(3_000),
        },
        None,
    )
    .ok()?;
    let status: Value = serde_json::from_str(&output.stdout).ok()?;
    let name = status["Self"]["DNSName"].as_str()?.trim_end_matches('.');
    (status["BackendState"] == "Running" && !name.is_empty()).then(|| name.into())
}

pub fn machine_name() -> String {
    let mut buffer = [0u8; 256];
    let ok = unsafe { libc::gethostname(buffer.as_mut_ptr().cast(), buffer.len() - 1) } == 0;
    let end = buffer.iter().position(|byte| *byte == 0).unwrap_or(0);
    let name = String::from_utf8_lossy(&buffer[..end]);
    let name = name.split('.').next().unwrap_or("").trim();
    if ok && !name.is_empty() { name.into() } else { "Linux".into() }
}

/// Our own `.local` name. The system's belongs to Avahi, when that runs.
pub fn bonjour_host(name: &str, mac_id: &str) -> String {
    let name: String = name.to_lowercase().chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '-' }).take(40).collect();
    format!("{}-{}.local", name.trim_matches('-'), mac_id[..4.min(mac_id.len())].to_lowercase())
}

/// Announced until dropped.
pub struct Announcement(ServiceDaemon);

impl Announcement {
    pub fn new(name: &str, mac_id: &str, port: u16) -> Option<Self> {
        let properties = [("macID", mac_id.to_owned()), ("v", crate::PROTOCOL_VERSION.to_string())];
        let host = format!("{}.", bonjour_host(name, mac_id));
        let service = ServiceInfo::new(SERVICE, name, &host, "", port, &properties[..]).ok()?.enable_addr_auto();
        let daemon = ServiceDaemon::new().ok()?;
        daemon.register(service).ok()?;
        Some(Self(daemon))
    }
}

impl Drop for Announcement {
    fn drop(&mut self) {
        let _ = self.0.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_are_sorted_into_paths() {
        let path = |interface: &str, address: &str| classify(interface, address.parse().unwrap());
        assert_eq!(path("wlan0", "192.168.1.20"), Some(Path::Lan));
        assert_eq!(path("tailscale0", "100.101.5.3"), Some(Path::Tailscale));
        assert_eq!(path("tailscale0", "fd7a:115c:a1e0::1"), Some(Path::Tailscale));
        for (interface, address) in
            [("lo", "127.0.0.1"), ("eth0", "169.254.1.1"), ("eth0", "fe80::1"), ("eth0", "2001:db8::1"), ("docker0", "172.17.0.1")]
        {
            assert_eq!(path(interface, address), None, "{address}");
        }
        assert_eq!(bonjour_host("Niko's PC", "AB12-"), "niko-s-pc-ab12.local");
    }
}
