use std::collections::HashSet;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LocalNetworkAddress {
    pub interface: String,
    pub ip: IpAddr,
}

/// Offline-detected local hostnames and routable LAN IP addresses (never loopback or link-local).
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct LocalNetworkInfo {
    pub hostnames: Vec<String>,
    pub ipv4_addresses: Vec<LocalNetworkAddress>,
    pub ipv6_addresses: Vec<LocalNetworkAddress>,
}

impl LocalNetworkInfo {
    /// Inspects local OS network interfaces and hostname completely offline (zero network traffic).
    pub fn detect() -> Self {
        let mut hostnames = Vec::new();
        if let Ok(os_name) = hostname::get() {
            let raw = os_name.to_string_lossy().trim().to_owned();
            if !raw.is_empty() && !raw.eq_ignore_ascii_case("localhost") {
                if raw.contains('.') {
                    hostnames.push(raw);
                } else {
                    hostnames.push(format!("{raw}.local"));
                    hostnames.push(raw);
                }
            }
        }

        let mut ipv4_addresses = Vec::new();
        let mut ipv6_addresses = Vec::new();
        let mut seen_ips = HashSet::new();

        if let Ok(interfaces) = local_ip_address::list_afinet_netifas() {
            for (iface, ip) in interfaces {
                if !is_usable_lan_ip(ip) || !seen_ips.insert(ip) {
                    continue;
                }
                match ip {
                    IpAddr::V4(_) => ipv4_addresses.push(LocalNetworkAddress {
                        interface: iface,
                        ip,
                    }),
                    IpAddr::V6(_) => ipv6_addresses.push(LocalNetworkAddress {
                        interface: iface,
                        ip,
                    }),
                }
            }
        }

        ipv4_addresses.sort_by(|a, b| {
            interface_priority(&a.interface, a.ip)
                .cmp(&interface_priority(&b.interface, b.ip))
                .then_with(|| a.interface.cmp(&b.interface))
                .then_with(|| a.ip.to_string().cmp(&b.ip.to_string()))
        });
        ipv6_addresses.sort_by(|a, b| {
            interface_priority(&a.interface, a.ip)
                .cmp(&interface_priority(&b.interface, b.ip))
                .then_with(|| a.interface.cmp(&b.interface))
                .then_with(|| a.ip.to_string().cmp(&b.ip.to_string()))
        });

        Self {
            hostnames,
            ipv4_addresses,
            ipv6_addresses,
        }
    }

    pub fn preferred_ipv4(&self) -> Option<String> {
        self.ipv4_addresses.first().map(|entry| entry.ip.to_string())
    }

    pub fn preferred_ipv6(&self) -> Option<String> {
        self.ipv6_addresses.first().map(|entry| entry.ip.to_string())
    }

    pub fn preferred_hostname(&self) -> Option<String> {
        self.hostnames.first().cloned()
    }

    /// Chooses the best reachable LAN address or hostname for client URLs & QR codes
    /// when `bind_host` is a wildcard (`0.0.0.0` or `::`) and `public_host` is unset.
    pub fn preferred_display_host(&self, prefer_ipv6: bool) -> Option<String> {
        if prefer_ipv6 {
            self.preferred_ipv6()
                .or_else(|| self.preferred_hostname())
                .or_else(|| self.preferred_ipv4())
        } else {
            self.preferred_ipv4()
                .or_else(|| self.preferred_hostname())
                .or_else(|| self.preferred_ipv6())
        }
    }

    /// Suggested `(bind_value, label)` presets for the Bind-Host input (wildcards + local LAN IPs).
    pub fn bind_host_candidates(&self) -> Vec<(String, String)> {
        let mut out = vec![
            ("0.0.0.0".to_owned(), "0.0.0.0".to_owned()),
            ("::".to_owned(), "::".to_owned()),
        ];
        for entry in &self.ipv4_addresses {
            let ip = entry.ip.to_string();
            let label = if entry.interface.is_empty() {
                ip.clone()
            } else {
                format!("{ip} ({})", entry.interface)
            };
            out.push((ip, label));
        }
        for entry in &self.ipv6_addresses {
            let ip = entry.ip.to_string();
            let label = if entry.interface.is_empty() {
                ip.clone()
            } else {
                format!("{ip} ({})", entry.interface)
            };
            out.push((ip, label));
        }
        out
    }

