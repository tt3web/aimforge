//! Field-map pipeline tests: SHA-256 vectors, manifest lookup, named-field
//! preset construction, cache staleness, engine detection and chain validation.

use std::fs;
use std::path::PathBuf;
use std::time::{Duration, SystemTime};

use aim_engine::fieldmap::{
    build_preset, classify_engine, detect_engine, find_blob, validate_target, validate_vtable,
    CacheState, DumpCache, EngineFacts, Manifest, ManifestEntry, PeFile, PresetInputs,
};
use aim_engine::{
    bind_preset, sandbox_preset, AimTuning, ChainRole, HotkeyConfig, MemoryReader, Provider,
    RegionInfo, SinkKind, VirtualProcess, SANDBOX_MODULE_BASE, SANDBOX_SCREEN,
};

const ARENA_ENTRY: &str = r#"{
  "game": "AIMFORGE Arena",
  "module_hash": "abc123",
  "build": "0.1.0",
  "engine": "arena",
  "verified": true,
  "process": "aimforge-arena.exe",
  "module": "aimforge-arena.exe",
  "fov_y_deg": 60,
  "fields": {
    "Entity": { "health": 0, "team": 4, "spotted": 8, "bones": 16 },
    "EntityList": { "stride": 512, "count": 10 },
    "BoneMatrix": { "stride": 48 },
    "Bones": { "head": 6, "feet": 15 },
    "LocalPlayer": { "health": 0, "team": 4, "spotted": 8, "yaw": 16, "pitch": 20 }
  },
  "sigs": {
    "entityList": { "pattern": "41 46 45 4C 49 53 54 31", "kind": "direct", "base_offset": 16, "steps": [ { "deref": true, "offset": 0 } ] },
    "localPlayer": { "pattern": "41 46 4C 4F 43 41 4C 31", "kind": "direct", "base_offset": 16 },
    "viewMatrix": { "pattern": "41 46 56 49 45 57 30 31", "kind": "direct", "base_offset": 16 }
  },
  "aim": { "deadzone_px": 3, "bone": "head" },
  "output": { "sink": "angle", "hz": 60 }
}
"#;

fn inputs() -> (AimTuning, HotkeyConfig) {
    (
        AimTuning::default(),
        HotkeyConfig {
            toggle: "F6".into(),
            panic: "F8".into(),
            cycle_bone: "F7".into(),
        },
    )
}

fn build(entry: &ManifestEntry) -> aim_engine::Preset {
    let (tuning, hotkeys) = inputs();
    build_preset(
        entry,
        &PresetInputs {
            game_id: "arena",
            game_title: "AIMFORGE Arena",
            process: "catalog.exe",
            module: "catalog.exe",
            tuning: &tuning,
            hz: 60,
            now: "2026-01-01T00:00:00Z",
            hotkeys: &hotkeys,
        },
    )
    .expect("preset from field map")
}

#[test]
fn sha256_matches_the_standard_vectors() {
    use aim_engine::fieldmap::sha256_hex;
    assert_eq!(
        sha256_hex(b""),
        "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855"
    );
    assert_eq!(
        sha256_hex(b"abc"),
        "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
    );
    assert_eq!(
        sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"),
        "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1"
    );
}

#[test]
fn manifest_parses_and_finds_by_module_hash() {
    let text = format!(
        r#"{{ "schema_version": 1, "dumpers": {{ "il2cpp": {{ "name": "Il2CppDumper", "version": "1", "url": "http://x/d.exe", "sha256": "dd" }} }}, "entries": [ {ARENA_ENTRY} ] }}"#
    );
    let manifest = Manifest::parse(&text).expect("manifest");
    assert_eq!(manifest.schema_version, 1);
    let entry = manifest.find("ABC123").expect("entry by hash (case-insensitive)");
    assert_eq!(entry.game, "AIMFORGE Arena");
    assert!(manifest.find("nope").is_none());
    let dumper = manifest.dumper_for("il2cpp").expect("dumper for il2cpp");
    assert_eq!(dumper.name, "Il2CppDumper");
    assert!(Manifest::parse("{ not json").is_err());
}

