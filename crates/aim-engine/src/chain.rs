//! Pointer-chain resolution over any [`MemoryReader`].
//!
//! A chain starts at `signature_address + base_offset`, then for each step:
//!
//! * `deref == true`: read an 8-byte pointer at the current address, validate
//!   it is a readable canonical user address, and add `offset`;
//! * `deref == false`: just add `offset` to the current address.
//!
//! After the last step the resulting address must be readable (8 bytes). Every
//! failure names the chain label and, for steps, the 1-based step number.

use serde::Serialize;

use crate::error::{EngineError, EngineResult, ErrorCode};
use crate::memory::{read_u64, RegionInfo};
use crate::types::PointerChain;

/// Lowest canonical user-mode address (`0x1_0000`).
pub const CANONICAL_USER_MIN: u64 = 0x0000_0000_0001_0000;
/// Highest canonical user-mode address (`0x0000_7FFF_FFFF_FFFF`).
pub const CANONICAL_USER_MAX: u64 = 0x0000_7FFF_FFFF_FFFF;

/// Anything that can read another address space: the sandbox process, a real
/// process handle, or a mock reader in tests.
pub trait MemoryReader {
    /// Reads exactly `out.len()` bytes at `address`.
    fn read(&self, address: u64, out: &mut [u8]) -> EngineResult<()>;
    /// Whether `len` bytes starting at `address` can be read.
    fn is_readable(&self, address: u64, len: usize) -> bool;
    /// Readable committed regions, in ascending address order.
    fn regions(&self) -> EngineResult<Vec<RegionInfo>>;
    /// Highest address that can be part of a user-mode pointer.
    fn max_user_address(&self) -> u64 {
        CANONICAL_USER_MAX
    }
}

/// Whether `addr` is a canonical user-mode address
/// (`0x1_0000 ..= 0x0000_7FFF_FFFF_FFFF`).
pub fn is_canonical_user(addr: u64) -> bool {
    (CANONICAL_USER_MIN..=CANONICAL_USER_MAX).contains(&addr)
}

/// Adds a signed offset to an address, returning `None` on underflow or
/// overflow of the 64-bit address space.
pub fn add_offset(base: u64, offset: i64) -> Option<u64> {
    let value = base as i128 + offset as i128;
    if value < 0 || value > u64::MAX as i128 {
        None
    } else {
        Some(value as u64)
    }
}

/// Result of a successful chain walk: the final address and the address after
/// every step.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainTrace {
    /// Final resolved address.
    pub address: u64,
    /// Address after each step, in order.
    pub hops: Vec<u64>,
}

/// Walks `chain` starting at `signature_address`.
///
/// Errors:
/// * `ChainInvalidBase` – `signature_address + base_offset` is not a
///   canonical user address;
/// * `ChainInvalidPointer` – a step's pointer is unreadable, the pointer value
///   is not canonical, or the address after adding the step offset is not
///   canonical;
/// * `ChainUnreadable` – the final address is not readable.
pub fn resolve_chain(
    reader: &dyn MemoryReader,
    signature_address: u64,
    chain: &PointerChain,
) -> EngineResult<ChainTrace> {
    let base = match add_offset(signature_address, chain.base_offset) {
        Some(address) if is_canonical_user(address) => address,
        _ => {
            return Err(EngineError::new(
                ErrorCode::ChainInvalidBase,
                format!(
                    "chain '{}' base 0x{:X} with offset {} is not a user-mode address",
                    chain.label, signature_address, chain.base_offset
                ),
            ));
        }
    };

    let mut address = base;
    let mut hops: Vec<u64> = Vec::with_capacity(chain.steps.len());
    for (index, step) in chain.steps.iter().enumerate() {
        let number = index + 1;
        if step.deref {
            if !is_canonical_user(address) || !reader.is_readable(address, 8) {
                return Err(EngineError::new(
                    ErrorCode::ChainInvalidPointer,
                    format!(
                        "chain '{}' step {}: pointer 0x{:X} is not readable",
                        chain.label, number, address
                    ),
                ));
            }
            let pointer = match read_u64(reader, address) {
                Ok(value) => value,
                Err(_) => {
                    return Err(EngineError::new(
                        ErrorCode::ChainInvalidPointer,
                        format!(
                            "chain '{}' step {}: pointer 0x{:X} is not readable",
                            chain.label, number, address
                        ),
                    ));
                }
            };
            if !is_canonical_user(pointer) {
                return Err(EngineError::new(
                    ErrorCode::ChainInvalidPointer,
                    format!(
                        "chain '{}' step {}: pointer 0x{:X} is not a user-mode address",
                        chain.label, number, pointer
                    ),
                ));
            }
            address = match add_offset(pointer, step.offset) {
                Some(next) if is_canonical_user(next) => next,
                _ => {
                    return Err(EngineError::new(
                        ErrorCode::ChainInvalidPointer,
                        format!(
                            "chain '{}' step {}: address 0x{:X} + {} is not a user-mode address",
                            chain.label, number, pointer, step.offset
                        ),
                    ));
                }
            };
        } else {
            address = match add_offset(address, step.offset) {
                Some(next) if is_canonical_user(next) => next,
                _ => {
                    return Err(EngineError::new(
                        ErrorCode::ChainInvalidPointer,
                        format!(
                            "chain '{}' step {}: address 0x{:X} + {} is not a user-mode address",
                            chain.label, number, address, step.offset
                        ),
                    ));
                }
            };
        }
        hops.push(address);
    }

    if !is_canonical_user(address) || !reader.is_readable(address, 8) {
        return Err(EngineError::new(
            ErrorCode::ChainUnreadable,
            format!(
                "chain '{}' resolved to unreadable address 0x{:X}",
                chain.label, address
            ),
        ));
    }

    Ok(ChainTrace { address, hops })
}
