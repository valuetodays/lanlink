//! Windows x86-64 IP Helper ABI. Parse the returned buffer using checked
//! offsets; never dereference pointers embedded in it.
use super::{AdapterAddress, append, invalid};
use lanlink_core::discovery_policy::{InterfaceAddress, InterfaceSelection};
use std::ffi::c_void;
use std::io;
use std::net::Ipv4Addr;
use std::ptr;

const AF_INET: u32 = 2;
const INITIAL_BYTES: u32 = 15 * 1024;
const MAX_BYTES: u32 = 1024 * 1024;
const ERROR_BUFFER_OVERFLOW: u32 = 111;
const ERROR_NO_DATA: u32 = 232;

#[link(name = "iphlpapi")]
unsafe extern "system" {
    fn GetAdaptersAddresses(
        family: u32,
        flags: u32,
        reserved: *mut c_void,
        addresses: *mut c_void,
        size: *mut u32,
    ) -> u32;
}

fn field<const N: usize>(record: &[u8], offset: usize) -> io::Result<[u8; N]> {
    record
        .get(offset..offset + N)
        .and_then(|bytes| bytes.try_into().ok())
        .ok_or_else(|| invalid("truncated native interface record"))
}

fn number(record: &[u8], offset: usize) -> io::Result<u32> {
    Ok(u32::from_ne_bytes(field(record, offset)?))
}

fn pointer(record: &[u8], offset: usize) -> io::Result<usize> {
    Ok(usize::from_ne_bytes(field(record, offset)?))
}

struct Buffer<'a> {
    base: usize,
    bytes: &'a [u8],
}

impl Buffer<'_> {
    fn tail(&self, addr: usize) -> io::Result<&[u8]> {
        addr.checked_sub(self.base)
            .and_then(|offset| self.bytes.get(offset..))
            .ok_or_else(|| invalid("native interface pointer outside buffer"))
    }

    fn record(&self, addr: usize, minimum: usize) -> io::Result<&[u8]> {
        let tail = self.tail(addr)?;
        let length = number(tail, 0)? as usize;
        if length < minimum {
            return Err(invalid("short native interface structure"));
        }
        tail.get(..length)
            .ok_or_else(|| invalid("native interface structure outside buffer"))
    }

    fn identity(&self, addr: usize) -> io::Result<Vec<u8>> {
        let tail = self.tail(addr)?;
        let end = tail
            .iter()
            .take(256)
            .position(|byte| *byte == 0)
            .ok_or_else(|| invalid("unterminated native adapter identity"))?;
        Ok(tail[..end].to_vec())
    }

    fn parse(&self) -> io::Result<Vec<AdapterAddress>> {
        let mut rows = Vec::new();
        let mut adapter = self.base;
        let mut nodes = 0;
        while adapter != 0 {
            nodes += 1;
            if nodes > 4096 {
                return Err(invalid("native interface list limit exceeded"));
            }
            // IP_ADAPTER_ADDRESSES_LH through OperStatus (x64).
            let record = self.record(adapter, 108)?;
            adapter = pointer(record, 8)?;
            let id = self.identity(pointer(record, 16)?)?;
            let index = number(record, 4)?;
            let if_type = number(record, 100)?;
            let operational = number(record, 104)? == 1;
            let mut unicast = pointer(record, 24)?;
            while unicast != 0 {
                nodes += 1;
                if nodes > 4096 {
                    return Err(invalid("native interface list limit exceeded"));
                }
                // IP_ADAPTER_UNICAST_ADDRESS_LH through OnLinkPrefixLength.
                let row = self.record(unicast, 57)?;
                unicast = pointer(row, 8)?;
                let addr = self.tail(pointer(row, 16)?)?;
                let length = number(row, 24)? as usize;
                let address = addr
                    .get(..length)
                    .ok_or_else(|| invalid("native socket address outside buffer"))?;
                if u16::from_ne_bytes(field(address, 0)?) != AF_INET as u16 {
                    continue;
                }
                if length < 16 {
                    return Err(invalid("short IPv4 socket address"));
                }
                let address = Ipv4Addr::from(field::<4>(address, 4)?);
                let preferred = number(row, 40)? == 4 && number(row, 44)? > 0;
                let transient = number(row, 4)? & 2 != 0;
                append(
                    &mut rows,
                    AdapterAddress {
                        interface: InterfaceAddress {
                            selection: InterfaceSelection {
                                index,
                                address,
                                prefix: row[56],
                            },
                            up: operational && preferred && !transient,
                            broadcast_capable: matches!(if_type, 6 | 71),
                        },
                        adapter_id: id.clone(),
                    },
                )?;
            }
        }
        Ok(rows)
    }
}

