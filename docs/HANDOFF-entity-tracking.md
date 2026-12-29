# AIMFORGE — Handoff: fase entity tracking (t45–t49)

Data: 2026-12-29. Projeto: `C:\Users\Administrator\Documents\Luna\Projetos\aimforge` (cwd da sessão: `...\Luna\Projetos`).
Stack: Electron 45 + React 19 (TS strict) + Vite 7 + Tailwind 4; core Rust `aimforge-core` (JSON-RPC stdio, rusqlite); `aim-engine` (Win32 FFI); `aimforge-arena` (alvo de teste).
Aceite da fase: entidades em até 1s do spawn; aliado nunca classificado como inimigo; morto some em 1 frame; UI 60fps com snapshots a 30Hz.

## Estado atual

- **Frontend da lista de entidades: PRONTO** (subagente `frontend-entities`, não commitado — o projeto NÃO tem git repo):
  - `src/stores/entities.ts` (zustand `useEntitiesStore`; `isStaleSnapshot` descarta seq ≤ último; `sortEntitiesByDistance`)
  - `src/components/EntityStream.tsx` (status ok/frozen/closed; badges ALIADO/INIMIGO; HP; distância toFixed(1) px; #id; linhas memoizadas, `transition-all duration-150`)
  - `src/schemas/index.ts`: `ScreenBoxSchema`, `EntityRowSchema`, `EntitySnapshotSchema`, `parseEntitySnapshot`
  - `src/lib/ipc.ts` `onEntities` em `"engine://entities"`; `src/lib/hooks.ts` wiring; `src/i18n/ns/apply.ts` (7 chaves pt/en); `src/screens/ApplyScreen.tsx` renderiza `<EntityStream />`
  - `src/lib/mock.ts`: opções `entityIntervalMs`/`entitySwapMs`/`entityFreezeMs` (default 33/4000/10000ms); 8 entidades ids `HEAP_BASE+0x1000·n`; emitidas ordenadas asc; closed com `entities: []`
  - `tests/entities.test.ts`: 6 testes (parse válido/inválido, seq stale descartado, sort asc, morto some no mesmo frame, integração mock ≥2 snapshots ok, frozen 1x com frozenHop 'entity_list' depois ok, closed no engine_stop). **78/78 vitest, typecheck exit 0.**
- **Backend da fase: NÃO escrito ainda.** Design finalizado, âncoras verificadas (seção 3), código draftado (seção 4).
- Electron `main.cjs` encaminha TODOS os eventos do core via `aimforge:event` — eventos novos fluem sem mudança no Electron.

## Ordem de trabalho ao retomar

1. **t45** — `crates/aim-engine/src/entities.rs` (draft §4.1) + `ScreenTarget.id`/`world_pos` + `ProcessReader::is_alive()` + wiring no `aim-engine/src/lib.rs` (`pub mod entities;` + re-export).
2. **t47** — edits em `engine.rs` e `model.rs` (§3.2/§3.3): `Attached.engine`, `Command::SetEngine`/`CloseGame`, campos do `Run`, snapshot 30Hz em `tick_once`, morte do processo → `closed`, `stop_run` mapeia `closed` e emite snapshot final.
3. **t46** — `crates/aimforge-core/src/watcher.rs` (draft §4.2) + wiring no `lib.rs` do core (§3.4).
4. **t48** — já pronto no frontend; conferir nomes de campos serde (camelCase: `distancePx`, `worldPos`, `box`) batem com §3.3.
5. **t49** — testes: `crates/aim-engine/tests/entities.rs` (classify puro), `#[cfg(test)]` inline no watcher (diff_runs), aceitação via `Core::open(temp, sink_capturando)` (§5). Depois `cargo test` workspace todo.
6. Opcional ao retomar: `git init` no aimforge e ramo de feature (AGENTS.md pede commits atômicos; hoje não há repo — trabalho do subagente e todo o backend estão só em disco).

## §3 Âncoras verificadas (texto exato, editar com `edit`)

### 3.1 aim-engine
- `runtime.rs` — `ScreenBox { left, top, right, bottom: f32 }` Copy+Serialize camelCase (L67-78). `ScreenTarget` (L83-108): derives `Clone, Debug, PartialEq, Serialize` + `#[serde(rename_all = "camelCase")]`; campos index/x/y/depth/health/team/enemy/visible/in_fov/distance_px/bbox (`#[serde(rename = "box", default, skip_serializing_if = "Option::is_none")]`).
  - Edit A: após `    pub distance_px: f32,` (único no arquivo) inserir `id: u64` + `world_pos: [f32; 3]` (docs abaixo do draft §4.1).
  - Edit B: push site (L759-771) — âncora exata:
    ```
            distance_px,
            bbox,
        });
    ```
    → inserir `id: entity,` e `world_pos: position,` antes de `bbox,`. Variáveis confirmadas: `let Some(entity) = entity_base(bindings.entity_list, index, layout.stride)` (L649); `head = project_with_camera(&view, position, screen, fov_y_deg)` (L732) → `position` são os 3 f32.
- `memory.rs` — `ProcessReader { #[cfg(windows)] handle: usize, pid: u32, writable: bool }` (L67-73); `pub fn pid(&self) -> u32 { self.pid }` (L123-126). Inserir `is_alive()` + helper `is_alive_win()` logo depois (padrão `return` dentro de blocos `#[cfg]` — ver §6 gotcha 2).
- `lib.rs` — re-exports L80-89: `pub use runtime::{read_targets_camera, AimRuntime, ResolvedBindings, ScreenBox, ScreenTarget, TargetRead, DEFAULT_FOV_PX}`; `pub use memory::{MemoryReader, ProcessReader}`; `pub use types::{AimConfig, AimTuning, BoneDef, ...}`; `pub use virtual_process::{sandbox_preset, VirtualProcess, SANDBOX_*}`; `pub use vision::{...}`; `pub mod prelude` (L123-129).
  - Edit: `pub mod entities;` na lista de módulos (grep `pub mod` no arquivo) e re-export `pub use entities::{classify, ClassifiedEntity, EntitySource, EntitySourceCtx};` antes da linha `pub use memory::{MemoryReader, ProcessReader};`.

### 3.2 aimforge-core engine.rs (âncoras exatas confirmadas)
- Imports (L17-22):
  ```
  use aim_engine::{
      bind_preset_module, clamp_tick_delta, create_sink, find_process, inspect_preset_module,
      AimRuntime, InputSink, MemoryReader, Preset, PresetInspection, ProcessReader, Provider,
      ResolvedBindings, SinkKind, VirtualProcess, SANDBOX_MODULE_BASE, SANDBOX_MODULE_SIZE,
      SANDBOX_PROCESS,
  };
  ```
  → adicionar `ClassifiedEntity, EntitySource, EntitySourceCtx` (ordem alfabética dentro do use).
- `EventSink = Arc<dyn Fn(&str, serde_json::Value) + Send + Sync>` (L33). `pub fn emit_event` existe (L35). `Ctx` (L58-70) com campos pub: `events, db, status, telemetry, data_dir, db_path, exports_dir, shutdown, app_focus`. `pub fn spawn_worker(ctx: Ctx) -> (Sender<Command>, JoinHandle<()>)` (L504).
- `Attached` (L380-386) exato:
  ```
  pub struct Attached {
      pub preset_id: String,
      pub simulated: bool,
      pub pid: Option<u32>,
      pub reader: Option<TargetReader>,
      pub bindings: Option<ResolvedBindings>,
  }
  ```
  → `pub engine: String,` após `pid`. `TargetReader { Sandbox(Box<VirtualProcess>), Real(ProcessReader) }` com `pub fn memory(&self) -> &dyn MemoryReader` (L198).
- 4 sítios de construção de `Attached`:
  - simulado (L666): âncora `        simulated: true,\n        pid: None,` → inserir `        engine: "arena".to_string(),`.
  - CV real (L718): âncora `            simulated: false,\n            pid: Some(pid),\n            reader: None,` → inserir `            engine: "generic".to_string(),`.
  - attach real (L808) e ensure_bound (L951) são IDÊNTICOS: âncora `            simulated: false,\n            pid: Some(pid),\n            reader: Some(TargetReader::Real(reader)),\n            bindings: Some(bindings.clone()),` com `replace_all: true` → inserir `            engine: "generic".to_string(),`.
- `Command` enum (L492-500): Attach/Detach/Start/Stop/Hotkey/HoldAim. Edit: após `    HoldAim { active: bool },` (uma linha) inserir:
  ```rust
    /// Selects the engine family of the attached game (entity source).
    SetEngine { engine: String },
    /// The watcher saw the attached game's window disappear: close the run.
    CloseGame { reply: SyncSender<RunResult> },
  ```
  (Se o literal do HoldAim diferir, grep `HoldAim` no engine.rs.)
- Worker arms: âncora `            Some(Command::Hotkey { action }) => {` → inserir ANTES:
  ```rust
            Some(Command::SetEngine { engine }) => {
                if let Some(target) = attached.as_mut() {
                    target.engine = engine;
                }
            }
            Some(Command::CloseGame { reply }) => {
                let result = if run.is_some() {
                    stop_run(&ctx, &mut run, "closed", Some("Game process exited"))
                } else {
                    RunResult {
                        ok: false,
                        status: ctx.status(),
                        session: None,
                        error: Some("No run is active".into()),
                    }
                };
                let _ = reply.send(result);
            }
  ```
- `Run` struct (L392-425): âncora `    hold_aim_required: bool,\n    hold_active: bool,\n}` → inserir:
  ```rust
    /// Engine family of the attached game (`EntitySource` selection).
    engine: String,
    /// Monotonic sequence number of the last emitted entity snapshot.
    snapshot_seq: u64,
    /// Cadence gate for the 30 Hz entity snapshot.
    last_snapshot: Instant,
    /// Entities of the last snapshot (kept for diffing and tests).
    last_entities: Vec<ClassifiedEntity>,
  ```
- Const: âncora `const TELEMETRY_EMIT_INTERVAL: Duration = Duration::from_millis(33);` → após, `/// Minimum gap between entity snapshots pushed on `engine://entities` (30 Hz).` + `const SNAPSHOT_EMIT_INTERVAL: Duration = Duration::from_millis(33);`.
- Construção do `Run` em `cmd_start` (fim exato L1261-1263): âncora:
  ```
        hold_aim_required,
        hold_active: false,
    });
  ```
  → inserir antes do `});`: `engine: current.engine.clone(),` `snapshot_seq: 0,` `last_snapshot: now,` `last_entities: Vec::new(),`. (`now` em escopo — usado em L1250; `current` é o `as_ref()` de L1163.) ATENÇÃO: `hold_aim_required` é variável local do cmd_start; `AimConfig` (types.rs L162-182) NÃO tem esse campo (campos: smoothing, deadzone_px, fov_px, max_step, predict_ms, bone, fov_y_deg).
- `tick_once` (L1454+): reader/bindings via `as_ref()` (L1462-1473). Err branch exato (L1474-1477):
  ```
    let out = match run.runtime.tick(reader.memory(), bindings, mono_ms) {
        Ok(out) => out,
        Err(error) => return TickEnd::Stop("failed", error.message),
    };
  ```
  → substituir o braço Err por:
  ```rust
        Err(error) => {
            // A game process that exited is a clean close, not a failure.
            if let TargetReader::Real(process) = reader {
                if !process.is_alive() {
                    return TickEnd::Stop("closed", "Game process exited".to_string());
                }
            }
            return TickEnd::Stop("failed", error.message);
        }
  ```
- Emissão de snapshot — âncora exata (L1606-1609):
  ```
    if run.last_emit.elapsed() >= TELEMETRY_EMIT_INTERVAL {
        run.last_emit = Instant::now();
        ctx.emit_telemetry(run.telemetry());
    }
  ```
  → depois dela, inserir bloco `if run.last_snapshot.elapsed() >= SNAPSHOT_EMIT_INTERVAL { ... }` do §4.3.
- `stop_run` (L1321+): cauda exata:
  ```
    if status_kind == "failed" {
        status.kind = "error".into();
        status.message = message.map(str::to_string);
    }
    ctx.set_status(status);
  ```
  → inserir `else if status_kind == "closed" { status.kind = "game_closed".into(); status.message = message.map(str::to_string); }` e, entre o if/else e o set_status, snapshot closed (seq = `active.snapshot_seq + 1`, game_id/preset_id do `status` ANTES do set_status, `entities: vec![]`) emitido em `engine://entities`. `RunResult` está em model.rs L420 (engine.rs tem `use crate::model::*;` L27).

### 3.3 model.rs
- Import exato (L5): `use aim_engine::{Preset, Provider, ScanCompare, ScanValueType, ScreenTarget, SignatureKind};` → adicionar `ClassifiedEntity`.
- Inserir `EntityRowView` + `From<&ClassifiedEntity>` + `EntitySnapshot` (código no §4.4) logo após o `impl From<&ScreenTarget> for TargetView` (L172-188, verificado). TargetView tem `team` e `bbox` (L155-170) — espelhar o mesmo estilo serde.

### 3.4 core lib.rs + commands.rs
- lib.rs: módulos L5-13 (`commands, db, devtools, engine, fields, hotkeys, model, seed, time`). Edit: `pub mod watcher;` após `pub mod time;` (L13). Wiring: âncora `hotkeys::spawn(ctx.clone(), tx.clone());` (L88) → depois, `watcher::spawn(ctx.clone(), tx.clone());`. `pub fn open(data_dir: &Path, events: EventSink) -> Result<Core, String>` (L65); `pub fn invoke(&self, method: &str, params: &serde_json::Value) -> Result<serde_json::Value, String>` (L99).
- commands.rs apply_game: âncora:
  ```
    apply_step(
        &mut steps,
        "motor",
        format!("rodando — sink {}", engine::sink_name(preset.output.sink)),
        true,
    );
    Ok(ApplyResult {
  ```
  → entre eles, enviar `engine::Command::SetEngine { engine: ... }` via `channel(state)` (guard `if let Ok(tx) = ...`). **Verificar ao retomar o nome exato do parâmetro engine em `apply_game` (grep `fn apply_game`)** — a detecção retorna `Option<String>` de engine.

## §4 Drafts de código

### 4.1 crates/aim-engine/src/entities.rs (arquivo novo)
```rust
//! Entity classification layer: per-engine `EntitySource` implementations on
//! top of the camera target reader.

use serde::Serialize;

use crate::chain::MemoryReader;
use crate::runtime::{read_targets_camera, ResolvedBindings, ScreenBox, ScreenTarget};
use crate::types::{BoneDef, Layout};
use crate::{EngineError, EngineResult};

/// One classified entity row pushed to the UI at 30 Hz.
#[derive(Clone, Debug, PartialEq, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ClassifiedEntity {
    /// Stable entity id (base address of the entity in game memory).
    pub id: u64,
    /// Team id.
    pub team: i32,
    /// Health; dead entities are already dropped by `classify`.
    pub health: i32,
    /// World position `[x, y, z]` of the aimed bone.
    pub world_pos: [f32; 3],
    /// Head-to-feet overlay box relative to the screen centre.
    pub screen_box: Option<ScreenBox>,
    /// Distance from the screen centre in pixels.
    pub distance: f32,
    /// `true` when the entity is on the local player's team.
    pub ally: bool,
}

/// Context every `EntitySource` reads against.
pub struct EntitySourceCtx<'a> {
    pub reader: &'a dyn MemoryReader,
    pub bindings: &'a ResolvedBindings,
    pub layout: &'a Layout,
    pub bones: &'a [BoneDef],
    pub bone: &'a str,
    pub screen: (u32, u32),
    pub fov_px: f32,
    pub fov_y_deg: Option<f32>,
}

/// Reads entities from one game-engine family and classifies them.
pub trait EntitySource {
    /// Engine family name (matches `EntitySource::for_engine`).
    fn engine(&self) -> &'static str;

    /// Read and classify; default projects the camera target list.
    fn read(&self, ctx: &EntitySourceCtx<'_>) -> EngineResult<Vec<ClassifiedEntity>> {
        let read = read_targets_camera(
            ctx.reader,
            ctx.bindings,
            ctx.layout,
            ctx.bones,
            ctx.bone,
            ctx.screen,
            ctx.fov_px,
            ctx.fov_y_deg,
        )?;
        Ok(classify(&read.targets))
    }
}

/// Pure classification: drop dead and zero-position rows, mark allies,
/// sort by screen distance. No I/O, fully unit-testable.
pub fn classify(targets: &[ScreenTarget]) -> Vec<ClassifiedEntity> {
    let mut rows: Vec<ClassifiedEntity> = targets
        .iter()
        .filter(|t| t.health > 0)
        .filter(|t| t.world_pos != [0.0, 0.0, 0.0])
        .map(|t| ClassifiedEntity {
            id: t.id,
            team: t.team,
            health: t.health,
            world_pos: t.world_pos,
            screen_box: t.bbox,
            distance: t.distance_px,
            ally: !t.enemy,
        })
        .collect();
    rows.sort_by(|a, b| a.distance.total_cmp(&b.distance));
    rows
}

#[derive(Clone, Debug, Default)]
pub struct ArenaSource;
impl EntitySource for ArenaSource {
    fn engine(&self) -> &'static str {
        "arena"
    }
}

#[derive(Clone, Debug, Default)]
pub struct UnrealSource;
impl EntitySource for UnrealSource {
    fn engine(&self) -> &'static str {
        "unreal"
    }
}

#[derive(Clone, Debug, Default)]
pub struct UnitySource;
impl EntitySource for UnitySource {
    fn engine(&self) -> &'static str {
        "unity"
    }
}

#[derive(Clone, Debug, Default)]
pub struct Source2Source;
impl EntitySource for Source2Source {
    fn engine(&self) -> &'static str {
        "source2"
    }
}

#[derive(Clone, Debug, Default)]
pub struct GenericSource;
impl EntitySource for GenericSource {
    fn engine(&self) -> &'static str {
        "generic"
    }
}

impl EntitySource {
    /// Pick the source for an engine family name (trimmed, case-insensitive).
    pub fn for_engine(name: &str) -> Box<dyn EntitySource> {
        match name.trim().to_lowercase().as_str() {
            "arena" => Box::new(ArenaSource),
            "unreal" => Box::new(UnrealSource),
            "unity" | "il2cpp" => Box::new(UnitySource),
            "source2" | "source" => Box::new(Source2Source),
            _ => Box::new(GenericSource),
        }
    }
}
```
Notas: `ScreenBox` é Copy (`screen_box: t.bbox` move ok); `ScreenTarget` não tem Deserialize (ok, push unidirecional); `EngineError`/`EngineResult` existem na raiz do crate (verificar import no arquivo novo — se o trait default não usar EngineError explicitamente, remover o import); `MemoryReader` está em `chain.rs` (re-exportado na raiz) — ajustar o `use` se necessário.

### 4.2 crates/aimforge-core/src/watcher.rs (arquivo novo)
Estrutura completa (draft):
- `RunningGame { pid: u32, process: String, window_title: String }` (nao serde).
- `GameInfo { game_id: String, title: String, process: String }` + `WatchEvent { process, pid, window_title, game_id: Option<String>, state: "detected"|"running"|"closed" }`, ambos `#[serde(rename_all = "camelCase")]` + Serialize/Deserialize/Clone/Debug.
- `pub fn diff_runs(previous: &[RunningGame], current: &[RunningGame], catalog: &[GameInfo], running_pid: Option<u32>) -> Vec<WatchEvent>` — PURO (testável): pid novo → `detected`; jogo anexado presente → heartbeat `running`; pid sumiu → `closed`. game_id via `catalog_game_id` (match case-insensitive por process). Jogos inalterados não emitem nada.
- `load_catalog(ctx: &Ctx) -> Vec<GameInfo>`: `db::catalog_all(&conn)` (pub, db.rs L155; abrir `rusqlite::Connection::open(ctx.db_path)` com `if let Ok`) + manifests em cache: `std::fs::read_dir(fields::dumps_dir(&ctx.data_dir))`, filtrar `.json`, `serde_json::from_str::<aim_engine::fieldmap::Manifest>` e mapear cada `ManifestEntry` → GameInfo { game_id: entry.game, title: entry.game, process: entry.process }. Campos ManifestEntry VERIFICADOS (fieldmap.rs L174-213): game, module_hash, build, engine, dumper, fields, sigs, verified, process, module, fov_y_deg, aim, output — todos `#[serde(default)]`.
- `list_visible_games() -> Vec<RunningGame>`: Win32 via `#[cfg(windows)]` (padrão `return list_visible_games_win();` + `#[cfg(not(windows))] return Vec::new();` — ver gotcha 2). Dedup por pid. `process_image_name(pid)`: `OpenProcess(0x0800 PROCESS_QUERY_LIMITED_INFORMATION)` + `QueryFullProcessImageNameW` + `CloseHandle`; fallback: título da janela. EnumWindows com callback `unsafe extern "system"` empurrando para thread_local `RefCell<Vec<VisibleWindow>>`; título via `GetWindowTextW` (buffer 512 u16). Envelopar todo unsafe em `unsafe {}` (gotcha 1).
- `pub fn spawn(ctx: Ctx, tx: Sender<Command>)`: thread nomeada `aimforge-watch`; loop `while !ctx.shutdown.load(Ordering::Relaxed) { sleep(WATCH_INTERVAL = 2s); ... }`; `previous` começa vazio; catálogo carregado uma vez; a cada ciclo: `list_visible_games`, `running_pid = ctx.status().pid`, `diff_runs`, emitir `watch://game` por evento via `emit_event(&ctx.events, ...)`; quando um evento `closed` tem `pid == running_pid` → `tx.send(Command::CloseGame { reply })` com `sync_channel(1)` (ignorar erro de send).
- Imports do core: `use crate::engine::{emit_event, Command, Ctx};` + `use crate::{db, fields};` + `serde_json`. `Command::CloseGame` vem do edit §3.2 (fazer os edits do engine.rs ANTES de compilar o watcher).
- Testes inline `#[cfg(test)] mod tests` (estilo do core: hotkeys.rs L244, db.rs L1092): diff_runs — (a) pid novo → detected com game_id do catalog; (b) jogo anexado presente → running; (c) pid sumiu → closed; (d) inalterado → sem eventos; (e) game_id case-insensitive por process.

### 4.3 Snapshot emit em tick_once (inserir após o bloco TELEMETRY)
```rust
    if run.last_snapshot.elapsed() >= SNAPSHOT_EMIT_INTERVAL {
        run.last_snapshot = Instant::now();
        let status_view = ctx.status();
        let (entities, frozen_hop) =
            match EntitySource::for_engine(&run.engine).read(&EntitySourceCtx {
                reader: reader.memory(),
                bindings,
                layout: &run.preset.layout,
                bones: &run.preset.bones,
                bone: &run.preset.aim.bone,
                screen: run.screen,
                fov_px: run.preset.aim.fov_px,
                fov_y_deg: run.preset.aim.fov_y_deg,
            }) {
                Ok(rows) => (rows, None),
                Err(error) => (run.last_entities.clone(), Some(error.message)),
            };
        run.snapshot_seq += 1;
        run.last_entities = entities.clone();
        let snapshot = EntitySnapshot {
            seq: run.snapshot_seq,
            game_id: status_view.game_id.clone(),
            preset_id: status_view.preset_id.clone(),
            status: if frozen_hop.is_some() { "frozen" } else { "ok" }.to_string(),
            frozen_hop,
            entities: entities.iter().map(EntityRowView::from).collect(),
        };
        emit_event(
            &ctx.events,
            "engine://entities",
            serde_json::to_value(&snapshot).expect("entity snapshot serializes"),
        );
    }
```
`run.screen` é `(u32, u32)` (verificado L405). Em erro de leitura, manter `last_entities` + `frozen_hop = Some(error.message)` → status `frozen` (UI mostra amber "leitura congelada"). seq++ por emissão; snapshot `closed` (stop_run) usa seq = snapshot_seq+1.

### 4.4 Tipos em model.rs (inserir após o From<&ScreenTarget>)
```rust
/// One classified entity row as the UI sees it (mirror of `EntityRowSchema`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntityRowView {
    pub id: u64,
    pub team: i32,
    pub health: i32,
    pub world_pos: [f32; 3],
    /// Head-to-feet overlay box; absent when the preset has no feet bone.
    #[serde(rename = "box", default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<aim_engine::ScreenBox>,
    pub distance_px: f32,
    pub ally: bool,
}

impl From<&ClassifiedEntity> for EntityRowView {
    fn from(e: &ClassifiedEntity) -> Self {
        Self {
            id: e.id,
            team: e.team,
            health: e.health,
            world_pos: e.world_pos,
            bbox: e.screen_box,
            distance_px: e.distance,
            ally: e.ally,
        }
    }
}

/// One 30 Hz entity snapshot pushed on `engine://entities`.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct EntitySnapshot {
    pub seq: u64,
    pub game_id: Option<String>,
    pub preset_id: Option<String>,
    /// `"ok"`, `"frozen"` (read error, last entities kept) or `"closed"`.
    pub status: String,
    pub frozen_hop: Option<String>,
    pub entities: Vec<EntityRowView>,
}
```
Contrato com o frontend (subagente): camelCase `distancePx`, `worldPos`, `box` — confere.

### 4.5 is_alive em memory.rs
```rust
    /// `true` while the attached process is still alive.
    pub fn is_alive(&self) -> bool {
        #[cfg(windows)]
        return self.is_alive_win();
        #[cfg(not(windows))]
        return true;
    }

    #[cfg(windows)]
    fn is_alive_win(&self) -> bool {
        const STILL_ACTIVE: u32 = 259;
        unsafe extern "system" {
            fn GetExitCodeProcess(handle: usize, exit_code: *mut u32) -> i32;
        }
        let mut exit_code = 0u32;
        // SAFETY: `self.handle` is a valid process handle owned by this reader;
        // `exit_code` is a valid out-parameter.
        unsafe {
            if GetExitCodeProcess(self.handle, &mut exit_code) == 0 {
                return false;
            }
        }
        exit_code == STILL_ACTIVE
    }
