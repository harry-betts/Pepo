//! Wire format of the RCON protocol as the vanilla server speaks it.
//!
//! A frame is a little-endian `i32` length followed by that many bytes: request id (`i32` LE),
//! type (`i32` LE), the body and two null bytes.

use thiserror::Error;

pub const TYPE_RESPONSE_VALUE: i32 = 0;
/// Sent by clients to run a command, and by the server as the answer to a login.
pub const TYPE_EXEC_COMMAND: i32 = 2;
pub const TYPE_AUTH_RESPONSE: i32 = 2;
pub const TYPE_AUTH: i32 = 3;
pub const AUTH_FAILURE_ID: i32 = -1;

/// Id, type and one terminating byte: the shortest frame vanilla can read a body from.
pub const MIN_LENGTH: usize = 9;
/// Vanilla reads a whole frame, length prefix included, into a 1460 byte buffer.
pub const MAX_LENGTH: usize = 1456;
/// Vanilla `RconClient.sendCmdResponse` splits after this many Java (UTF-16) characters.
pub const MAX_FRAGMENT_CHARS: usize = 4096;

#[derive(Debug, Error, PartialEq, Eq)]
pub enum PacketError {
    #[error("invalid packet length {0}")]
    InvalidLength(i64),
    #[error("truncated packet")]
    Truncated,
}

#[derive(Debug, PartialEq, Eq)]
pub struct Request {
    pub id: i32,
    pub kind: i32,
    pub body: String,
}

/// Validates the length prefix of an incoming frame, before anything is allocated for it.
pub fn decode_length(header: [u8; 4]) -> Result<usize, PacketError> {
    let raw = i32::from_le_bytes(header);
    match usize::try_from(raw) {
        Ok(length) if (MIN_LENGTH..=MAX_LENGTH).contains(&length) => Ok(length),
        _ => Err(PacketError::InvalidLength(i64::from(raw))),
    }
}

/// Decodes a frame without its length prefix.
pub fn decode_payload(payload: &[u8]) -> Result<Request, PacketError> {
    if !(MIN_LENGTH..=MAX_LENGTH).contains(&payload.len()) {
        return Err(PacketError::InvalidLength(
            i64::try_from(payload.len()).unwrap_or(i64::MAX),
        ));
    }
    let (id, rest) = payload
        .split_first_chunk::<4>()
        .ok_or(PacketError::Truncated)?;
    let (kind, rest) = rest
        .split_first_chunk::<4>()
        .ok_or(PacketError::Truncated)?;
    // The last byte is a terminator; the body also ends at the first null before it.
    let (_, rest) = rest.split_last().ok_or(PacketError::Truncated)?;
    let body = rest.split(|&byte| byte == 0).next().unwrap_or_default();
    Ok(Request {
        id: i32::from_le_bytes(*id),
        kind: i32::from_le_bytes(*kind),
        body: String::from_utf8_lossy(body).into_owned(),
    })
}

/// Encodes a complete frame, length prefix included.
pub fn encode(id: i32, kind: i32, body: &str) -> Result<Vec<u8>, PacketError> {
    let length = body.len().saturating_add(10);
    let prefix = i32::try_from(length).map_err(|_| PacketError::InvalidLength(i64::MAX))?;
    let mut frame = Vec::with_capacity(length.saturating_add(4));
    frame.extend_from_slice(&prefix.to_le_bytes());
    frame.extend_from_slice(&id.to_le_bytes());
    frame.extend_from_slice(&kind.to_le_bytes());
    frame.extend_from_slice(body.as_bytes());
    frame.extend_from_slice(&[0, 0]);
    Ok(frame)
}

