//! AOB signature resolution (direct and rip32-relative).
//!
//! `try_resolve_signature` trusts the signature's pattern to locate its match
//! and then computes an absolute address:
//!
//! * `Direct`: `module_base + match + addend`, which must stay inside the
//!   module image `[module_base, module_base + len)`.
//! * `Rip32`: `module_base + match + xref_offset + 4 + disp32 + addend`.
//!
//! Every resolved address must be a canonical user-mode address
//! (`0x1_0000 ..= 0x0000_7FFF_FFFF_FFFF`).
//!
//! There are two scan paths sharing the same address computation:
//!
//! * the slice functions (`try_resolve_signature`, `try_resolve_signature_in`)
//!   scan a full in-memory image (sandbox-sized fixtures and tests);
//! * [`try_resolve_signature_in_module`] parses the PE header of a loaded
//!   module through the [`MemoryReader`] and scans only its executable
//!   sections (plus `.rdata` when nothing matches in code) in 8 MiB chunks,
//!   so large modules are never copied whole (see [`crate::module_scan`]).

use serde::Serialize;

use crate::chain::{is_canonical_user, MemoryReader};
use crate::error::{EngineError, EngineResult, ErrorCode};
use crate::module_scan::{parse_pe, search_module_pattern};
use crate::pattern::AobPattern;
use crate::types::{SignatureDef, SignatureKind};

/// Hard cap on the number of matches recorded for one signature.
pub const MAX_SIGNATURE_MATCHES: usize = 4096;

/// A signature that resolved to an address.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ResolvedSignature {
    /// Signature id.
    pub id: String,
    /// Signature label.
    pub label: String,
    /// Absolute address of the pattern match (`module_base + match offset`).
    pub match_address: u64,
    /// Number of matches found in the module (capped at 4096).
    pub match_count: u32,
    /// Resolved absolute address.
    pub resolved: u64,
    /// The rip32 displacement that was read, when the signature is `Rip32`.
    pub disp: Option<i32>,
}

/// Result of trying to resolve one signature inside an inspection pass.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SignatureResolution {
    /// Signature id.
    pub id: String,
    /// Signature label.
    pub label: String,
    /// Whether resolution succeeded.
    pub ok: bool,
    /// The resolved address when `ok`.
    pub address: Option<u64>,
    /// Number of pattern matches found (0 when the pattern did not match or
    /// could not be parsed).
    pub match_count: u32,
    /// Absolute address of the chosen match when one was found.
    pub match_address: Option<u64>,
    /// The rip32 displacement that was read, when applicable.
    pub disp: Option<i32>,
    /// Why resolution failed, when it did.
    pub error: Option<EngineError>,
}

/// Scans `module_bytes` for `pattern` and returns every match offset (up to
/// `limit`; `0` means unlimited). Used by slice-based tests.
pub fn scan_signature_matches(
    module_bytes: &[u8],
    pattern: &str,
    limit: usize,
) -> EngineResult<Vec<usize>> {
    let parsed = AobPattern::parse(pattern)?;
    Ok(parsed.find_all(module_bytes, limit))
}

/// Resolves `def` against a module image without a module name.
///
/// A missing match produces `SignatureNotFound` with the message
/// `signature 'LABEL' (ID) not found` and no context. Use
/// [`try_resolve_signature_in`] when the module name is known so the message
/// becomes `signature 'LABEL' (ID) not found in module 'NAME'` and the name is
/// stored as the error context.
pub fn try_resolve_signature(
    module_base: u64,
    module_bytes: &[u8],
    def: &SignatureDef,
) -> EngineResult<ResolvedSignature> {
    resolve_signature(None, module_base, module_bytes, def)
}

/// Resolves `def` against a module image, naming the module in errors.
pub fn try_resolve_signature_in(
    module_name: &str,
    module_base: u64,
    module_bytes: &[u8],
    def: &SignatureDef,
) -> EngineResult<ResolvedSignature> {
    resolve_signature(Some(module_name), module_base, module_bytes, def)
}

/// Resolves `def` against the loaded module of `reader`.
///
/// The PE header is parsed through the reader and only sections with
/// `IMAGE_SCN_MEM_EXECUTE` are scanned; when nothing matches in code, `.rdata`
/// is scanned as a fallback. Ranges are clamped by `VirtualSize`, the mapped
/// size and `SizeOfImage`, skipped when uncommitted, and read in 8 MiB chunks
/// with a 256-byte tail overlap. See [`crate::module_scan`].
pub fn try_resolve_signature_in_module(
    module_name: &str,
    reader: &dyn MemoryReader,
    module_base: u64,
    module_size: u64,
    def: &SignatureDef,
) -> EngineResult<ResolvedSignature> {
    resolve_signature_module(Some(module_name), reader, module_base, module_size, def).0
}

