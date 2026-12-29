//! Output sinks that deliver aim deltas to a mouse or to an external device.
//!
//! * [`VirtualSink`] – records deltas in memory (simulator / tests / preview).
//! * [`SendInputSink`] – injects relative mouse movement with `SendInput`.
//! * [`UdpSink`] – sends an 8-byte datagram (`i32 dx`, `i32 dy`, LE).
//! * [`SerialSink`] – writes a 6-byte packet (`A5`, `i16 dx` LE, `i16 dy` LE,
//!   `5A`) to a serial port (`COM3` or `COM3@115200`).
//!
//! Every sink accumulates the fractional part of each axis so slow 60 Hz aim
//! corrections are not lost to integer truncation.

use std::net::UdpSocket;

use crate::error::{EngineError, EngineResult, ErrorCode};
use crate::types::{OutputConfig, SinkKind};

/// A destination for per-tick aim deltas, in screen pixels.
pub trait InputSink: Send {
    /// Sends one delta. Implementations clamp and accumulate fractions as
    /// needed for their transport.
    fn send(&mut self, dx: f32, dy: f32) -> EngineResult<()>;
    /// Short stable name of the sink (`virtual`, `sendinput`, `udp`, `serial`).
    fn name(&self) -> &'static str;
}

/// Creates the sink described by an [`OutputConfig`].
///
/// `SinkKind::Hid` is a stub in this build and fails here, before any session
/// starts, with [`ErrorCode::SinkUnavailable`] instead of silently dropping
/// input.
pub fn create_sink(output: &OutputConfig) -> EngineResult<Box<dyn InputSink>> {
    match output.sink {
        SinkKind::Virtual => Ok(Box::new(VirtualSink::new())),
        SinkKind::SendInput => Ok(Box::new(SendInputSink::relative()?)),
        SinkKind::SendInputAbsolute => Ok(Box::new(SendInputSink::absolute()?)),
        SinkKind::Hid => Err(EngineError::new(
            ErrorCode::SinkUnavailable,
            "HID sink is not implemented in this build (stub): use sendinput, sendinputAbsolute, serial, udp or virtual",
        )),
        SinkKind::Serial => Ok(Box::new(SerialSink::open(&output.port)?)),
        SinkKind::Udp => Ok(Box::new(UdpSink::connect(&output.port)?)),
        SinkKind::Angle => Ok(Box::new(AngleSink)),
    }
}

/// Placeholder sink for [`SinkKind::Angle`]. The real write happens in the aim
/// worker tick, which owns the target memory reader and the resolved local
/// player address; calling `send` here means the worker bypassed that path and
/// is reported loud instead of silently dropping deltas.
pub struct AngleSink;

impl InputSink for AngleSink {
    fn send(&mut self, _dx: f32, _dy: f32) -> EngineResult<()> {
        Err(EngineError::new(
            ErrorCode::SinkWriteFailed,
            "angle sink writes to target memory and is applied by the aim worker tick, not by InputSink::send",
        ))
    }

    fn name(&self) -> &'static str {
        "angle"
    }
}

fn finite_or_zero(value: f32) -> f64 {
    if value.is_finite() {
        value as f64
    } else {
        0.0
    }
}

/// Accumulates `value` into the fractional remainder and returns the whole
/// part (saturating at the `i64` range).
fn accumulate(frac: &mut f64, value: f32) -> i64 {
    let total = *frac + finite_or_zero(value);
    let whole = total.trunc();
    *frac = total - whole;
    // float → int casts saturate in Rust, so huge deltas clamp safely.
    whole as i64
}

fn clamp_i32(value: i64) -> i32 {
    value.clamp(i32::MIN as i64, i32::MAX as i64) as i32
}

fn clamp_i16(value: i64) -> i16 {
    value.clamp(i16::MIN as i64, i16::MAX as i64) as i16
}

// ---------------------------------------------------------------------------
// Virtual sink
// ---------------------------------------------------------------------------

/// In-memory sink: collects every delta so the simulator, tests and the UI
/// preview can inspect what the aim loop emitted.
#[derive(Clone, Debug, Default)]
pub struct VirtualSink {
    deltas: Vec<(f32, f32)>,
}