```

## §5 Testes (t49)

- `crates/aim-engine/tests/entities.rs` (estilo: tests/serde_contract.rs — asserts com mensagem): `classify` descarta health<=0; descarta world_pos [0,0,0]; aliado = !enemy; ordena por distance asc; `EntitySource::for_engine`: "arena"/"UNREAL"/" il2cpp "/"Source"/desconhecido → engine names corretos (trim + case-insensitive, fallback generic). Sem serde_json (dev-dep não confirmado — checar Cargo.toml do aim-engine antes de testar serde).
- watcher `diff_runs`: inline no watcher.rs (§4.2).
- Aceitação core: `Core::open(temp_dir, events)` com `events` capturando `Vec<(String, Value)>` (assinatura verificada: `open(data_dir: &Path, events: EventSink)`). Fluxo: invoke apply de jogo simulado (descobrir método dispatch grep `"[a-z_]+\.[a-z_]+"` em commands.rs — pendente) → esperar primeiro `engine://entities` ≤1s → seq monotônico → ally+enemy presentes → stop → snapshot `closed` com seq > último ok. Alternativa se invoke complicar: `Ctx` manual (todos os campos pub, engine.rs L58-70) + `spawn_worker` (pub, L504) + `Command::Attach`/`Start` — mas aí precisa de db com catálogo (não há `pub fn init`/`seed` em db.rs; grep na retomada).
- Arena suporta runs simulados: `VirtualProcess`, `SANDBOX_MODULE_BASE/SIZE`, `SANDBOX_PROCESS`, `SANDBOX_ENTITY_COUNT`, `SANDBOX_ALLY_TEAM`/`SANDBOX_ENEMY_TEAM`, `SANDBOX_LOCAL_PLAYER`.
- "Morto some em 1 frame": classify descarta health<=0 server-side → row some no primeiro snapshot pós-morte (≤33ms).
- Ao fim: `cargo test` no workspace todo (AGENTS.md: nunca modificar testes existentes para passar).

