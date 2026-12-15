//! Network subnet port scanner for discovering Android TV ADB endpoints.

use anyhow::Result;
use log::info;
use std::net::{IpAddr, Ipv4Addr, SocketAddr, TcpStream};
use std::process::Command;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc;
use std::thread;
use std::time::Duration;

const SCAN_WORKERS: usize = 16;
const PROBE_TIMEOUT: Duration = Duration::from_millis(250);
const NEARBY_PROBE_LIMIT: usize = 32;
const TUNNEL_PREFIXES: [&str; 8] = [
    "tailscale",
    "tun",
    "tap",
    "wg",
    "docker",
    "br-",
    "veth",
    "virbr",
];

/// Local network scanner for finding open ADB ports.
pub struct Scanner;

impl Scanner {
    /// Probes a single IP and port with a short timeout.
    #[must_use]
    pub fn probe_tcp_port(ip: &str, port: u16, timeout: Duration) -> bool {
        let Ok(ip_addr) = ip.parse::<IpAddr>() else {
            return false;
        };
        let socket_addr = SocketAddr::new(ip_addr, port);
        TcpStream::connect_timeout(&socket_addr, timeout).is_ok()
    }

    /// Auto-detects the local IPv4 address and /24 subnet base (e.g. "192.168.1").
    #[must_use]
    pub fn detect_local_subnet_base() -> Option<(String, Ipv4Addr)> {
        if let Some(res) = detect_via_ip_command() {
            return Some(res);
        }
        detect_via_udp_probe()
    }

    /// Probes the closest `±16` neighbors around `prev_ip` in outward order.
    #[must_use]
    pub fn scan_nearby_for_adb(
        port: u16,
        subnet_override: Option<&str>,
        prev_ip: Option<&str>,
    ) -> Option<String> {
        scan_first_with_limit(port, subnet_override, prev_ip, Some(NEARBY_PROBE_LIMIT))
    }

    /// Scans a /24 subnet outward from `prev_ip`, stopping at the first open ADB port.
    #[must_use]
    pub fn scan_first_adb(
        port: u16,
        subnet_override: Option<&str>,
        prev_ip: Option<&str>,
    ) -> Option<String> {
        scan_first_with_limit(port, subnet_override, prev_ip, None)
    }

    /// Scans a /24 subnet for open ADB ports (default 5555).
    ///
    /// # Errors
    /// Returns an error if scanning threads fail.
    pub fn scan_subnet_for_adb(
        port: u16,
        subnet_override: Option<&str>,
        quick_check_ip: Option<&str>,
    ) -> Result<Vec<String>> {
        if let Some(ip) = quick_check_ip
            && !ip.is_empty()
            && ip != "auto"
            && Self::probe_tcp_port(ip, port, Duration::from_millis(1000))
        {
            info!("Target IP {ip}:{port} responded immediately!");
            return Ok(vec![ip.to_string()]);
        }

        let (subnet_base, my_ip) = resolve_subnet_range(subnet_override, quick_check_ip);
        info!("Scanning subnet {subnet_base}.1-254 on port {port}...");

        let candidate_ips = generate_candidate_ips(&subnet_base, my_ip, quick_check_ip);
        let discovered = probe_ips_multithreaded(&candidate_ips, port);
        Ok(discovered)
    }
}

fn scan_first_with_limit(
    port: u16,
    subnet_override: Option<&str>,
    prev_ip: Option<&str>,
    limit: Option<usize>,
) -> Option<String> {
    let (subnet_base, my_ip) = resolve_subnet_range(subnet_override, prev_ip);
    if limit.is_none() {
        info!("Scanning subnet {subnet_base}.1-254 outward on port {port}...");
    }
    let candidates = generate_candidate_ips(&subnet_base, my_ip, prev_ip);
    let slice = match limit {
        Some(n) => &candidates[..candidates.len().min(n)],
        None => &candidates,
    };
    let found = probe_first_open(slice, port);
    if let Some(ref ip) = found {
        info!("Discovered device with ADB port {port} open at {ip}");
    }
    found
}

/// Orders host octets `1..=254` outward from `center` (`c-1, c+1, c-2, c+2, ...`).
#[must_use]
pub fn ordered_host_octets(center: Option<u8>) -> Vec<u8> {
    let Some(origin) = center.filter(|&o| (1..=254).contains(&o)) else {
        return (1_u8..=254).collect();
    };
    let mut octets = Vec::with_capacity(253);
    for delta in 1_u8..=254 {
        let low = origin.checked_sub(delta).filter(|&o| o >= 1);
        let high = origin.checked_add(delta).filter(|&o| o <= 254);
        if low.is_none() && high.is_none() {
            break;
        }
        if let Some(o) = low {
            octets.push(o);
        }
        if let Some(o) = high {
            octets.push(o);
        }
    }
    octets
}

