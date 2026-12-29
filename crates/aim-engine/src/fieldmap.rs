//! Field-map pipeline primitives shared by the app core and the standalone
//! dumper tool: SHA-256 hashing, the manifest document, engine detection from
//! PE imports/sections, the dump cache, preset construction from named fields
//! and the chain validation that runs before a target is accepted.
//!
//! No game offset lives in this file: every offset comes from a manifest entry
//! or from a dumper output (both `fields: { Class: { field: offset } }`).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::time::SystemTime;

use serde::{Deserialize, Serialize};

use crate::chain::MemoryReader;
use crate::memory::{read_u32, read_u64};
use crate::runtime::{read_targets_camera, ResolvedBindings, ScreenBox};
use crate::types::{
    AimConfig, AimTuning, AngleConfig, BoneDef, ChainRole, ChainStep, HotkeyConfig, Layout,
    OutputConfig, PointerChain, Preset, Provider, SignatureDef, SignatureKind, SinkKind,
};

/// Schema version written to the manifest and to cache files.
pub const FIELD_MAP_SCHEMA_VERSION: u32 = 1;
/// Inclusive range accepted for the entity count (fixed layout or dynamic).
pub const ENTITY_COUNT_MIN: u32 = 1;
pub const ENTITY_COUNT_MAX: u32 = 8192;
/// Smallest number of entities that must project with a sane box.
pub const MIN_PROJECTED_BOXES: usize = 2;
/// Magic that opens the self-describing field map blob embedded in a target
/// binary the project owns (written by the dumper as the manifest entry).
pub const FIELD_MAP_MAGIC: &[u8; 8] = b"AFMAP001";
/// Magic that closes the embedded field map blob.
pub const FIELD_MAP_END: &[u8; 8] = b"AFMAPEND";

/* ------------------------------------------------------------------ */
/*  SHA-256 (pure Rust, no dependency)                                 */
/* ------------------------------------------------------------------ */

const SHA256_K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
    0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
    0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
    0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
    0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
    0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
    0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
    0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

const SHA256_H0: [u32; 8] = [
    0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
];

/// SHA-256 of `data` (FIPS 180-4).
pub fn sha256(data: &[u8]) -> [u8; 32] {
    let mut h = SHA256_H0;
    let bit_len = (data.len() as u64).wrapping_mul(8);
    let mut padded = Vec::with_capacity(data.len() + 72);
    padded.extend_from_slice(data);
    padded.push(0x80);
    while padded.len() % 64 != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());
    for chunk in padded.chunks_exact(64) {
        let mut w = [0u32; 64];
        for (i, word) in chunk.chunks_exact(4).enumerate() {
            w[i] = u32::from_be_bytes([word[0], word[1], word[2], word[3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16]
                .wrapping_add(s0)
                .wrapping_add(w[i - 7])
                .wrapping_add(s1);
        }
        let (mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh) =
            (h[0], h[1], h[2], h[3], h[4], h[5], h[6], h[7]);
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let temp1 = hh
                .wrapping_add(s1)
                .wrapping_add(ch)
                .wrapping_add(SHA256_K[i])
                .wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let temp2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(temp1);
            d = c;
            c = b;
            b = a;
            a = temp1.wrapping_add(temp2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }
    let mut out = [0u8; 32];
    for (i, word) in h.iter().enumerate() {
        out[i * 4..i * 4 + 4].copy_from_slice(&word.to_be_bytes());
    }
    out
}

/// Lowercase hex SHA-256 of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut out = String::with_capacity(64);
    for byte in sha256(data) {
        out.push_str(&format!("{byte:02x}"));
    }
    out
}

/// Lowercase hex SHA-256 of a file; the error names the path and the OS error.
pub fn sha256_file(path: &Path) -> Result<String, String> {
    let bytes = fs::read(path)
        .map_err(|error| format!("não foi possível ler '{}' para hash: {error}", path.display()))?;
    Ok(sha256_hex(&bytes))
}

/* ------------------------------------------------------------------ */
/*  Manifest document                                                  */
/* ------------------------------------------------------------------ */

/// A remote manifest: static JSON served from a configurable URL.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Manifest {
    /// Schema version; `0` is accepted for hand-written documents.
    #[serde(default)]
    pub schema_version: u32,
    /// Dumper executables per engine name (`il2cpp`, `source2`, `unreal`, ...).
    #[serde(default)]
    pub dumpers: BTreeMap<String, DumperSpec>,
    /// One entry per game/build, keyed by `module_hash`.
    #[serde(default)]
    pub entries: Vec<ManifestEntry>,
}

/// How to obtain and run a dumper executable.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct DumperSpec {
    /// Tool name (`Il2CppDumper`, `cs2-dumper`, `Dumper-7`, ...).
    pub name: String,
    /// Tool version label, informational.
    #[serde(default)]
    pub version: String,
    /// Download URL (empty: the tool must already sit in the tools folder).
    #[serde(default)]
    pub url: String,
    /// Expected SHA-256 of the downloaded executable (hex, lowercase).
    #[serde(default)]
    pub sha256: String,
    /// Argument template; placeholders `{module}`, `{out}`, `{tools}`.
    /// Empty = `--module {module} --out {out}`.
    #[serde(default)]
    pub args: Vec<String>,
}