#[test]
fn preset_is_built_from_names_and_tuning() {
    let entry = ManifestEntry::parse(ARENA_ENTRY).expect("entry");
    let preset = build(&entry);
    assert_eq!(preset.provider, Provider::Mem);
    assert_eq!(preset.process, "aimforge-arena.exe");
    assert_eq!(preset.layout.stride, 512);
    assert_eq!(preset.layout.health, 0);
    assert_eq!(preset.layout.team, 4);
    assert_eq!(preset.layout.spotted, 8);
    assert_eq!(preset.layout.bonematrix, 16);
    assert_eq!(preset.layout.entity_count, 10);
    assert_eq!(preset.layout.bone_stride, 48);
    assert_eq!(preset.bones.len(), 2);
    assert!(preset.bones.iter().any(|bone| bone.name == "head" && bone.index == 6));
    assert_eq!(preset.sigset.len(), 3);
    assert!(preset.sigset.iter().all(|sig| sig.kind == aim_engine::SignatureKind::Direct));
    let chain = preset.chains.iter().find(|chain| chain.role == ChainRole::EntityList).expect("entityList chain");
    assert_eq!(chain.base_offset, 16);
    assert_eq!(chain.steps.len(), 1);
    assert!(chain.steps[0].deref);
    // Default steps apply when the sig omits them.
    let local = preset.chains.iter().find(|chain| chain.role == ChainRole::LocalPlayer).expect("local chain");
    assert_eq!(local.steps.len(), 1);
    // Tuning overrides the manifest hints; deadzone/bone come from the entry.
    assert_eq!(preset.aim.smoothing, 0.35);
    assert_eq!(preset.aim.fov_px, 300.0);
    assert_eq!(preset.aim.max_step, 40.0);
    assert_eq!(preset.aim.predict_ms, 30.0);
    assert_eq!(preset.aim.deadzone_px, 3.0);
    assert_eq!(preset.aim.bone, "head");
    assert_eq!(preset.aim.fov_y_deg, Some(60.0));
    assert_eq!(preset.output.sink, SinkKind::Angle);
    assert_eq!(preset.output.hz, 60);
    let angle = preset.angle.expect("angle offsets");
    assert_eq!(angle.yaw_offset, 16);
    assert_eq!(angle.pitch_offset, 20);
}

#[test]
fn missing_field_names_the_exact_class_and_field() {
    let mut entry = ManifestEntry::parse(ARENA_ENTRY).expect("entry");
    entry.fields.get_mut("Entity").unwrap().remove("health");
    let (tuning, hotkeys) = inputs();
    let error = build_preset(
        &entry,
        &PresetInputs {
            game_id: "arena",
            game_title: "AIMFORGE Arena",
            process: "p",
            module: "m",
            tuning: &tuning,
            hz: 60,
            now: "t",
            hotkeys: &hotkeys,
        },
    )
    .expect_err("missing health");
    assert!(error.contains("Entity.health"), "{error}");
    // Angle sink without the LocalPlayer angle fields fails naming them.
    let mut entry = ManifestEntry::parse(ARENA_ENTRY).expect("entry");
    entry.fields.remove("LocalPlayer");
    let error = build_preset(
        &entry,
        &PresetInputs {
            game_id: "arena",
            game_title: "AIMFORGE Arena",
            process: "p",
            module: "m",
            tuning: &tuning,
            hz: 60,
            now: "t",
            hotkeys: &hotkeys,
        },
    )
    .expect_err("missing local player");
    assert!(error.contains("LocalPlayer.yaw"), "{error}");
}

