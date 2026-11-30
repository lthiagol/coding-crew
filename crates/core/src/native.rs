//! The harness's own session ids: the id a harness keeps its transcript
//! under, and the token the crew prints in its place (ADR 0021).
//!
//! The id is a uuid v4, minted from the OS's random bytes: `uuidgen` is not
//! assumed to exist. Each harness shapes it; [`crate::harness`] holds that.

use std::io::{self, Read};

/// The token the crew prints in place of an agent's native session id. The
/// orchestrator mints the id before the tab opens and substitutes it here, in
/// both the start args and the start env, so one substitution fills both. The
/// token is one shell word: nothing in it splits, expands or needs quoting.
pub const PLACEHOLDER: &str = "@native-id@";

/// A uuid v4: 16 random bytes from the OS, with the version and variant bits
/// set.
pub fn uuid_v4() -> io::Result<String> {
    let mut bytes = [0u8; 16];
    std::fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    // Version 4, RFC 4122 variant.
    bytes[6] = (bytes[6] & 0x0f) | 0x40;
    bytes[8] = (bytes[8] & 0x3f) | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02x}")).collect();
    Ok(format!(
        "{}-{}-{}-{}-{}",
        &hex[0..8],
        &hex[8..12],
        &hex[12..16],
        &hex[16..20],
        &hex[20..32]
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Whether `id` is the text of a uuid v4 and nothing else.
    fn is_uuid_v4(id: &str) -> bool {
        let bytes = id.as_bytes();
        bytes.len() == 36
            && bytes.iter().enumerate().all(|(index, byte)| match index {
                8 | 13 | 18 | 23 => *byte == b'-',
                14 => *byte == b'4',
                19 => matches!(*byte, b'8' | b'9' | b'a' | b'b'),
                _ => byte.is_ascii_hexdigit() && !byte.is_ascii_uppercase(),
            })
    }

    #[test]
    fn a_minted_id_is_a_uuid_v4() {
        let id = uuid_v4().expect("the OS's random bytes");
        assert!(is_uuid_v4(&id), "{id}");
        // The shape is checked, not every 36-character hex string: a wrong
        // version or variant is refused.
        assert!(!is_uuid_v4("00000000-0000-1000-8000-000000000000"));
        assert!(!is_uuid_v4("00000000-0000-4000-c000-000000000000"));
    }

    #[test]
    fn each_minted_id_is_its_own() {
        let first = uuid_v4().expect("the OS's random bytes");
        let second = uuid_v4().expect("the OS's random bytes");
        assert_ne!(first, second);
    }

    #[test]
    fn the_placeholder_is_one_bare_shell_word() {
        // One token, so one substitution fills the args and the env; bare, so
        // a pasted line keeps it whole.
        assert_eq!(PLACEHOLDER.split_whitespace().count(), 1);
        assert!(!PLACEHOLDER.contains('\'') && !PLACEHOLDER.contains('"'));
        assert!(
            !PLACEHOLDER.contains(['$', '`', '*', '?', '[', ']', '!', '~', '#']),
            "{PLACEHOLDER}"
        );
    }
}