/// One game build in the manifest, keyed by the module hash.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ManifestEntry {
    /// Display name of the game.
    #[serde(default)]
    pub game: String,
    /// SHA-256 (hex) of the game module this entry was produced for.
    #[serde(default)]
    pub module_hash: String,
    /// Build label of the game.
    #[serde(default)]
    pub build: String,
    /// Engine name (`il2cpp`, `source2`, `unreal`, ...).
    #[serde(default)]
    pub engine: String,
    /// Per-entry dumper override (wins over `Manifest::dumpers`).
    #[serde(default)]
    pub dumper: Option<DumperSpec>,
    /// Field offsets by class name and field name.
    #[serde(default)]
    pub fields: BTreeMap<String, BTreeMap<String, i64>>,
    /// Signatures (and their chains) by signature id.
    #[serde(default)]
    pub sigs: BTreeMap<String, SigSpec>,
    /// Whether a human verified this entry.
    #[serde(default)]
    pub verified: bool,
    /// Process executable name; falls back to the catalog entry.
    #[serde(default)]
    pub process: String,
    /// Module name; falls back to the catalog entry.
    #[serde(default)]
    pub module: String,
    /// Vertical FOV in degrees for view-only matrices.
    #[serde(default)]
    pub fov_y_deg: Option<f32>,
    /// Game-specific aim hints (deadzone, bone); tuning still comes from settings.
    #[serde(default)]
    pub aim: Option<AimSpec>,
    /// Game-specific output hints (sink, port).
    #[serde(default)]
    pub output: Option<OutputSpec>,
    /// Provenance when read from a dump cache: `manifest` or `dumper`.
    #[serde(default)]
    pub source: Option<String>,
    /// ISO timestamp of when the dump was written.
    #[serde(default)]
    pub created_at: Option<String>,
}

/// Signature + chain description inside a manifest entry.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct SigSpec {
    /// AOB pattern, whitespace separated tokens.
    pub pattern: String,
    /// `direct` (default) or `rip32`.
    #[serde(default)]
    pub kind: String,
    /// Byte offset of the disp32 inside the pattern (`rip32`).
    #[serde(default)]
    pub xref_offset: Option<u32>,
    /// Signed constant added to the resolved address.
    #[serde(default)]
    pub addend: i64,
    /// Signed offset added to the signature address before the chain steps.
    #[serde(default)]
    pub base_offset: i64,
    /// Pointer chain steps; empty = one deref step at offset 0.
    #[serde(default)]
    pub steps: Vec<StepSpec>,
    /// `entityList` only: offset of the dynamic `u32` count.
    #[serde(default)]
    pub count_offset: Option<i64>,
    /// `entityList` only: cap for the dynamic count.
    #[serde(default)]
    pub max_slots: Option<u32>,
    /// Human label shown in errors; defaults to the signature id.
    #[serde(default)]
    pub label: Option<String>,
}

/// One pointer-chain step.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct StepSpec {
    /// Dereference the 8-byte pointer before adding `offset`.
    #[serde(default)]
    pub deref: bool,
    /// Signed byte offset.
    #[serde(default)]
    pub offset: i64,
}

/// Game-specific aim hints; absent values take the user's tuning/defaults.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct AimSpec {
    #[serde(default)]
    pub smoothing: Option<f32>,
    #[serde(default)]
    pub deadzone_px: Option<f32>,
    #[serde(default)]
    pub fov_px: Option<f32>,
    #[serde(default)]
    pub max_step: Option<f32>,
    #[serde(default)]
    pub predict_ms: Option<f32>,
    #[serde(default)]
    pub bone: Option<String>,
}

/// Game-specific output hints.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct OutputSpec {
    #[serde(default)]
    pub sink: String,
    #[serde(default)]
    pub hz: Option<u32>,
    #[serde(default)]
    pub port: Option<String>,
}

impl Manifest {
    /// Parses a manifest document; the error is in pt-BR and names the field.
    pub fn parse(text: &str) -> Result<Manifest, String> {
        serde_json::from_str::<Manifest>(text)
            .map_err(|error| format!("manifesto inválido: {error}"))
    }

    /// Finds the entry for `module_hash` (case-insensitive hex comparison).
    pub fn find(&self, module_hash: &str) -> Option<&ManifestEntry> {
        let needle = module_hash.trim().to_ascii_lowercase();
        if needle.is_empty() {
            return None;
        }
        self.entries
            .iter()
            .find(|entry| entry.module_hash.trim().to_ascii_lowercase() == needle)
    }

    /// Dumper spec for an engine name from the top-level `dumpers` map.
    pub fn dumper_for(&self, engine: &str) -> Option<&DumperSpec> {
        self.dumpers.get(engine)
    }
}

impl ManifestEntry {
    /// Parses one dump/cache file (same shape as a manifest entry).
    pub fn parse(text: &str) -> Result<ManifestEntry, String> {
        serde_json::from_str::<ManifestEntry>(text)
            .map_err(|error| format!("dump inválido: {error}"))
    }

    /// Serialises the entry as pretty JSON (cache file).
    pub fn to_json(&self) -> Result<String, String> {
        serde_json::to_string_pretty(self).map_err(|error| format!("não foi possível serializar o dump: {error}"))
    }

    /// Required class/field lookup; the error names `Class.field`.
    pub fn field(&self, class: &str, field: &str) -> Result<i64, String> {
        self.fields
            .get(class)
            .and_then(|fields| fields.get(field))
            .copied()
            .ok_or_else(|| format!("campo '{class}.{field}' ausente no mapa de campos"))
    }

    /// Optional class/field lookup.
    pub fn field_opt(&self, class: &str, field: &str) -> Option<i64> {
        self.fields.get(class).and_then(|fields| fields.get(field)).copied()
    }
}

/* ------------------------------------------------------------------ */
/*  PE header parsing on the file image (engine detection)             */
/* ------------------------------------------------------------------ */

