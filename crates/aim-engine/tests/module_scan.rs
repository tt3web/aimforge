//! Tests for the PE-section module scanner: a synthetic module larger than
//! 64 MiB, a signature crossing an 8 MiB chunk boundary, execute-only section
//! selection (`.data` is never scanned, `.rdata` only as a fallback), range
//! clamping/skipping of uncommitted pages, the 512 MiB soft warning and the
//! sandbox going through the same PE path.

use aim_engine::{
    bind_preset_module, find_pattern_hits, inspect_preset_module, module_scan_ranges, parse_pe,
    sandbox_preset, scan_warning, search_module_pattern, try_resolve_signature_in_module,
    AobPattern, EngineError, EngineResult, ErrorCode, MemoryReader, RegionInfo, ScanFilter,
    ScanRange, SignatureDef, SignatureKind, VirtualProcess, SCAN_SOFT_WARNING_BYTES,
    SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, SANDBOX_VIEW_MATRIX,
};

const BASE: u64 = 0x1_4000_0000;
const MIB: u64 = 1024 * 1024;

const SIG: [u8; 12] = [0xDE, 0xAD, 0xBE, 0xEF, 0x11, 0x22, 0x33, 0x44, 0x55, 0x66, 0x77, 0x88];
const SIG_PATTERN: &str = "DE AD BE EF 11 22 33 44 55 66 77 88";
const SIG2: [u8; 12] = [0xAA, 0xBB, 0xCC, 0xDD, 0xEE, 0xFF, 0x10, 0x20, 0x30, 0x40, 0x50, 0x60];
const SIG2_PATTERN: &str = "AA BB CC DD EE FF 10 20 30 40 50 60";
const DATA_SIG: [u8; 12] = [0xCA, 0xFE, 0xBA, 0xBE, 0x01, 0x02, 0x03, 0x04, 0x05, 0x06, 0x07, 0x08];
const DATA_PATTERN: &str = "CA FE BA BE 01 02 03 04 05 06 07 08";
const RDATA_SIG: [u8; 12] = [0x13, 0x37, 0xC0, 0xDE, 0x0A, 0x0B, 0x0C, 0x0D, 0x0E, 0x0F, 0x10, 0x11];
const RDATA_PATTERN: &str = "13 37 C0 DE 0A 0B 0C 0D 0E 0F 10 11";

/* ------------------------------------------------------------------ */
/*  Synthetic PE fixture                                               */
/* ------------------------------------------------------------------ */

/// Layout of a three-section PE32+ module: `.text` (executable), `.rdata`
/// (initialized data, read-only) and `.data` (initialized data, writable).
#[derive(Clone, Copy, Debug)]
struct Layout {
    text_rva: u64,
    text_size: u64,
    rdata_rva: u64,
    rdata_size: u64,
    data_rva: u64,
    data_size: u64,
    image_size: u64,
}

fn layout(text_size: u64) -> Layout {
    let text_rva = 0x1000;
    let rdata_rva = text_rva + text_size;
    let rdata_size = 0x2000;
    let data_rva = rdata_rva + rdata_size;
    let data_size = 0x2000;
    let image_size = (data_rva + data_size + 0xFFF) & !0xFFF;
    Layout {
        text_rva,
        text_size,
        rdata_rva,
        rdata_size,
        data_rva,
        data_size,
        image_size,
    }
}

fn write_u16(buffer: &mut [u8], at: usize, value: u16) {
    buffer[at..at + 2].copy_from_slice(&value.to_le_bytes());
}

fn write_u32(buffer: &mut [u8], at: usize, value: u32) {
    buffer[at..at + 4].copy_from_slice(&value.to_le_bytes());
}

fn write_section(
    header: &mut [u8],
    at: usize,
    name: &[u8],
    virtual_size: u64,
    rva: u64,
    characteristics: u32,
) {
    header[at..at + name.len()].copy_from_slice(name);
    write_u32(header, at + 8, virtual_size as u32);
    write_u32(header, at + 12, rva as u32);
    write_u32(header, at + 16, virtual_size as u32);
    write_u32(header, at + 36, characteristics);
}