/// Splits a command response into fragments of at most 4096 UTF-16 code units, without cutting a
/// character in half. An empty response is still one (empty) fragment.
#[must_use]
pub fn fragments(response: &str) -> Vec<&str> {
    let mut out = Vec::new();
    let mut rest = response;
    loop {
        let mut units = 0;
        let mut split = rest.len();
        for (index, ch) in rest.char_indices() {
            units += ch.len_utf16();
            if units > MAX_FRAGMENT_CHARS {
                split = index;
                break;
            }
        }
        let Some((head, tail)) = rest.split_at_checked(split) else {
            out.push(rest);
            return out;
        };
        out.push(head);
        if tail.is_empty() {
            return out;
        }
        rest = tail;
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn payload(id: i32, kind: i32, body: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(&id.to_le_bytes());
        out.extend_from_slice(&kind.to_le_bytes());
        out.extend_from_slice(body);
        out.extend_from_slice(&[0, 0]);
        out
    }

    #[test]
    fn encodes_like_vanilla() {
        assert_eq!(
            encode(7, TYPE_RESPONSE_VALUE, "hi").unwrap(),
            [12, 0, 0, 0, 7, 0, 0, 0, 0, 0, 0, 0, b'h', b'i', 0, 0]
        );
        assert_eq!(
            encode(AUTH_FAILURE_ID, TYPE_AUTH_RESPONSE, "").unwrap(),
            [10, 0, 0, 0, 255, 255, 255, 255, 2, 0, 0, 0, 0, 0]
        );
    }

    #[test]
    fn round_trip() {
        let frame = encode(42, TYPE_AUTH, "secret").unwrap();
        let (header, rest) = frame.split_first_chunk::<4>().unwrap();
        assert_eq!(decode_length(*header).unwrap(), rest.len());
        assert_eq!(
            decode_payload(rest).unwrap(),
            Request {
                id: 42,
                kind: TYPE_AUTH,
                body: "secret".to_owned()
            }
        );
    }

    #[test]
    fn length_bounds() {
        for bad in [i32::MIN, -1, 0, 8, 1457, i32::MAX] {
            assert!(decode_length(bad.to_le_bytes()).is_err(), "{bad}");
        }
        assert_eq!(decode_length(9i32.to_le_bytes()), Ok(9));
        assert_eq!(decode_length(1456i32.to_le_bytes()), Ok(1456));
    }

    #[test]
    fn short_and_oversized_payloads_are_rejected() {
        for length in 0..MIN_LENGTH {
            assert!(decode_payload(&vec![0; length]).is_err());
        }
        assert!(decode_payload(&vec![0; MAX_LENGTH + 1]).is_err());
    }

    #[test]
    fn body_stops_at_first_null() {
        let request = decode_payload(&payload(1, 2, b"list\0garbage")).unwrap();
        assert_eq!(request.body, "list");
    }

    #[test]
    fn last_byte_is_never_part_of_the_body() {
        let mut raw = 1i32.to_le_bytes().to_vec();
        raw.extend_from_slice(&2i32.to_le_bytes());
        raw.extend_from_slice(b"abc");
        assert_eq!(decode_payload(&raw).unwrap().body, "ab");
    }

    #[test]
    fn invalid_utf8_is_replaced() {
        let request = decode_payload(&payload(1, 2, &[0xff, b'a'])).unwrap();
        assert_eq!(request.body, "\u{fffd}a");
    }

    #[test]
    fn unknown_types_decode() {
        assert_eq!(decode_payload(&payload(5, -9, b"")).unwrap().kind, -9);
    }

    #[test]
    fn fragmenting() {
        assert_eq!(fragments(""), [""]);
        let exact = "a".repeat(4096);
        assert_eq!(fragments(&exact), [exact.as_str()]);
        let over = "a".repeat(4097);
        let parts = fragments(&over);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts.concat(), over);
        // Characters are counted, not bytes.
        let umlauts = "ä".repeat(4096);
        assert_eq!(fragments(&umlauts).len(), 1);
        // A surrogate pair counts as two and is never split.
        let pair = format!("{}😀", "a".repeat(4095));
        let parts = fragments(&pair);
        assert_eq!(parts.len(), 2);
        assert_eq!(parts.last().copied(), Some("😀"));
    }
}