/// One PE section of a file image.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FileSection {
    /// Section name (`.text`, `.rdata`, ...).
    pub name: String,
    /// Virtual address (RVA) of the section.
    pub virtual_address: u32,
    /// Virtual size.
    pub virtual_size: u32,
    /// File offset of the raw data.
    pub raw_ptr: u32,
    /// Raw data size on disk.
    pub raw_size: u32,
    /// `IMAGE_SECTION_HEADER.Characteristics`.
    pub characteristics: u32,
}

impl FileSection {
    /// `IMAGE_SCN_MEM_EXECUTE`.
    pub fn is_executable(&self) -> bool {
        self.characteristics & 0x2000_0000 != 0
    }

    /// Bytes addressed by the section, virtual or raw whichever is larger.
    fn span(&self) -> u32 {
        self.virtual_size.max(self.raw_size)
    }
}

/// Minimal PE file view: sections and the import directory.
#[derive(Clone, Debug, Default)]
pub struct PeFile {
    /// `SizeOfHeaders` (RVA of the first section).
    pub size_of_headers: u32,
    /// `SizeOfImage`.
    pub image_size: u32,
    /// Sections in table order.
    pub sections: Vec<FileSection>,
    /// RVA of the import directory, when present.
    pub import_rva: Option<u32>,
    /// Size of the import directory.
    pub import_size: u32,
}

fn u16_at(bytes: &[u8], at: usize) -> Option<u16> {
    bytes.get(at..at + 2).map(|b| u16::from_le_bytes([b[0], b[1]]))
}

fn u32_at(bytes: &[u8], at: usize) -> Option<u32> {
    bytes.get(at..at + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
}

impl PeFile {
    /// Parses the DOS/PE headers of `bytes` (the on-disk image).
    pub fn parse(bytes: &[u8]) -> Result<PeFile, String> {
        if bytes.len() < 0x40 || &bytes[0..2] != b"MZ" {
            return Err("assinatura MZ ausente".into());
        }
        let pe = u32_at(bytes, 0x3C).ok_or("e_lfanew fora do arquivo")? as usize;
        if bytes.get(pe..pe + 4) != Some(b"PE\0\0".as_slice()) {
            return Err("assinatura PE ausente".into());
        }
        let section_count = u16_at(bytes, pe + 6).ok_or("COFF truncado")? as usize;
        let optional_size = u16_at(bytes, pe + 20).ok_or("COFF truncado")? as usize;
        if section_count == 0 || section_count > 96 {
            return Err(format!("número de seções {section_count} fora de 1..96"));
        }
        let optional = pe + 24;
        let magic = u16_at(bytes, optional).ok_or("cabeçalho opcional truncado")?;
        let (data_dir_at, size_of_headers_at, image_size_at) = match magic {
            0x10B => (optional + 96, optional + 60, optional + 56),
            0x20B => (optional + 112, optional + 60, optional + 56),
            other => return Err(format!("magic do cabeçalho opcional 0x{other:X} desconhecido")),
        };
        let image_size = u32_at(bytes, image_size_at).unwrap_or(0);
        let size_of_headers = u32_at(bytes, size_of_headers_at).unwrap_or(0);
        let dir_count = u32_at(bytes, data_dir_at - 4).unwrap_or(0) as usize;
        let mut import_rva = None;
        let mut import_size = 0u32;
        if dir_count > 1 {
            if let (Some(rva), Some(size)) = (u32_at(bytes, data_dir_at + 8), u32_at(bytes, data_dir_at + 12)) {
                if rva != 0 {
                    import_rva = Some(rva);
                    import_size = size;
                }
            }
        }
        let table = optional + optional_size;
        let mut sections = Vec::with_capacity(section_count);
        for index in 0..section_count {
            let at = table + index * 40;
            let Some(entry) = bytes.get(at..at + 40) else {
                return Err("tabela de seções truncada".into());
            };
            let name_end = entry[..8].iter().position(|byte| *byte == 0).unwrap_or(8);
            sections.push(FileSection {
                name: String::from_utf8_lossy(&entry[..name_end]).into_owned(),
                virtual_size: u32::from_le_bytes([entry[8], entry[9], entry[10], entry[11]]),
                virtual_address: u32::from_le_bytes([entry[12], entry[13], entry[14], entry[15]]),
                raw_size: u32::from_le_bytes([entry[16], entry[17], entry[18], entry[19]]),
                raw_ptr: u32::from_le_bytes([entry[20], entry[21], entry[22], entry[23]]),
                characteristics: u32::from_le_bytes([entry[36], entry[37], entry[38], entry[39]]),
            });
        }
        Ok(PeFile {
            size_of_headers,
            image_size,
            sections,
            import_rva,
            import_size,
        })
    }

    /// Maps an RVA to a file offset using the section table.
    pub fn rva_to_offset(&self, rva: u32) -> Option<usize> {
        if rva < self.size_of_headers {
            return Some(rva as usize);
        }
        for section in &self.sections {
            if rva >= section.virtual_address {
                let delta = rva - section.virtual_address;
                if delta < section.span() {
                    if delta < section.raw_size {
                        return Some((section.raw_ptr + delta) as usize);
                    }
                    return None;
                }
            }
        }
        None
    }

    /// Imported DLL names (lowercase), from the import directory.
    pub fn imports(&self, bytes: &[u8]) -> Vec<String> {
        let mut out: Vec<String> = Vec::new();
        let (Some(rva), _) = (self.import_rva, self.import_size) else {
            return out;
        };
        let Some(mut offset) = self.rva_to_offset(rva) else {
            return out;
        };
        for _ in 0..4096 {
            let Some(desc) = bytes.get(offset..offset + 20) else { break };
            let name_rva = u32::from_le_bytes([desc[12], desc[13], desc[14], desc[15]]);
            if name_rva == 0 {
                break;
            }
            if let Some(name_offset) = self.rva_to_offset(name_rva) {
                let end = bytes[name_offset..]
                    .iter()
                    .position(|byte| *byte == 0)
                    .map(|len| name_offset + len)
                    .unwrap_or(bytes.len());
                let name = String::from_utf8_lossy(&bytes[name_offset..end]).to_ascii_lowercase();
                if !name.is_empty() {
                    out.push(name);
                }
            }
            offset += 20;
        }
        out
    }
}

/* ------------------------------------------------------------------ */
/*  Engine detection                                                   */
/* ------------------------------------------------------------------ */

/// Result of engine detection for one target module.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct EngineDetection {
    /// Engine name: `il2cpp`, `source2`, `unreal`, `unknown` (or `arena`).
    pub engine: String,
    /// Why this engine was chosen (pt-BR, shown in the progress line).
    pub reason: String,
}

