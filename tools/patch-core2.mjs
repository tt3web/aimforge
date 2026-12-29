// Second one-shot patch for aimforge-core: engine worker handle + hotkey shutdown.
import { readFileSync, writeFileSync } from "node:fs";

const root = new URL("../crates/aimforge-core/src/", import.meta.url);
const patches = [];

function patch(file, oldText, newText) {
  patches.push({ file, oldText, newText });
}

patch(
  "engine.rs",
  `/// Spawns the engine worker and returns the command channel.
pub fn spawn_worker(ctx: Ctx) -> Sender<Command> {
    let (tx, rx) = mpsc::channel::<Command>();
    std::thread::Builder::new()
        .name("aimforge-engine".into())
        .spawn(move || worker(ctx, rx))
        .expect("spawn aimforge engine worker");
    tx
}`,
  `/// Spawns the engine worker and returns the command channel plus its join
/// handle so shutdown can wait for the final session flush.
pub fn spawn_worker(ctx: Ctx) -> (Sender<Command>, std::thread::JoinHandle<()>) {
    let (tx, rx) = mpsc::channel::<Command>();
    let handle = std::thread::Builder::new()
        .name("aimforge-engine".into())
        .spawn(move || worker(ctx, rx))
        .expect("spawn aimforge engine worker");
    (tx, handle)
}`,
);

patch(
  "hotkeys.rs",
  `    use crate::engine::{Command, Ctx};
    use crate::model::Settings;
    use std::ffi::c_void;
    use std::sync::mpsc::Sender;
    use std::time::Duration;`,
  `    use crate::engine::{Command, Ctx};
    use crate::model::Settings;
    use std::ffi::c_void;
    use std::sync::atomic::Ordering;
    use std::sync::mpsc::Sender;
    use std::time::Duration;`,
);

patch(
  "hotkeys.rs",
  `        loop {
            let settings = {
                let conn = ctx.db.lock().expect("db lock");
                crate::db::settings_get(&conn).unwrap_or_default()
            };`,
  `        loop {
            if ctx.shutdown.load(Ordering::Relaxed) {
                for (index, slot) in SLOTS.iter().enumerate() {
                    if active[index].is_some() {
                        unsafe {
                            UnregisterHotKey(std::ptr::null_mut(), slot.0);
                        }
                        active[index] = None;
                    }
                }
                return;
            }
            let settings = {
                let conn = ctx.db.lock().expect("db lock");
                crate::db::settings_get(&conn).unwrap_or_default()
            };`,
);

for (const { file, oldText, newText } of patches) {
  const path = new URL(file, root);
  const source = readFileSync(path, "utf8");
  const first = source.indexOf(oldText);
  if (first < 0) throw new Error(`${file}: old text not found:\n${oldText.slice(0, 120)}`);
  if (source.indexOf(oldText, first + 1) >= 0) throw new Error(`${file}: old text matches more than once`);
  writeFileSync(path, source.replace(oldText, newText), "utf8");
  console.log(`patched ${file}`);
}
