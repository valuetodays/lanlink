//! Restricted IP Messenger unicast text/ACK wire codec.
//! Parsing does not authenticate a peer, authorize a network action, or prove
//! delivery. Only explicit UTF-8 and unambiguous ASCII are accepted.

use crate::ipmsg_discovery::{
    DiscoveryEnvelope, EnvelopeError, MAX_DATAGRAM_BYTES, UTF8_OPTION, decimal, valid_name,
};

pub const SENDMSG: u32 = 0x20;
pub const RECVMSG: u32 = 0x21;
pub const SENDCHECK_OPTION: u32 = 0x0000_0100;
const MODE_MASK: u32 = 0xff;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextEncoding {
    Ascii,
    Utf8,
}

impl TextEncoding {
    fn from_command(command: u32) -> Self {
        if command & UTF8_OPTION == 0 {
            Self::Ascii
        } else {
            Self::Utf8
        }
    }

    fn flag(self) -> u32 {
        match self {
            Self::Ascii => 0,
            Self::Utf8 => UTF8_OPTION,
        }
    }

    fn decode(self, bytes: &[u8]) -> Result<&str, TextError> {
        if self == Self::Ascii && !bytes.is_ascii() {
            return Err(TextError::InvalidEncoding);
        }
        std::str::from_utf8(bytes).map_err(|_| TextError::InvalidEncoding)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextError {
    Header(EnvelopeError),
    UnsupportedFlags,
    InvalidEncoding,
    InvalidText,
    InvalidAckNumber,
    MissingTerminator,
}

impl From<EnvelopeError> for TextError {
    fn from(error: EnvelopeError) -> Self {
        Self::Header(error)
    }
}

/// The ACK carries the original SENDMSG number, not its own packet number.
/// The originating SENDMSG may have requested an ACK; no action is taken here.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextPayload<'a> {
    Message { body: &'a str, request_ack: bool },
    Ack { original_packet_number: u32 },
}

/// Untrusted wire data; do not log this value or its payload.
/// The legacy text subset uses 32-bit unsigned packet numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct TextEnvelope<'a> {
    pub packet_number: u32,
    pub sender_name: &'a str,
    pub sender_host: &'a str,
    pub encoding: TextEncoding,
    pub payload: TextPayload<'a>,
}

fn name(encoding: TextEncoding, bytes: &[u8]) -> Result<&str, TextError> {
    if !valid_name(bytes) {
        return Err(EnvelopeError::InvalidName.into());
    }
    let name = encoding.decode(bytes)?;
    if name.chars().any(char::is_control) {
        return Err(EnvelopeError::InvalidName.into());
    }
    Ok(name)
}

/// Validate the body only, including explicit encoding and control characters.
/// The full datagram still has to fit after the sender header is added.
pub fn message(encoding: TextEncoding, bytes: &[u8]) -> Result<&str, TextError> {
    if bytes.len() > MAX_DATAGRAM_BYTES {
        return Err(EnvelopeError::TooLarge.into());
    }
    let body = encoding.decode(bytes)?;
    if body.is_empty()
        || body
            .chars()
            .any(|ch| ch.is_control() && ch != '\n' && ch != '\t')
    {
        return Err(TextError::InvalidText);
    }
    Ok(body)
}

impl<'a> TextEnvelope<'a> {
    /// Accept exactly one NUL terminator and no trailing extension bytes.
    /// A complete UDP datagram is required; the transport must detect truncation.
    pub fn parse(datagram: &'a [u8]) -> Result<Self, TextError> {
        let fields = DiscoveryEnvelope::parse_fields(datagram)?;
        let mode = fields.command & MODE_MASK;
        let allowed = match mode {
            SENDMSG => MODE_MASK | UTF8_OPTION | SENDCHECK_OPTION,
            RECVMSG => MODE_MASK | UTF8_OPTION,
            _ => return Err(EnvelopeError::UnsupportedCommand.into()),
        };
        if fields.command & !allowed != 0 {
            return Err(TextError::UnsupportedFlags);
        }
        let packet_number =
            u32::try_from(fields.packet_number).map_err(|_| EnvelopeError::InvalidPacketNumber)?;
        let encoding = TextEncoding::from_command(fields.command);
        let sender_name = name(encoding, fields.sender_name)?;
        let sender_host = name(encoding, fields.sender_host)?;
        let extension = fields
            .extension
            .strip_suffix(&[0])
            .ok_or(TextError::MissingTerminator)?;
        let payload = if mode == SENDMSG {
            TextPayload::Message {
                body: message(encoding, extension)?,
                request_ack: fields.command & SENDCHECK_OPTION != 0,
            }
        } else {
            TextPayload::Ack {
                original_packet_number: decimal(extension, 10)
                    .and_then(|value| u32::try_from(value).ok())
                    .ok_or(TextError::InvalidAckNumber)?,
            }
        };
        Ok(Self {
            packet_number,
            sender_name,
            sender_host,
            encoding,
            payload,
        })
    }