/// What detection saw; kept separate so the classification is testable.
#[derive(Clone, Debug, Default)]
pub struct EngineFacts {
    /// Process executable name.
    pub process: String,
    /// Module name.
    pub module: String,
    /// Module file path on disk.
    pub module_path: String,
    /// Imported DLL names (lowercase).
    pub imports: Vec<String>,
    /// Section names.
    pub sections: Vec<String>,
    /// Files present next to the executable (lowercase names).
    pub siblings: Vec<String>,
    /// The module contains the self-describing field map magic.
    pub has_field_map: bool,
}

/// Classifies engine facts into `il2cpp` / `source2` / `unreal` / `arena` / `unknown`.
pub fn classify_engine(facts: &EngineFacts) -> EngineDetection {
    let lower = facts.module_path.to_ascii_lowercase();
    let process = facts.process.to_ascii_lowercase();
    let module = facts.module.to_ascii_lowercase();
    let has = |needle: &str| facts.imports.iter().any(|item| item == needle);
    let has_section = |needle: &str| facts.sections.iter().any(|item| item.to_ascii_lowercase().contains(needle));
    let has_file = |needle: &str| facts.siblings.iter().any(|item| item == needle);

    if facts.has_field_map {
        return EngineDetection {
            engine: "arena".into(),
            reason: "descritor AFMAP001 embutido no módulo".into(),
        };
    }
    if has("unityplayer.dll") || has("gameassembly.dll") || has_file("gameassembly.dll") || has_section("il2cpp") {
        return EngineDetection {
            engine: "il2cpp".into(),
            reason: "UnityPlayer/GameAssembly (IL2CPP)".into(),
        };
    }
    if (has("engine.dll") && has("client.dll")) || (has_file("engine.dll") && has_file("client.dll")) {
        return EngineDetection {
            engine: "source2".into(),
            reason: "engine.dll + client.dll (Source 2)".into(),
        };
    }
    let unreal_name = process.contains("ue4game")
        || process.contains("unrealed")
        || process.contains("-win64-shipping")
        || module.contains("ue4game")
        || module.contains("-win64-shipping")
        || lower.contains("\\ue4\\")
        || lower.contains("unrealengine");
    if unreal_name || has_section("unreal") {
        return EngineDetection {
            engine: "unreal".into(),
            reason: "UE4Game/UnrealEngine (Unreal)".into(),
        };
    }
    EngineDetection {
        engine: "unknown".into(),
        reason: "engine não reconhecida por imports e seções".into(),
    }
}

/// Detects the engine of the module at `module_path` by reading its bytes.
pub fn detect_engine(process: &str, module: &str, module_path: &Path) -> EngineDetection {
    let bytes = match fs::read(module_path) {
        Ok(bytes) => bytes,
        Err(error) => {
            return EngineDetection {
                engine: "unknown".into(),
                reason: format!("não foi possível ler '{}': {error}", module_path.display()),
            }
        }
    };
    let mut facts = EngineFacts {
        process: process.to_string(),
        module: module.to_string(),
        module_path: module_path.display().to_string(),
        imports: Vec::new(),
        sections: Vec::new(),
        siblings: Vec::new(),
        has_field_map: find_blob(&bytes, FIELD_MAP_MAGIC, FIELD_MAP_END).is_some(),
    };
    if let Ok(pe) = PeFile::parse(&bytes) {
        facts.imports = pe.imports(&bytes);
        facts.sections = pe.sections.iter().map(|section| section.name.clone()).collect();
    }
    if let Some(dir) = module_path.parent() {
        if let Ok(entries) = fs::read_dir(dir) {
            for entry in entries.flatten() {
                if let Some(name) = entry.file_name().to_str() {
                    facts.siblings.push(name.to_ascii_lowercase());
                }
            }
        }
    }
    classify_engine(&facts)
}

/// Extracts the payload between `start` and `end` magics, when both exist in order.
pub fn find_blob<'a>(bytes: &'a [u8], start: &[u8], end: &[u8]) -> Option<&'a [u8]> {
    let begin = find_bytes(bytes, start)? + start.len();
    let rest = &bytes[begin..];
    let stop = find_bytes(rest, end)?;
    Some(&rest[..stop])
}

fn find_bytes(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack.windows(needle.len()).position(|window| window == needle)
}

/// Executable name of the dumper for an engine in the tools folder.
pub fn dumper_tool_name(engine: &str) -> Option<&'static str> {
    match engine {
        "il2cpp" => Some("Il2CppDumper.exe"),
        "source2" => Some("cs2-dumper.exe"),
        "unreal" => Some("Dumper-7.exe"),
        "arena" => Some("aimforge-dump.exe"),
        _ => None,
    }
}