/// Builds the 0x400-byte PE header (DOS + NT + optional + three sections).
fn pe_header(spec: &Layout) -> Vec<u8> {
    let mut header = vec![0u8; 0x400];
    header[0..2].copy_from_slice(b"MZ");
    write_u32(&mut header, 0x3C, 0x80);
    header[0x80..0x84].copy_from_slice(b"PE\0\0");
    let file = 0x84;
    write_u16(&mut header, file, 0x8664); // AMD64
    write_u16(&mut header, file + 2, 3); // NumberOfSections
    write_u16(&mut header, file + 16, 0xF0); // SizeOfOptionalHeader
    let optional = 0x98;
    write_u16(&mut header, optional, 0x20B); // PE32+
    write_u32(&mut header, optional + 56, spec.image_size as u32); // SizeOfImage
    write_u32(&mut header, optional + 60, 0x400); // SizeOfHeaders
    let table = 0x188;
    write_section(
        &mut header,
        table,
        b".text",
        spec.text_size,
        spec.text_rva,
        0x6000_0020, // CNT_CODE | MEM_EXECUTE | MEM_READ
    );
    write_section(
        &mut header,
        table + 40,
        b".rdata",
        spec.rdata_size,
        spec.rdata_rva,
        0x4000_0040, // CNT_INITIALIZED_DATA | MEM_READ
    );
    write_section(
        &mut header,
        table + 80,
        b".data",
        spec.data_size,
        spec.data_rva,
        0xC000_0040, // CNT_INITIALIZED_DATA | MEM_READ | MEM_WRITE
    );
    header
}

/// Sparse address-space mock: committed regions read as zero except for a few
/// byte patches, so fixtures larger than 64 MiB (or 512 MiB) cost no RAM.
struct SparseReader {
    regions: Vec<(u64, u64)>,
    patches: Vec<(u64, Vec<u8>)>,
}

impl SparseReader {
    fn new(regions: &[(u64, u64)]) -> Self {
        Self {
            regions: regions.to_vec(),
            patches: Vec::new(),
        }
    }

    fn patch(mut self, address: u64, bytes: &[u8]) -> Self {
        self.patches.push((address, bytes.to_vec()));
        self
    }

    fn module_with_header(base: u64, spec: &Layout) -> Self {
        Self::new(&[(base, spec.image_size)]).patch(base, &pe_header(spec))
    }
}

fn read_failed(address: u64) -> EngineError {
    EngineError::new(
        ErrorCode::ReadFailed,
        format!("sparse read at 0x{address:X} failed"),
    )
}

impl MemoryReader for SparseReader {
    fn read(&self, address: u64, out: &mut [u8]) -> EngineResult<()> {
        let Some(end) = address.checked_add(out.len() as u64) else {
            return Err(read_failed(address));
        };
        let readable = self
            .regions
            .iter()
            .any(|(base, size)| address >= *base && end <= base.saturating_add(*size));
        if !readable {
            return Err(read_failed(address));
        }
        out.fill(0);
        for (patch_address, bytes) in &self.patches {
            let patch_end = patch_address.saturating_add(bytes.len() as u64);
            let start = address.max(*patch_address);
            let stop = end.min(patch_end);
            if stop > start {
                let dst = (start - address) as usize..(stop - address) as usize;
                let src = (start - patch_address) as usize..(stop - patch_address) as usize;
                out[dst].copy_from_slice(&bytes[src]);
            }
        }
        Ok(())
    }

    fn is_readable(&self, address: u64, len: usize) -> bool {
        let Some(end) = address.checked_add(len as u64) else {
            return false;
        };
        self.regions
            .iter()
            .any(|(base, size)| address >= *base && end <= base.saturating_add(*size))
    }

    fn regions(&self) -> EngineResult<Vec<RegionInfo>> {
        Ok(self
            .regions
            .iter()
            .map(|(base, size)| RegionInfo {
                base: *base,
                size: *size,
                readable: true,
                writable: false,
                executable: true,
                kind: "image".to_string(),
            })
            .collect())
    }
}

fn direct_def(pattern: &str) -> SignatureDef {
    SignatureDef {
        id: "sig_test".to_string(),
        label: "Test".to_string(),
        pattern: pattern.to_string(),
        kind: SignatureKind::Direct,
        xref_offset: None,
        addend: 0,
    }
}

/* ------------------------------------------------------------------ */
/*  Tests                                                              */
/* ------------------------------------------------------------------ */