    /// Canonical decimal header and ACK reference, one NUL terminator.
    /// No unsupported mode or option can be constructed by this typed encoder.
    pub fn encode(&self) -> Result<Vec<u8>, TextError> {
        name(self.encoding, self.sender_name.as_bytes())?;
        name(self.encoding, self.sender_host.as_bytes())?;
        match self.payload {
            TextPayload::Message { body, request_ack } => {
                message(self.encoding, body.as_bytes())?;
                let mut command = SENDMSG | self.encoding.flag();
                if request_ack {
                    command |= SENDCHECK_OPTION;
                }
                self.encode_payload(command, body.as_bytes())
            }
            TextPayload::Ack {
                original_packet_number,
            } => {
                let number = original_packet_number.to_string();
                self.encode_payload(RECVMSG | self.encoding.flag(), number.as_bytes())
            }
        }
    }

    fn encode_payload(&self, command: u32, extension: &[u8]) -> Result<Vec<u8>, TextError> {
        let fields = DiscoveryEnvelope {
            packet_number: u64::from(self.packet_number),
            sender_name: self.sender_name.as_bytes(),
            sender_host: self.sender_host.as_bytes(),
            command,
            extension,
        };
        Ok(fields.encode_fields(true)?)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn example() -> TextEnvelope<'static> {
        TextEnvelope {
            packet_number: 17,
            sender_name: "test-user",
            sender_host: "test-host",
            encoding: TextEncoding::Ascii,
            payload: TextPayload::Message {
                body: "hello:world\nnext\tline",
                request_ack: true,
            },
        }
    }

    #[test]
    fn ascii_message_fixture_round_trip() {
        let wire = b"1:17:test-user:test-host:288:hello:world\nnext\tline\0";
        assert_eq!(TextEnvelope::parse(wire).unwrap(), example());
        assert_eq!(example().encode().unwrap(), wire);
    }

    #[test]
    fn utf8_message_fixture_round_trip() {
        let packet = TextEnvelope {
            encoding: TextEncoding::Utf8,
            sender_name: "测试",
            payload: TextPayload::Message {
                body: "你好:世界\n第二行",
                request_ack: false,
            },
            ..example()
        };
        let wire = "1:17:测试:test-host:8388640:你好:世界\n第二行\0".as_bytes();
        assert_eq!(TextEnvelope::parse(wire).unwrap(), packet);
        assert_eq!(packet.encode().unwrap(), wire);
    }

    #[test]
    fn all_four_send_flag_combinations_round_trip() {
        for encoding in [TextEncoding::Ascii, TextEncoding::Utf8] {
            for request_ack in [false, true] {
                let packet = TextEnvelope {
                    encoding,
                    payload: TextPayload::Message {
                        body: "fixture",
                        request_ack,
                    },
                    ..example()
                };
                let bytes = packet.encode().unwrap();
                assert_eq!(TextEnvelope::parse(&bytes).unwrap(), packet);
            }
        }
    }