/// Default argument template used when a dumper spec has no `args`.
pub fn default_dumper_args() -> Vec<String> {
    vec!["--module".into(), "{module}".into(), "--out".into(), "{out}".into()]
}

/// Expands `{module}`, `{out}` and `{tools}` in a dumper argument template.
pub fn expand_dumper_args(template: &[String], module: &Path, out: &Path, tools: &Path) -> Vec<String> {
    let module_text = module.display().to_string();
    let out_text = out.display().to_string();
    let tools_text = tools.display().to_string();
    template
        .iter()
        .map(|arg| {
            arg.replace("{module}", &module_text)
                .replace("{out}", &out_text)
                .replace("{tools}", &tools_text)
        })
        .collect()
}

/* ------------------------------------------------------------------ */
/*  Dump cache                                                         */
/* ------------------------------------------------------------------ */

/// What a cache lookup found.
#[derive(Clone, Debug)]
pub enum CacheState {
    /// No file for this module hash.
    Missing,
    /// A file exists but is older than the loaded module.
    Stale(String),
    /// A file exists but is unreadable, malformed or claims another hash.
    Invalid(String),
    /// Usable dump for this exact module hash.
    Valid(Box<ManifestEntry>),
}

/// `%APPDATA%\aimforge\dumps\<module_hash>.json` (the directory is injected).
#[derive(Clone, Debug)]
pub struct DumpCache {
    dir: PathBuf,
}

impl DumpCache {
    /// Cache rooted at `dir` (created lazily on write).
    pub fn new(dir: impl Into<PathBuf>) -> Self {
        Self { dir: dir.into() }
    }

    /// Cache directory.
    pub fn dir(&self) -> &Path {
        &self.dir
    }

    /// Path of the dump file for `module_hash`.
    pub fn path(&self, module_hash: &str) -> PathBuf {
        self.dir
            .join(format!("{}.json", module_hash.trim().to_ascii_lowercase()))
    }

    /// Looks up the dump for `module_hash`. A dump older than `module_mtime`
    /// (the module file on disk), or whose embedded `module_hash` differs, is
    /// discarded: never used.
    pub fn lookup(&self, module_hash: &str, module_mtime: Option<SystemTime>) -> CacheState {
        let path = self.path(module_hash);
        let meta = match fs::metadata(&path) {
            Ok(meta) => meta,
            Err(_) => return CacheState::Missing,
        };
        if let (Ok(dump_time), Some(module_time)) = (meta.modified(), module_mtime) {
            if dump_time < module_time {
                return CacheState::Stale(format!(
                    "dump '{}' é mais velho que o módulo carregado (dump {:?} < módulo {:?})",
                    path.display(),
                    dump_time,
                    module_time
                ));
            }
        }
        let text = match fs::read_to_string(&path) {
            Ok(text) => text,
            Err(error) => return CacheState::Invalid(format!("dump '{}' ilegível: {error}", path.display())),
        };
        let entry = match ManifestEntry::parse(&text) {
            Ok(entry) => entry,
            Err(error) => return CacheState::Invalid(format!("dump '{}': {error}", path.display())),
        };
        if !entry.module_hash.trim().eq_ignore_ascii_case(module_hash.trim()) {
            return CacheState::Invalid(format!(
                "dump '{}' guarda o hash '{}' em vez de '{module_hash}'",
                path.display(),
                entry.module_hash
            ));
        }
        CacheState::Valid(Box::new(entry))
    }

    /// Writes `entry` to `<dir>/<module_hash>.json` and returns the path.
    pub fn write(&self, entry: &ManifestEntry) -> Result<PathBuf, String> {
        let hash = entry.module_hash.trim().to_ascii_lowercase();
        if hash.is_empty() {
            return Err("não é possível gravar dump sem module_hash".into());
        }
        fs::create_dir_all(&self.dir)
            .map_err(|error| format!("não foi possível criar '{}': {error}", self.dir.display()))?;
        let path = self.path(&hash);
        let text = entry.to_json()?;
        fs::write(&path, text.as_bytes())
            .map_err(|error| format!("não foi possível gravar '{}': {error}", path.display()))?;
        Ok(path)
    }
}

/* ------------------------------------------------------------------ */
/*  Preset construction from named fields                              */
/* ------------------------------------------------------------------ */

/// Everything a preset needs that is not part of the field map.
pub struct PresetInputs<'a> {
    /// Catalog id of the game.
    pub game_id: &'a str,
    /// Catalog title of the game (display).
    pub game_title: &'a str,
    /// Catalog process name (fallback when the entry does not set one).
    pub process: &'a str,
    /// Catalog module name (fallback when the entry does not set one).
    pub module: &'a str,
    /// User tuning (four sliders).
    pub tuning: &'a AimTuning,
    /// Output rate in Hz (from settings).
    pub hz: u32,
    /// ISO timestamp for `createdAt`/`updatedAt`.
    pub now: &'a str,
    /// Hotkey labels copied into the preset.
    pub hotkeys: &'a HotkeyConfig,
}

