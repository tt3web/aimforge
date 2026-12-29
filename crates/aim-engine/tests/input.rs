//! Tests for `input`: virtual sink, UDP datagrams, serial failures and the
//! SendInput constructor. No test calls `SendInputSink::send`, so the real
//! mouse is never moved.

use std::net::UdpSocket;
use std::time::Duration;

use aim_engine::{
    create_sink, ErrorCode, InputSink, OutputConfig, SendInputSink, SerialSink, SinkKind, UdpSink,
    VirtualSink,
};

const READ_TIMEOUT: Duration = Duration::from_secs(5);

fn recv_pair(listener: &UdpSocket) -> (i32, i32) {
    let mut buffer = [0u8; 16];
    let (received, _) = listener
        .recv_from(&mut buffer)
        .expect("datagram must arrive");
    assert_eq!(received, 8, "every datagram is exactly 8 bytes");
    let dx = i32::from_le_bytes([buffer[0], buffer[1], buffer[2], buffer[3]]);
    let dy = i32::from_le_bytes([buffer[4], buffer[5], buffer[6], buffer[7]]);
    (dx, dy)
}

#[test]
fn virtual_sink_collects_deltas_and_create_sink_returns_it() {
    let mut sink = VirtualSink::new();
    assert_eq!(sink.name(), "virtual");
    assert_eq!(sink.len(), 0);
    assert!(sink.is_empty());

    sink.send(1.5, -2.25).expect("send");
    sink.send(0.25, 0.5).expect("send");
    sink.send(f32::NAN, f32::INFINITY)
        .expect("non-finite deltas are neutralised");
    assert_eq!(sink.len(), 3);
    let deltas = sink.take();
    assert_eq!(deltas, vec![(1.5, -2.25), (0.25, 0.5), (0.0, 0.0)]);
    assert_eq!(sink.len(), 0);
    assert!(sink.take().is_empty());

    let output = OutputConfig {
        sink: SinkKind::Virtual,
        port: String::new(),
        hz: 60,
    };
    let mut boxed = create_sink(&output).expect("virtual sink");
    assert_eq!(boxed.name(), "virtual");
    boxed.send(3.0, 4.0).expect("send through the trait object");
    assert_eq!(boxed.name(), "virtual");

    // The default sink of the sandbox preset is the virtual sink.
    let sandbox_output = aim_engine::sandbox_preset().output;
    assert_eq!(sandbox_output.sink, SinkKind::Virtual);
    assert_eq!(
        create_sink(&sandbox_output).expect("sandbox sink").name(),
        "virtual"
    );
}

#[test]
fn udp_sink_sends_eight_byte_little_endian_datagrams() {
    let listener = UdpSocket::bind("127.0.0.1:0").expect("bind listener");
    listener
        .set_read_timeout(Some(READ_TIMEOUT))
        .expect("set read timeout");
    let port = listener.local_addr().expect("local addr").port();

    // Explicit host:port.
    let mut sink = UdpSink::connect(&format!("127.0.0.1:{port}")).expect("connect");
    assert_eq!(sink.name(), "udp");
    assert_eq!(sink.target(), format!("127.0.0.1:{port}"));
    sink.send(5.0, -3.0).expect("send");
    assert_eq!(recv_pair(&listener), (5, -3));

    // Fractional parts accumulate across sends: 0.6 → 0 then 0.6 + 0.6 → 1.
    sink.send(0.6, -0.4).expect("send");
    assert_eq!(recv_pair(&listener), (0, 0));
    sink.send(0.6, -0.7).expect("send");
    assert_eq!(recv_pair(&listener), (1, -1));

    // Deltas beyond i32 saturate instead of wrapping.
    sink.send(1e20, -1e20).expect("send huge delta");
    assert_eq!(recv_pair(&listener), (i32::MAX, i32::MIN));

    // A bare port number means 127.0.0.1:<port>.
    let mut bare = UdpSink::connect(&port.to_string()).expect("bare port");
    assert_eq!(bare.target(), format!("127.0.0.1:{port}"));
    bare.send(-2.0, 7.0).expect("send");
    assert_eq!(recv_pair(&listener), (-2, 7));

    // create_sink wires the UDP sink through OutputConfig.
    let output = OutputConfig {
        sink: SinkKind::Udp,
        port: format!("127.0.0.1:{port}"),
        hz: 60,
    };
    let mut boxed = create_sink(&output).expect("udp sink");
    assert_eq!(boxed.name(), "udp");
    boxed.send(9.0, -8.0).expect("send");
    assert_eq!(recv_pair(&listener), (9, -8));

    // Invalid addresses fail with SinkUnavailable naming the address.
    let error = UdpSink::connect("   ").expect_err("empty address");
    assert_eq!(error.code, ErrorCode::SinkUnavailable);
    let error = UdpSink::connect("not a valid address").expect_err("garbage address");
    assert_eq!(error.code, ErrorCode::SinkUnavailable);
    assert!(
        error.message.contains("not a valid address"),
        "message: {}",
        error.message
    );
    let output = OutputConfig {
        sink: SinkKind::Udp,
        port: String::new(),
        hz: 60,
    };
    assert_eq!(
        create_sink(&output).err().expect("empty udp port").code,
        ErrorCode::SinkUnavailable
    );
}

