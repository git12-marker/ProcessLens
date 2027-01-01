//! On-demand TCP/UDP socket endpoint enumeration using IP Helper tables.

use crate::error::{map_win32_error, now_unix_ms};
use processlens_core::{EndpointList, Field, NetProtocol, NetworkEndpoint, UnavailableReason};
use std::net::{Ipv4Addr, Ipv6Addr};
use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, GetExtendedUdpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCP6TABLE_OWNER_PID,
    MIB_TCPROW_OWNER_PID, MIB_TCPTABLE_OWNER_PID, MIB_UDP6ROW_OWNER_PID, MIB_UDP6TABLE_OWNER_PID,
    MIB_UDPROW_OWNER_PID, MIB_UDPTABLE_OWNER_PID, TCP_TABLE_OWNER_PID_ALL, UDP_TABLE_OWNER_PID,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

const MAX_RETRIES: usize = 6;
const MAX_TABLE_BYTES: usize = 64 * 1024 * 1024; // 64 MiB safety cap

/// Collect all IPv4/IPv6 TCP and UDP endpoints owned by `pid`.
pub fn collect_network_endpoints(pid: u32) -> Field<EndpointList> {
    let checked_at_ms = now_unix_ms();
    let mut items = Vec::new();
    let mut any_ok = false;
    let mut first_err: Option<UnavailableReason> = None;

    match read_tcp4(pid) {
        Ok(rows) => {
            any_ok = true;
            items.extend(rows);
        }
        Err(e) => {
            first_err.get_or_insert(e);
        }
    }

    match read_tcp6(pid) {
        Ok(rows) => {
            any_ok = true;
            items.extend(rows);
        }
        Err(e) => {
            first_err.get_or_insert(e);
        }
    }

    match read_udp4(pid) {
        Ok(rows) => {
            any_ok = true;
            items.extend(rows);
        }
        Err(e) => {
            first_err.get_or_insert(e);
        }
    }

    match read_udp6(pid) {
        Ok(rows) => {
            any_ok = true;
            items.extend(rows);
        }
        Err(e) => {
            first_err.get_or_insert(e);
        }
    }

    if !any_ok {
        return Field::Unavailable(first_err.unwrap_or(UnavailableReason::AccessDenied));
    }

    items.sort_by(|a, b| {
        protocol_rank(a.protocol)
            .cmp(&protocol_rank(b.protocol))
            .then_with(|| a.local_addr.cmp(&b.local_addr))
            .then_with(|| a.local_port.cmp(&b.local_port))
            .then_with(|| a.remote_addr.cmp(&b.remote_addr))
            .then_with(|| a.remote_port.cmp(&b.remote_port))
    });

    Field::Available(EndpointList {
        items,
        checked_at_ms,
        source: "GetExtendedTcpTable / GetExtendedUdpTable".into(),
    })
}

fn protocol_rank(p: NetProtocol) -> u8 {
    match p {
        NetProtocol::Tcp4 => 0,
        NetProtocol::Tcp6 => 1,
        NetProtocol::Udp4 => 2,
        NetProtocol::Udp6 => 3,
    }
}

fn port_from_dw(raw: u32) -> u16 {
    u16::from_be((raw & 0xFFFF) as u16)
}

fn ipv4_from_dw(raw: u32) -> String {
    Ipv4Addr::from(raw.to_ne_bytes()).to_string()
}

fn tcp_state_name(state: u32) -> String {
    match state {
        1 => "CLOSED".into(),
        2 => "LISTEN".into(),
        3 => "SYN_SENT".into(),
        4 => "SYN_RCVD".into(),
        5 => "ESTABLISHED".into(),
        6 => "FIN_WAIT1".into(),
        7 => "FIN_WAIT2".into(),
        8 => "CLOSE_WAIT".into(),
        9 => "CLOSING".into(),
        10 => "LAST_ACK".into(),
        11 => "TIME_WAIT".into(),
        12 => "DELETE_TCB".into(),
        other => format!("UNKNOWN({other})"),
    }
}