    #[test]
    fn ack_contains_original_number_not_own_number() {
        let packet = TextEnvelope {
            packet_number: 99,
            payload: TextPayload::Ack {
                original_packet_number: 17,
            },
            ..example()
        };
        let wire = b"1:99:test-user:test-host:33:17\0";
        assert_eq!(TextEnvelope::parse(wire).unwrap(), packet);
        assert_eq!(packet.encode().unwrap(), wire);
        let utf8 = TextEnvelope {
            encoding: TextEncoding::Utf8,
            ..packet
        };
        let wire = b"1:99:test-user:test-host:8388641:17\0";
        assert_eq!(TextEnvelope::parse(wire).unwrap(), utf8);
        assert_eq!(utf8.encode().unwrap(), wire);
    }

    #[test]
    fn packet_numbers_are_unsigned_32_bit_and_canonical() {
        let parsed = TextEnvelope::parse(b"1:0000:a:b:33:4294967295\0").unwrap();
        assert_eq!(parsed.packet_number, 0);
        assert_eq!(
            parsed.payload,
            TextPayload::Ack {
                original_packet_number: u32::MAX,
            }
        );
        assert_eq!(parsed.encode().unwrap(), b"1:0:a:b:33:4294967295\0");
        let parsed = TextEnvelope::parse(b"1:4294967295:a:b:33:0000\0").unwrap();
        assert_eq!(parsed.packet_number, u32::MAX);
        assert_eq!(parsed.encode().unwrap(), b"1:4294967295:a:b:33:0\0");
        assert_eq!(
            TextEnvelope::parse(b"1:4294967296:a:b:33:1\0"),
            Err(EnvelopeError::InvalidPacketNumber.into())
        );
        for wire in [
            b"1:1:a:b:33:4294967296\0".as_slice(),
            b"1:1:a:b:33:+1\0",
            b"1:1:a:b:33:-1\0",
            b"1:1:a:b:33:1:2\0",
            b"1:1:a:b:33:\0",
            b"1:1:a:b:33:1\0\0",
        ] {
            assert_eq!(TextEnvelope::parse(wire), Err(TextError::InvalidAckNumber));
        }
    }

    #[test]
    fn only_the_text_and_ack_whitelist_is_accepted() {
        for command in [
            SENDMSG | 0x200,
            SENDMSG | 0x400,
            SENDMSG | 0x800,
            SENDMSG | 0x0020_0000,
            SENDMSG | 0x0040_0000,
            SENDMSG | 0x0100_0000,
            SENDMSG | 0x8000_0000,
            RECVMSG | SENDCHECK_OPTION,
        ] {
            let wire = format!("1:1:a:b:{command}:1\0");
            assert_eq!(
                TextEnvelope::parse(wire.as_bytes()),
                Err(TextError::UnsupportedFlags)
            );
        }
        for command in [1, 2, 3, 4, 0x30] {
            let wire = format!("1:1:a:b:{command}:1\0");
            assert_eq!(
                TextEnvelope::parse(wire.as_bytes()),
                Err(EnvelopeError::UnsupportedCommand.into())
            );
        }
    }

    #[test]
    fn rejects_unmarked_non_ascii_and_invalid_utf8() {
        for wire in [
            b"1:1:a:b:32:\xff\0".as_slice(),
            b"1:1:a:b:8388640:\xff\0",
            "1:1:a:b:32:你好\0".as_bytes(),
            "1:1:测试:b:33:1\0".as_bytes(),
        ] {
            assert_eq!(TextEnvelope::parse(wire), Err(TextError::InvalidEncoding));
        }
        let packet = TextEnvelope {
            payload: TextPayload::Message {
                body: "你好",
                request_ack: false,
            },
            ..example()
        };
        assert_eq!(packet.encode(), Err(TextError::InvalidEncoding));
    }

