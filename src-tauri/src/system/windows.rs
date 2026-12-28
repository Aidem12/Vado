//! What Vado asks of Windows, apart from Bluetooth.
use crate::network::Adapter;
use std::io;
use std::net::{Ipv4Addr, Shutdown, TcpStream};
use std::os::windows::io::AsRawSocket;
use std::path::Path;
use std::time::Duration;
use windows::Win32::NetworkManagement::IpHelper::{GetAdaptersAddresses, GAA_FLAG_INCLUDE_GATEWAYS, GAA_FLAG_SKIP_ANYCAST, GAA_FLAG_SKIP_DNS_SERVER, GAA_FLAG_SKIP_MULTICAST, IP_ADAPTER_ADDRESSES_LH};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::Networking::WinSock::{select, AF_INET, FD_SET, SOCKADDR, SOCKADDR_IN, SOCKET, TIMEVAL};

/// The folder is in the user's profile, which other people of the computer cannot read.
pub fn keep_private(_: &Path) -> io::Result<()> {
    Ok(())
}

pub fn in_spanish() -> bool {
    (unsafe { windows::Win32::Globalization::GetUserDefaultUILanguage() }) & 0x3ff == 0x0a
}

pub fn computer_name() -> Option<String> {
    std::env::var("COMPUTERNAME").ok()
}

/// It goes up each time that something is copied.
pub fn clipboard_changes() -> u32 {
    unsafe { windows::Win32::System::DataExchange::GetClipboardSequenceNumber() }
}

/// Password managers ask that nobody else looks at what they copy.
pub fn clipboard_is_secret() -> bool {
    use windows::Win32::System::DataExchange::{IsClipboardFormatAvailable, RegisterClipboardFormatW};
    unsafe { IsClipboardFormatAvailable(RegisterClipboardFormatW(windows::core::w!("ExcludeClipboardContentFromMonitorProcessing"))) }.is_ok()
}

/// The hour, for the log.
pub fn clock() -> String {
    let time = unsafe { windows::Win32::System::SystemInformation::GetLocalTime() };
    format!("{:02}:{:02}:{:02}", time.wHour, time.wMinute, time.wSecond)
}

/// Ends a connection from another thread, which wakes the one that reads.
pub fn cut(sock: &TcpStream) {
    let _ = sock.shutdown(Shutdown::Both);
}

/// Whether there is something to read, or the other side closed.
pub fn readable(sock: &TcpStream, wait: Duration) -> bool {
    let mut readable = FD_SET { fd_count: 1, ..Default::default() };
    readable.fd_array[0] = SOCKET(sock.as_raw_socket() as _);
    unsafe { select(0, Some(&mut readable), None, None, Some(&TIMEVAL { tv_sec: wait.as_secs() as _, tv_usec: wait.subsec_micros() as _ })) != 0 }
}

unsafe fn address_of(address: *const SOCKADDR) -> Option<Ipv4Addr> {
    if address.is_null() || (*address).sa_family != AF_INET {
        return None;
    }
    Some(Ipv4Addr::from(u32::from_be((*(address as *const SOCKADDR_IN)).sin_addr.S_un.S_addr)))
}

pub fn adapters() -> Vec<Adapter> {
    let flags = GAA_FLAG_INCLUDE_GATEWAYS | GAA_FLAG_SKIP_ANYCAST | GAA_FLAG_SKIP_MULTICAST | GAA_FLAG_SKIP_DNS_SERVER;
    let mut size = 32 * 1024u32;
    let mut found = vec![];
    for _ in 0..3 {
        let mut room = vec![0u64; size as usize / 8 + 1];
        let first = room.as_mut_ptr() as *mut IP_ADAPTER_ADDRESSES_LH;
        unsafe {
            match GetAdaptersAddresses(AF_INET.0 as u32, flags, None, Some(first), &mut size) {
                0 => {}
                111 => continue,           // it needs more room, and says how much
                _ => return found,
            }
            let mut at = first as *const IP_ADAPTER_ADDRESSES_LH;
            while let Some(adapter) = at.as_ref() {
                let mut one = adapter.FirstUnicastAddress;
                while let Some(item) = one.as_ref() {
                    if let Some(address) = address_of(item.Address.lpSockaddr).filter(|address| adapter.OperStatus == IfOperStatusUp && !address.is_loopback()) {
                        let hosts = u32::MAX.checked_shr(item.OnLinkPrefixLength as u32).unwrap_or(0);
                        let gateway = adapter.FirstGatewayAddress.as_ref().and_then(|gateway| address_of(gateway.Address.lpSockaddr)).filter(|gateway| !gateway.is_unspecified());
                        found.push(Adapter { address, everybody: Ipv4Addr::from(u32::from(address) | hosts), gateway });
                    }
                    one = item.Next;
                }
                at = adapter.Next;
            }
        }
        break;
    }
    found
}
