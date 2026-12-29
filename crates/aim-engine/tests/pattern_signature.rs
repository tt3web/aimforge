//! Tests for `pattern` (AOB parsing / scanning) and `signature` resolution.

mod common;

use aim_engine::{
    scan_signature_matches, try_resolve_signature, try_resolve_signature_in, AobPattern, ErrorCode,
    SignatureDef, SignatureKind,
};

// ---------------------------------------------------------------------------
// Pattern
// ---------------------------------------------------------------------------

#[test]
fn pattern_matches_exact_wildcards_and_nibbles() {
    let data = [
        0x48, 0x8B, 0x05, 0x12, 0x34, 0x56, 0x78, 0x48, 0x85, 0xC0, 0x74, 0x12,
    ];
    let pattern = AobPattern::parse("48 8B 05 ?? ?? ?? ?? 48 85 C0 74 12").expect("pattern parses");
    assert_eq!(pattern.len(), 12);
    assert!(!pattern.is_empty());
    assert_eq!(pattern.find_first(&data), Some(0));
    assert!(pattern.matches_at(&data, 0));
    assert!(!pattern.matches_at(&data, 1));
    assert!(!pattern.matches_at(&data, 1_000));
    assert!(
        !pattern.matches_at(&data[..5], 0),
        "a short buffer must not match"
    );

    // Single '?' and '??' are full wildcards.
    let any = AobPattern::parse("? ??").expect("wildcards parse");
    assert_eq!(any.tokens(), &[(0, 0), (0, 0)]);
    assert_eq!(any.find_all(&[1, 2, 3], 0), vec![0, 1]);

    // Nibble wildcards: '4?' fixes the high nibble, '?8' fixes the low nibble.
    let nibbles = AobPattern::parse("4? ?8").expect("nibbles parse");
    assert_eq!(nibbles.tokens(), &[(0x40, 0xF0), (0x08, 0x0F)]);
    assert_eq!(nibbles.find_first(&[0x41, 0x28]), Some(0));
    assert_eq!(nibbles.find_first(&[0x4F, 0xF8, 0x99]), Some(0));
    assert_eq!(nibbles.find_first(&[0x51, 0x28]), None);
    assert_eq!(nibbles.find_first(&[0x41, 0x29]), None);

    // Lower-case hex digits are accepted.
    let lower = AobPattern::parse("4a 8b").expect("lower-case pattern parses");
    assert_eq!(lower.find_first(&[0x00, 0x4A, 0x8B]), Some(1));
}

#[test]
fn pattern_find_all_with_limit_and_overlap() {
    let pattern = AobPattern::parse("AA AA").expect("pattern parses");
    let data = [0xAA, 0xAA, 0xAA, 0xAA];
    assert_eq!(pattern.find_first(&data), Some(0));
    assert_eq!(
        pattern.find_all(&data, 0),
        vec![0, 1, 2],
        "limit 0 means unlimited"
    );
    assert_eq!(pattern.find_all(&data, 2), vec![0, 1]);
    assert_eq!(pattern.find_all(&data, 1), vec![0]);
    assert_eq!(pattern.find_all(&[0xAA], 0), Vec::<usize>::new());

    // A leading wildcard still finds every occurrence.
    let leading = AobPattern::parse("?? BB").expect("pattern parses");
    assert_eq!(leading.find_all(&[0xBB, 0x01, 0xBB, 0xBB], 0), vec![1, 2]);

    // An all-wildcard pattern matches at every offset.
    let all = AobPattern::parse("?? ?? ??").expect("pattern parses");
    assert_eq!(all.find_all(&[0u8; 5], 0), vec![0, 1, 2]);
}

