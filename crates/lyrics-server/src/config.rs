use std::net::{IpAddr, Ipv6Addr};

use lyrics_core::data::server::{DEFAULT_BIND_HOST, DEFAULT_SERVER_PORT};
use serde::{Deserialize, Serialize};

use crate::error::ServerError;
use crate::network::LocalNetworkInfo;

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(default)]
pub struct ServerConfig {
    pub bind_host: String,
    pub port: u16,
    pub public_host: Option<String>,
    /// When enabled, `/audience` and `/ws/audience` require login with an `Audience` or `Regie` account.
    pub require_audience_pin: bool,
    /// When enabled, `/projector` and `/ws/projector` require login with a `Projector` or `Regie` account.
    pub require_projector_pin: bool,
    /// Optional global maximum number of concurrent `/audience` WebSocket connections.
    pub audience_max_slots: Option<usize>,
    /// Optional informational notice about the strictly necessary technical session cookie on login pages.
    pub show_cookie_notice: bool,
    /// Optional custom cookie notice text configured by Regie (when empty, uses default notice).
    pub cookie_notice_text: Option<String>,
}

impl Default for ServerConfig {
    fn default() -> Self {
        Self {
            bind_host: DEFAULT_BIND_HOST.to_owned(),
            port: DEFAULT_SERVER_PORT,
            public_host: None,
            require_audience_pin: false,
            require_projector_pin: false,
            audience_max_slots: None,
            show_cookie_notice: false,
            cookie_notice_text: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientUrls {
    pub base: String,
    pub projector: String,
    pub audience: String,
    pub musician: String,
    pub prompter: String,
    pub stream: String,
    pub stream_transparent: String,
}

impl ServerConfig {
    pub fn validate(&self) -> Result<(), ServerError> {
        let host = strip_brackets(self.bind_host.trim());
        if host.is_empty() {
            return Err(ServerError::EmptyBindHost);
        }
        if host.chars().any(char::is_whitespace) || host.contains('/') || host.contains('?') {
            return Err(ServerError::InvalidHost(self.bind_host.clone()));
        }
        if self.port == 0 {
            return Err(ServerError::InvalidPort);
        }
        if let Some(public) = self.public_host.as_deref().map(str::trim) {
            if !public.is_empty()
                && (public.chars().any(char::is_whitespace)
                    || public.contains('/')
                    || public.contains('?'))
            {
                return Err(ServerError::InvalidHost(public.to_owned()));
            }
        }
        Ok(())
    }

    /// Returns the bind host stripped of optional IPv6 brackets, ready for `lookup_host((host, port))`.
    pub fn normalized_bind_host(&self) -> String {
        strip_brackets(self.bind_host.trim()).to_owned()
    }

    /// Resolves the host shown in client URLs using detected LAN IPs/hostnames when `bind_host`
    /// is a wildcard (`0.0.0.0` or `::`), avoiding useless `0.0.0.0` / `127.0.0.1` links.
    pub fn display_host_with_network(&self, net: &LocalNetworkInfo) -> String {
        if let Some(public) = self
            .public_host
            .as_deref()
            .map(str::trim)
            .filter(|host| !host.is_empty())
        {
            return strip_brackets(public).to_owned();
        }
        let bind = strip_brackets(self.bind_host.trim());
        match bind {
            "" | "0.0.0.0" => net
                .preferred_display_host(false)
                .unwrap_or_else(|| "localhost".to_owned()),
            "::" | "0:0:0:0:0:0:0:0" => net
                .preferred_display_host(true)
                .unwrap_or_else(|| "::1".to_owned()),
            other => other.to_owned(),
        }
    }

    /// Resolves the host shown in client URLs, falling back to detected LAN address/hostname or loopback.
    pub fn display_host(&self) -> String {
        self.display_host_with_network(&LocalNetworkInfo::default())
    }

    pub fn client_urls(&self) -> ClientUrls {
        self.client_urls_with_network(&LocalNetworkInfo::default())
    }

    pub fn client_urls_with_network(&self, net: &LocalNetworkInfo) -> ClientUrls {
        let host = self.display_host_with_network(net);
        let base = format_base_url(&host, self.port);
        ClientUrls {
            projector: format!("{base}/projector"),
            audience: format!("{base}/audience"),
            musician: format!("{base}/musician"),
            prompter: format!("{base}/prompter"),
            stream: format!("{base}/stream"),
            stream_transparent: format!("{base}/stream?transparent=1"),
            base,
        }
    }
}

/// Formats a host + port into an HTTP base URL, wrapping IPv6 literals in `[...]`.
pub fn format_base_url(host: &str, port: u16) -> String {
    let formatted_host = format_host_for_url(host);
    format!("http://{formatted_host}:{port}")
}

/// Wraps IPv6 literals in square brackets (`[::1]`), while leaving IPv4 addresses and hostnames bare.
pub fn format_host_for_url(host: &str) -> String {
    let clean = strip_brackets(host.trim());
    if clean.parse::<Ipv6Addr>().is_ok() || is_scoped_ipv6(clean) {
        format!("[{clean}]")
    } else if clean.parse::<IpAddr>().is_ok() {
        clean.to_owned()
    } else {
        clean.to_owned()
    }
}

fn strip_brackets(host: &str) -> &str {
    host.strip_prefix('[')
        .and_then(|s| s.strip_suffix(']'))
        .unwrap_or(host)
}

fn is_scoped_ipv6(host: &str) -> bool {
    if let Some((addr, _zone)) = host.split_once('%') {
        addr.parse::<Ipv6Addr>().is_ok()
    } else {
        false
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_ipv4_ipv6_and_hostname_urls_correctly() {
        let ipv4 = ServerConfig {
            bind_host: "127.0.0.1".to_owned(),
            port: 8080,
            ..ServerConfig::default()
        };
        assert_eq!(
            ipv4.client_urls().projector,
            "http://127.0.0.1:8080/projector"
        );
        assert_eq!(ipv4.client_urls().audience, "http://127.0.0.1:8080/audience");

        let ipv6 = ServerConfig {
            bind_host: "::1".to_owned(),
            port: 8080,
            ..ServerConfig::default()
        };
        assert_eq!(
            ipv6.client_urls().projector,
            "http://[::1]:8080/projector"
        );
        assert_eq!(ipv6.client_urls().audience, "http://[::1]:8080/audience");
        assert_eq!(
            ipv6.client_urls().stream_transparent,
            "http://[::1]:8080/stream?transparent=1"
        );

        let ipv6_full = ServerConfig {
            bind_host: "[2001:db8::42]".to_owned(),
            port: 9090,
            ..ServerConfig::default()
        };
        assert_eq!(ipv6_full.normalized_bind_host(), "2001:db8::42");
        assert_eq!(
            ipv6_full.client_urls().musician,
            "http://[2001:db8::42]:9090/musician"
        );

        let hostname = ServerConfig {
            bind_host: "0.0.0.0".to_owned(),
            port: 8443,
            public_host: Some("regie.local".to_owned()),
            require_audience_pin: true,
            require_projector_pin: true,
            audience_max_slots: Some(50),
            show_cookie_notice: true,
            cookie_notice_text: Some("Custom notice".to_owned()),
        };
        assert_eq!(
            hostname.client_urls().projector,
            "http://regie.local:8443/projector"
        );
        assert_eq!(
            hostname.client_urls().prompter,
            "http://regie.local:8443/prompter"
        );
        assert!(hostname.require_audience_pin);
        assert!(hostname.require_projector_pin);
        assert_eq!(hostname.audience_max_slots, Some(50));
        assert!(hostname.show_cookie_notice);
    }

    #[test]
    fn wildcard_bind_hosts_resolve_to_detected_lan_ip_or_hostname_in_urls() {
        let net = LocalNetworkInfo {
            hostnames: vec!["stage.local".to_owned()],
            ipv4_addresses: vec![crate::network::LocalNetworkAddress {
                interface: "eth0".to_owned(),
                ip: IpAddr::V4(std::net::Ipv4Addr::new(192, 168, 10, 50)),
            }],
            ipv6_addresses: vec![crate::network::LocalNetworkAddress {
                interface: "eth0".to_owned(),
                ip: "fd00::50".parse().unwrap(),
            }],
        };

        let v4_any = ServerConfig {
            bind_host: "0.0.0.0".to_owned(),
            port: 8080,
            ..ServerConfig::default()
        };
        assert_eq!(
            v4_any.client_urls_with_network(&net).base,
            "http://192.168.10.50:8080"
        );
        assert_eq!(v4_any.client_urls().base, "http://localhost:8080");

        let v6_any = ServerConfig {
            bind_host: "::".to_owned(),
            port: 8080,
            ..ServerConfig::default()
        };
        assert_eq!(
            v6_any.client_urls_with_network(&net).base,
            "http://[fd00::50]:8080"
        );
        assert_eq!(v6_any.client_urls().base, "http://[::1]:8080");
    }

    #[test]
    fn validates_server_config_inputs() {
        assert!(ServerConfig::default().validate().is_ok());

        let empty_host = ServerConfig {
            bind_host: "   ".to_owned(),
            ..ServerConfig::default()
        };
        assert!(matches!(empty_host.validate(), Err(ServerError::EmptyBindHost)));

        let zero_port = ServerConfig {
            port: 0,
            ..ServerConfig::default()
        };
        assert!(matches!(zero_port.validate(), Err(ServerError::InvalidPort)));

        let bad_host = ServerConfig {
            bind_host: "http://localhost".to_owned(),
            ..ServerConfig::default()
        };
        assert!(matches!(bad_host.validate(), Err(ServerError::InvalidHost(_))));
    }
}