/// Reader-based resolution that also reports how many bytes of module
/// sections were scanned (0 when the pattern or the PE header failed before
/// scanning).
pub(crate) fn resolve_signature_module(
    module_name: Option<&str>,
    reader: &dyn MemoryReader,
    module_base: u64,
    module_size: u64,
    def: &SignatureDef,
) -> (EngineResult<ResolvedSignature>, u64) {
    let pattern = match AobPattern::parse(&def.pattern) {
        Ok(pattern) => pattern,
        Err(error) => {
            return (
                Err(with_module(
                    error.with_context(signature_scope(def)),
                    module_name,
                )),
                0,
            )
        }
    };
    let headers = match parse_pe(reader, module_base, module_size) {
        Ok(headers) => headers,
        Err(error) => return (Err(with_module(error, module_name)), 0),
    };
    let search = match search_module_pattern(
        reader,
        module_base,
        module_size,
        &headers,
        &pattern,
        MAX_SIGNATURE_MATCHES,
        &|| false,
    ) {
        Ok(search) => search,
        Err(error) => return (Err(with_module(error, module_name)), 0),
    };
    let scanned_bytes = search.scanned_bytes;
    let Some(first_rva) = search.first_rva else {
        return (Err(not_found(def, module_name)), scanned_bytes);
    };
    let outcome = resolve_match(
        module_name,
        module_base,
        module_size,
        def,
        &pattern,
        first_rva,
        &search.first_bytes,
        search.match_count as u32,
    );
    (outcome, scanned_bytes)
}

/// Builds a [`SignatureResolution`] from a resolution attempt. Never fails:
/// errors are stored in the `error` field and the `ok` flag is `false`.
pub(crate) fn resolution_from_result(
    def: &SignatureDef,
    result: &EngineResult<ResolvedSignature>,
) -> SignatureResolution {
    match result {
        Ok(resolved) => SignatureResolution {
            id: def.id.clone(),
            label: def.label.clone(),
            ok: true,
            address: Some(resolved.resolved),
            match_count: resolved.match_count,
            match_address: Some(resolved.match_address),
            disp: resolved.disp,
            error: None,
        },
        Err(error) => SignatureResolution {
            id: def.id.clone(),
            label: def.label.clone(),
            ok: false,
            address: None,
            match_count: 0,
            match_address: None,
            disp: None,
            error: Some(error.clone()),
        },
    }
}

fn signature_scope(def: &SignatureDef) -> String {
    format!("signature '{}' ({})", def.label, def.id)
}

fn with_module(mut error: EngineError, module_name: Option<&str>) -> EngineError {
    if error.context.is_none() {
        if let Some(name) = module_name {
            if !name.is_empty() {
                error.context = Some(name.to_string());
            }
        }
    }
    error
}

fn not_found(def: &SignatureDef, module_name: Option<&str>) -> EngineError {
    match module_name {
        Some(name) if !name.is_empty() => EngineError::new(
            ErrorCode::SignatureNotFound,
            format!(
                "signature '{}' ({}) not found in module '{}'",
                def.label, def.id, name
            ),
        )
        .with_stored_context(name),
        _ => EngineError::new(
            ErrorCode::SignatureNotFound,
            format!("signature '{}' ({}) not found", def.label, def.id),
        ),
    }
}

fn invalid_xref(message: String, module_name: Option<&str>) -> EngineError {
    with_module(
        EngineError::new(ErrorCode::SignatureInvalidXref, message),
        module_name,
    )
}

fn invalid_resolved(message: String, module_name: Option<&str>) -> EngineError {
    with_module(
        EngineError::new(ErrorCode::ResolvedAddressInvalid, message),
        module_name,
    )
}

fn hex_i128(value: i128) -> String {
    if value < 0 {
        format!("-0x{:X}", -value)
    } else {
        format!("0x{:X}", value)
    }
}

fn resolve_signature(
    module_name: Option<&str>,
    module_base: u64,
    module_bytes: &[u8],
    def: &SignatureDef,
) -> EngineResult<ResolvedSignature> {
    let pattern = AobPattern::parse(&def.pattern)
        .map_err(|error| with_module(error.with_context(signature_scope(def)), module_name))?;
    let matches = pattern.find_all(module_bytes, MAX_SIGNATURE_MATCHES);
    if matches.is_empty() {
        return Err(not_found(def, module_name));
    }
    let first = matches[0];
    let match_count = matches.len().min(MAX_SIGNATURE_MATCHES) as u32;
    let first_bytes = &module_bytes[first..first + pattern.len()];
    resolve_match(
        module_name,
        module_base,
        module_bytes.len() as u64,
        def,
        &pattern,
        first as u64,
        first_bytes,
        match_count,
    )
}