impl VirtualSink {
    /// Creates an empty virtual sink.
    pub fn new() -> Self {
        Self { deltas: Vec::new() }
    }

    /// Removes and returns every recorded delta, in send order.
    pub fn take(&mut self) -> Vec<(f32, f32)> {
        std::mem::take(&mut self.deltas)
    }

    /// Number of deltas recorded so far.
    pub fn len(&self) -> usize {
        self.deltas.len()
    }

    /// Whether no delta has been recorded yet.
    pub fn is_empty(&self) -> bool {
        self.deltas.is_empty()
    }
}

impl InputSink for VirtualSink {
    fn send(&mut self, dx: f32, dy: f32) -> EngineResult<()> {
        self.deltas.push((
            if dx.is_finite() { dx } else { 0.0 },
            if dy.is_finite() { dy } else { 0.0 },
        ));
        Ok(())
    }

    fn name(&self) -> &'static str {
        "virtual"
    }
}

// ---------------------------------------------------------------------------
// SendInput sink
// ---------------------------------------------------------------------------

/// How [`SendInputSink`] injects motion.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SendInputMode {
    /// `MOUSEEVENTF_MOVE` with relative dx/dy (the default).
    Relative,
    /// `MOUSEEVENTF_MOVE | MOUSEEVENTF_ABSOLUTE`: the sink tracks the cursor
    /// with `GetCursorPos`, adds the delta and re-emits the new position
    /// normalized to the primary monitor (0..65535).
    Absolute,
}

/// Injects mouse movement with `SendInput`.
///
/// The Windows implementation accumulates fractional pixels; on other
/// platforms the constructors return [`ErrorCode::Unsupported`].
#[derive(Debug)]
pub struct SendInputSink {
    mode: SendInputMode,
    #[cfg(windows)]
    frac_x: f64,
    #[cfg(windows)]
    frac_y: f64,
}

impl SendInputSink {
    /// Relative sink (same as [`SendInputSink::relative`]).
    pub fn new() -> EngineResult<Self> {
        Self::relative()
    }

    /// Creates the default relative sink. Never injects anything until
    /// [`InputSink::send`] is called.
    #[cfg(windows)]
    pub fn relative() -> EngineResult<Self> {
        Ok(Self {
            mode: SendInputMode::Relative,
            frac_x: 0.0,
            frac_y: 0.0,
        })
    }

    /// Creates an absolute sink.
    #[cfg(windows)]
    pub fn absolute() -> EngineResult<Self> {
        Ok(Self {
            mode: SendInputMode::Absolute,
            frac_x: 0.0,
            frac_y: 0.0,
        })
    }

    /// Non-Windows stub: always `Unsupported`.
    #[cfg(not(windows))]
    pub fn relative() -> EngineResult<Self> {
        Err(EngineError::unsupported("the SendInput sink"))
    }

    /// Non-Windows stub: always `Unsupported`.
    #[cfg(not(windows))]
    pub fn absolute() -> EngineResult<Self> {
        Err(EngineError::unsupported("the SendInput absolute sink"))
    }

    /// The injection mode this sink was created with.
    pub fn mode(&self) -> SendInputMode {
        self.mode
    }
}

impl InputSink for SendInputSink {
    #[cfg(windows)]
    fn send(&mut self, dx: f32, dy: f32) -> EngineResult<()> {
        let step_x = clamp_i32(accumulate(&mut self.frac_x, dx));
        let step_y = clamp_i32(accumulate(&mut self.frac_y, dy));
        if step_x == 0 && step_y == 0 {
            return Ok(());
        }
        let result = match self.mode {
            SendInputMode::Relative => crate::winapi::send_input_mouse(step_x, step_y),
            SendInputMode::Absolute => crate::winapi::send_input_mouse_absolute_step(step_x, step_y),
        };
        result.map_err(|code| {
            EngineError::new(
                ErrorCode::SinkWriteFailed,
                format!(
                    "SendInput failed to inject {} mouse movement ({step_x}, {step_y}): os error {code}",
                    match self.mode {
                        SendInputMode::Relative => "relative",
                        SendInputMode::Absolute => "absolute",
                    }
                ),
            )
        })
    }

