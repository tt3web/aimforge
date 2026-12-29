//! Serialization contract: camelCase preset JSON, enum spellings, error JSON,
//! and the serde defaults of the layout.

use aim_engine::{
    inspect_preset, sandbox_preset, AimConfig, ChainRole, ChainStep, EngineError, ErrorCode,
    Layout, OutputConfig, PointerChain, Preset, Provider, ScanCompare, ScanValueType, SignatureDef,
    SignatureKind, SinkKind, VirtualProcess, SANDBOX_MODULE_BASE,
};
use serde_json::{json, Value};

#[test]
fn preset_json_uses_camel_case_and_round_trips() {
    let preset = sandbox_preset();
    let text = serde_json::to_string(&preset).expect("serialize preset");
    let value: Value = serde_json::from_str(&text).expect("parse preset JSON");

    // Top-level keys.
    for key in [
        "schemaVersion",
        "id",
        "gameId",
        "name",
        "game",
        "build",
        "provider",
        "process",
        "module",
        "sigset",
        "chains",
        "layout",
        "bones",
        "aim",
        "output",
        "hotkeys",
        "createdAt",
        "updatedAt",
    ] {
        assert!(
            value.get(key).is_some(),
            "missing top-level key {key} in {text}"
        );
    }
    assert!(value.get("schema_version").is_none());
    assert_eq!(value["schemaVersion"], 1);
    assert_eq!(value["gameId"], "range9");
    assert_eq!(value["provider"], "mem");
    assert_eq!(value["id"], "preset_sandbox_default");
    assert_eq!(value["name"], "Range 9 · Default");
    assert_eq!(value["build"], "1.0.0-sim");

    // Signatures.
    let sig = &value["sigset"][0];
    assert_eq!(sig["id"], "sig_entity_list");
    assert_eq!(sig["label"], "Entity list");
    assert_eq!(sig["kind"], "rip32");
    assert_eq!(sig["xrefOffset"], 3);
    assert_eq!(sig["addend"], 0);
    assert_eq!(sig["pattern"], "48 8B 05 ?? ?? ?? ?? 48 85 C0 74 12");
    assert!(sig.get("xref_offset").is_none());
    assert_eq!(value["sigset"].as_array().expect("sigset array").len(), 3);

    // Chains.
    let chain = &value["chains"][0];
    assert_eq!(chain["role"], "entityList");
    assert_eq!(chain["signatureId"], "sig_entity_list");
    assert_eq!(chain["baseOffset"], 0);
    assert_eq!(chain["steps"][0]["offset"], 0);
    assert_eq!(chain["steps"][0]["deref"], true);
    assert_eq!(value["chains"][1]["role"], "localPlayer");
    assert_eq!(value["chains"][2]["role"], "viewMatrix");
    assert!(value["chains"][2]["steps"]
        .as_array()
        .expect("steps array")
        .is_empty());

    // Layout.
    let layout = &value["layout"];
    assert_eq!(layout["stride"], 0x1C0);
    assert_eq!(layout["health"], 0);
    assert_eq!(layout["team"], 4);
    assert_eq!(layout["spotted"], 8);
    assert_eq!(layout["bonematrix"], 16);
    assert_eq!(layout["boneStride"], 48);
    assert_eq!(layout["entityCount"], 24);

    // Bones, aim, output, hotkeys.
    assert_eq!(value["bones"][3]["name"], "head");
    assert_eq!(value["bones"][3]["index"], 6);
    assert_eq!(value["aim"]["deadzonePx"], 3.0);
    assert_eq!(value["aim"]["fovPx"], 240.0);
    assert_eq!(value["aim"]["maxStep"], 28.0);
    assert_eq!(value["aim"]["predictMs"], 40.0);
    assert_eq!(value["aim"]["bone"], "head");
    assert_eq!(value["output"]["sink"], "virtual");
    assert_eq!(value["output"]["hz"], 60);
    assert_eq!(value["hotkeys"]["toggle"], "F6");
    assert_eq!(value["hotkeys"]["panic"], "F8");
    assert_eq!(value["hotkeys"]["cycleBone"], "F7");
    assert_eq!(value["createdAt"], "2026-01-01T00:00:00Z");
    assert_eq!(value["updatedAt"], "2026-01-01T00:00:00Z");

    // Round trip back into Preset.
    let parsed: Preset = serde_json::from_str(&text).expect("deserialize preset");
    assert_eq!(parsed, preset);

    // A front-end JSON built by hand (camelCase, snake values) deserializes too.
    let manual: Preset = serde_json::from_value(json!({
        "schemaVersion": 1,
        "id": "p1",
        "gameId": "g1",
        "name": "Manual",
        "game": "Game",
        "build": "0.1",
        "provider": "hybrid",
        "process": "game.exe",
        "module": "game.exe",
        "sigset": [{
            "id": "sig_a",
            "label": "A",
            "pattern": "48 8B 05",
            "kind": "direct",
            "addend": 16
        }],
        "chains": [{
            "id": "chain_a",
            "role": "custom",
            "label": "Custom",
            "signatureId": "sig_a",
            "baseOffset": -8,
            "steps": [{"offset": 16, "deref": true}]
        }],
        "layout": {"stride": 256, "health": 8, "team": 12, "spotted": 16, "bonematrix": 24},
        "bones": [{"name": "head", "index": 2}],
        "aim": {"smoothing": 0.5, "deadzonePx": 2.0, "fovPx": 120.0, "maxStep": 10.0, "predictMs": 0.0, "bone": "head"},
        "output": {"sink": "udp", "port": "27015", "hz": 120},
        "hotkeys": {"toggle": "F1", "panic": "F2", "cycleBone": "F3"},
        "createdAt": "2026-01-01T00:00:00Z",
        "updatedAt": "2026-01-01T00:00:00Z"
    }))
    .expect("manual preset deserializes");
    assert_eq!(manual.provider, Provider::Hybrid);
    assert_eq!(manual.sigset[0].kind, SignatureKind::Direct);
    assert_eq!(manual.sigset[0].xref_offset, None);
    assert_eq!(manual.sigset[0].addend, 16);
    assert_eq!(manual.chains[0].role, ChainRole::Custom);
    assert_eq!(manual.chains[0].base_offset, -8);
    assert_eq!(manual.layout.bone_stride, 48, "boneStride defaults to 48");
    assert_eq!(manual.layout.entity_count, 32, "entityCount defaults to 32");
    assert_eq!(manual.output.sink, SinkKind::Udp);
}