    #[test]
    fn names_are_bounded_and_cannot_inject_header_or_control() {
        for sender_name in ["", "a:b", "a\0b", "a\nb", "a\u{85}b"] {
            let packet = TextEnvelope {
                sender_name,
                encoding: TextEncoding::Utf8,
                ..example()
            };
            assert_eq!(packet.encode(), Err(EnvelopeError::InvalidName.into()));
        }
        let invalid_name = "a".repeat(crate::ipmsg_discovery::MAX_NAME_BYTES + 1);
        let packet = TextEnvelope {
            sender_host: &invalid_name,
            ..example()
        };
        assert_eq!(packet.encode(), Err(EnvelopeError::InvalidName.into()));
        assert_eq!(
            TextEnvelope::parse(b"1:1:a\n:b:32:x\0"),
            Err(EnvelopeError::InvalidName.into())
        );
    }

    #[test]
    fn rejects_empty_control_and_embedded_nul_text_in_both_directions() {
        for body in ["", "a\0b", "a\r\nb", "a\u{7f}b", "a\u{85}b"] {
            let packet = TextEnvelope {
                encoding: TextEncoding::Utf8,
                payload: TextPayload::Message {
                    body,
                    request_ack: false,
                },
                ..example()
            };
            assert_eq!(packet.encode(), Err(TextError::InvalidText));
            let wire = format!("1:17:a:b:8388640:{body}\0");
            assert_eq!(
                TextEnvelope::parse(wire.as_bytes()),
                Err(TextError::InvalidText)
            );
        }
    }

    #[test]
    fn exactly_one_final_nul_is_required() {
        for wire in [
            b"1:1:a:b:32:x".as_slice(),
            b"1:1:a:b:33:1",
            b"1:1:a:b:32:x\0extra",
        ] {
            assert_eq!(TextEnvelope::parse(wire), Err(TextError::MissingTerminator));
        }
        assert_eq!(
            TextEnvelope::parse(b"1:1:a:b:32:x\0extra\0"),
            Err(TextError::InvalidText)
        );
        assert_eq!(
            TextEnvelope::parse(b"1:1:a:b:32:x\0\0"),
            Err(TextError::InvalidText)
        );
    }

    #[test]
    fn entire_datagram_limit_includes_header_and_nul() {
        let overhead = b"1:17:test-user:test-host:288:\0".len();
        let text = "a".repeat(MAX_DATAGRAM_BYTES - overhead);
        let packet = TextEnvelope {
            payload: TextPayload::Message {
                body: &text,
                request_ack: true,
            },
            ..example()
        };
        let mut wire = packet.encode().unwrap();
        assert_eq!(wire.len(), MAX_DATAGRAM_BYTES);
        assert_eq!(TextEnvelope::parse(&wire).unwrap(), packet);
        wire.push(0);
        assert_eq!(
            TextEnvelope::parse(&wire),
            Err(EnvelopeError::TooLarge.into())
        );
        let too_long = format!("{text}a");
        let packet = TextEnvelope {
            payload: TextPayload::Message {
                body: &too_long,
                request_ack: true,
            },
            ..example()
        };
        assert_eq!(packet.encode(), Err(EnvelopeError::TooLarge.into()));
    }

    #[test]
    fn discovery_still_rejects_text_and_accepts_opaque_extension() {
        let wire = example().encode().unwrap();
        assert_eq!(
            DiscoveryEnvelope::parse(&wire),
            Err(EnvelopeError::UnsupportedCommand)
        );
        let wire = b"1:1:\xff:b:1:alias\0group\0\xfe";
        let discovery = DiscoveryEnvelope::parse(wire).unwrap();
        assert_eq!(discovery.encode().unwrap(), wire);
    }

    #[test]
    fn arbitrary_short_bytes_do_not_panic() {
        for first in 0..=u8::MAX {
            for second in [b':', b'0', b'1', 0, 0xff] {
                let input = [first, second, b':', b'1', b':', b'a', b':', b'b'];
                let _ = TextEnvelope::parse(&input);
            }
        }
    }
}
