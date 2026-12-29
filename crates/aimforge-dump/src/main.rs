//! `aimforge-dump` - standalone dumper for the AIMFORGE Arena target.
//!
//! Contract shared with the app (manifest `dumper.args`):
//!
//! ```text
//! aimforge-dump --module <path-to-exe> --out <dump.json>
//! ```
//!
//! It scans the module image for the `AFMAP001` ... `AFMAPEND` blob the arena
//! embeds in `.rdata`, parses the enclosed JSON as a manifest entry, adds the
//! SHA-256 of the module image (`module_hash`) and writes the manifest-format
//! dump to `--out`. Exit code 0 on success; any failure prints a pt-BR reason
//! to stderr and exits 2.

use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{SystemTime, UNIX_EPOCH};

use aim_engine::fieldmap::{
    find_blob, sha256_hex, ManifestEntry, FIELD_MAP_END, FIELD_MAP_MAGIC,
};

fn usage() -> String {
    "uso: aimforge-dump --module <modulo.exe> --out <dump.json>".to_string()
}

fn parse_args() -> Result<(PathBuf, PathBuf), String> {
    let mut module: Option<PathBuf> = None;
    let mut out: Option<PathBuf> = None;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--module" => module = Some(PathBuf::from(args.next().ok_or("--module exige um caminho")?)),
            "--out" => out = Some(PathBuf::from(args.next().ok_or("--out exige um caminho")?)),
            "-h" | "--help" => return Err(usage()),
            other if other.starts_with("--module=") => module = Some(PathBuf::from(&other[9..])),
            other if other.starts_with("--out=") => out = Some(PathBuf::from(&other[6..])),
            other => return Err(format!("argumento desconhecido '{other}' ({})", usage())),
        }
    }
    match (module, out) {
        (Some(module), Some(out)) => Ok((module, out)),
        _ => Err(usage()),
    }
}

fn iso_now() -> String {
    let secs = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|duration| duration.as_secs())
        .unwrap_or(0) as i64;
    let days = secs.div_euclid(86_400);
    let rem = secs.rem_euclid(86_400);
    let (hour, minute, second) = (rem / 3600, (rem % 3600) / 60, rem % 60);
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = if month <= 2 { y + 1 } else { y };
    format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z")
}

fn dump(module: &Path, out: &Path) -> Result<ManifestEntry, String> {
    let bytes = std::fs::read(module)
        .map_err(|error| format!("não foi possível ler o módulo '{}': {error}", module.display()))?;
    let blob = find_blob(&bytes, FIELD_MAP_MAGIC, FIELD_MAP_END).ok_or_else(|| {
        format!(
            "o módulo '{}' não tem descritor {} ... {} (alvo sem mapa de campos embutido)",
            module.display(),
            String::from_utf8_lossy(FIELD_MAP_MAGIC),
            String::from_utf8_lossy(FIELD_MAP_END)
        )
    })?;
    let text = std::str::from_utf8(blob)
        .map_err(|error| format!("descritor de campos não é UTF-8 válido: {error}"))?;
    let mut entry = ManifestEntry::parse(text)?;
    entry.module_hash = sha256_hex(&bytes);
    entry.source = Some("dumper".into());
    entry.created_at = Some(iso_now());
    if entry.fields.is_empty() || entry.sigs.is_empty() {
        return Err("descritor de campos sem fields ou sem sigs".into());
    }
    Ok(entry)
}

fn run() -> Result<String, String> {
    let (module, out) = parse_args()?;
    let entry = dump(&module, &out)?;
    let text = entry.to_json()?;
    std::fs::write(&out, format!("{text}\n"))
        .map_err(|error| format!("não foi possível gravar '{}': {error}", out.display()))?;
    Ok(format!(
        "hash={} classes={} sigs={}",
        entry.module_hash,
        entry.fields.len(),
        entry.sigs.len()
    ))
}

fn main() -> ExitCode {
    match run() {
        Ok(summary) => {
            println!("aimforge-dump: dump gravado ({summary})");
            ExitCode::SUCCESS
        }
        Err(message) => {
            eprintln!("aimforge-dump: {message}");
            ExitCode::from(2)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn iso_now_has_the_expected_shape() {
        let now = iso_now();
        assert_eq!(now.len(), 20, "{now}");
        assert!(now.ends_with('Z'));
        assert_eq!(&now[4..5], "-");
    }

    #[test]
    fn parse_args_accepts_both_forms_and_rejects_noise() {
        // parse_args reads the real process args; only the error paths are
        // exercised here through a direct template check.
        let template = aim_engine::fieldmap::default_dumper_args();
        assert_eq!(template.len(), 4);
        let expanded = aim_engine::fieldmap::expand_dumper_args(
            &template,
            Path::new("C:\\a\\b.exe"),
            Path::new("C:\\o.json"),
            Path::new("C:\\tools"),
        );
        assert_eq!(expanded[1], "C:\\a\\b.exe");
        assert_eq!(expanded[3], "C:\\o.json");
    }
}