fn temp_dir(name: &str) -> PathBuf {
    let root = std::env::var_os("CARGO_TARGET_TMPDIR")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from("target").join("tmp"));
    let dir = root.join(format!("fieldmap-{}-{name}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap_or_else(|error| panic!("temp dir {}: {error}", dir.display()));
    dir
}

#[test]
fn cache_hit_stale_missing_and_foreign_hash() {
    let dir = temp_dir("cache");
    let cache = DumpCache::new(&dir);
    let entry = ManifestEntry::parse(ARENA_ENTRY).expect("entry");
    assert!(matches!(cache.lookup("abc123", None), CacheState::Missing));
    let path = cache.write(&entry).expect("write");
    assert_eq!(path.file_name().unwrap(), "abc123.json");
    assert!(matches!(cache.lookup("abc123", None), CacheState::Valid(_)));
    match cache.lookup("abc123", None) {
        CacheState::Valid(found) => assert_eq!(found.module_hash, "abc123"),
        other => panic!("expected Valid, got {other:?}"),
    }
    // A module newer than the dump discards the dump: never used.
    let module_newer = SystemTime::now() + Duration::from_secs(60);
    match cache.lookup("abc123", Some(module_newer)) {
        CacheState::Stale(reason) => assert!(reason.contains("mais velho"), "{reason}"),
        other => panic!("expected Stale, got {other:?}"),
    }
    // A dump whose embedded hash differs from the requested one is invalid.
    let text = fs::read_to_string(&path).expect("dump");
    let mut other = ManifestEntry::parse(&text).expect("entry");
    other.module_hash = "deadbeef".into();
    fs::write(&path, other.to_json().unwrap()).expect("rewrite");
    assert!(matches!(cache.lookup("abc123", None), CacheState::Invalid(_)));
    // Garbage JSON is invalid, not a crash.
    fs::write(&path, b"not json").expect("garbage");
    assert!(matches!(cache.lookup("abc123", None), CacheState::Invalid(_)));
}

#[test]
fn classify_engine_by_imports_sections_and_names() {
    let facts = |imports: &[&str], names: &str| EngineFacts {
        process: names.into(),
        module: names.into(),
        module_path: format!("C:\\games\\{names}"),
        imports: imports.iter().map(|item| item.to_string()).collect(),
        sections: vec![".text".into(), ".rdata".into()],
        siblings: Vec::new(),
        has_field_map: false,
    };
    assert_eq!(classify_engine(&facts(&["unityplayer.dll", "kernel32.dll"], "game.exe")).engine, "il2cpp");
    assert_eq!(classify_engine(&facts(&["engine.dll", "client.dll"], "cs2.exe")).engine, "source2");
    assert_eq!(classify_engine(&facts(&[], "Game-Win64-Shipping.exe")).engine, "unreal");
    assert_eq!(classify_engine(&facts(&["kernel32.dll"], "tool.exe")).engine, "unknown");
    let mut arena = facts(&[], "aimforge-arena.exe");
    arena.has_field_map = true;
    assert_eq!(classify_engine(&arena).engine, "arena");
    // Sections alone can mark IL2CPP.
    let mut sectioned = facts(&[], "game.exe");
    sectioned.sections.push("il2cpp_data".into());
    assert_eq!(classify_engine(&sectioned).engine, "il2cpp");
}

fn synth_pe(imports: &[&str]) -> Vec<u8> {
    // Headers at 0x0, .text raw at 0x400 (rva 0x1000), .rdata raw at 0x800 (rva 0x2000).
    let mut bytes = vec![0u8; 0xE00];
    bytes[0..2].copy_from_slice(b"MZ");
    let pe = 0x40usize;
    bytes[0x3C..0x40].copy_from_slice(&(pe as u32).to_le_bytes());
    bytes[pe..pe + 4].copy_from_slice(b"PE\0\0");
    bytes[pe + 4..pe + 6].copy_from_slice(&0x8664u16.to_le_bytes());
    bytes[pe + 6..pe + 8].copy_from_slice(&2u16.to_le_bytes());
    bytes[pe + 20..pe + 22].copy_from_slice(&0xF0u16.to_le_bytes());
    let opt = pe + 24;
    bytes[opt..opt + 2].copy_from_slice(&0x20Bu16.to_le_bytes());
    bytes[opt + 56..opt + 60].copy_from_slice(&0x4000u32.to_le_bytes());
    bytes[opt + 60..opt + 64].copy_from_slice(&0x400u32.to_le_bytes());
    bytes[opt + 108..opt + 112].copy_from_slice(&16u32.to_le_bytes());
    let rdata_rva = 0x2000u32;
    let rdata_raw = 0x800usize;
    let import_dir_size = ((imports.len() + 1) * 20) as u32;
    bytes[opt + 112 + 8..opt + 112 + 12].copy_from_slice(&rdata_rva.to_le_bytes());
    bytes[opt + 112 + 12..opt + 112 + 16].copy_from_slice(&import_dir_size.to_le_bytes());
    let names_at = rdata_raw + 0x200;
    let mut name_off = names_at;
    for (index, import) in imports.iter().enumerate() {
        let desc = rdata_raw + index * 20;
        let name_rva = rdata_rva + (name_off - rdata_raw) as u32;
        bytes[desc + 12..desc + 16].copy_from_slice(&name_rva.to_le_bytes());
        let raw = import.as_bytes();
        bytes[name_off..name_off + raw.len()].copy_from_slice(raw);
        name_off += raw.len() + 1;
    }
    let table = opt + 0xF0;
    let sections = [
        (".text", 0x1000u32, 0x100u32, 0x400u32, 0x600u32, 0x6000_0020u32),
        (".rdata", 0x2000u32, 0x400u32, 0x800u32, 0x600u32, 0x4000_0040u32),
    ];
    for (index, (name, va, vsize, raw_ptr, raw_size, flags)) in sections.iter().enumerate() {
        let at = table + index * 40;
        bytes[at..at + name.len()].copy_from_slice(name.as_bytes());
        bytes[at + 8..at + 12].copy_from_slice(&vsize.to_le_bytes());
        bytes[at + 12..at + 16].copy_from_slice(&va.to_le_bytes());
        bytes[at + 16..at + 20].copy_from_slice(&raw_size.to_le_bytes());
        bytes[at + 20..at + 24].copy_from_slice(&raw_ptr.to_le_bytes());
        bytes[at + 36..at + 40].copy_from_slice(&flags.to_le_bytes());
    }
    bytes
}

#[test]
fn pe_parser_reads_sections_and_imports_from_disk_image() {
    let bytes = synth_pe(&["UnityPlayer.dll", "KERNEL32.dll"]);
    let pe = PeFile::parse(&bytes).expect("pe");
    assert_eq!(pe.sections.len(), 2);
    assert!(pe.sections[0].is_executable());
    assert_eq!(pe.imports(&bytes), vec!["unityplayer.dll".to_string(), "kernel32.dll".to_string()]);
    assert!(PeFile::parse(b"nope").is_err());
}

#[test]
fn detect_engine_reads_the_file_and_finds_the_embedded_field_map() {
    let dir = temp_dir("detect");
    let unity = dir.join("game.exe");
    fs::write(&unity, synth_pe(&["UnityPlayer.dll"])).expect("write");
    assert_eq!(detect_engine("game.exe", "game.exe", &unity).engine, "il2cpp");
    let embedded = dir.join("aimforge-arena.exe");
    fs::write(&embedded, b"junkAFMAP001{\"fields\":{}}AFMAPENDjunk").expect("write");
    assert_eq!(detect_engine("aimforge-arena.exe", "aimforge-arena.exe", &embedded).engine, "arena");
    assert_eq!(find_blob(b"xxAFMAP001dataAFMAPENDyy", b"AFMAP001", b"AFMAPEND"), Some(b"data".as_slice()));
    let missing = detect_engine("x.exe", "x.exe", &dir.join("none.exe"));
    assert_eq!(missing.engine, "unknown");
}

#[test]
fn validate_target_accepts_the_sandbox_and_names_a_failed_hop() {
    let process = VirtualProcess::new();
    let preset = sandbox_preset();
    let module = process.module_bytes().to_vec();
    let bindings = bind_preset(&process, SANDBOX_MODULE_BASE, &module, &preset).expect("bind");
    let report = validate_target(&process, &preset, &bindings, SANDBOX_SCREEN);
    assert!(report.ok, "validation: {:?}", report.error);
    assert!(report.sane_boxes >= 2, "boxes: {}", report.sane_boxes);
    assert_eq!(report.count, preset.layout.entity_count);
    assert!(report.checks.iter().any(|check| check.name == "entityList.count"));
    // A bad hop aborts and is named.
    let mut broken = bindings.clone();
    broken.entity_list = 0x10;
    let report = validate_target(&process, &preset, &broken, SANDBOX_SCREEN);
    assert!(!report.ok);
    let error = report.error.expect("error");
    assert!(error.contains("hop 'entityList'"), "{error}");
}

struct FakeMemory {
    regions: Vec<(u64, usize, bool)>,
    data: Vec<(u64, Vec<u8>)>,
}

impl MemoryReader for FakeMemory {
    fn read(&self, address: u64, out: &mut [u8]) -> aim_engine::EngineResult<()> {
        for (base, bytes) in &self.data {
            if address >= *base && address + out.len() as u64 <= *base + bytes.len() as u64 {
                let start = (address - base) as usize;
                out.copy_from_slice(&bytes[start..start + out.len()]);
                return Ok(());
            }
        }
        Err(aim_engine::EngineError::new(aim_engine::ErrorCode::ReadFailed, "unreadable"))
    }
    fn is_readable(&self, address: u64, len: usize) -> bool {
        self.data.iter().any(|(base, bytes)| {
            address >= *base && address + len as u64 <= *base + bytes.len() as u64
        })
    }
    fn regions(&self) -> aim_engine::EngineResult<Vec<RegionInfo>> {
        Ok(self
            .regions
            .iter()
            .map(|(base, size, executable)| RegionInfo {
                base: *base,
                size: *size as u64,
                readable: true,
                writable: !*executable,
                executable: *executable,
                kind: "private".into(),
            })
            .collect())
    }
}

#[test]
fn vtable_must_point_into_an_executable_section() {
    let slot_base = 0x2000_0000u64;
    let mut slot = vec![0u8; 16];
    slot[0..8].copy_from_slice(&0x1000_0400u64.to_le_bytes());
    let memory = FakeMemory {
        regions: vec![(0x1000_0000, 0x1000, true), (slot_base, 0x1000, false)],
        data: vec![(slot_base, slot)],
    };
    assert_eq!(validate_vtable(&memory, slot_base, 0).unwrap(), 0x1000_0400);
    // Pointer into a non-executable region: named failure.
    let mut bad = vec![0u8; 16];
    bad[0..8].copy_from_slice(&slot_base.to_le_bytes());
    let memory = FakeMemory {
        regions: vec![(0x1000_0000, 0x1000, true), (slot_base, 0x1000, false)],
        data: vec![(slot_base, bad)],
    };
    let error = validate_vtable(&memory, slot_base, 0).expect_err("non-executable vtable");
    assert!(error.contains("hop 'Entity.vtable'"), "{error}");
    // Unreadable pointer field names the same hop.
    let error = validate_vtable(&memory, 0x3000_0000, 0).expect_err("unreadable");
    assert!(error.contains("hop 'Entity.vtable'"), "{error}");
}