fn query_table(
    mut call: impl FnMut(Option<*mut core::ffi::c_void>, *mut u32) -> u32,
) -> Result<Vec<u32>, UnavailableReason> {
    let mut needed_bytes: u32 = 0;
    let first = call(None, &mut needed_bytes);
    if first != ERROR_INSUFFICIENT_BUFFER.0 && first != ERROR_SUCCESS.0 {
        return Err(map_win32_error(first));
    }

    for _ in 0..MAX_RETRIES {
        let alloc_bytes = (needed_bytes as usize).max(std::mem::size_of::<u32>());
        if alloc_bytes > MAX_TABLE_BYTES {
            return Err(UnavailableReason::OsError(ERROR_INSUFFICIENT_BUFFER.0));
        }
        let words = alloc_bytes.div_ceil(std::mem::size_of::<u32>());
        let mut buf = vec![0u32; words];
        let mut buf_bytes = (buf.len() * std::mem::size_of::<u32>()) as u32;

        let rc = call(Some(buf.as_mut_ptr().cast()), &mut buf_bytes);
        if rc == ERROR_SUCCESS.0 {
            return Ok(buf);
        }
        if rc == ERROR_INSUFFICIENT_BUFFER.0 {
            needed_bytes = buf_bytes.max(needed_bytes.saturating_mul(2));
            continue;
        }
        return Err(map_win32_error(rc));
    }

    Err(UnavailableReason::OsError(ERROR_INSUFFICIENT_BUFFER.0))
}

fn read_tcp4(pid: u32) -> Result<Vec<NetworkEndpoint>, UnavailableReason> {
    let buf = query_table(|ptr, size| unsafe {
        GetExtendedTcpTable(
            ptr,
            size,
            false,
            AF_INET.0 as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    })?;
    let buf_bytes = buf.len() * std::mem::size_of::<u32>();
    if buf_bytes < std::mem::size_of::<u32>() {
        return Ok(Vec::new());
    }
    let table = unsafe { &*(buf.as_ptr() as *const MIB_TCPTABLE_OWNER_PID) };
    let count = table.dwNumEntries as usize;
    let header_bytes = std::mem::offset_of!(MIB_TCPTABLE_OWNER_PID, table);
    let max_rows =
        buf_bytes.saturating_sub(header_bytes) / std::mem::size_of::<MIB_TCPROW_OWNER_PID>();
    let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), count.min(max_rows)) };

    let mut out = Vec::new();
    for row in rows {
        if row.dwOwningPid != pid {
            continue;
        }
        out.push(NetworkEndpoint {
            protocol: NetProtocol::Tcp4,
            local_addr: ipv4_from_dw(row.dwLocalAddr),
            local_port: port_from_dw(row.dwLocalPort),
            remote_addr: Some(ipv4_from_dw(row.dwRemoteAddr)),
            remote_port: Some(port_from_dw(row.dwRemotePort)),
            state: Some(tcp_state_name(row.dwState)),
        });
    }
    Ok(out)
}

fn read_tcp6(pid: u32) -> Result<Vec<NetworkEndpoint>, UnavailableReason> {
    let buf = query_table(|ptr, size| unsafe {
        GetExtendedTcpTable(
            ptr,
            size,
            false,
            AF_INET6.0 as u32,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        )
    })?;
    let buf_bytes = buf.len() * std::mem::size_of::<u32>();
    if buf_bytes < std::mem::size_of::<u32>() {
        return Ok(Vec::new());
    }
    let table = unsafe { &*(buf.as_ptr() as *const MIB_TCP6TABLE_OWNER_PID) };
    let count = table.dwNumEntries as usize;
    let header_bytes = std::mem::offset_of!(MIB_TCP6TABLE_OWNER_PID, table);
    let max_rows =
        buf_bytes.saturating_sub(header_bytes) / std::mem::size_of::<MIB_TCP6ROW_OWNER_PID>();
    let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), count.min(max_rows)) };

    let mut out = Vec::new();
    for row in rows {
        if row.dwOwningPid != pid {
            continue;
        }
        out.push(NetworkEndpoint {
            protocol: NetProtocol::Tcp6,
            local_addr: Ipv6Addr::from(row.ucLocalAddr).to_string(),
            local_port: port_from_dw(row.dwLocalPort),
            remote_addr: Some(Ipv6Addr::from(row.ucRemoteAddr).to_string()),
            remote_port: Some(port_from_dw(row.dwRemotePort)),
            state: Some(tcp_state_name(row.dwState)),
        });
    }
    Ok(out)
}