/// Builds a preset from a manifest entry / dump purely by class and field
/// name. Every missing field fails with its `Class.field` name.
pub fn build_preset(entry: &ManifestEntry, inputs: &PresetInputs) -> Result<Preset, String> {
    let entity_health = off(entry, "Entity", "health")?;
    let entity_team = off(entry, "Entity", "team")?;
    let entity_spotted = off(entry, "Entity", "spotted")?;
    let entity_bones = off(entry, "Entity", "bones")?;
    let list_stride = off(entry, "EntityList", "stride")?;
    let list_count = off(entry, "EntityList", "count")?;
    let bone_stride = off(entry, "BoneMatrix", "stride")?;
    if list_stride <= 0 || list_stride > 0x4000 {
        return Err(format!("campo 'EntityList.stride' fora de 1..16384: {list_stride}"));
    }
    if list_count <= 0 || list_count > i64::from(ENTITY_COUNT_MAX) {
        return Err(format!(
            "campo 'EntityList.count' fora de {ENTITY_COUNT_MIN}..{ENTITY_COUNT_MAX}: {list_count}"
        ));
    }
    if bone_stride < 12 || bone_stride > 4096 {
        return Err(format!("campo 'BoneMatrix.stride' fora de 12..4096: {bone_stride}"));
    }

    let mut bones: Vec<BoneDef> = Vec::new();
    if let Some(fields) = entry.fields.get("Bones") {
        for (name, index) in fields {
            if !(0..=255).contains(index) {
                return Err(format!("campo 'Bones.{name}' fora de 0..255: {index}"));
            }
            let clean = name.trim();
            if clean.len() < 2 || clean.len() > 24 || !clean.chars().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_') {
                return Err(format!("campo 'Bones.{name}' tem nome de osso inválido"));
            }
            bones.push(BoneDef {
                name: clean.to_string(),
                index: *index as u32,
            });
        }
    }
    if bones.is_empty() {
        return Err("campo 'Bones' ausente no mapa de campos (nenhum osso nomeado)".into());
    }

    let mut sigset: Vec<SignatureDef> = Vec::new();
    let mut chains: Vec<PointerChain> = Vec::new();
    for (id, spec) in &entry.sigs {
        let kind = match spec.kind.trim().to_ascii_lowercase().as_str() {
            "" | "direct" => SignatureKind::Direct,
            "rip32" => SignatureKind::Rip32,
            other => return Err(format!("assinatura '{id}': tipo '{other}' desconhecido")),
        };
        if spec.pattern.trim().is_empty() {
            return Err(format!("assinatura '{id}' sem pattern"));
        }
        crate::pattern::AobPattern::parse(&spec.pattern)
            .map_err(|error| format!("assinatura '{id}': pattern inválido ({})", error.message))?;
        if kind == SignatureKind::Rip32 && spec.xref_offset.is_none() {
            return Err(format!("assinatura '{id}': rip32 sem xref_offset"));
        }
        let label = spec.label.clone().unwrap_or_else(|| id.clone());
        sigset.push(SignatureDef {
            id: id.clone(),
            label: label.clone(),
            pattern: spec.pattern.split_whitespace().collect::<Vec<_>>().join(" "),
            kind,
            xref_offset: spec.xref_offset,
            addend: spec.addend,
        });
        let role = match id.as_str() {
            "entityList" => ChainRole::EntityList,
            "localPlayer" => ChainRole::LocalPlayer,
            "viewMatrix" => ChainRole::ViewMatrix,
            _ => ChainRole::Custom,
        };
        let steps = if spec.steps.is_empty() {
            vec![ChainStep {
                offset: 0,
                deref: true,
            }]
        } else {
            spec.steps
                .iter()
                .map(|step| ChainStep {
                    offset: step.offset,
                    deref: step.deref,
                })
                .collect()
        };
        if (spec.count_offset.is_some() || spec.max_slots.is_some()) && role != ChainRole::EntityList {
            return Err(format!(
                "assinatura '{id}': count_offset/max_slots só valem para a corrente 'entityList'"
            ));
        }
        chains.push(PointerChain {
            id: format!("chain_{id}"),
            role,
            label,
            signature_id: id.clone(),
            base_offset: spec.base_offset,
            steps,
            count_offset: spec.count_offset,
            max_slots: spec.max_slots,
        });
    }
    for required in [["entityList", "EntityList"], ["localPlayer", "LocalPlayer"], ["viewMatrix", "ViewMatrix"]] {
        if !entry.sigs.contains_key(required[0]) {
            return Err(format!("assinatura '{}' ausente no mapa de campos", required[0]));
        }
    }

    let hints = entry.aim.clone().unwrap_or_default();
    let tuning = inputs.tuning;
    let bone = hints
        .bone
        .clone()
        .filter(|name| !name.trim().is_empty())
        .unwrap_or_else(|| bones[0].name.clone());
    if !bones.iter().any(|item| item.name == bone) {
        return Err(format!("campo 'Bones.{bone}' ausente no mapa de campos"));
    }
    let aim = AimConfig {
        smoothing: tuning.smoothing,
        deadzone_px: hints.deadzone_px.filter(|v| v.is_finite() && *v >= 0.0).unwrap_or(0.0),
        fov_px: tuning.fov_px,
        max_step: tuning.max_step,
        predict_ms: tuning.predict_ms,
        bone,
        fov_y_deg: entry.fov_y_deg,
    };

    let output_hint = entry.output.clone().unwrap_or_default();
    let sink = parse_sink(&output_hint.sink)?;
    let angle = if sink == SinkKind::Angle {
        let yaw_offset = off(entry, "LocalPlayer", "yaw")?;
        let pitch_offset = off(entry, "LocalPlayer", "pitch")?;
        Some(AngleConfig {
            yaw_offset: i32::try_from(yaw_offset)
                .map_err(|_| format!("campo 'LocalPlayer.yaw' fora do intervalo i32: {yaw_offset}"))?,
            pitch_offset: i32::try_from(pitch_offset)
                .map_err(|_| format!("campo 'LocalPlayer.pitch' fora do intervalo i32: {pitch_offset}"))?,
        })
    } else {
        None
    };

    let layout = Layout {
        stride: list_stride as u32,
        health: i32::try_from(entity_health).map_err(|_| "campo 'Entity.health' fora do intervalo i32".to_string())?,
        team: i32::try_from(entity_team).map_err(|_| "campo 'Entity.team' fora do intervalo i32".to_string())?,
        spotted: i32::try_from(entity_spotted).map_err(|_| "campo 'Entity.spotted' fora do intervalo i32".to_string())?,
        bonematrix: i32::try_from(entity_bones).map_err(|_| "campo 'Entity.bones' fora do intervalo i32".to_string())?,
        bone_stride: bone_stride as u32,
        entity_count: list_count as u32,
    };

    let id = preset_id_for(inputs.game_id);
    let name_stem: String = format!("{} · auto", inputs.game_title.trim()).chars().take(64).collect();
    Ok(Preset {
        schema_version: 1,
        id,
        game_id: inputs.game_id.to_string(),
        name: name_stem,
        game: inputs.game_title.to_string(),
        build: if entry.build.trim().is_empty() { "1.0.0".into() } else { entry.build.clone() },
        provider: Provider::Mem,
        process: if entry.process.trim().is_empty() { inputs.process.to_string() } else { entry.process.clone() },
        module: if entry.module.trim().is_empty() { inputs.module.to_string() } else { entry.module.clone() },
        sigset,
        chains,
        layout,
        bones,
        aim,
        output: OutputConfig {
            sink,
            port: output_hint.port.unwrap_or_default(),
            hz: inputs.hz.clamp(10, 1000),
        },
        angle,
        hotkeys: inputs.hotkeys.clone(),
        created_at: inputs.now.to_string(),
        updated_at: inputs.now.to_string(),
    })
}

