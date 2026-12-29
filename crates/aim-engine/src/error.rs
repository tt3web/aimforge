//! Error types shared by every module of the aim engine.
//!
//! Every fallible public function returns [`EngineResult<T>`], a plain
//! `Result<T, EngineError>`.  An [`EngineError`] carries a stable machine code
//! ([`ErrorCode`], serialised as `snake_case`), a human message that names the
//! broken item (signature label + id, chain label + step, address in hex, ...)
//! and an optional context string (module name, process, ...).

use serde::Serialize;

/// Stable, machine-readable error codes. Serialised as `snake_case`
/// (`"signature_not_found"`, `"chain_invalid_pointer"`, ...).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum ErrorCode {
    /// An AOB pattern could not be parsed (bad token, empty pattern).
    PatternInvalid,
    /// The AOB pattern matched nothing in the module image.
    SignatureNotFound,
    /// A rip32 signature has no usable `xref_offset` for its pattern.
    SignatureInvalidXref,
    /// The resolved address is not a canonical user-mode address (or, for
    /// direct signatures, points outside the module image).
    ResolvedAddressInvalid,
    /// The requested process is not running.
    ProcessNotFound,
    /// The process or one of its snapshots could not be opened.
    ProcessAttachFailed,
    /// The requested module is not loaded in the process.
    ModuleNotFound,
    /// The module image is larger than the configured read limit.
    ModuleTooLarge,
    /// The module's PE header is missing or malformed.
    PeHeaderInvalid,
    /// A memory read failed (bad address, protected page, ...).
    ReadFailed,
    /// `VirtualQueryEx` failed for the given address.
    RegionQueryFailed,
    /// The pointer chain base is not a valid user-mode address.
    ChainInvalidBase,
    /// A pointer chain step read or computed an invalid pointer.
    ChainInvalidPointer,
    /// The pointer chain resolved to an address that cannot be read.
    ChainUnreadable,
    /// Reserved for an empty chain request.
    ChainEmpty,
    /// The ONNX model file is missing.
    ModelMissing,
    /// The ONNX model could not be loaded.
    ModelError,
    /// Running the ONNX model (or preparing its input) failed.
    InferenceFailed,
    /// An output sink could not be opened (UDP bind, serial port, ...).
    SinkUnavailable,
    /// Writing to an output sink failed.
    SinkWriteFailed,
    /// The operation is only available on Windows.
    Unsupported,
    /// The caller supplied an invalid request (bad alignment, bad dims, ...).
    InvalidRequest,
}

/// The single error type of the aim engine.
///
/// `Display` prints the `message`; `context` holds the surrounding scope
/// (for example the module name for a missing signature) and is omitted from
/// the JSON when absent.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error, Serialize)]
#[error("{message}")]
pub struct EngineError {
    /// Stable machine-readable code.
    pub code: ErrorCode,
    /// Human-readable message naming the broken item.
    pub message: String,
    /// Optional scope (module name, process, ...), skipped when `None`.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub context: Option<String>,
}

impl EngineError {
    /// Creates an error with `code` and `message`, without context.
    pub fn new(code: ErrorCode, message: impl Into<String>) -> Self {
        Self {
            code,
            message: message.into(),
            context: None,
        }
    }

    /// Stores `ctx` as the error context and appends ` (ctx)` to the message,
    /// so the `Display` form keeps the extra scope. An empty context is
    /// ignored.
    pub fn with_context(mut self, ctx: impl Into<String>) -> Self {
        let ctx = ctx.into();
        if !ctx.is_empty() {
            self.message = format!("{} ({})", self.message, ctx);
            self.context = Some(ctx);
        }
        self
    }

    /// Stores `ctx` as the error context without touching the message (used
    /// when the message already embeds the scope, e.g. the module name of a
    /// missing signature).
    pub fn with_stored_context(mut self, ctx: impl Into<String>) -> Self {
        let ctx = ctx.into();
        if !ctx.is_empty() {
            self.context = Some(ctx);
        }
        self
    }

    /// Convenience constructor for the "Windows only" stubs.
    pub fn unsupported(feature: &str) -> Self {
        Self::new(
            ErrorCode::Unsupported,
            format!("{feature} is only available on Windows"),
        )
    }
}

/// Result alias used across the crate.
pub type EngineResult<T> = Result<T, EngineError>;