/// Turns a located match into the resolved address of `def`: `Direct` checks
/// the address stays inside `[module_base, module_base + module_size)`,
/// `Rip32` reads the disp32 from the matched bytes at `xref_offset`.
fn resolve_match(
    module_name: Option<&str>,
    module_base: u64,
    module_size: u64,
    def: &SignatureDef,
    pattern: &AobPattern,
    match_rva: u64,
    first_bytes: &[u8],
    match_count: u32,
) -> EngineResult<ResolvedSignature> {
    let match_address = match module_base.checked_add(match_rva) {
        Some(address) => address,
        None => {
            return Err(invalid_resolved(
                format!(
                    "signature '{}' ({}) match offset 0x{:X} overflows the module base 0x{:X}",
                    def.label, def.id, match_rva, module_base
                ),
                module_name,
            ));
        }
    };

    match def.kind {
        SignatureKind::Direct => {
            let raw = module_base as i128 + match_rva as i128 + def.addend as i128;
            if raw < 0 || raw > u64::MAX as i128 {
                return Err(invalid_resolved(
                    format!(
                        "signature '{}' ({}) direct address {} (module base 0x{:X} + match 0x{:X} + addend {}) is outside the 64-bit address space",
                        def.label,
                        def.id,
                        hex_i128(raw),
                        module_base,
                        match_rva,
                        def.addend
                    ),
                    module_name,
                ));
            }
            let resolved = raw as u64;
            let module_end = module_base.checked_add(module_size);
            let inside = resolved >= module_base && module_end.map_or(false, |end| resolved < end);
            if !inside {
                let scope = module_name.filter(|name| !name.is_empty()).map_or_else(
                    || "the module".to_string(),
                    |name| format!("module '{name}'"),
                );
                return Err(invalid_resolved(
                    format!(
                        "signature '{}' ({}) direct address 0x{:X} is outside {} [0x{:X}, 0x{:X})",
                        def.label,
                        def.id,
                        resolved,
                        scope,
                        module_base,
                        module_end.unwrap_or(u64::MAX)
                    ),
                    module_name,
                ));
            }
            ensure_canonical(def, resolved, "direct address", module_name)?;
            Ok(ResolvedSignature {
                id: def.id.clone(),
                label: def.label.clone(),
                match_address,
                match_count,
                resolved,
                disp: None,
            })
        }
        SignatureKind::Rip32 => {
            let offset = match def.xref_offset {
                Some(offset)
                    if (offset as usize)
                        .checked_add(4)
                        .map_or(false, |end| end <= pattern.len()) =>
                {
                    offset
                }
                Some(offset) => {
                    return Err(invalid_xref(
                        format!(
                            "signature '{}' ({}) rip32 xref_offset {} with a 4-byte displacement exceeds the pattern length {}",
                            def.label,
                            def.id,
                            offset,
                            pattern.len()
                        ),
                        module_name,
                    ));
                }
                None => {
                    return Err(invalid_xref(
                        format!(
                            "signature '{}' ({}) is kind rip32 but has no xref_offset",
                            def.label, def.id
                        ),
                        module_name,
                    ));
                }
            };
            let disp_at = offset as usize;
            let Some(disp_bytes) = first_bytes.get(disp_at..disp_at + 4) else {
                return Err(invalid_xref(
                    format!(
                        "signature '{}' ({}) rip32 xref_offset {} points outside the module image at match 0x{:X}",
                        def.label, def.id, offset, match_rva
                    ),
                    module_name,
                ));
            };
            let disp =
                i32::from_le_bytes([disp_bytes[0], disp_bytes[1], disp_bytes[2], disp_bytes[3]]);
            let raw = module_base as i128
                + match_rva as i128
                + offset as i128
                + 4
                + disp as i128
                + def.addend as i128;
            if raw < 0 || raw > u64::MAX as i128 {
                return Err(invalid_resolved(
                    format!(
                        "signature '{}' ({}) rip32 address {} (module base 0x{:X} + match 0x{:X} + {} + 4 + disp {} + addend {}) is outside the 64-bit address space",
                        def.label,
                        def.id,
                        hex_i128(raw),
                        module_base,
                        match_rva,
                        offset,
                        disp,
                        def.addend
                    ),
                    module_name,
                ));
            }
            let resolved = raw as u64;
            ensure_canonical(def, resolved, "rip32 address", module_name)?;
            Ok(ResolvedSignature {
                id: def.id.clone(),
                label: def.label.clone(),
                match_address,
                match_count,
                resolved,
                disp: Some(disp),
            })
        }
    }
}

fn ensure_canonical(
    def: &SignatureDef,
    resolved: u64,
    what: &str,
    module_name: Option<&str>,
) -> EngineResult<()> {
    if is_canonical_user(resolved) {
        return Ok(());
    }
    Err(invalid_resolved(
        format!(
            "signature '{}' ({}) {} 0x{:X} is not a user-mode address (expected 0x10000..=0x7FFFFFFFFFFF)",
            def.label, def.id, what, resolved
        ),
        module_name,
    ))
}