fn off(entry: &ManifestEntry, class: &str, field: &str) -> Result<i64, String> {
    let value = entry.field(class, field)?;
    if value < 0 {
        return Err(format!("campo '{class}.{field}' negativo: {value}"));
    }
    Ok(value)
}

fn parse_sink(text: &str) -> Result<SinkKind, String> {
    match text.trim().to_ascii_lowercase().as_str() {
        "" | "sendinput" => Ok(SinkKind::SendInput),
        "sendinputabsolute" | "sendinput_absolute" => Ok(SinkKind::SendInputAbsolute),
        "angle" => Ok(SinkKind::Angle),
        "serial" => Ok(SinkKind::Serial),
        "udp" => Ok(SinkKind::Udp),
        "virtual" => Ok(SinkKind::Virtual),
        "hid" => Ok(SinkKind::Hid),
        other => Err(format!("sink '{other}' desconhecido no mapa de campos")),
    }
}

/// Deterministic preset id for an auto-generated preset.
pub fn preset_id_for(game_id: &str) -> String {
    let mut clean = String::new();
    for ch in game_id.trim().to_ascii_lowercase().chars() {
        if ch.is_ascii_lowercase() || ch.is_ascii_digit() || ch == '_' || ch == '-' {
            clean.push(ch);
        } else {
            clean.push('_');
        }
    }
    let clean = clean.trim_matches('_').to_string();
    let stem = if clean.is_empty() { "game".to_string() } else { clean };
    let id = format!("auto_{stem}");
    id.chars().take(40).collect()
}

/* ------------------------------------------------------------------ */
/*  Chain validation                                                   */
/* ------------------------------------------------------------------ */

/// One validation step shown to the user / logged.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ChainCheck {
    /// Hop or check name (`entityList`, `entityList.count`, `entidades`, ...).
    pub name: String,
    /// Whether the hop passed.
    pub ok: bool,
    /// Short pt-BR detail (value read, count, reason).
    pub detail: String,
}

/// Outcome of validating a resolved target: every hop named when it fails.
#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct FieldValidation {
    /// True when every required hop passed.
    pub ok: bool,
    /// Checks in execution order.
    pub checks: Vec<ChainCheck>,
    /// First failing hop, in pt-BR, naming the hop.
    pub error: Option<String>,
    /// Number of entities that projected with a sane box.
    pub sane_boxes: usize,
    /// Effective entity count that was validated.
    pub count: u32,
}

impl FieldValidation {
    fn new() -> Self {
        Self {
            ok: true,
            checks: Vec::new(),
            error: None,
            sane_boxes: 0,
            count: 0,
        }
    }

    fn pass(&mut self, name: &str, detail: String) {
        self.checks.push(ChainCheck {
            name: name.to_string(),
            ok: true,
            detail,
        });
    }

    fn fail(&mut self, name: &str, message: String) -> FieldValidation {
        self.checks.push(ChainCheck {
            name: name.to_string(),
            ok: false,
            detail: message.clone(),
        });
        self.ok = false;
        if self.error.is_none() {
            self.error = Some(format!("hop '{name}': {message}"));
        }
        self.clone()
    }
}

fn box_sane(box_: &ScreenBox, screen: (u32, u32)) -> bool {
    let width_limit = screen.0 as f32;
    let height_limit = screen.1 as f32 * 2.0;
    if !box_.left.is_finite() || !box_.top.is_finite() || !box_.right.is_finite() || !box_.bottom.is_finite() {
        return false;
    }
    let width = box_.right - box_.left;
    let height = box_.bottom - box_.top;
    width >= 2.0 && width <= width_limit && height >= 4.0 && height <= height_limit && height >= width * 0.5
}

