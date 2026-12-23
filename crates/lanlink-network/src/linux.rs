//! Linux x86-64 glibc getifaddrs / if_nametoindex ABI.
use super::{AdapterAddress, append, invalid};
use lanlink_core::discovery_policy::{InterfaceAddress, InterfaceSelection};
use std::ffi::{CStr, c_char, c_int, c_uint, c_void};
use std::io;
use std::net::Ipv4Addr;
use std::ptr;

const AF_INET: u16 = 2;
const IFF_UP: c_uint = 0x1;
const IFF_BROADCAST: c_uint = 0x2;
const IFF_LOOPBACK: c_uint = 0x8;
const IFF_POINTOPOINT: c_uint = 0x10;
const IFF_RUNNING: c_uint = 0x40;

#[repr(C)]
struct SockAddrIn {
    family: u16,
    port: u16,
    address: [u8; 4],
    padding: [u8; 8],
}

#[repr(C)]
struct IfAddrs {
    next: *mut IfAddrs,
    name: *const c_char,
    flags: c_uint,
    addr: *const u16,
    netmask: *const u16,
    broadaddr: *const u16,
    data: *mut c_void,
}

unsafe extern "C" {
    fn getifaddrs(out: *mut *mut IfAddrs) -> c_int;
    fn freeifaddrs(list: *mut IfAddrs);
    fn if_nametoindex(name: *const c_char) -> c_uint;
}

struct List(*mut IfAddrs);

impl Drop for List {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: sole owner of the successful getifaddrs allocation.
            unsafe { freeifaddrs(self.0) };
        }
    }
}

// SAFETY: callers provide pointers from the live OS-owned list. AF_INET
// identifies an initialized sockaddr_in, not an arbitrary sockaddr layout.
unsafe fn ipv4(addr: *const u16) -> Option<Ipv4Addr> {
    if addr.is_null() || unsafe { *addr } != AF_INET {
        return None;
    }
    let addr = unsafe { &*addr.cast::<SockAddrIn>() };
    Some(Ipv4Addr::from(addr.address))
}

fn prefix(mask: Ipv4Addr) -> io::Result<u8> {
    let bits = u32::from(mask);
    let count = bits.leading_ones();
    if bits != u32::MAX.checked_shl(32 - count).unwrap_or(0) {
        return Err(invalid("non-contiguous IPv4 netmask"));
    }
    Ok(count as u8)
}

pub(super) fn snapshot() -> io::Result<Vec<AdapterAddress>> {
    let mut head = ptr::null_mut();
    // SAFETY: valid output pointer; on success the list is owned by List.
    if unsafe { getifaddrs(&mut head) } != 0 {
        return Err(io::Error::last_os_error());
    }
    let list = List(head);
    let mut current = list.0;
    let mut rows = Vec::new();
    let mut nodes = 0;
    while !current.is_null() {
        nodes += 1;
        if nodes > 4096 {
            return Err(invalid("native interface list limit exceeded"));
        }
        // SAFETY: current comes from the OS list, kept alive by list.
        let node = unsafe { &*current };
        current = node.next;
        // SAFETY: native address pointers are owned by the live list.
        let Some(address) = (unsafe { ipv4(node.addr) }) else {
            continue;
        };
        let mask = unsafe { ipv4(node.netmask) }.ok_or_else(|| invalid("missing IPv4 netmask"))?;
        if node.name.is_null() {
            return Err(invalid("missing native interface identity"));
        }
        // SAFETY: getifaddrs supplies a NUL-terminated interface name.
        let name = unsafe { CStr::from_ptr(node.name) }.to_bytes();
        if name.len() > 15 {
            return Err(invalid("invalid Linux interface identity"));
        }
        let index = unsafe { if_nametoindex(node.name) };
        let flags = node.flags;
        let broadcast_capable = flags & IFF_BROADCAST != 0
            && flags & (IFF_LOOPBACK | IFF_POINTOPOINT) == 0
            && unsafe { ipv4(node.broadaddr) }
                == Some(Ipv4Addr::from(u32::from(address) | !u32::from(mask)));
        append(
            &mut rows,
            AdapterAddress {
                interface: InterfaceAddress {
                    selection: InterfaceSelection {
                        index,
                        address,
                        prefix: prefix(mask)?,
                    },
                    up: flags & (IFF_UP | IFF_RUNNING) == (IFF_UP | IFF_RUNNING),
                    broadcast_capable,
                },
                adapter_id: name.to_vec(),
            },
        )?;
    }
    Ok(rows)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn masks_are_contiguous() {
        for n in 0..=32 {
            let mask = u32::MAX.checked_shl(32 - n).unwrap_or(0);
            assert_eq!(prefix(Ipv4Addr::from(mask)).unwrap(), n as u8);
        }
        assert!(prefix(Ipv4Addr::new(255, 0, 255, 0)).is_err());
    }
}