#[test]
fn serial_sink_reports_bogus_ports_and_bad_specs() {
    let allowed = [
        ErrorCode::SinkUnavailable,
        ErrorCode::SinkWriteFailed,
        ErrorCode::Unsupported,
    ];

    // COM254 does not exist on a normal machine: opening must fail cleanly.
    let error = SerialSink::open("COM254@115200").expect_err("COM254 must not open");
    assert!(
        allowed.contains(&error.code),
        "unexpected code {:?}: {}",
        error.code,
        error.message
    );
    assert!(
        error.message.contains("COM254"),
        "message: {}",
        error.message
    );

    let error = SerialSink::open("COM254").expect_err("COM254 must not open");
    assert!(
        allowed.contains(&error.code),
        "unexpected code {:?}: {}",
        error.code,
        error.message
    );
    assert!(
        error.message.contains("COM254"),
        "message: {}",
        error.message
    );

    let output = OutputConfig {
        sink: SinkKind::Serial,
        port: "COM254".to_string(),
        hz: 60,
    };
    let error = create_sink(&output)
        .err()
        .expect("bogus serial port must fail");
    assert!(
        allowed.contains(&error.code),
        "unexpected code {:?}: {}",
        error.code,
        error.message
    );

    // Malformed specs are rejected before touching the OS.
    let error = SerialSink::open("").expect_err("empty port");
    assert_eq!(error.code, ErrorCode::SinkUnavailable);
    let error = SerialSink::open("COM3@fast").expect_err("bad baud");
    assert_eq!(error.code, ErrorCode::SinkUnavailable);
    assert!(
        error.message.contains("COM3@fast"),
        "message: {}",
        error.message
    );
    let error = SerialSink::open("@115200").expect_err("missing port name");
    assert_eq!(error.code, ErrorCode::SinkUnavailable);
    let output = OutputConfig {
        sink: SinkKind::Serial,
        port: String::new(),
        hz: 60,
    };
    assert_eq!(
        create_sink(&output).err().expect("empty serial port").code,
        ErrorCode::SinkUnavailable
    );
}

#[test]
fn send_input_sink_constructs_without_injecting_anything() {
    // NOTE: `send()` is intentionally never called here: it would move the
    // real mouse cursor. Only construction and the sink name are checked.
    #[cfg(windows)]
    {
        let sink = SendInputSink::new().expect("SendInput sink is available on Windows");
        assert_eq!(sink.name(), "sendinput");
        let output = OutputConfig {
            sink: SinkKind::SendInput,
            port: String::new(),
            hz: 60,
        };
        let boxed = create_sink(&output).expect("SendInput sink");
        assert_eq!(boxed.name(), "sendinput");
    }
    #[cfg(not(windows))]
    {
        let error = SendInputSink::new()
            .err()
            .expect("SendInput is Windows only");
        assert_eq!(error.code, ErrorCode::Unsupported);
        let output = OutputConfig {
            sink: SinkKind::SendInput,
            port: String::new(),
            hz: 60,
        };
        assert_eq!(
            create_sink(&output)
                .err()
                .expect("SendInput is Windows only")
                .code,
            ErrorCode::Unsupported
        );
    }
}

#[test]
fn all_sinks_are_send() {
    fn assert_send<T: Send>() {}
    assert_send::<VirtualSink>();
    assert_send::<SendInputSink>();
    assert_send::<UdpSink>();
    assert_send::<SerialSink>();
    assert_send::<Box<dyn aim_engine::InputSink>>();
}