    #[cfg(not(windows))]
    fn send(&mut self, _dx: f32, _dy: f32) -> EngineResult<()> {
        Err(EngineError::unsupported("the SendInput sink"))
    }

    fn name(&self) -> &'static str {
        match self.mode {
            SendInputMode::Relative => "sendinput",
            SendInputMode::Absolute => "sendinputAbsolute",
        }
    }
}

// ---------------------------------------------------------------------------
// HID stub
// ---------------------------------------------------------------------------

/// Raw HID report sink. This build ships only the stub: `send` fails with
/// [`ErrorCode::Unsupported`] and [`create_sink`] rejects `SinkKind::Hid`
/// before a session starts.
#[derive(Debug, Default)]
pub struct HidSink;

impl HidSink {
    /// Creates the stub.
    pub fn open() -> EngineResult<Self> {
        Ok(Self)
    }
}

impl InputSink for HidSink {
    fn send(&mut self, _dx: f32, _dy: f32) -> EngineResult<()> {
        Err(EngineError::new(
            ErrorCode::Unsupported,
            "HID sink is not implemented in this build (stub)",
        ))
    }

    fn name(&self) -> &'static str {
        "hid"
    }
}

// ---------------------------------------------------------------------------
// UDP sink
// ---------------------------------------------------------------------------

/// Sends 8-byte datagrams (`i32 dx` LE, `i32 dy` LE) to a connected UDP peer.
#[derive(Debug)]
pub struct UdpSink {
    socket: UdpSocket,
    target: String,
    frac_x: f64,
    frac_y: f64,
}

impl UdpSink {
    /// Connects a UDP socket to `addr`.
    ///
    /// `addr` is `host:port`; when it contains no `:` it is treated as a bare
    /// port on `127.0.0.1` (`"27015"` → `"127.0.0.1:27015"`).
    pub fn connect(addr: &str) -> EngineResult<Self> {
        let raw = addr.trim();
        if raw.is_empty() {
            return Err(EngineError::new(
                ErrorCode::SinkUnavailable,
                "UDP sink address is empty (expected host:port, for example \"127.0.0.1:27015\")",
            ));
        }
        let target = if raw.contains(':') {
            raw.to_string()
        } else {
            format!("127.0.0.1:{raw}")
        };
        let socket = UdpSocket::bind("0.0.0.0:0").map_err(|error| {
            EngineError::new(
                ErrorCode::SinkUnavailable,
                format!("could not create a UDP socket for '{target}': {error}"),
            )
        })?;
        socket.connect(&target).map_err(|error| {
            EngineError::new(
                ErrorCode::SinkUnavailable,
                format!("UDP sink '{target}' is unavailable: {error}"),
            )
        })?;
        Ok(Self {
            socket,
            target,
            frac_x: 0.0,
            frac_y: 0.0,
        })
    }

    /// The resolved `host:port` this sink sends to.
    pub fn target(&self) -> &str {
        &self.target
    }
}

impl InputSink for UdpSink {
    fn send(&mut self, dx: f32, dy: f32) -> EngineResult<()> {
        let step_x = clamp_i32(accumulate(&mut self.frac_x, dx));
        let step_y = clamp_i32(accumulate(&mut self.frac_y, dy));
        let mut packet = [0u8; 8];
        packet[0..4].copy_from_slice(&step_x.to_le_bytes());
        packet[4..8].copy_from_slice(&step_y.to_le_bytes());
        let sent = self.socket.send(&packet).map_err(|error| {
            EngineError::new(
                ErrorCode::SinkWriteFailed,
                format!("UDP send to '{}' failed: {error}", self.target),
            )
        })?;
        if sent != packet.len() {
            return Err(EngineError::new(
                ErrorCode::SinkWriteFailed,
                format!("UDP send to '{}' wrote {sent} of 8 bytes", self.target),
            ));
        }
        Ok(())
    }

    fn name(&self) -> &'static str {
        "udp"
    }
}

// ---------------------------------------------------------------------------
// Serial sink
// ---------------------------------------------------------------------------

/// Writes 6-byte packets (`A5`, `i16 dx` LE, `i16 dy` LE, `5A`) to a serial
/// port configured as 8N1 at the requested baud rate.
///
/// The port spec is `COM3` (defaults to 115200 baud) or `COM3@115200`.
#[derive(Debug)]
pub struct SerialSink {
    port: String,
    baud: u32,
    #[cfg(windows)]
    handle: usize,
    #[cfg(windows)]
    frac_x: f64,
    #[cfg(windows)]
    frac_y: f64,
}

