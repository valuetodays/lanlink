//! Byte-level IP Messenger discovery envelope, not a trusted peer identity.
//! No socket, character-set guessing, or option/extension semantics here.

pub const MAX_DATAGRAM_BYTES: usize = 8192;
pub const MAX_NAME_BYTES: usize = 255;

const MODE_MASK: u32 = 0xff;
pub const UTF8_OPTION: u32 = 0x0080_0000;
pub const CAP_UTF8_OPTION: u32 = 0x0100_0000;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DiscoveryMode {
    Entry,
    Exit,
    AnswerEntry,
    Absence,
}

impl DiscoveryMode {
    fn from_command(command: u32) -> Result<Self, EnvelopeError> {
        match command & MODE_MASK {
            1 => Ok(Self::Entry),
            2 => Ok(Self::Exit),
            3 => Ok(Self::AnswerEntry),
            4 => Ok(Self::Absence),
            _ => Err(EnvelopeError::UnsupportedCommand),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EnvelopeError {
    TooLarge,
    MissingField,
    UnsupportedVersion,
    InvalidPacketNumber,
    InvalidCommand,
    InvalidName,
    UnsupportedCommand,
}

/// The header names and extension are untrusted bytes; callers must validate
/// their semantics and character encoding before use. The command is preserved
/// including unknown option bits; parsing does not grant permission to respond.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DiscoveryEnvelope<'a> {
    pub packet_number: u64,
    pub sender_name: &'a [u8],
    pub sender_host: &'a [u8],
    pub command: u32,
    pub extension: &'a [u8],
}

pub(crate) fn valid_name(name: &[u8]) -> bool {
    !name.is_empty()
        && name.len() <= MAX_NAME_BYTES
        && name
            .iter()
            .all(|byte| !byte.is_ascii_control() && *byte != b':')
}

pub(crate) fn decimal(field: &[u8], max_digits: usize) -> Option<u64> {
    if field.is_empty() || field.len() > max_digits {
        return None;
    }
    field.iter().try_fold(0u64, |number, digit| {
        if !digit.is_ascii_digit() {
            return None;
        }
        number
            .checked_mul(10)?
            .checked_add(u64::from(*digit - b'0'))
    })
}

impl<'a> DiscoveryEnvelope<'a> {
    /// Only the first five colons delimit the header; the extension is opaque.
    pub fn parse(datagram: &'a [u8]) -> Result<Self, EnvelopeError> {
        let fields = Self::parse_fields(datagram)?;
        fields.mode()?;
        if !valid_name(fields.sender_name) || !valid_name(fields.sender_host) {
            return Err(EnvelopeError::InvalidName);
        }
        Ok(fields)
    }

    // Shared wire fields only. The caller must validate command and names
    // before treating these bytes as discovery or text.
    pub(crate) fn parse_fields(datagram: &'a [u8]) -> Result<Self, EnvelopeError> {
        if datagram.len() > MAX_DATAGRAM_BYTES {
            return Err(EnvelopeError::TooLarge);
        }
        let mut fields = datagram.splitn(6, |byte| *byte == b':');
        let version = fields.next().ok_or(EnvelopeError::MissingField)?;
        let packet = fields.next().ok_or(EnvelopeError::MissingField)?;
        let sender_name = fields.next().ok_or(EnvelopeError::MissingField)?;
        let sender_host = fields.next().ok_or(EnvelopeError::MissingField)?;
        let command = fields.next().ok_or(EnvelopeError::MissingField)?;
        let extension = fields.next().ok_or(EnvelopeError::MissingField)?;
        if version != b"1" {
            return Err(EnvelopeError::UnsupportedVersion);
        }
        let packet_number = decimal(packet, 20).ok_or(EnvelopeError::InvalidPacketNumber)?;
        let command = decimal(command, 10)
            .and_then(|value| u32::try_from(value).ok())
            .ok_or(EnvelopeError::InvalidCommand)?;
        Ok(Self {
            packet_number,
            sender_name,
            sender_host,
            command,
            extension,
        })
    }

    pub fn mode(&self) -> Result<DiscoveryMode, EnvelopeError> {
        DiscoveryMode::from_command(self.command)
    }

    pub fn options(&self) -> u32 {
        self.command & !MODE_MASK
    }

    /// Canonical decimal header; leading zeroes in input numbers are not
    /// reproduced. All name and extension bytes are retained exactly.
    pub fn encode(&self) -> Result<Vec<u8>, EnvelopeError> {
        self.mode()?;
        self.encode_fields(false)
    }

    // Shared bounded wire encoder; the caller selects and validates the command.
    pub(crate) fn encode_fields(&self, trailing_nul: bool) -> Result<Vec<u8>, EnvelopeError> {
        if !valid_name(self.sender_name) || !valid_name(self.sender_host) {
            return Err(EnvelopeError::InvalidName);
        }
        if self.extension.len() > MAX_DATAGRAM_BYTES {
            return Err(EnvelopeError::TooLarge);
        }
        let prefix = format!("1:{}:", self.packet_number);
        let suffix = format!(":{}:", self.command);
        // All component lengths above are bounded before adding.
        let size = prefix.len()
            + self.sender_name.len()
            + 1
            + self.sender_host.len()
            + suffix.len()
            + self.extension.len()
            + usize::from(trailing_nul);
        if size > MAX_DATAGRAM_BYTES {
            return Err(EnvelopeError::TooLarge);
        }
        let mut bytes = Vec::with_capacity(size);
        bytes.extend_from_slice(prefix.as_bytes());
        bytes.extend_from_slice(self.sender_name);
        bytes.push(b':');
        bytes.extend_from_slice(self.sender_host);
        bytes.extend_from_slice(suffix.as_bytes());
        bytes.extend_from_slice(self.extension);
        if trailing_nul {
            bytes.push(0);
        }
        Ok(bytes)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> DiscoveryEnvelope<'static> {
        DiscoveryEnvelope {
            packet_number: 17,
            sender_name: b"test-user",
            sender_host: b"test-host",
            command: 1,
            extension: b"display:alias\0group\0\xff",
        }
    }

    #[test]
    fn all_four_discovery_modes_round_trip() {
        for (command, mode) in [
            (1, DiscoveryMode::Entry),
            (2, DiscoveryMode::Exit),
            (3, DiscoveryMode::AnswerEntry),
            (4, DiscoveryMode::Absence),
        ] {
            let packet = DiscoveryEnvelope {
                command,
                ..example()
            };
            let encoded = packet.encode().unwrap();
            let decoded = DiscoveryEnvelope::parse(&encoded).unwrap();
            assert_eq!(decoded, packet);
            assert_eq!(decoded.mode(), Ok(mode));
        }
    }

    #[test]
    fn literal_frame_preserves_colons_nul_and_non_utf8() {
        let wire = b"1:17:test-user:test-host:1:display:alias\0group\0\xff";
        let decoded = DiscoveryEnvelope::parse(wire).unwrap();
        assert_eq!(decoded, example());
        assert_eq!(decoded.encode().unwrap(), wire);
        let opaque = DiscoveryEnvelope::parse(b"1:9:\xff:\xfe:2:").unwrap();
        assert_eq!(opaque.sender_name, b"\xff");
        assert_eq!(opaque.sender_host, b"\xfe");
        assert!(opaque.extension.is_empty());
    }

    #[test]
    fn option_bits_are_preserved_without_interpreting_them() {
        let packet = DiscoveryEnvelope {
            command: UTF8_OPTION | CAP_UTF8_OPTION | 0x8000_0000 | 3,
            ..example()
        };
        let bytes = packet.encode().unwrap();
        let decoded = DiscoveryEnvelope::parse(&bytes).unwrap();
        assert_eq!(decoded.mode(), Ok(DiscoveryMode::AnswerEntry));
        assert_eq!(decoded.options(), 0x8180_0000);
        assert_eq!(decoded, packet);
        assert_eq!(
            DiscoveryEnvelope::parse(b"1:17:a:b:32:message"),
            Err(EnvelopeError::UnsupportedCommand)
        );
    }

    #[test]
    fn rejects_incomplete_or_unsupported_headers() {
        for wire in [b"".as_slice(), b"1:17:a:b:1", b"1:17:a"] {
            assert_eq!(
                DiscoveryEnvelope::parse(wire),
                Err(EnvelopeError::MissingField)
            );
        }
        assert_eq!(
            DiscoveryEnvelope::parse(b"2:17:a:b:1:x"),
            Err(EnvelopeError::UnsupportedVersion)
        );
        assert_eq!(
            DiscoveryEnvelope::parse(b"1:17::b:1:x"),
            Err(EnvelopeError::InvalidName)
        );
        assert_eq!(
            DiscoveryEnvelope::parse(b"1:17:a:b\0:1:x"),
            Err(EnvelopeError::InvalidName)
        );
        assert_eq!(
            DiscoveryEnvelope::parse(b"1:17:a\n:b:1:x"),
            Err(EnvelopeError::InvalidName)
        );
    }

    #[test]
    fn numbers_are_decimal_and_bounded() {
        let parsed = DiscoveryEnvelope::parse(b"1:18446744073709551615:a:b:4294967041:").unwrap();
        assert_eq!(parsed.packet_number, u64::MAX);
        assert_eq!(parsed.command, 0xffff_ff01);
        for wire in [
            b"1:18446744073709551616:a:b:1:".as_slice(),
            b"1:+1:a:b:1:",
            b"1:-1:a:b:1:",
            b"1::a:b:1:",
            b"1:1x:a:b:1:",
        ] {
            assert_eq!(
                DiscoveryEnvelope::parse(wire),
                Err(EnvelopeError::InvalidPacketNumber)
            );
        }
        for wire in [
            b"1:1:a:b:4294967296:".as_slice(),
            b"1:1:a:b:0x1:",
            b"1:1:a:b:+1:",
            b"1:1:a:b::",
        ] {
            assert_eq!(
                DiscoveryEnvelope::parse(wire),
                Err(EnvelopeError::InvalidCommand)
            );
        }
        let canonical = DiscoveryEnvelope::parse(b"1:0001:a:b:0001:").unwrap();
        assert_eq!(canonical.encode().unwrap(), b"1:1:a:b:1:");
    }

    #[test]
    fn length_limits_apply_to_both_directions() {
        let empty = DiscoveryEnvelope {
            extension: b"",
            ..example()
        };
        let overhead = empty.encode().unwrap().len();
        let payload = vec![0xff; MAX_DATAGRAM_BYTES - overhead];
        let at_limit = DiscoveryEnvelope {
            extension: &payload,
            ..empty
        };
        let mut wire = at_limit.encode().unwrap();
        assert_eq!(wire.len(), MAX_DATAGRAM_BYTES);
        assert_eq!(DiscoveryEnvelope::parse(&wire).unwrap(), at_limit);
        wire.push(0);
        assert_eq!(
            DiscoveryEnvelope::parse(&wire),
            Err(EnvelopeError::TooLarge)
        );
        let payload = vec![0u8; MAX_DATAGRAM_BYTES];
        let too_large = DiscoveryEnvelope {
            extension: &payload,
            ..empty
        };
        assert_eq!(too_large.encode(), Err(EnvelopeError::TooLarge));
        let name = vec![b'a'; MAX_NAME_BYTES + 1];
        let invalid = DiscoveryEnvelope {
            sender_name: &name,
            ..empty
        };
        assert_eq!(invalid.encode(), Err(EnvelopeError::InvalidName));
        let valid = DiscoveryEnvelope {
            sender_name: &name[..MAX_NAME_BYTES],
            ..empty
        };
        let mut bytes = valid.encode().unwrap();
        assert_eq!(DiscoveryEnvelope::parse(&bytes).unwrap(), valid);
        bytes.insert(5, b'a');
        assert_eq!(
            DiscoveryEnvelope::parse(&bytes),
            Err(EnvelopeError::InvalidName)
        );
    }

    #[test]
    fn encoder_rejects_header_injection_and_other_modes() {
        for name in [b"a:b".as_slice(), b"a\0b", b"a\nb", b""] {
            assert_eq!(
                DiscoveryEnvelope {
                    sender_name: name,
                    ..example()
                }
                .encode(),
                Err(EnvelopeError::InvalidName)
            );
        }
        assert_eq!(
            DiscoveryEnvelope {
                command: 32,
                ..example()
            }
            .encode(),
            Err(EnvelopeError::UnsupportedCommand)
        );
    }

    #[test]
    fn arbitrary_short_bytes_never_panic() {
        // Deterministic synthetic byte coverage, not a fuzzing certification.
        for first in 0..=u8::MAX {
            for second in [b':', b'0', b'1', 0, 0xff] {
                let input = [first, second, b':', b'1', b':', b'a', b':', b'b'];
                let _ = DiscoveryEnvelope::parse(&input);
            }
        }
    }
}
