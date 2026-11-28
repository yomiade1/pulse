//! Network adapter classification and totals (B18). Virtual adapters (Hyper-V and WSL switches, VPN and
//! tunnel interfaces, virtual machine host adapters) carry traffic that a physical adapter also counts, so
//! they are reported per adapter but excluded from the machine totals.

use crate::accounting;
use crate::model::{Adapter, Metric};
use std::collections::HashMap;

/// IANA interface types (ifType) the classification uses.
pub mod if_type {
    pub const ETHERNET: u32 = 6;
    pub const PPP: u32 = 23;
    pub const SOFTWARE_LOOPBACK: u32 = 24;
    pub const PROP_VIRTUAL: u32 = 53;
    pub const IEEE80211: u32 = 71;
    pub const TUNNEL: u32 = 131;
    pub const IEEE1394: u32 = 144;
    pub const WWANPP: u32 = 243;
    pub const WWANPP2: u32 = 244;
}

const VIRTUAL_NAMES: [&str; 17] = [
    "hyper-v",
    "vethernet",
    "wsl",
    "virtualbox",
    "vmware",
    "vpn",
    "tap-windows",
    "tap adapter",
    "wireguard",
    "wintun",
    "openvpn",
    "tailscale",
    "zerotier",
    "npcap",
    "loopback",
    "docker",
    "teredo",
];

/// One adapter as read from the operating system.
#[derive(Clone, Debug, PartialEq)]
pub struct AdapterReading {
    pub id: String,
    pub name: String,
    pub description: String,
    pub if_type: u32,
    pub hardware: Option<bool>,
    pub rx: u64,
    pub tx: u64,
}

/// "physical", "virtual" or "loopback".
pub fn classify(a: &AdapterReading) -> &'static str {
    if a.if_type == if_type::SOFTWARE_LOOPBACK {
        return "loopback";
    }
    let text = format!("{} {}", a.name, a.description).to_lowercase();
    if matches!(
        a.if_type,
        if_type::PROP_VIRTUAL | if_type::TUNNEL | if_type::PPP
    ) || VIRTUAL_NAMES.iter().any(|n| text.contains(n))
        || a.hardware == Some(false)
    {
        return "virtual";
    }
    "physical"
}

/// Totals over the included adapters, with per-adapter rates. Keeps the previous counters between calls.
#[derive(Default)]
pub struct NetworkTotals {
    previous: HashMap<String, (u64, u64)>,
}

pub struct NetworkSample {
    pub download: Metric,
    pub upload: Metric,
    pub adapters: Vec<Adapter>,
}