fn read_udp4(pid: u32) -> Result<Vec<NetworkEndpoint>, UnavailableReason> {
    let buf = query_table(|ptr, size| unsafe {
        GetExtendedUdpTable(ptr, size, false, AF_INET.0 as u32, UDP_TABLE_OWNER_PID, 0)
    })?;
    let buf_bytes = buf.len() * std::mem::size_of::<u32>();
    if buf_bytes < std::mem::size_of::<u32>() {
        return Ok(Vec::new());
    }
    let table = unsafe { &*(buf.as_ptr() as *const MIB_UDPTABLE_OWNER_PID) };
    let count = table.dwNumEntries as usize;
    let header_bytes = std::mem::offset_of!(MIB_UDPTABLE_OWNER_PID, table);
    let max_rows =
        buf_bytes.saturating_sub(header_bytes) / std::mem::size_of::<MIB_UDPROW_OWNER_PID>();
    let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), count.min(max_rows)) };

    let mut out = Vec::new();
    for row in rows {
        if row.dwOwningPid != pid {
            continue;
        }
        out.push(NetworkEndpoint {
            protocol: NetProtocol::Udp4,
            local_addr: ipv4_from_dw(row.dwLocalAddr),
            local_port: port_from_dw(row.dwLocalPort),
            remote_addr: None,
            remote_port: None,
            state: None,
        });
    }
    Ok(out)
}

fn read_udp6(pid: u32) -> Result<Vec<NetworkEndpoint>, UnavailableReason> {
    let buf = query_table(|ptr, size| unsafe {
        GetExtendedUdpTable(ptr, size, false, AF_INET6.0 as u32, UDP_TABLE_OWNER_PID, 0)
    })?;
    let buf_bytes = buf.len() * std::mem::size_of::<u32>();
    if buf_bytes < std::mem::size_of::<u32>() {
        return Ok(Vec::new());
    }
    let table = unsafe { &*(buf.as_ptr() as *const MIB_UDP6TABLE_OWNER_PID) };
    let count = table.dwNumEntries as usize;
    let header_bytes = std::mem::offset_of!(MIB_UDP6TABLE_OWNER_PID, table);
    let max_rows =
        buf_bytes.saturating_sub(header_bytes) / std::mem::size_of::<MIB_UDP6ROW_OWNER_PID>();
    let rows = unsafe { std::slice::from_raw_parts(table.table.as_ptr(), count.min(max_rows)) };

    let mut out = Vec::new();
    for row in rows {
        if row.dwOwningPid != pid {
            continue;
        }
        out.push(NetworkEndpoint {
            protocol: NetProtocol::Udp6,
            local_addr: Ipv6Addr::from(row.ucLocalAddr).to_string(),
            local_port: port_from_dw(row.dwLocalPort),
            remote_addr: None,
            remote_port: None,
            state: None,
        });
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn decodes_network_byte_order_ports_and_ipv4_addresses() {
        assert_eq!(port_from_dw(u32::from(80u16.to_be())), 80);
        assert_eq!(port_from_dw(u32::from(443u16.to_be())), 443);
        assert_eq!(port_from_dw(0), 0);
        assert_eq!(port_from_dw(0xFFFF_0000 | u32::from(8080u16.to_be())), 8080);

        let loopback_dw = u32::from_ne_bytes([127, 0, 0, 1]);
        assert_eq!(ipv4_from_dw(loopback_dw), "127.0.0.1");
        assert_eq!(ipv4_from_dw(0), "0.0.0.0");
    }

    #[test]
    fn maps_all_documented_tcp_states_and_unknown() {
        assert_eq!(tcp_state_name(1), "CLOSED");
        assert_eq!(tcp_state_name(2), "LISTEN");
        assert_eq!(tcp_state_name(5), "ESTABLISHED");
        assert_eq!(tcp_state_name(8), "CLOSE_WAIT");
        assert_eq!(tcp_state_name(11), "TIME_WAIT");
        assert_eq!(tcp_state_name(12), "DELETE_TCB");
        assert_eq!(tcp_state_name(99), "UNKNOWN(99)");
    }
}