/// Validates the resolved target: readable pointers, entity count in
/// 1..=8192, and at least two entities projected with a sane head-to-feet box.
/// A failed hop aborts and names itself (`hop '<name>'`).
pub fn validate_target(
    reader: &dyn MemoryReader,
    preset: &Preset,
    bindings: &ResolvedBindings,
    screen: (u32, u32),
) -> FieldValidation {
    let mut report = FieldValidation::new();

    if !reader.is_readable(bindings.entity_list, 8) {
        return report.fail("entityList", format!("ponteiro 0x{:X} não legível", bindings.entity_list));
    }
    report.pass("entityList", format!("ponteiro legível 0x{:X}", bindings.entity_list));

    if !reader.is_readable(bindings.local_player, 8) {
        return report.fail("localPlayer", format!("ponteiro 0x{:X} não legível", bindings.local_player));
    }
    report.pass("localPlayer", format!("ponteiro legível 0x{:X}", bindings.local_player));

    if !reader.is_readable(bindings.view_matrix, 64) {
        return report.fail("viewMatrix", format!("matriz 0x{:X} não legível (64 bytes)", bindings.view_matrix));
    }
    report.pass("viewMatrix", format!("matriz legível 0x{:X}", bindings.view_matrix));

    // Count: dynamic u32 when the entityList chain sets count_offset, else the
    // fixed layout.entity_count. Must be in 1..=8192.
    let count_chain = preset.chains.iter().find(|chain| chain.role == ChainRole::EntityList);
    let dynamic_offset = count_chain.and_then(|chain| chain.count_offset);
    let count: u32 = match dynamic_offset {
        Some(offset) => {
            let Some(address) = add_i64(bindings.entity_list, offset) else {
                return report.fail("entityList.count", format!("endereço 0x{:X} + {offset} estoura", bindings.entity_list));
            };
            match read_u32(reader, address) {
                Ok(value) => value,
                Err(error) => {
                    return report.fail("entityList.count", format!("leitura em 0x{address:X} falhou: {}", error.message));
                }
            }
        }
        None => preset.layout.entity_count,
    };
    if !(ENTITY_COUNT_MIN..=ENTITY_COUNT_MAX).contains(&count) {
        return report.fail(
            "entityList.count",
            format!("contagem {count} fora de {ENTITY_COUNT_MIN}..{ENTITY_COUNT_MAX}"),
        );
    }
    report.count = count;
    report.pass("entityList.count", format!("contagem {count}"));

    let read = match read_targets_camera(
        reader,
        bindings,
        &preset.layout,
        &preset.bones,
        &preset.aim.bone,
        screen,
        preset.aim.fov_px,
        preset.aim.fov_y_deg,
    ) {
        Ok(read) => read,
        Err(error) => return report.fail("entidades", error.message),
    };
    let sane = read
        .targets
        .iter()
        .filter(|target| target.bbox.as_ref().is_some_and(|box_| box_sane(box_, screen)))
        .count();
    report.sane_boxes = sane;
    if sane < MIN_PROJECTED_BOXES {
        return report.fail(
            "entidades",
            format!("{sane} de {MIN_PROJECTED_BOXES} entidades projetadas com caixa sã (erros de leitura: {})", read.read_errors),
        );
    }
    report.pass("entidades", format!("{sane} entidades projetadas com caixa sã"));
    report
}

/// Validates an entity vtable pointer: reads the `u64` at the first entity
/// slot plus `vtable_offset` and requires it to fall inside an executable
/// region. Returns the pointer on success; the error names `Entity.vtable`.
pub fn validate_vtable(
    reader: &dyn MemoryReader,
    entity_list: u64,
    vtable_offset: i32,
) -> Result<u64, String> {
    let Some(address) = add_i64(entity_list, i64::from(vtable_offset)) else {
        return Err(format!("hop 'Entity.vtable': endereço 0x{entity_list:X} + {vtable_offset} estoura"));
    };
    let pointer = read_u64(reader, address)
        .map_err(|error| format!("hop 'Entity.vtable': leitura em 0x{address:X} falhou: {}", error.message))?;
    let regions = reader
        .regions()
        .map_err(|error| format!("hop 'Entity.vtable': regiões ilegíveis: {}", error.message))?;
    let executable = regions.iter().any(|region| {
        region.executable
            && region.size > 0
            && pointer >= region.base
            && pointer < region.base.saturating_add(region.size)
    });
    if !executable {
        return Err(format!(
            "hop 'Entity.vtable': ponteiro 0x{pointer:X} não aponta para seção executável"
        ));
    }
    Ok(pointer)
}

fn add_i64(base: u64, offset: i64) -> Option<u64> {
    let value = base as i128 + offset as i128;
    if value < 0 || value > u64::MAX as i128 {
        None
    } else {
        Some(value as u64)
    }
}

/// All class names present in a field map (diagnostics / UI listing).
pub fn class_names(entry: &ManifestEntry) -> BTreeSet<String> {
    entry.fields.keys().cloned().collect()
}

/// Reads a dynamic count the same way [`validate_target`] does (helper for
/// callers that only have a `MemoryReader`); returns `Err` naming the hop on
/// any failure.
pub fn read_entity_count(
    reader: &dyn MemoryReader,
    preset: &Preset,
    bindings: &ResolvedBindings,
) -> Result<u32, String> {
    let chain = preset.chains.iter().find(|chain| chain.role == ChainRole::EntityList);
    let count = match chain.and_then(|chain| chain.count_offset) {
        Some(offset) => {
            let address = add_i64(bindings.entity_list, offset)
                .ok_or_else(|| "hop 'entityList.count': endereço estourou".to_string())?;
            read_u32(reader, address)
                .map_err(|error| format!("hop 'entityList.count': leitura em 0x{address:X} falhou: {}", error.message))?
        }
        None => preset.layout.entity_count,
    };
    if !(ENTITY_COUNT_MIN..=ENTITY_COUNT_MAX).contains(&count) {
        return Err(format!(
            "hop 'entityList.count': contagem {count} fora de {ENTITY_COUNT_MIN}..{ENTITY_COUNT_MAX}"
        ));
    }
    Ok(count)
}