impl SerialSink {
    /// Opens and configures the serial port.
    ///
    /// An empty or malformed spec, or a port that cannot be opened, returns
    /// [`ErrorCode::SinkUnavailable`] naming the port. On non-Windows targets
    /// the call returns [`ErrorCode::Unsupported`].
    pub fn open(port: &str) -> EngineResult<Self> {
        let (name, baud) = parse_serial_spec(port)?;
        #[cfg(windows)]
        {
            match crate::winapi::open_serial(&name, baud) {
                Ok(handle) => Ok(Self {
                    port: name,
                    baud,
                    handle,
                    frac_x: 0.0,
                    frac_y: 0.0,
                }),
                Err(code) => Err(EngineError::new(
                    ErrorCode::SinkUnavailable,
                    format!("serial port '{name}' at {baud} baud is unavailable: os error {code}"),
                )),
            }
        }
        #[cfg(not(windows))]
        {
            Err(EngineError::new(
                ErrorCode::Unsupported,
                format!("serial port '{name}' at {baud} baud is only available on Windows"),
            ))
        }
    }

    /// The port name without the `@baud` suffix.
    pub fn port(&self) -> &str {
        &self.port
    }

    /// The configured baud rate.
    pub fn baud(&self) -> u32 {
        self.baud
    }
}

#[cfg(windows)]
impl Drop for SerialSink {
    fn drop(&mut self) {
        crate::winapi::close_handle(self.handle);
    }
}

impl InputSink for SerialSink {
    #[cfg(windows)]
    fn send(&mut self, dx: f32, dy: f32) -> EngineResult<()> {
        let step_x = clamp_i16(accumulate(&mut self.frac_x, dx));
        let step_y = clamp_i16(accumulate(&mut self.frac_y, dy));
        let mut packet = [0u8; 6];
        packet[0] = 0xA5;
        packet[1..3].copy_from_slice(&step_x.to_le_bytes());
        packet[3..5].copy_from_slice(&step_y.to_le_bytes());
        packet[5] = 0x5A;
        let written = crate::winapi::write_serial(self.handle, &packet).map_err(|code| {
            EngineError::new(
                ErrorCode::SinkWriteFailed,
                format!("serial write to '{}' failed: os error {code}", self.port),
            )
        })?;
        if written != packet.len() {
            return Err(EngineError::new(
                ErrorCode::SinkWriteFailed,
                format!("serial write to '{}' wrote {written} of 6 bytes", self.port),
            ));
        }
        Ok(())
    }

    #[cfg(not(windows))]
    fn send(&mut self, _dx: f32, _dy: f32) -> EngineResult<()> {
        Err(EngineError::new(
            ErrorCode::Unsupported,
            format!("serial port '{}' is only available on Windows", self.port),
        ))
    }

    fn name(&self) -> &'static str {
        "serial"
    }
}

/// Parses `COM3` / `COM3@115200`. Default baud rate is 115200.
fn parse_serial_spec(port: &str) -> EngineResult<(String, u32)> {
    let spec = port.trim();
    if spec.is_empty() {
        return Err(EngineError::new(
            ErrorCode::SinkUnavailable,
            "serial sink requires a port name such as \"COM3\" or \"COM3@115200\"",
        ));
    }
    let (name, baud_text) = match spec.split_once('@') {
        Some((name, baud)) => (name.trim(), Some(baud.trim())),
        None => (spec, None),
    };
    if name.is_empty() {
        return Err(EngineError::new(
            ErrorCode::SinkUnavailable,
            format!("serial port spec '{port}' has an empty port name"),
        ));
    }
    let baud = match baud_text {
        None => 115_200,
        Some(text) => match text.parse::<u32>() {
            Ok(value) if value > 0 => value,
            _ => {
                return Err(EngineError::new(
                    ErrorCode::SinkUnavailable,
                    format!("serial port spec '{port}' has an invalid baud rate '{text}'"),
                ));
            }
        },
    };
    Ok((name.to_string(), baud))
}