pub(super) fn snapshot() -> io::Result<Vec<AdapterAddress>> {
    let mut size = INITIAL_BYTES;
    for _ in 0..3 {
        if size == 0 || size > MAX_BYTES {
            return Err(invalid("native interface buffer limit exceeded"));
        }
        let mut words = vec![0u64; (size as usize).div_ceil(8)];
        let capacity = words.len() * 8;
        size = capacity as u32;
        // SAFETY: initialized, aligned, writable storage of size bytes;
        // the API is synchronous and retains no pointer.
        let status = unsafe {
            GetAdaptersAddresses(
                AF_INET,
                0x2 | 0x4 | 0x8 | 0x20,
                ptr::null_mut(),
                words.as_mut_ptr().cast(),
                &mut size,
            )
        };
        match status {
            ERROR_BUFFER_OVERFLOW => continue,
            ERROR_NO_DATA => return Ok(Vec::new()),
            0 => {
                if size as usize > capacity {
                    return Err(invalid("invalid native interface buffer size"));
                }
                // SAFETY: all bytes belong to initialized u64 storage;
                // the slice cannot outlive words and is read-only.
                let bytes = unsafe {
                    std::slice::from_raw_parts(words.as_ptr().cast::<u8>(), size as usize)
                };
                return Buffer {
                    base: bytes.as_ptr() as usize,
                    bytes,
                }
                .parse();
            }
            code => return Err(io::Error::from_raw_os_error(code as i32)),
        }
    }
    Err(invalid(
        "native interface topology changed during enumeration",
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn put<const N: usize>(bytes: &mut [u8], offset: usize, value: [u8; N]) {
        bytes[offset..offset + N].copy_from_slice(&value);
    }

    #[test]
    fn parses_synthetic_adapter_and_rejects_bad_pointers() {
        let base = 4096usize;
        let mut bytes = [0u8; 256];
        put(&mut bytes, 0, 112u32.to_ne_bytes());
        put(&mut bytes, 4, 7u32.to_ne_bytes());
        put(&mut bytes, 16, (base + 112).to_ne_bytes());
        put(&mut bytes, 24, (base + 128).to_ne_bytes());
        put(&mut bytes, 100, 6u32.to_ne_bytes());
        put(&mut bytes, 104, 1u32.to_ne_bytes());
        bytes[112] = b'A';
        put(&mut bytes, 128, 64u32.to_ne_bytes());
        put(&mut bytes, 144, (base + 192).to_ne_bytes());
        put(&mut bytes, 152, 16u32.to_ne_bytes());
        put(&mut bytes, 168, 4u32.to_ne_bytes());
        put(&mut bytes, 172, 60u32.to_ne_bytes());
        bytes[184] = 24;
        put(&mut bytes, 192, 2u16.to_ne_bytes());
        put(&mut bytes, 196, [192, 0, 2, 1]);
        let rows = Buffer {
            base,
            bytes: &bytes,
        }
        .parse()
        .unwrap();
        assert_eq!(rows.len(), 1);
        assert_eq!(
            rows[0].interface.selection.address,
            Ipv4Addr::new(192, 0, 2, 1)
        );
        assert_eq!(rows[0].interface.selection.prefix, 24);
        assert_eq!(rows[0].interface.selection.index, 7);
        assert!(rows[0].interface.up && rows[0].interface.broadcast_capable);
        put(&mut bytes, 168, 3u32.to_ne_bytes());
        assert!(
            !Buffer {
                base,
                bytes: &bytes
            }
            .parse()
            .unwrap()[0]
                .interface
                .up
        );
        put(&mut bytes, 144, (base + 257).to_ne_bytes());
        assert!(
            Buffer {
                base,
                bytes: &bytes
            }
            .parse()
            .is_err()
        );
    }
}