#[test]
fn enum_spellings_match_the_contract() {
    let to_value = |value: &dyn erased::Ser| value.to_json();
    // Provider: lowercase.
    assert_eq!(to_value(&Provider::Cv), json!("cv"));
    assert_eq!(to_value(&Provider::Mem), json!("mem"));
    assert_eq!(to_value(&Provider::Hybrid), json!("hybrid"));
    // SignatureKind: camelCase (already lowercase words).
    assert_eq!(to_value(&SignatureKind::Direct), json!("direct"));
    assert_eq!(to_value(&SignatureKind::Rip32), json!("rip32"));
    // ChainRole: camelCase.
    assert_eq!(to_value(&ChainRole::EntityList), json!("entityList"));
    assert_eq!(to_value(&ChainRole::LocalPlayer), json!("localPlayer"));
    assert_eq!(to_value(&ChainRole::ViewMatrix), json!("viewMatrix"));
    assert_eq!(to_value(&ChainRole::Custom), json!("custom"));
    // SinkKind: lowercase.
    assert_eq!(to_value(&SinkKind::SendInput), json!("sendinput"));
    assert_eq!(to_value(&SinkKind::Serial), json!("serial"));
    assert_eq!(to_value(&SinkKind::Udp), json!("udp"));
    assert_eq!(to_value(&SinkKind::Virtual), json!("virtual"));
    // Scan types: lowercase.
    assert_eq!(to_value(&ScanValueType::I32), json!("i32"));
    assert_eq!(to_value(&ScanValueType::F64), json!("f64"));
    assert_eq!(to_value(&ScanCompare::Changed), json!("changed"));
    assert_eq!(to_value(&ScanCompare::Unchanged), json!("unchanged"));
    assert_eq!(to_value(&ScanCompare::Exact), json!("exact"));
    assert_eq!(to_value(&ScanCompare::Increased), json!("increased"));
    assert_eq!(to_value(&ScanCompare::Decreased), json!("decreased"));
    // Round trips through serde.
    let provider: Provider = serde_json::from_str("\"cv\"").expect("cv");
    assert_eq!(provider, Provider::Cv);
    let sink: SinkKind = serde_json::from_str("\"sendinput\"").expect("sendinput");
    assert_eq!(sink, SinkKind::SendInput);
    let role: ChainRole = serde_json::from_str("\"viewMatrix\"").expect("viewMatrix");
    assert_eq!(role, ChainRole::ViewMatrix);
    assert!(serde_json::from_str::<ChainRole>("\"ViewMatrix\"").is_err());
    let scan_type: ScanValueType = serde_json::from_str("\"u32\"").expect("u32");
    assert_eq!(scan_type, ScanValueType::U32);
    assert!(serde_json::from_str::<ScanValueType>("\"U32\"").is_err());
}