    /// Suggested `(host_value, label)` presets for the Public / URL Host input (hostnames + local LAN IPs).
    pub fn public_host_candidates(&self) -> Vec<(String, String)> {
        let mut out = Vec::new();
        for host in &self.hostnames {
            out.push((host.clone(), host.clone()));
        }
        for entry in &self.ipv4_addresses {
            let ip = entry.ip.to_string();
            let label = if entry.interface.is_empty() {
                ip.clone()
            } else {
                format!("{ip} ({})", entry.interface)
            };
            out.push((ip, label));
        }
        for entry in &self.ipv6_addresses {
            let ip = entry.ip.to_string();
            let label = if entry.interface.is_empty() {
                ip.clone()
            } else {
                format!("{ip} ({})", entry.interface)
            };
            out.push((ip, label));
        }
        out
    }
}

/// Returns true for usable LAN/routable IP addresses (excludes loopback, unspecified, and link-local).
pub fn is_usable_lan_ip(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v4) => is_usable_lan_ipv4(v4),
        IpAddr::V6(v6) => is_usable_lan_ipv6(v6),
    }
}

fn is_usable_lan_ipv4(v4: Ipv4Addr) -> bool {
    !v4.is_loopback() && !v4.is_unspecified() && !v4.is_link_local() && !v4.is_broadcast() && !v4.is_multicast()
}

fn is_usable_lan_ipv6(v6: Ipv6Addr) -> bool {
    if v6.is_loopback() || v6.is_unspecified() || v6.is_multicast() {
        return false;
    }
    // Exclude fe80::/10 link-local IPv6 because browsers cannot navigate to scoped link-local URLs.
    let seg0 = v6.segments()[0];
    (seg0 & 0xffc0) != 0xfe80
}

fn interface_priority(iface: &str, ip: IpAddr) -> u8 {
    let lower = iface.to_ascii_lowercase();
    let is_virtual = lower.starts_with("docker")
        || lower.starts_with("br-")
        || lower.starts_with("veth")
        || lower.starts_with("virbr")
        || lower.starts_with("vmnet")
        || lower.starts_with("vbox")
        || lower.starts_with("zt")
        || lower.starts_with("wg")
        || lower.starts_with("tailscale")
        || lower.starts_with("tun");
    let is_private_v4 = matches!(ip, IpAddr::V4(v4) if v4.is_private());

    match (is_virtual, is_private_v4) {
        (false, true) => 0,
        (false, false) => 1,
        (true, true) => 2,
        (true, false) => 3,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn filters_out_loopback_unspecified_and_link_local_addresses() {
        assert!(!is_usable_lan_ip(IpAddr::V4(Ipv4Addr::LOCALHOST)));
        assert!(!is_usable_lan_ip(IpAddr::V4(Ipv4Addr::UNSPECIFIED)));
        assert!(!is_usable_lan_ip(IpAddr::V4(Ipv4Addr::new(169, 254, 1, 5))));
        assert!(is_usable_lan_ip(IpAddr::V4(Ipv4Addr::new(192, 168, 178, 42))));
        assert!(is_usable_lan_ip(IpAddr::V4(Ipv4Addr::new(10, 0, 0, 12))));

        assert!(!is_usable_lan_ip(IpAddr::V6(Ipv6Addr::LOCALHOST)));
        assert!(!is_usable_lan_ip(IpAddr::V6(Ipv6Addr::UNSPECIFIED)));
        assert!(!is_usable_lan_ip("fe80::1".parse().unwrap()));
        assert!(is_usable_lan_ip("fd00::42".parse().unwrap()));
        assert!(is_usable_lan_ip("2001:db8::10".parse().unwrap()));
    }

    #[test]
    fn preferred_display_host_uses_lan_ip_and_hostname_instead_of_loopback() {
        let info = LocalNetworkInfo {
            hostnames: vec!["regie-pc.local".to_owned(), "regie-pc".to_owned()],
            ipv4_addresses: vec![LocalNetworkAddress {
                interface: "wlan0".to_owned(),
                ip: IpAddr::V4(Ipv4Addr::new(192, 168, 1, 25)),
            }],
            ipv6_addresses: vec![LocalNetworkAddress {
                interface: "wlan0".to_owned(),
                ip: "fd12::25".parse().unwrap(),
            }],
        };

        assert_eq!(
            info.preferred_display_host(false).as_deref(),
            Some("192.168.1.25")
        );
        assert_eq!(info.preferred_display_host(true).as_deref(), Some("fd12::25"));

        // Bind presets must NOT include 127.0.0.1 or ::1.
        let bind_values: Vec<String> = info
            .bind_host_candidates()
            .into_iter()
            .map(|(v, _)| v)
            .collect();
        assert!(!bind_values.iter().any(|v| v == "127.0.0.1" || v == "::1"));
        assert!(bind_values.contains(&"0.0.0.0".to_owned()));
        assert!(bind_values.contains(&"192.168.1.25".to_owned()));
    }
}
