//! Seed fixtures. `seed.json` is generated from the TypeScript single source
//! (`npm run seed:dump`) and embedded at compile time, so the catalog, presets,
//! settings and demo sessions can never drift between preview and desktop.

use serde::Deserialize;
use std::sync::OnceLock;

use crate::model::{CatalogEntry, LogEntry, SessionSummary, Settings};
use aim_engine::Preset;

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedSession {
    pub summary: SessionSummary,
    pub logs: Vec<LogEntry>,
}

#[derive(Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct SeedBundle {
    pub catalog: Vec<CatalogEntry>,
    pub presets: Vec<Preset>,
    pub settings: Settings,
    pub sessions: Vec<SeedSession>,
}

static BUNDLE: OnceLock<SeedBundle> = OnceLock::new();

/// Parses the embedded seed once. Invalid JSON panics at first use: the app
/// cannot run without its catalog, and a silent fallback would hide a broken
/// seed dump.
pub fn load() -> &'static SeedBundle {
    BUNDLE.get_or_init(|| match serde_json::from_str::<SeedBundle>(include_str!("../seed.json")) {
        Ok(bundle) => bundle,
        Err(error) => panic!("crates/aimforge-core/seed.json is invalid ({error}); run `npm run seed:dump`"),
    })
}