/// Tiny helper so the enum assertions stay one-liners.
mod erased {
    pub trait Ser {
        fn to_json(&self) -> serde_json::Value;
    }
    impl<T: serde::Serialize> Ser for T {
        fn to_json(&self) -> serde_json::Value {
            serde_json::to_value(self).expect("serializes")
        }
    }
}

#[test]
fn error_json_is_snake_case_and_omits_missing_context() {
    let error = EngineError::new(
        ErrorCode::SignatureNotFound,
        "signature 'X' (sig_x) not found",
    );
    let value = serde_json::to_value(&error).expect("serialize error");
    assert_eq!(value["code"], "signature_not_found");
    assert_eq!(value["message"], "signature 'X' (sig_x) not found");
    assert!(
        value.get("context").is_none(),
        "context is skipped when absent: {value}"
    );
    assert_eq!(error.to_string(), "signature 'X' (sig_x) not found");

    let with_context = error.clone().with_context("test.exe");
    let value = serde_json::to_value(&with_context).expect("serialize error");
    assert_eq!(value["context"], "test.exe");
    assert_eq!(
        value["message"],
        "signature 'X' (sig_x) not found (test.exe)"
    );
    assert_eq!(
        with_context.to_string(),
        "signature 'X' (sig_x) not found (test.exe)"
    );

    // with_stored_context keeps the message untouched.
    let stored = EngineError::new(
        ErrorCode::SignatureNotFound,
        "signature 'X' (sig_x) not found in module 'test.exe'",
    )
    .with_stored_context("test.exe");
    assert_eq!(stored.context.as_deref(), Some("test.exe"));
    assert_eq!(
        stored.to_string(),
        "signature 'X' (sig_x) not found in module 'test.exe'"
    );

    // Every code has a stable snake_case spelling.
    let codes = [
        (ErrorCode::PatternInvalid, "pattern_invalid"),
        (ErrorCode::SignatureNotFound, "signature_not_found"),
        (ErrorCode::SignatureInvalidXref, "signature_invalid_xref"),
        (
            ErrorCode::ResolvedAddressInvalid,
            "resolved_address_invalid",
        ),
        (ErrorCode::ProcessNotFound, "process_not_found"),
        (ErrorCode::ProcessAttachFailed, "process_attach_failed"),
        (ErrorCode::ModuleNotFound, "module_not_found"),
        (ErrorCode::ModuleTooLarge, "module_too_large"),
        (ErrorCode::PeHeaderInvalid, "pe_header_invalid"),
        (ErrorCode::ReadFailed, "read_failed"),
        (ErrorCode::RegionQueryFailed, "region_query_failed"),
        (ErrorCode::ChainInvalidBase, "chain_invalid_base"),
        (ErrorCode::ChainInvalidPointer, "chain_invalid_pointer"),
        (ErrorCode::ChainUnreadable, "chain_unreadable"),
        (ErrorCode::ChainEmpty, "chain_empty"),
        (ErrorCode::ModelMissing, "model_missing"),
        (ErrorCode::ModelError, "model_error"),
        (ErrorCode::InferenceFailed, "inference_failed"),
        (ErrorCode::SinkUnavailable, "sink_unavailable"),
        (ErrorCode::SinkWriteFailed, "sink_write_failed"),
        (ErrorCode::Unsupported, "unsupported"),
        (ErrorCode::InvalidRequest, "invalid_request"),
    ];
    for (code, expected) in codes {
        assert_eq!(
            serde_json::to_value(code).expect("serialize code"),
            json!(expected)
        );
    }
}