#[test]
fn pattern_parse_errors_name_index_and_token() {
    let error = AobPattern::parse("48 ZZ ?? ?? FF").expect_err("bad token");
    assert_eq!(error.code, ErrorCode::PatternInvalid);
    assert!(
        error.message.contains("position 2"),
        "message: {}",
        error.message
    );
    assert!(error.message.contains("'ZZ'"), "message: {}", error.message);

    let error = AobPattern::parse("48 8B 123").expect_err("three-digit token");
    assert_eq!(error.code, ErrorCode::PatternInvalid);
    assert!(
        error.message.contains("position 3"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("'123'"),
        "message: {}",
        error.message
    );

    let error = AobPattern::parse("0x48").expect_err("prefixed token");
    assert_eq!(error.code, ErrorCode::PatternInvalid);
    assert!(
        error.message.contains("position 1"),
        "message: {}",
        error.message
    );

    let error = AobPattern::parse("?G").expect_err("bad nibble");
    assert_eq!(error.code, ErrorCode::PatternInvalid);
    assert!(
        error.message.contains("position 1"),
        "message: {}",
        error.message
    );
    assert!(error.message.contains("'?G'"), "message: {}", error.message);

    let error = AobPattern::parse("   \t ").expect_err("empty pattern");
    assert_eq!(error.code, ErrorCode::PatternInvalid);
    assert!(
        error.message.contains("empty"),
        "message: {}",
        error.message
    );
}

// ---------------------------------------------------------------------------
// Signature helpers
// ---------------------------------------------------------------------------

const MODULE_BASE: u64 = 0x1000_0000;
const CODE_OFFSET: usize = 0x100;
const PATTERN: &str = "48 8B 05 ?? ?? ?? ?? 48 85 C0 74 12";

/// Module with the entity-list style rip32 code at `0x100`.
fn planted_module() -> Vec<u8> {
    let mut module = vec![0u8; 0x2000];
    let code: [u8; 12] = [0x48, 0x8B, 0x05, 0, 0, 0, 0, 0x48, 0x85, 0xC0, 0x74, 0x12];
    module[CODE_OFFSET..CODE_OFFSET + 12].copy_from_slice(&code);
    module
}

/// Patches the disp32 at `CODE_OFFSET + 3` so the rip32 resolves to
/// `target_offset` inside the module.
fn patch_disp(module: &mut [u8], target_offset: i64) {
    let disp = (target_offset - (CODE_OFFSET as i64 + 7)) as i32;
    module[CODE_OFFSET + 3..CODE_OFFSET + 7].copy_from_slice(&disp.to_le_bytes());
}

fn rip_def() -> SignatureDef {
    SignatureDef {
        id: "sig_slot".to_string(),
        label: "Slot".to_string(),
        pattern: PATTERN.to_string(),
        kind: SignatureKind::Rip32,
        xref_offset: Some(3),
        addend: 0,
    }
}

fn direct_def() -> SignatureDef {
    SignatureDef {
        id: "sig_direct".to_string(),
        label: "Direct".to_string(),
        pattern: "48 8B 05 ?? ?? ?? ??".to_string(),
        kind: SignatureKind::Direct,
        xref_offset: None,
        addend: 0,
    }
}

#[test]
fn rip32_resolves_to_slot_and_reports_disp() {
    let mut module = planted_module();
    patch_disp(&mut module, 0x800);
    let resolved = try_resolve_signature(MODULE_BASE, &module, &rip_def()).expect("rip32 resolves");
    assert_eq!(resolved.id, "sig_slot");
    assert_eq!(resolved.label, "Slot");
    assert_eq!(resolved.match_address, MODULE_BASE + 0x100);
    assert_eq!(resolved.match_count, 1);
    assert_eq!(resolved.resolved, MODULE_BASE + 0x800);
    let expected_disp = (0x800i64 - 0x107) as i32;
    assert_eq!(resolved.disp, Some(expected_disp));

    // The addend is added on top of the rip32 result.
    let mut with_addend = rip_def();
    with_addend.addend = 0x10;
    let resolved = try_resolve_signature(MODULE_BASE, &module, &with_addend)
        .expect("rip32 with addend resolves");
    assert_eq!(resolved.resolved, MODULE_BASE + 0x810);
    assert_eq!(resolved.disp, Some(expected_disp));
}

#[test]
fn rip32_handles_negative_displacement() {
    let mut module = planted_module();
    // Target at 0x40, before the match at 0x100: disp is negative.
    patch_disp(&mut module, 0x40);
    assert!(module[CODE_OFFSET + 3] != 0, "the disp must be negative");
    let resolved =
        try_resolve_signature(MODULE_BASE, &module, &rip_def()).expect("negative disp resolves");
    assert_eq!(resolved.resolved, MODULE_BASE + 0x40);
    let expected_disp = (0x40i64 - 0x107) as i32;
    assert_eq!(resolved.disp, Some(expected_disp));
    assert!(expected_disp < 0);
}

#[test]
fn signature_not_found_names_label_message_and_module_context() {
    let module = vec![0u8; 0x400];
    let error = try_resolve_signature_in("test.exe", MODULE_BASE, &module, &rip_def())
        .expect_err("not found");
    assert_eq!(error.code, ErrorCode::SignatureNotFound);
    assert_eq!(
        error.message,
        "signature 'Slot' (sig_slot) not found in module 'test.exe'"
    );
    assert_eq!(error.context.as_deref(), Some("test.exe"));

    // Without a module name the message still names label and id.
    let error = try_resolve_signature(MODULE_BASE, &module, &rip_def()).expect_err("not found");
    assert_eq!(error.code, ErrorCode::SignatureNotFound);
    assert!(
        error
            .message
            .contains("signature 'Slot' (sig_slot) not found"),
        "message: {}",
        error.message
    );
    assert_eq!(error.context, None);
}

#[test]
fn rip32_requires_valid_xref_offset() {
    let mut module = planted_module();
    patch_disp(&mut module, 0x800);

    let mut def = rip_def();
    def.xref_offset = None;
    let error = try_resolve_signature(MODULE_BASE, &module, &def).expect_err("missing xref");
    assert_eq!(error.code, ErrorCode::SignatureInvalidXref);
    assert!(
        error.message.contains("'Slot' (sig_slot)"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("xref_offset"),
        "message: {}",
        error.message
    );

    // 9 + 4 = 13 > 12 tokens → invalid.
    let mut def = rip_def();
    def.xref_offset = Some(9);
    let error =
        try_resolve_signature(MODULE_BASE, &module, &def).expect_err("xref past pattern end");
    assert_eq!(error.code, ErrorCode::SignatureInvalidXref);
    assert!(
        error.message.contains("'Slot' (sig_slot)"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("xref_offset 9"),
        "message: {}",
        error.message
    );

    // 8 + 4 = 12 == pattern length → accepted (generic disp reader reads the
    // bytes that follow the pattern's own wildcard at offset 3).
    let mut def = rip_def();
    def.xref_offset = Some(8);
    let resolved = try_resolve_signature(MODULE_BASE, &module, &def)
        .expect("xref at the last 4 bytes is allowed");
    assert_eq!(
        resolved.disp,
        Some(i32::from_le_bytes([0x85, 0xC0, 0x74, 0x12]))
    );
}

#[test]
fn direct_signature_resolves_inside_module_only() {
    let module = planted_module();

    let resolved =
        try_resolve_signature(MODULE_BASE, &module, &direct_def()).expect("direct resolves");
    assert_eq!(resolved.resolved, MODULE_BASE + 0x100);
    assert_eq!(resolved.disp, None);
    assert_eq!(resolved.match_address, MODULE_BASE + 0x100);

    let mut def = direct_def();
    def.addend = 0x20;
    let resolved =
        try_resolve_signature(MODULE_BASE, &module, &def).expect("direct with addend resolves");
    assert_eq!(resolved.resolved, MODULE_BASE + 0x120);

    // Past the end of the module → ResolvedAddressInvalid.
    let mut def = direct_def();
    def.addend = 0x3000;
    let error = try_resolve_signature(MODULE_BASE, &module, &def).expect_err("outside module");
    assert_eq!(error.code, ErrorCode::ResolvedAddressInvalid);
    assert!(
        error.message.contains("'Direct' (sig_direct)"),
        "message: {}",
        error.message
    );
    assert!(
        error.message.contains("outside"),
        "message: {}",
        error.message
    );

    // Before the base of the module → ResolvedAddressInvalid.
    let mut def = direct_def();
    def.addend = -0x200;
    let error = try_resolve_signature(MODULE_BASE, &module, &def).expect_err("below module");
    assert_eq!(error.code, ErrorCode::ResolvedAddressInvalid);

    // A "module" mapped into kernel space is not a canonical user address.
    let kernel_base = 0xFFFF_8000_0000_0000u64;
    let bytes: [u8; 12] = [0x48, 0x8B, 0x05, 0, 0, 0, 0, 0x48, 0x85, 0xC0, 0x74, 0x12];
    let def = direct_def(); // addend 0 → resolved = module_base, inside the module but not user space
    let error = try_resolve_signature(kernel_base, &bytes, &def).expect_err("kernel address");
    assert_eq!(error.code, ErrorCode::ResolvedAddressInvalid);
    assert!(
        error.message.contains("not a user-mode address"),
        "message: {}",
        error.message
    );
}

#[test]
fn rip32_result_must_be_canonical_user_address() {
    let mut module = planted_module();
    // Force the resolved value into kernel space: base 0xFFFF_0000_0000_1000
    // with a positive disp cannot reach back, so use a wraparound: compute a
    // target just below 2^64 by a huge positive disp is impossible with i32;
    // instead map the module at a low base so that base + match + disp < 0x10000.
    let low_base = 0x100u64;
    patch_disp(&mut module, 0x800);
    let error = try_resolve_signature(low_base, &module, &rip_def())
        .expect_err("low address is not canonical");
    assert_eq!(error.code, ErrorCode::ResolvedAddressInvalid);
    assert!(
        error.message.contains("not a user-mode address"),
        "message: {}",
        error.message
    );

    // Arithmetic overflow of the 64-bit address space.
    let mut module = vec![0u8; 0x100];
    module[0x10..0x16].copy_from_slice(&[0xE8, 0, 0, 0, 0, 0]);
    let mut def = rip_def();
    def.pattern = "E8 ?? ?? ?? ??".to_string();
    def.xref_offset = Some(1);
    def.addend = 0;
    patch_rip(&mut module, 0x10, 0x7FFF_FFFF);
    let error = try_resolve_signature(u64::MAX - 0x1000, &module, &def).expect_err("overflow");
    assert_eq!(error.code, ErrorCode::ResolvedAddressInvalid);
    assert!(
        error.message.contains("64-bit address space"),
        "message: {}",
        error.message
    );
}

/// Patches a disp32 at `match_offset + 1` (pattern `E8 <disp32>`).
fn patch_rip(module: &mut [u8], match_offset: usize, disp: i32) {
    module[match_offset + 1..match_offset + 5].copy_from_slice(&disp.to_le_bytes());
}

#[test]
fn multiple_matches_use_the_first_and_count_them() {
    let mut module = planted_module();
    patch_disp(&mut module, 0x800);
    // Second copy at 0x400 with an unrelated disp.
    let code: [u8; 12] = [0x48, 0x8B, 0x05, 0, 0, 0, 0, 0x48, 0x85, 0xC0, 0x74, 0x12];
    module[0x400..0x40C].copy_from_slice(&code);
    let third_offset = 0x900;
    module[third_offset..third_offset + 12].copy_from_slice(&code);

    let resolved = try_resolve_signature(MODULE_BASE, &module, &rip_def()).expect("resolves");
    assert_eq!(resolved.match_count, 3);
    assert_eq!(
        resolved.match_address,
        MODULE_BASE + 0x100,
        "the first match wins"
    );
    assert_eq!(resolved.resolved, MODULE_BASE + 0x800);
}

#[test]
fn signature_match_count_is_capped() {
    // 4100 matches of a single byte pattern → capped at 4096.
    let module = vec![0x90u8; 4100];
    let def = SignatureDef {
        id: "sig_many".to_string(),
        label: "Many".to_string(),
        pattern: "90".to_string(),
        kind: SignatureKind::Direct,
        xref_offset: None,
        addend: 0,
    };
    let resolved = try_resolve_signature(MODULE_BASE, &module, &def).expect("resolves");
    assert_eq!(resolved.match_count, 4096);
    assert_eq!(resolved.resolved, MODULE_BASE);
}

#[test]
fn signature_tester_scan_signature_matches() {
    let mut module = planted_module();
    patch_disp(&mut module, 0x800);
    let offsets = scan_signature_matches(&module, PATTERN, 16).expect("scan works");
    assert_eq!(offsets, vec![0x100]);
    let offsets = scan_signature_matches(&module, "48 8B 05", 0).expect("short scan works");
    assert_eq!(offsets, vec![0x100]);
    let error = scan_signature_matches(&module, "nope", 16).expect_err("bad pattern");
    assert_eq!(error.code, ErrorCode::PatternInvalid);
    assert_eq!(
        scan_signature_matches(&module, "DE AD BE EF", 16).expect("no match is not an error"),
        Vec::<usize>::new()
    );
}