impl NetworkTotals {
    pub fn sample(&mut self, readings: &[AdapterReading], elapsed: f64) -> NetworkSample {
        let kinds: Vec<&str> = readings.iter().map(classify).collect();
        let any_physical = kinds.contains(&"physical");
        // With no physical adapter up (for example only a VPN), count the virtual ones rather than report nothing.
        let include = |kind: &str| kind != "loopback" && (kind == "physical" || !any_physical);
        let mut rx_total = 0.0;
        let mut tx_total = 0.0;
        let (mut included, mut measured) = (0, 0);
        let mut adapters = Vec::with_capacity(readings.len());
        let mut next = HashMap::new();
        for (a, kind) in readings.iter().zip(&kinds) {
            next.insert(a.id.clone(), (a.rx, a.tx));
            let rates = self.previous.get(&a.id).and_then(|(prx, ptx)| {
                Some((
                    accounting::rate_u64(*prx, a.rx, elapsed)?,
                    accounting::rate_u64(*ptx, a.tx, elapsed)?,
                ))
            });
            let counted = include(kind);
            if counted {
                included += 1;
                if let Some((r, t)) = rates {
                    rx_total += r;
                    tx_total += t;
                    measured += 1;
                }
            }
            if *kind != "loopback" {
                adapters.push(Adapter {
                    name: crate::text::name(&a.name),
                    description: crate::text::name(&a.description),
                    kind: (*kind).into(),
                    included: counted,
                    download: rates.map(|r| r.0),
                    upload: rates.map(|r| r.1),
                });
            }
        }
        self.previous = next;
        let ready = measured > 0;
        let status = if !ready {
            "warming up"
        } else if measured == included {
            "available"
        } else {
            "partial coverage"
        };
        let source = if any_physical {
            "active physical interfaces (virtual adapters excluded)"
        } else {
            "active virtual interfaces (no physical adapter up)"
        };
        NetworkSample {
            download: Metric::new(ready.then_some(rx_total), "B/s", source, status),
            upload: Metric::new(ready.then_some(tx_total), "B/s", source, status),
            adapters,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn adapter(
        id: &str,
        name: &str,
        kind: u32,
        hardware: Option<bool>,
        rx: u64,
        tx: u64,
    ) -> AdapterReading {
        AdapterReading {
            id: id.into(),
            name: name.into(),
            description: name.into(),
            if_type: kind,
            hardware,
            rx,
            tx,
        }
    }

    #[test]
    fn classification() {
        assert_eq!(
            classify(&adapter(
                "1",
                "Ethernet",
                if_type::ETHERNET,
                Some(true),
                0,
                0
            )),
            "physical"
        );
        assert_eq!(
            classify(&adapter("2", "Wi-Fi", if_type::IEEE80211, Some(true), 0, 0)),
            "physical"
        );
        assert_eq!(
            classify(&adapter(
                "3",
                "vEthernet (WSL)",
                if_type::ETHERNET,
                Some(false),
                0,
                0
            )),
            "virtual"
        );
        assert_eq!(
            classify(&adapter(
                "4",
                "Hyper-V Virtual Ethernet Adapter",
                if_type::ETHERNET,
                None,
                0,
                0
            )),
            "virtual"
        );
        assert_eq!(
            classify(&adapter(
                "5",
                "Corp",
                if_type::PROP_VIRTUAL,
                Some(true),
                0,
                0
            )),
            "virtual"
        );
        assert_eq!(
            classify(&adapter(
                "6",
                "Loopback Pseudo-Interface 1",
                if_type::SOFTWARE_LOOPBACK,
                None,
                0,
                0
            )),
            "loopback"
        );
        assert_eq!(
            classify(&adapter(
                "7",
                "WireGuard Tunnel",
                if_type::ETHERNET,
                Some(true),
                0,
                0
            )),
            "virtual"
        );
    }

    #[test]
    fn virtual_adapters_are_reported_but_not_totalled() {
        let mut totals = NetworkTotals::default();
        let first = [
            adapter("e", "Ethernet", if_type::ETHERNET, Some(true), 1000, 100),
            adapter(
                "v",
                "vEthernet (WSL)",
                if_type::ETHERNET,
                Some(false),
                500,
                50,
            ),
        ];
        let s = totals.sample(&first, 2.0);
        assert_eq!(s.download.value, None);
        assert_eq!(s.download.status, "warming up");
        let second = [
            adapter("e", "Ethernet", if_type::ETHERNET, Some(true), 3000, 300),
            adapter(
                "v",
                "vEthernet (WSL)",
                if_type::ETHERNET,
                Some(false),
                2500,
                250,
            ),
        ];
        let s = totals.sample(&second, 2.0);
        assert_eq!(
            s.download.value,
            Some(1000.0),
            "only the physical adapter counts"
        );
        assert_eq!(s.upload.value, Some(100.0));
        assert_eq!(s.download.status, "available");
        assert_eq!(s.adapters.len(), 2);
        assert!(s.adapters[0].included && !s.adapters[1].included);
        assert_eq!(
            s.adapters[1].download,
            Some(1000.0),
            "virtual adapter still has its own rate"
        );
    }

    #[test]
    fn only_virtual_adapters_are_counted_when_nothing_physical_is_up() {
        let mut totals = NetworkTotals::default();
        totals.sample(
            &[adapter(
                "v",
                "Corp VPN",
                if_type::PROP_VIRTUAL,
                Some(false),
                0,
                0,
            )],
            1.0,
        );
        let s = totals.sample(
            &[adapter(
                "v",
                "Corp VPN",
                if_type::PROP_VIRTUAL,
                Some(false),
                10,
                20,
            )],
            1.0,
        );
        assert_eq!(s.download.value, Some(10.0));
        assert!(s.download.source.contains("virtual"));
    }

    #[test]
    fn counter_reset_gives_partial_coverage() {
        let mut totals = NetworkTotals::default();
        totals.sample(
            &[
                adapter("a", "Ethernet", 6, Some(true), 100, 100),
                adapter("b", "Wi-Fi", 71, Some(true), 100, 100),
            ],
            1.0,
        );
        let s = totals.sample(
            &[
                adapter("a", "Ethernet", 6, Some(true), 200, 200),
                adapter("b", "Wi-Fi", 71, Some(true), 50, 50),
            ],
            1.0,
        );
        assert_eq!(s.download.status, "partial coverage");
        assert_eq!(s.download.value, Some(100.0));
    }
}