fn last_octet_for_base(ip_str: &str, subnet_base: &str) -> Option<u8> {
    let parsed: Ipv4Addr = ip_str.trim().parse().ok()?;
    let [a, b, c, d] = parsed.octets();
    (format!("{a}.{b}.{c}") == subnet_base).then_some(d)
}

/// Parses the output of `ip -4 -o addr show scope global`, preferring physical LAN over Tailscale/CGNAT.
fn detect_via_ip_command() -> Option<(String, Ipv4Addr)> {
    let output = Command::new("ip")
        .args(["-4", "-o", "addr", "show", "scope", "global"])
        .output()
        .ok()?;

    if !output.status.success() {
        return None;
    }

    let stdout = String::from_utf8_lossy(&output.stdout);
    select_best_ip_line(&stdout)
}

/// Selects the highest-priority physical LAN IPv4 interface from `ip -4 -o addr` output.
fn select_best_ip_line(stdout: &str) -> Option<(String, Ipv4Addr)> {
    stdout
        .lines()
        .filter_map(parse_ip_line_ranked)
        .filter(|(rank, _, _)| *rank < 2)
        .min_by_key(|(rank, _, _)| *rank)
        .map(|(_, base, ip)| (base, ip))
}

/// Parses a single line from `ip -4 -o addr` and returns `(priority_rank, subnet_base, ipv4)`.
/// Lower rank is preferred: RFC1918 physical LAN (0) < public/other (1) < Tailscale CGNAT/tunnel (2).
fn parse_ip_line_ranked(line: &str) -> Option<(u8, String, Ipv4Addr)> {
    let mut parts = line.split_whitespace();
    let _index = parts.next()?;
    let iface = parts.next()?.split('@').next().unwrap_or("");
    parts.position(|p| p == "inet")?;
    let cidr = parts.next()?;
    let (ip_str, _) = cidr.split_once('/')?;
    let ipv4 = ip_str.parse::<Ipv4Addr>().ok()?;

    if ipv4.is_loopback() || ipv4.is_link_local() {
        return None;
    }

    let rank = interface_priority_rank(iface, ipv4);
    let [a, b, c, _] = ipv4.octets();
    Some((rank, format!("{a}.{b}.{c}"), ipv4))
}

fn is_cgnat(ip: Ipv4Addr) -> bool {
    let [a, b, ..] = ip.octets();
    a == 100 && (64..=127).contains(&b)
}

/// Assigns selection priority so Tailscale/tunnel/docker interfaces never shadow LAN interfaces.
fn interface_priority_rank(iface: &str, ip: Ipv4Addr) -> u8 {
    let lower = iface.to_lowercase();
    let is_tunnel = TUNNEL_PREFIXES.iter().any(|p| lower.starts_with(p));
    if is_tunnel || is_cgnat(ip) {
        2
    } else {
        u8::from(!ip.is_private())
    }
}

/// Fallback detection by connecting a dummy UDP socket towards public DNS.
fn detect_via_udp_probe() -> Option<(String, Ipv4Addr)> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("1.1.1.1:80").ok()?;
    let IpAddr::V4(ipv4) = socket.local_addr().ok()?.ip() else {
        return None;
    };
    if ipv4.is_loopback() || ipv4.is_link_local() || is_cgnat(ipv4) {
        return None;
    }
    let [a, b, c, _] = ipv4.octets();
    Some((format!("{a}.{b}.{c}"), ipv4))
}

/// Resolves the subnet base string and own IP address.
fn resolve_subnet_range(
    subnet_override: Option<&str>,
    quick_check_ip: Option<&str>,
) -> (String, Option<Ipv4Addr>) {
    if let Some(cidr) = subnet_override {
        let base = cidr
            .split_once('/')
            .and_then(|(ip, _)| subnet_base_from_ip(ip))
            .unwrap_or_else(|| "192.168.1".to_string());
        return (base, None);
    }
    if let Some((base, ip)) = Scanner::detect_local_subnet_base() {
        return (base, Some(ip));
    }
    if let Some(base) = quick_check_ip
        .filter(|ip| *ip != "auto")
        .and_then(subnet_base_from_ip)
    {
        return (base, None);
    }
    info!("Could not detect local subnet, defaulting to 192.168.1.0/24");
    ("192.168.1".to_string(), None)
}

/// Extracts `a.b.c` from an IPv4 string.
fn subnet_base_from_ip(ip: &str) -> Option<String> {
    let parsed: Ipv4Addr = ip.trim().parse().ok()?;
    let [a, b, c, _] = parsed.octets();
    Some(format!("{a}.{b}.{c}"))
}