## §6 Gotchas verificados

1. `aim-engine/src/lib.rs` L40 tem `#![forbid(unsafe_op_in_unsafe_fn)]` — todo unsafe precisa de bloco `unsafe {}` explícito.
2. Blocos `#[cfg(windows)] { ... }` como statements NÃO viram tail expression — usar `return` dentro (padrão em §4.5).
3. `ScreenBox` é Copy; `ScreenTarget` só deriva Serialize (push unidirecional, ok).
4. `AimConfig` não tem `hold_aim_required` — é variável local do cmd_start.
5. `tools.glob` com barra forward não acha arquivo no Windows — usar pwsh `Get-ChildItem` ou padrão com backslash.
6. Inspeções em lote muito grandes são podadas no meio — ler em pedaços menores.
7. aimforge-core NÃO tem tests/ — testes unitários inline `#[cfg(test)]`; aim-engine tem tests/serde_contract.rs como referência de integração.
8. O worker Stop arm faz `stop_run(&ctx, &mut run, "completed", None)` hardcoded — por isso `CloseGame` (e não Stop) para close do watcher; morte do processo detectada em tick_once vira `closed` também.
9. Electron `main.cjs` encaminha eventos genericamente — não precisa mexer.
10. aimforge não é repo git — commits só depois de `git init` (perguntar à pessoa se quer).

## §7 Como retomar

Pedir: "continuar AIMFORGE" (esta conversa ou nova). Ler este arquivo + timeline t45–t49. Seguir §3/§4 na ordem da seção "Ordem de trabalho". Verificaçõespendentes curtas: (a) grep `pub mod` no aim-engine lib.rs; (b) grep `fn apply_game` em commands.rs; (c) grep dispatch method strings; (d) checar dev-deps do aim-engine Cargo.toml (serde_json?).