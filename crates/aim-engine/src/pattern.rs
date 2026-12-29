//! Array-of-bytes (AOB) pattern parsing and scanning.
//!
//! A pattern is a whitespace separated list of tokens:
//!
//! * `48`  – exact byte
//! * `??` or `?` – any byte (mask `0x00`)
//! * `?F`  – low nibble known, high nibble unknown (value `0x0F`, mask `0x0F`)
//! * `F?`  – high nibble known, low nibble unknown (value `0xF0`, mask `0xF0`)
//!
//! Scanning uses the first fully-known byte as an anchor so only candidate
//! positions are fully checked; matches may overlap.

use crate::error::{EngineError, EngineResult, ErrorCode};

/// A parsed AOB pattern: an ordered list of `(value, mask)` tokens.
#[derive(Clone, Debug, PartialEq, Eq, Default)]
pub struct AobPattern {
    tokens: Vec<(u8, u8)>,
}

impl AobPattern {
    /// Parses a textual pattern.
    ///
    /// Returns [`ErrorCode::PatternInvalid`] when the pattern is empty or a
    /// token is malformed; the message names the 1-based token index and the
    /// offending token.
    pub fn parse(text: &str) -> EngineResult<Self> {
        let mut tokens: Vec<(u8, u8)> = Vec::new();
        for (index, raw) in text.split_whitespace().enumerate() {
            let parsed = if raw == "?" || raw == "??" {
                Some((0u8, 0u8))
            } else {
                parse_token(raw)
            };
            match parsed {
                Some(token) => tokens.push(token),
                None => {
                    return Err(EngineError::new(
                        ErrorCode::PatternInvalid,
                        format!(
                            "invalid AOB token at position {}: '{}' (expected two hex digits, '??', '?', '?F' or 'F?')",
                            index + 1,
                            raw
                        ),
                    ));
                }
            }
        }
        if tokens.is_empty() {
            return Err(EngineError::new(
                ErrorCode::PatternInvalid,
                "pattern is empty",
            ));
        }
        Ok(Self { tokens })
    }

    /// Number of tokens (bytes) in the pattern.
    pub fn len(&self) -> usize {
        self.tokens.len()
    }

    /// Whether the pattern has no tokens (only possible via `Default`).
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }

    /// The parsed `(value, mask)` tokens; a byte matches when
    /// `(byte & mask) == (value & mask)`.
    pub fn tokens(&self) -> &[(u8, u8)] {
        &self.tokens
    }

    /// Returns the offset of the first match in `data`, if any.
    pub fn find_first(&self, data: &[u8]) -> Option<usize> {
        self.find_all(data, 1).first().copied()
    }

    /// Returns every matching offset in ascending order. Matches may overlap.
    ///
    /// `limit` caps the number of offsets returned; `0` means "no limit".
    pub fn find_all(&self, data: &[u8], limit: usize) -> Vec<usize> {
        let mut out = Vec::new();
        let len = self.tokens.len();
        if len == 0 || data.len() < len {
            return out;
        }
        let anchor = self.anchor_index();
        // The anchor is only an exact byte when its mask is 0xFF; a pattern
        // made of wildcards only scans every position.
        let (anchor_value, anchor_mask) = self.tokens[anchor];
        let anchor_is_exact = anchor_mask == 0xFF;
        let last_start = data.len() - len;
        let mut i = anchor;
        let last_anchor = last_start + anchor;
        while i <= last_anchor {
            if !anchor_is_exact || data[i] == anchor_value {
                let start = i - anchor;
                if self.matches_at(data, start) {
                    out.push(start);
                    if limit > 0 && out.len() >= limit {
                        break;
                    }
                }
            }
            i += 1;
        }
        out
    }

    /// Calls `visit` with every matching start offset below `window_len`, in
    /// ascending order, without allocating.
    ///
    /// `data` must hold the complete pattern for every such start: chunked
    /// scanners pass a tail overlap of at least `len() - 1` bytes, so a match
    /// crossing a chunk boundary is still whole inside the buffer. Matches that
    /// start inside the overlap are not reported (the next window reports
    /// them), and `visit` returning `false` stops the walk.
    pub fn visit_matches_in_window(
        &self,
        data: &[u8],
        window_len: usize,
        visit: &mut dyn FnMut(usize) -> bool,
    ) {
        let len = self.tokens.len();
        if len == 0 || window_len == 0 || data.len() < len {
            return;
        }
        let anchor = self.anchor_index();
        let (anchor_value, anchor_mask) = self.tokens[anchor];
        let anchor_is_exact = anchor_mask == 0xFF;
        let max_start = window_len.min(data.len() - len + 1) - 1;
        let last_anchor = max_start + anchor;
        let mut i = anchor;
        while i <= last_anchor {
            if !anchor_is_exact || data[i] == anchor_value {
                let start = i - anchor;
                if self.matches_at(data, start) && !visit(start) {
                    return;
                }
            }
            i += 1;
        }
    }

    /// Whether the pattern matches `data` starting at `offset`.
    pub fn matches_at(&self, data: &[u8], offset: usize) -> bool {
        let len = self.tokens.len();
        if len == 0 {
            return false;
        }
        let Some(end) = offset.checked_add(len) else {
            return false;
        };
        if end > data.len() {
            return false;
        }
        for (idx, &(value, mask)) in self.tokens.iter().enumerate() {
            if (data[offset + idx] & mask) != (value & mask) {
                return false;
            }
        }
        true
    }

    /// Index of the first fully-known byte, used as scan anchor. When the
    /// pattern has no exact byte, index 0 is used and every position is
    /// checked.
    fn anchor_index(&self) -> usize {
        self.tokens
            .iter()
            .position(|&(_, mask)| mask == 0xFF)
            .unwrap_or(0)
    }
}

impl std::str::FromStr for AobPattern {
    type Err = EngineError;

    fn from_str(s: &str) -> EngineResult<Self> {
        Self::parse(s)
    }
}

fn hex_nibble(byte: u8) -> Option<u8> {
    match byte {
        b'0'..=b'9' => Some(byte - b'0'),
        b'a'..=b'f' => Some(byte - b'a' + 10),
        b'A'..=b'F' => Some(byte - b'A' + 10),
        _ => None,
    }
}

fn parse_token(token: &str) -> Option<(u8, u8)> {
    let bytes = token.as_bytes();
    if bytes.len() != 2 {
        return None;
    }
    let (hi, lo) = (bytes[0], bytes[1]);
    match (hi, lo) {
        (b'?', b'?') => Some((0x00, 0x00)),
        (b'?', low) => hex_nibble(low).map(|nibble| (nibble, 0x0F)),
        (high, b'?') => hex_nibble(high).map(|nibble| (nibble << 4, 0xF0)),
        (high, low) => match (hex_nibble(high), hex_nibble(low)) {
            (Some(h), Some(l)) => Some(((h << 4) | l, 0xFF)),
            _ => None,
        },
    }
}