#[test]
fn resolves_a_signature_past_64_mib_in_a_66_mib_text_section() {
    let spec = layout(66 * MIB);
    let sig_rva = 64 * MIB + 0x1234;
    let reader = SparseReader::module_with_header(BASE, &spec).patch(BASE + sig_rva, &SIG);

    let headers = parse_pe(&reader, BASE, spec.image_size).expect("PE header parses");
    let text = headers
        .sections
        .iter()
        .find(|section| section.name == ".text")
        .expect(".text present");
    assert!(text.is_executable());
    assert_eq!(text.mapped_size(), 66 * MIB);
    assert!(headers
        .sections
        .iter()
        .any(|section| section.name == ".rdata" && !section.is_executable()));

    let ranges =
        module_scan_ranges(&reader, BASE, spec.image_size, &headers, ScanFilter::Executable)
            .expect("ranges resolve");
    assert_eq!(
        ranges,
        vec![ScanRange {
            section: ".text".to_string(),
            address: BASE + spec.text_rva,
            len: 66 * MIB,
        }]
    );

    let resolved =
        try_resolve_signature_in_module("big.exe", &reader, BASE, spec.image_size, &direct_def(SIG_PATTERN))
            .expect("resolves past the old 64 MiB cap");
    assert_eq!(resolved.match_address, BASE + sig_rva);
    assert_eq!(resolved.resolved, BASE + sig_rva);
    assert_eq!(resolved.match_count, 1);

    let pattern = AobPattern::parse(SIG_PATTERN).expect("pattern");
    let search = search_module_pattern(
        &reader,
        BASE,
        spec.image_size,
        &headers,
        &pattern,
        0,
        &|| false,
    )
    .expect("search");
    assert_eq!(search.match_count, 1);
    assert_eq!(search.first_rva, Some(sig_rva));
    assert_eq!(search.section.as_deref(), Some(".text"));
    assert_eq!(search.scanned_bytes, 66 * MIB);
    assert!(scan_warning(search.scanned_bytes).is_none());
}

#[test]
fn finds_a_signature_across_an_8_mib_chunk_boundary_exactly_once() {
    let spec = layout(20 * MIB);
    // The `.text` window starts at rva 0x1000, so its first 8 MiB chunk ends
    // at rva 0x1000 + 8 MiB. The 12-byte pattern starts 4 bytes before that:
    // 4 bytes in chunk 1, 8 bytes in chunk 2 (only present through the tail).
    let sig_rva = 0x1000 + 8 * MIB - 4;
    let reader = SparseReader::module_with_header(BASE, &spec).patch(BASE + sig_rva, &SIG);

    let headers = parse_pe(&reader, BASE, spec.image_size).expect("PE header parses");
    let pattern = AobPattern::parse(SIG_PATTERN).expect("pattern");
    let search = search_module_pattern(
        &reader,
        BASE,
        spec.image_size,
        &headers,
        &pattern,
        0,
        &|| false,
    )
    .expect("search");
    assert_eq!(
        search.match_count, 1,
        "the overlap must not report the boundary match twice"
    );
    assert_eq!(search.first_rva, Some(sig_rva));
    assert_eq!(search.first_bytes, SIG);

    let hits = find_pattern_hits(&reader, BASE, spec.image_size, &headers, &pattern, 64)
        .expect("hits");
    assert_eq!(hits.hits.len(), 1);
    let hit = &hits.hits[0];
    assert_eq!(hit.rva, sig_rva);
    assert_eq!(hit.section, ".text");
    assert_eq!(hit.bytes, SIG);
    assert_eq!(hit.preview_back, 8);
    assert_eq!(hit.preview.len(), 8 + SIG.len() + 8);
    assert_eq!(&hit.preview[8..8 + SIG.len()], SIG);
    assert_eq!(hits.scanned_bytes, 20 * MIB);

    let resolved =
        try_resolve_signature_in_module("chunk.exe", &reader, BASE, spec.image_size, &direct_def(SIG_PATTERN))
            .expect("resolves across the chunk boundary");
    assert_eq!(resolved.match_address, BASE + sig_rva);
    assert_eq!(resolved.match_count, 1);
}