#[test]
fn runtime_report_types_serialize_in_camel_case() {
    let process = VirtualProcess::new();
    let preset = sandbox_preset();
    let module = process.module_bytes().to_vec();
    let inspection = inspect_preset(&process, SANDBOX_MODULE_BASE, &module, &preset);
    let value: Value = serde_json::to_value(&inspection).expect("serialize inspection");
    assert_eq!(value["ok"], true);
    assert!(value.get("firstFault").is_some());
    assert!(value["firstFault"].is_null());
    let signature = &value["signatures"][0];
    assert!(signature.get("matchCount").is_some());
    assert!(signature.get("matchAddress").is_some());
    assert!(signature.get("match_count").is_none());
    assert_eq!(signature["ok"], true);
    let chain = &value["chains"][0];
    assert_eq!(chain["role"], "entityList");
    assert_eq!(chain["ok"], true);
    assert!(chain.get("hops").is_some());
    assert_eq!(chain["error"], Value::Null);

    // TickOutput / ScreenTarget.
    let bindings =
        aim_engine::bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset).expect("bind");
    let mut runtime = aim_engine::AimRuntime::new(preset, aim_engine::SANDBOX_SCREEN);
    let tick = runtime
        .tick(&process, &bindings, process.time_ms())
        .expect("tick");
    let value: Value = serde_json::to_value(&tick).expect("serialize tick");
    for key in [
        "targets",
        "targetIndex",
        "target",
        "moveDx",
        "moveDy",
        "readErrors",
        "slots",
    ] {
        assert!(value.get(key).is_some(), "missing TickOutput key {key}");
    }
    let target = &value["targets"][0];
    for key in [
        "index",
        "x",
        "y",
        "depth",
        "health",
        "team",
        "enemy",
        "visible",
        "inFov",
        "distancePx",
    ] {
        assert!(target.get(key).is_some(), "missing ScreenTarget key {key}");
    }
    assert!(target.get("in_fov").is_none());
    assert!(target.get("distancePx").is_some());

    // Bindings serialize in camelCase too.
    let value: Value = serde_json::to_value(&bindings).expect("serialize bindings");
    for key in ["entityList", "localPlayer", "viewMatrix", "signatures"] {
        assert!(
            value.get(key).is_some(),
            "missing ResolvedBindings key {key}"
        );
    }
    assert!(
        value.get("dynamicEntityList").is_none(),
        "a fixed entity list must not emit dynamicEntityList"
    );
}

#[test]
fn structural_types_round_trip_through_json() {
    let layout = Layout {
        stride: 0x1C0,
        health: 0,
        team: 4,
        spotted: 8,
        bonematrix: 16,
        bone_stride: 48,
        entity_count: 24,
    };
    let text = serde_json::to_string(&layout).expect("layout");
    assert!(text.contains("\"boneStride\":48"));
    assert!(text.contains("\"entityCount\":24"));
    assert_eq!(
        serde_json::from_str::<Layout>(&text).expect("layout back"),
        layout
    );

    let sig = SignatureDef {
        id: "s".into(),
        label: "L".into(),
        pattern: "90".into(),
        kind: SignatureKind::Rip32,
        xref_offset: Some(1),
        addend: -4,
    };
    let text = serde_json::to_string(&sig).expect("sig");
    assert!(text.contains("\"xrefOffset\":1"));
    assert!(text.contains("\"addend\":-4"));
    assert_eq!(
        serde_json::from_str::<SignatureDef>(&text).expect("sig back"),
        sig
    );

    let chain = PointerChain {
        id: "c".into(),
        role: ChainRole::Custom,
        label: "C".into(),
        signature_id: "s".into(),
        base_offset: 8,
        steps: vec![
            ChainStep {
                offset: 16,
                deref: true,
            },
            ChainStep {
                offset: -8,
                deref: false,
            },
        ],
        count_offset: None,
        max_slots: None,
    };
    let text = serde_json::to_string(&chain).expect("chain");
    assert!(text.contains("\"signatureId\":\"s\""));
    assert!(text.contains("\"baseOffset\":8"));
    assert!(
        !text.contains("countOffset") && !text.contains("maxSlots"),
        "a chain without dynamic fields must not serialize them: {text}"
    );
    assert_eq!(
        serde_json::from_str::<PointerChain>(&text).expect("chain back"),
        chain
    );

    // A seed-style chain JSON without the new keys still parses as a fixed list.
    let legacy: PointerChain = serde_json::from_value(json!({
        "id": "c",
        "role": "entityList",
        "label": "C",
        "signatureId": "s",
        "baseOffset": 0,
        "steps": [],
    }))
    .expect("legacy chain");
    assert_eq!(legacy.count_offset, None);
    assert_eq!(legacy.max_slots, None);

    // Dynamic entity list fields round-trip in camelCase.
    let dynamic = PointerChain {
        count_offset: Some(-16),
        max_slots: Some(128),
        ..chain
    };
    let value = serde_json::to_value(&dynamic).expect("dynamic chain");
    assert_eq!(value["countOffset"], -16);
    assert_eq!(value["maxSlots"], 128);
    assert_eq!(
        serde_json::from_value::<PointerChain>(value).expect("dynamic back"),
        dynamic
    );

    let aim = AimConfig {
        smoothing: 0.35,
        deadzone_px: 3.0,
        fov_px: 240.0,
        max_step: 28.0,
        predict_ms: 40.0,
        bone: "head".into(),
        fov_y_deg: None,
    };
    let value = serde_json::to_value(&aim).expect("aim");
    assert_eq!(value["predictMs"], 40.0);
    let output = OutputConfig {
        sink: SinkKind::Udp,
        port: "27015".into(),
        hz: 60,
    };
    let value = serde_json::to_value(&output).expect("output");
    assert_eq!(value, json!({"sink": "udp", "port": "27015", "hz": 60}));
}
