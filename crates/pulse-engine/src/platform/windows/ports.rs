//! TCP listeners and UDP bindings for IPv4 and IPv6 with owner identity. Each owning PID is checked once per
//! inventory (B10), and the inventory runs on its own thread, never on the sampling loop.

use super::process;
use crate::model::{PortInventory, PortRow, ProcessRow};
use crate::time::Timestamp;
use std::collections::HashMap;
use std::net::{Ipv4Addr, Ipv6Addr};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, NO_ERROR};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, TCP_TABLE_OWNER_PID_LISTENER, UDP_TABLE_OWNER_PID,
};

const AF_INET: u32 = 2;
const AF_INET6: u32 = 23;
const MIB_TCP_STATE_LISTEN: u32 = 2;
const TABLE_LIMIT: u32 = 16 * 1024 * 1024;

fn u32_at(b: &[u8], offset: usize) -> u32 {
    u32::from_le_bytes([b[offset], b[offset + 1], b[offset + 2], b[offset + 3]])
}

fn query(family: u32, tcp: bool, buffer: Option<&mut [u64]>, size: &mut u32) -> u32 {
    let pointer = buffer.map(|b| b.as_mut_ptr().cast());
    // SAFETY: the buffer (when given) holds at least `size` bytes.
    unsafe {
        if tcp {
            GetExtendedTcpTable(pointer, size, true, family, TCP_TABLE_OWNER_PID_LISTENER, 0)
        } else {
            GetExtendedUdpTable(pointer, size, true, family, UDP_TABLE_OWNER_PID, 0)
        }
    }
}

struct Raw {
    protocol: &'static str,
    address: String,
    port: i32,
    pid: u32,
    binding: &'static str,
}

fn read_table(family: u32, tcp: bool, out: &mut Vec<Raw>, issues: &mut Vec<String>) {
    let label = format!("{family}/{}", if tcp { "True" } else { "False" });
    let mut size = 0u32;
    let code = query(family, tcp, None, &mut size);
    if code != ERROR_INSUFFICIENT_BUFFER.0 && code != NO_ERROR.0 {
        issues.push(format!("{label}: Windows error {code}"));
        return;
    }
    for _ in 0..3 {
        if !(4..=TABLE_LIMIT).contains(&size) {
            issues.push("Port table outside resource limit".into());
            return;
        }
        let allocated = size as usize;
        let mut buffer = vec![0u64; allocated.div_ceil(8)];
        let code = query(family, tcp, Some(&mut buffer), &mut size);
        if code == ERROR_INSUFFICIENT_BUFFER.0 {
            continue;
        }
        if code != NO_ERROR.0 {
            issues.push(format!("Port query error {code}"));
            return;
        }
        // SAFETY: the buffer is `allocated` bytes long and was filled by the call.
        let bytes = unsafe { std::slice::from_raw_parts(buffer.as_ptr() as *const u8, allocated) };
        let count = u32_at(bytes, 0) as usize;
        let stride = match (family, tcp) {
            (AF_INET, true) => 24,
            (AF_INET, false) => 12,
            (_, true) => 56,
            (_, false) => 28,
        };
        if 4 + count * stride > allocated {
            issues.push("Malformed port table".into());
            return;
        }
        for i in 0..count {
            let row = &bytes[4 + i * stride..4 + (i + 1) * stride];
            let (address, port, pid, loopback, wildcard) = if family == AF_INET {
                if tcp && u32_at(row, 0) != MIB_TCP_STATE_LISTEN {
                    continue;
                }
                let start = if tcp { 4 } else { 0 };
                let ip = Ipv4Addr::new(row[start], row[start + 1], row[start + 2], row[start + 3]);
                let port_offset = if tcp { 8 } else { 4 };
                let pid = u32_at(row, if tcp { 20 } else { 8 });
                (
                    ip.to_string(),
                    (row[port_offset] as i32) << 8 | row[port_offset + 1] as i32,
                    pid,
                    ip.is_loopback(),
                    ip.is_unspecified(),
                )
            } else {
                if tcp && u32_at(row, 48) != MIB_TCP_STATE_LISTEN {
                    continue;
                }
                let mut octets = [0u8; 16];
                octets.copy_from_slice(&row[0..16]);
                let ip = Ipv6Addr::from(octets);
                let scope = u32_at(row, 16);
                let text = if scope != 0 {
                    format!("{ip}%{scope}")
                } else {
                    ip.to_string()
                };
                let pid = u32_at(row, if tcp { 52 } else { 24 });
                (
                    text,
                    (row[20] as i32) << 8 | row[21] as i32,
                    pid,
                    ip.is_loopback(),
                    ip.is_unspecified(),
                )
            };
            out.push(Raw {
                protocol: if tcp { "TCP listen" } else { "UDP bind" },
                address,
                port,
                pid,
                binding: if loopback {
                    "loopback"
                } else if wildcard {
                    "wildcard"
                } else {
                    "interface"
                },
            });
        }
        return;
    }
    issues.push(format!(
        "{label}: table kept growing; coverage incomplete after 3 bounded attempts"
    ));
}

pub fn read_ports(processes: &[ProcessRow]) -> Result<PortInventory, String> {
    let mut raw = Vec::new();
    let mut issues = Vec::new();
    for family in [AF_INET, AF_INET6] {
        for tcp in [true, false] {
            read_table(family, tcp, &mut raw, &mut issues);
        }
    }
    let known: HashMap<i32, &ProcessRow> = processes.iter().map(|p| (p.pid, p)).collect();
    // One identity check per PID for the whole inventory (B10).
    let mut identity: HashMap<u32, Option<(i64, String)>> = HashMap::new();
    let mut rows: Vec<PortRow> = raw
        .into_iter()
        .map(|r| {
            let matched = identity
                .entry(r.pid)
                .or_insert_with(|| {
                    let original = known.get(&(r.pid as i32))?;
                    let live = process::start_ticks(r.pid).ok()?;
                    (live == original.created).then(|| (original.created, original.name.clone()))
                })
                .clone();
            PortRow {
                protocol: r.protocol.into(),
                address: r.address,
                port: r.port,
                pid: r.pid as i32,
                created: matched.as_ref().map(|m| m.0),
                process: matched.as_ref().map(|m| m.1.clone()),
                binding: r.binding.into(),
                identity_status: if matched.is_some() {
                    "matched across query window"
                } else {
                    "unresolved"
                }
                .into(),
                firewall: None,
            }
        })
        .collect();
    rows.sort_by_key(|r| r.port);
    Ok(PortInventory {
        at: Timestamp::now(),
        rows,
        issues,
    })
}