#[test]
fn execute_only_scan_skips_data_and_falls_back_to_rdata() {
    let spec = layout(8 * MIB);
    let data_rva = spec.data_rva + 0x40;
    let rdata_rva = spec.rdata_rva + 0x40;
    let reader = SparseReader::module_with_header(BASE, &spec)
        .patch(BASE + data_rva, &DATA_SIG)
        .patch(BASE + rdata_rva, &RDATA_SIG);
    let headers = parse_pe(&reader, BASE, spec.image_size).expect("PE header parses");
    let cancel = || false;

    // `.data` is never scanned, not even after the `.rdata` fallback.
    let data_pattern = AobPattern::parse(DATA_PATTERN).expect("pattern");
    let data_search = search_module_pattern(
        &reader,
        BASE,
        spec.image_size,
        &headers,
        &data_pattern,
        0,
        &cancel,
    )
    .expect("search");
    assert_eq!(data_search.match_count, 0);
    assert!(data_search.first_rva.is_none());
    assert!(data_search.section.is_none());
    let error =
        try_resolve_signature_in_module("data.exe", &reader, BASE, spec.image_size, &direct_def(DATA_PATTERN))
            .expect_err("a .data pattern must not resolve");
    assert_eq!(error.code, ErrorCode::SignatureNotFound);
    assert!(
        error.message.contains("not found in module 'data.exe'"),
        "message: {}",
        error.message
    );

    // `.rdata` is scanned only when nothing matched in the executable sections.
    let rdata_pattern = AobPattern::parse(RDATA_PATTERN).expect("pattern");
    let rdata_search = search_module_pattern(
        &reader,
        BASE,
        spec.image_size,
        &headers,
        &rdata_pattern,
        0,
        &cancel,
    )
    .expect("search");
    assert_eq!(rdata_search.match_count, 1);
    assert_eq!(rdata_search.first_rva, Some(rdata_rva));
    assert_eq!(rdata_search.section.as_deref(), Some(".rdata"));
    assert_eq!(rdata_search.scanned_bytes, spec.text_size + spec.rdata_size);
    let resolved =
        try_resolve_signature_in_module("rdata.exe", &reader, BASE, spec.image_size, &direct_def(RDATA_PATTERN))
            .expect("resolves through the .rdata fallback");
    assert_eq!(resolved.match_address, BASE + rdata_rva);

    // When both `.text` and `.rdata` contain the pattern, code wins.
    let text_rva = spec.text_rva + 0x100;
    let reader = SparseReader::module_with_header(BASE, &spec)
        .patch(BASE + text_rva, &SIG)
        .patch(BASE + spec.rdata_rva + 0x200, &SIG);
    let resolved =
        try_resolve_signature_in_module("both.exe", &reader, BASE, spec.image_size, &direct_def(SIG_PATTERN))
            .expect("resolves");
    assert_eq!(resolved.match_address, BASE + text_rva);
    assert_eq!(resolved.match_count, 1, ".rdata is not scanned after a .text hit");
    let search = search_module_pattern(
        &reader,
        BASE,
        spec.image_size,
        &headers,
        &AobPattern::parse(SIG_PATTERN).expect("pattern"),
        0,
        &cancel,
    )
    .expect("search");
    assert_eq!(search.scanned_bytes, spec.text_size);
}

#[test]
fn clamps_ranges_to_virtual_size_mapped_size_and_committed_pages() {
    // `.text` claims 16 MiB, but the loader-reported mapped size is 0x5000:
    // the range stops at the mapped size.
    let spec = layout(16 * MIB);
    let mapped = 0x5000u64;
    let reader = SparseReader::new(&[(BASE, mapped)]).patch(BASE, &pe_header(&spec));
    let headers = parse_pe(&reader, BASE, mapped).expect("PE header parses");
    let ranges = module_scan_ranges(&reader, BASE, mapped, &headers, ScanFilter::Executable)
        .expect("ranges resolve");
    assert_eq!(
        ranges,
        vec![ScanRange {
            section: ".text".to_string(),
            address: BASE + 0x1000,
            len: 0x4000,
        }],
        "range is clamped to the mapped size"
    );

    // Uncommitted pages inside a section are skipped: only two readable pieces
    // of `.text` are scanned, the gap between them is not.
    let reader = SparseReader::new(&[(BASE, 0x4000), (BASE + 0x200000, 0x4000)])
        .patch(BASE, &pe_header(&spec))
        .patch(BASE + 0x1010, &SIG)
        .patch(BASE + 0x200100, &SIG)
        .patch(BASE + 0x80000, &SIG); // inside `.text`, outside any committed region
    let headers = parse_pe(&reader, BASE, spec.image_size).expect("PE header parses");
    let ranges = module_scan_ranges(&reader, BASE, spec.image_size, &headers, ScanFilter::Executable)
        .expect("ranges resolve");
    assert_eq!(
        ranges,
        vec![
            ScanRange {
                section: ".text".to_string(),
                address: BASE + 0x1000,
                len: 0x3000,
            },
            ScanRange {
                section: ".text".to_string(),
                address: BASE + 0x200000,
                len: 0x4000,
            },
        ]
    );
    let pattern = AobPattern::parse(SIG_PATTERN).expect("pattern");
    let search = search_module_pattern(
        &reader,
        BASE,
        spec.image_size,
        &headers,
        &pattern,
        0,
        &|| false,
    )
    .expect("search");
    assert_eq!(search.match_count, 2, "the uncommitted gap is not scanned");
    assert_eq!(search.first_rva, Some(0x1010));
}