/// Generates outward-ordered candidate IPs for a /24 subnet, skipping self.
fn generate_candidate_ips(
    subnet_base: &str,
    my_ip: Option<Ipv4Addr>,
    center_ip: Option<&str>,
) -> Vec<String> {
    let my_octet = my_ip.and_then(|ip| {
        let [a, b, c, d] = ip.octets();
        (format!("{a}.{b}.{c}") == subnet_base).then_some(d)
    });
    let origin = center_ip
        .and_then(|ip| last_octet_for_base(ip, subnet_base))
        .or(my_octet);

    ordered_host_octets(origin)
        .into_iter()
        .filter(|&o| Some(o) != my_octet)
        .map(|o| format!("{subnet_base}.{o}"))
        .collect()
}

fn probe_worker(
    candidate_ips: &[String],
    port: u16,
    next_idx: &AtomicUsize,
    shared: (&AtomicBool, &mpsc::Sender<String>),
) {
    let (found, tx) = shared;
    while !found.load(Ordering::Relaxed) {
        let idx = next_idx.fetch_add(1, Ordering::Relaxed);
        let Some(ip) = candidate_ips.get(idx) else {
            return;
        };
        if Scanner::probe_tcp_port(ip, port, PROBE_TIMEOUT) {
            found.store(true, Ordering::Relaxed);
            let _ = tx.send(ip.clone());
            return;
        }
    }
}

fn probe_first_open(candidate_ips: &[String], port: u16) -> Option<String> {
    if candidate_ips.is_empty() {
        return None;
    }
    let next_idx = AtomicUsize::new(0);
    let found = AtomicBool::new(false);
    let (tx, rx) = mpsc::channel();
    let workers = SCAN_WORKERS.min(candidate_ips.len());

    thread::scope(|s| {
        for _ in 0..workers {
            let tx = tx.clone();
            let next_idx = &next_idx;
            let found = &found;
            s.spawn(move || probe_worker(candidate_ips, port, next_idx, (found, &tx)));
        }
    });
    drop(tx);
    rx.recv().ok()
}

/// Multithreaded TCP port probe across candidate IPs.
fn probe_ips_multithreaded(candidate_ips: &[String], port: u16) -> Vec<String> {
    let (tx, rx) = mpsc::channel();
    let chunk_size = candidate_ips.len().div_ceil(SCAN_WORKERS).max(1);

    thread::scope(|s| {
        for chunk in candidate_ips.chunks(chunk_size) {
            let tx = tx.clone();
            s.spawn(move || {
                for ip in chunk {
                    if Scanner::probe_tcp_port(ip, port, PROBE_TIMEOUT) {
                        let _ = tx.send(ip.clone());
                    }
                }
            });
        }
    });
    drop(tx);

    let mut discovered: Vec<String> = rx
        .iter()
        .inspect(|ip| info!("Discovered device with ADB port {port} open at {ip}"))
        .collect();
    discovered.sort();
    discovered
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_select_best_ip_line_prefers_lan_over_tailscale() {
        let output = "\
2: tailscale0    inet 100.65.191.50/32 scope global tailscale0
3: wlan0         inet 192.168.1.14/24 brd 192.168.1.255 scope global dynamic wlan0";
        let picked = select_best_ip_line(output);
        assert_eq!(
            picked,
            Some(("192.168.1".into(), Ipv4Addr::new(192, 168, 1, 14)))
        );
    }

    #[test]
    fn test_select_best_ip_line_skips_cgnat_even_on_eth() {
        let output = "\
2: tun0    inet 100.80.1.2/32 scope global tun0
3: eth0    inet 10.0.0.42/24 brd 10.0.0.255 scope global eth0";
        let picked = select_best_ip_line(output);
        assert_eq!(picked, Some(("10.0.0".into(), Ipv4Addr::new(10, 0, 0, 42))));
    }

    #[test]
    fn test_select_best_ip_line_skips_when_only_tailscale_is_up() {
        let output = "2: tailscale0    inet 100.65.191.86/32 scope global tailscale0";
        assert_eq!(select_best_ip_line(output), None);
    }

    #[test]
    fn test_ordered_host_octets_outward_from_38() {
        let octets = ordered_host_octets(Some(38));
        assert_eq!(&octets[..10], &[37, 39, 36, 40, 35, 41, 34, 42, 33, 43]);
        assert_eq!(octets.len(), 253);
        assert!(!octets.contains(&38));
    }

    #[test]
    fn test_generate_candidate_ips_outward_skips_self() {
        let ips = generate_candidate_ips(
            "192.168.1",
            Some(Ipv4Addr::new(192, 168, 1, 33)),
            Some("192.168.1.38"),
        );
        let expected: Vec<String> = [37, 39, 36, 40, 35, 41, 34, 42, 43]
            .into_iter()
            .map(|o| format!("192.168.1.{o}"))
            .collect();
        assert_eq!(&ips[..9], expected.as_slice());
        assert!(!ips.contains(&"192.168.1.33".to_string()));
    }
}