#[test]
fn rejects_a_non_pe_module_loudly() {
    let reader = SparseReader::new(&[(BASE, 0x2000)]);
    let error = parse_pe(&reader, BASE, 0x2000).expect_err("zeroed module has no MZ");
    assert_eq!(error.code, ErrorCode::PeHeaderInvalid);
    assert!(error.message.contains("MZ"), "message: {}", error.message);

    let mut header = pe_header(&layout(4 * MIB));
    header[0x80..0x84].copy_from_slice(b"PX\0\0");
    let reader = SparseReader::new(&[(BASE, 0x2000)]).patch(BASE, &header);
    let error = parse_pe(&reader, BASE, 0x2000).expect_err("bad PE signature");
    assert_eq!(error.code, ErrorCode::PeHeaderInvalid);
    assert!(error.message.contains("PE signature"), "message: {}", error.message);
}

#[test]
fn warns_above_512_mib_without_refusing_the_scan() {
    let spec = layout(520 * MIB);
    let sig_rva = 4 * MIB;
    let reader = SparseReader::module_with_header(BASE, &spec).patch(BASE + sig_rva, &SIG);
    let headers = parse_pe(&reader, BASE, spec.image_size).expect("PE header parses");
    let pattern = AobPattern::parse(SIG_PATTERN).expect("pattern");
    let search = search_module_pattern(
        &reader,
        BASE,
        spec.image_size,
        &headers,
        &pattern,
        0,
        &|| false,
    )
    .expect("a >512 MiB scan is not an error");
    assert_eq!(search.match_count, 1);
    assert_eq!(search.first_rva, Some(sig_rva));
    assert_eq!(search.scanned_bytes, 520 * MIB);
    let warning = scan_warning(search.scanned_bytes).expect("soft warning above 512 MiB");
    assert!(warning.contains("MiB"), "warning: {warning}");
    assert!(warning.contains("still runs"), "warning: {warning}");

    // Boundary: exactly 512 MiB is quiet, one byte more warns.
    assert!(scan_warning(SCAN_SOFT_WARNING_BYTES).is_none());
    assert!(scan_warning(SCAN_SOFT_WARNING_BYTES + 1).is_some());

    // Two signatures over a 260 MiB `.text` scan 520 MiB together: the
    // inspection succeeds and carries the warning; the slice inspection stays
    // warn-free for the 512 KiB sandbox.
    let spec = layout(260 * MIB);
    let reader = SparseReader::module_with_header(BASE, &spec)
        .patch(BASE + 2 * MIB, &SIG)
        .patch(BASE + 3 * MIB, &SIG2);
    let mut preset = sandbox_preset();
    preset.id = "preset_large".to_string();
    preset.name = "Large".to_string();
    preset.module = "large.exe".to_string();
    preset.process = "large.exe".to_string();
    preset.chains.clear();
    preset.sigset = vec![direct_def(SIG_PATTERN), direct_def(SIG2_PATTERN)];
    let inspection = inspect_preset_module(&reader, BASE, spec.image_size, &preset);
    assert!(inspection.ok, "fault: {:?}", inspection.first_fault);
    assert_eq!(inspection.scanned_bytes, 520 * MIB);
    assert_eq!(inspection.warnings.len(), 1);
    assert!(inspection.warnings[0].contains("MiB"));
}

#[test]
fn sandbox_module_resolves_through_pe_sections() {
    let process = VirtualProcess::new();
    let preset = sandbox_preset();
    let headers =
        parse_pe(&process, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE).expect("sandbox PE header");
    let text = headers
        .sections
        .iter()
        .find(|section| section.name == ".text")
        .expect(".text");
    assert!(text.is_executable());
    let rdata = headers
        .sections
        .iter()
        .find(|section| section.name == ".rdata")
        .expect(".rdata");
    assert!(!rdata.is_executable());

    let inspection = inspect_preset_module(&process, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, &preset);
    assert!(inspection.ok, "fault: {:?}", inspection.first_fault);
    assert_eq!(inspection.signatures.len(), 3);
    assert!(inspection.warnings.is_empty());
    assert!(inspection.scanned_bytes > 0);

    let bindings = bind_preset_module(&process, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE, &preset)
        .expect("sandbox preset binds through the PE sections");
    assert_eq!(bindings.signatures.len(), 3);
    assert_eq!(bindings.view_matrix, SANDBOX_VIEW_MATRIX);
}
