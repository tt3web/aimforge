# AIMFORGE

Motor de mira agnóstico de jogo + catálogo de presets, num app desktop só seu. Electron 45 + React 19 + TypeScript estrito, com backend Rust headless (`aimforge-core`, JSON-RPC por stdio) e o motor `aim-engine`. Nada de nuvem, nada de telemetria: processo, banco SQLite e exports vivem na sua máquina.

```
AIMFORGE.EXE
├─ primeira execução   onboarding em 3 telas (1 ação cada) que carrega o preset do Arena
├─ catálogo            7 títulos semeados (Range 9 simulado, AIMFORGE Arena, 5 jogos de exemplo)
├─ radar               plotagem ao vivo + overlay transparente de caixas (cabeça → pés)
├─ editor de preset    3 colunas: identidade · memória · mira
├─ dev tools           scanner de valores · pointer scan · testador de AOB (com teste 3x e reparo) · inspetor de struct · export
├─ sessões             histórico persistido com logs por sessão
├─ configurações       atalhos, saída, retenção, idioma, modelo CV, bandeja
└─ wizard              assistente guiado em 5 passos (processo → módulo → assinatura → revisão)
```

## Rodar

Requer Rust ≥ 1.92 (edition 2021), Node ≥ 20 e MSVC build tools.

```bash
npm install
npm run dev          # UI no navegador (bridge de pré-visualização em memória)
npm run core:dev     # compila crates/aimforge-core (debug)
npm run app:dev      # build do front + core debug + Electron
npm run app:build    # front + core release + portable/instalador em release/
npm run test         # testes unitários do front (68 testes: schemas, preview, utils, catalog-draft, i18n)
npm run core:test    # testes do crate aimforge-core (28 testes)
npm run engine:test  # testes do crate aim-engine (104 testes em 15 suítes)
cargo test --manifest-path crates/aimforge-arena/Cargo.toml   # 24 testes do alvo de teste
npm run typecheck    # tsc --noEmit
npm run seed:dump    # regenera crates/aimforge-core/seed.json a partir das fixtures TS

node tools/acceptance-fase1.mjs   # aceitação da fase 1 contra aimforge-arena.exe real
node tools/acceptance-fase2.mjs   # aceitação do núcleo da fase 2 (primeira execução, add game, reparo 3x, persistência)
node tools/electron-smoke.mjs     # shell Electron empacotado via CDP: onboarding real, Radar, iniciar minimizado, rota lembrada
```

`npm run dev` usa um bridge simulado (`src/lib/mock.ts`) quando `window.aimforge` não existe — todas as telas e estados funcionam sem o binário. No Electron o preload expõe `window.aimforge` (`invoke`, `onEvent`, `window`) para `src/lib/bridge.ts`; o `main.cjs` traduz `invoke` em uma linha JSON-RPC para o processo `aimforge-core`, que responde no stdout e emite eventos (`engine://telemetry`, `engine://status`, `engine://log`, `hotkey://action`) no mesmo canal. Se `npm run build` falhar com `Access is denied` no TEMP do esbuild (ACL restrita da sessão), rode com `$env:TEMP = "$pwd\.tmp\esbuild-temp"` e `$env:TMP = "$pwd\.tmp\esbuild-temp"` antes do comando.

O banco fica em `%APPDATA%\com.aimforge.desktop\aimforge.db`; exports em `%APPDATA%\com.aimforge.desktop\exports\`; o perfil do Chromium fica na mesma pasta. `AIMFORGE_DATA_DIR=<pasta>` sobrescreve esse diretório (runs portáteis/testes).

## Shell desktop (Electron)

O shell Tauri original (`src-tauri/`) foi substituído pelo Electron porque o WebView2 Runtime desta máquina crasha ao subir (`0x80000003` em `msedge.dll`) e nunca exibe a janela. O Electron traz o próprio Chromium e não depende do WebView2. Causa real desse crash (e do mesmo erro no Electron rodando de dentro do workspace): a pasta do projeto herda `Mandatory Label\Low` do ambiente — ver *Rótulo de integridade* abaixo.

- `electron/main.cjs` — janela frameless (1440×900 na primeira execução, geometria restaurada de `window-state.json`, mín. 1080×700), `contextIsolation` + `sandbox`, single-instance, spawn do `aimforge-core.exe` e broker JSON-RPC, broadcast de eventos, shutdown gracioso (fecha stdin, espera 2,5 s, mata).
- **Bandeja e segundo plano** — ícone em `build/icon.ico` (empacotado como `resources/icon.ico`): clique abre a janela; menu "Abrir AIMFORGE" / "Sair". Fechar pelo X esconde para a bandeja (o núcleo continua rodando); só "Sair" encerra de verdade, drenando o core. "Iniciar minimizado na bandeja" (Configurações) abre o app só no tray.
- **Janela lembrada** — `window-state.json` no diretório de dados, gravado com debounce a cada mover/redimensionar/maximizar; restaurado só se ainda cair em algum monitor (overlap ≥ 120×80 px), com estado maximizado.
- **Overlay** — janela separada transparente, click-through, sempre no topo (`screen-saver`), não focável (`electron/overlay.html` + `overlay-preload.cjs`): caixas cabeça → pés, marcador de cabeça, mira de trava, pip de vida. Alterna pelo atalho global `overlay_toggle` (F9) ou pelo IPC `aimforge:overlay`. A telemetria (`engine://telemetry`) só é encaminhada enquanto o overlay está visível.
- **Focus gate** — foco, blur, minimizar, esconder e fechar a janela chamam o RPC `app_focus { focused }`; o núcleo ignora atalhos globais e solta o hold-to-aim enquanto o AIMFORGE está em foco.
- `electron/preload.cjs` — `contextBridge.exposeInMainWorld("aimforge", { invoke, onEvent, window, overlay })`.
- Core empacotado em `resources/core/aimforge-core.exe`; em dev, `AIMFORGE_CORE` ou `crates/aimforge-core/target/{debug,release}/aimforge-core.exe`.

Ao lançar por um terminal que tenha `ELECTRON_RUN_AS_NODE=1` (o caso desta máquina/DSH), o Electron roda como Node puro e falha em `require("electron")` — remova a variável antes de subir (`Remove-Item Env:ELECTRON_RUN_AS_NODE`) ou abra o `.exe` pelo Explorer. Em sessões com `%APPDATA%` bloqueado, use `AIMFORGE_DATA_DIR`.

**Rótulo de integridade da pasta (importante neste ambiente):** a pasta do workspace (`...\Luna\Projetos\aimforge`) tem `Mandatory Label\Low` (No-Write-Up). Todo `.exe` gerado dentro dela herda o rótulo e, quando executado, roda em Low integrity: o sandbox do Chromium falha na inicialização (`0x80000003`) e o processo não consegue gravar em `%APPDATA%`. Por isso o app precisa ser executado de uma pasta normal — instale com `release\AIMFORGE-0.1.0-setup.exe` (instala em `%LOCALAPPDATA%\Programs\AIMFORGE` e cria os atalhos) ou copie `release\win-unpacked` para fora do workspace. Rode o instalador a partir de uma cópia fora do workspace (ex.: Desktop), senão ele mesmo roda em Low integrity. Confirmar: `icacls <pasta> | findstr Mandatory` não pode mostrar `Low`.

## Estrutura

```
electron/                  shell desktop
  main.cjs                 janela frameless, bandeja, window-state.json, overlay, spawn do core, broker IPC↔JSON-RPC, ciclo de vida
  preload.cjs              contextBridge → window.aimforge { invoke, onEvent, window, overlay }
  overlay.html             overlay transparente (canvas: caixas, cabeça, mira de trava, pip de vida)
  overlay-preload.cjs      contextBridge → window.aimforgeOverlay { onTelemetry }
crates/aimforge-core/      backend headless (lib + bin, JSON-RPC por linha no stdio)
  src/main.rs              loop stdin → resposta por request, eventos no stdout
  src/lib.rs               Core::open / invoke / shutdown
  src/commands.rs          34 métodos (mesmo contrato de src/lib/ipc.ts)
  src/engine.rs            worker único (leitor, bindings, runtime, sink, sessões, telemetria, clamp por tick, gates de pausa/hold)
  src/devtools.rs          scanner, pointer scan, AOB tester, struct inspector, memory peek (projeção com FOV/aspecto)
  src/db.rs                SQLite (rusqlite bundled): catalog, presets, sessions, session_logs, settings
  src/model.rs             tipos do fio (camelCase), espelho de src/schemas/index.ts
  src/seed.rs + seed.json  fixtures embutidas (geradas por npm run seed:dump)
  src/hotkeys.rs           polling global de 8 ms (GetAsyncKeyState): toggle/panic/cycle/hold_aim/overlay_toggle
  src/lib.rs               Core::open/shutdown + timeBeginPeriod(1) (winmm) para o tick passar dos 32 Hz padrão do Windows
electron-builder.yml       portable + NSIS x64, asar, extraResources → core/aimforge-core.exe + icon.ico
crates/aimforge-arena/     alvo de teste local (Win32 puro, sem dependências): publica 10 entidades, 3 âncoras .rdata, view matrix 4×4
src-tauri/                 shell Tauri legado (mantido como referência; não é mais usado)
crates/aim-engine/         motor puro, sem Tauri
  pattern.rs signature.rs memory.rs chain.rs process.rs scan.rs pointer_scan.rs
  input.rs vision.rs virtual_process.rs runtime.rs types.rs error.rs winapi.rs
src/                       front React
  schemas/                 contratos Zod + tipos
  lib/                     ipc · mock (preview) · queries (TanStack) · stores (Zustand) · seed · utils
  layout/                  AppShell · Sidebar · Topbar · CommandPalette (Ctrl+K)
  screens/                 Catalog · Radar · PresetEditor · DevTools · Sessions · Settings · Wizard
  ui/                      primitivos (botões, inputs, tabs, dialogs, toasts, skeletons…)
tests/                     vitest
tools/                     dump-seed.ts · preview-shot.mjs (CDP) · acceptance-fase1.mjs · acceptance-fase2.mjs · make-icons.py
```

## Motor (`aim-engine`)

Tudo é leitura pura (`ReadProcessMemory`/`VirtualQueryEx`); nada é escrito no processo alvo.

- **AOB signature** — `pattern.rs` aceita hex + `??`/`?`; `signature.rs` resolve `direct` (`base+match+addend`) ou `rip32` (`base+match+xref+4+disp+addend`), com contagem de matches e erro nomeado. O scan da imagem do módulo lê o header PE pelo `ReadProcessMemory` (DOS → NT → tabela de seções) e varre só as seções `IMAGE_SCN_MEM_EXECUTE` — mais `.rdata` quando a assinatura não casa no código —, com cada faixa limitada por `VirtualSize`, pelo tamanho mapeado e por `SizeOfImage` e cortada pelas regiões legíveis/commitadas (`module_scan.rs`). A leitura é em janelas de 8 MiB com 256 bytes de cauda num único buffer reaproveitado: a imagem nunca é copiada inteira e não existe mais o teto de 64 MiB. Acima de 512 MiB de faixa varrida sai um aviso em `VerifyReport.warnings` / `SignatureTestResult.warnings` (nunca uma recusa). Verificação, bind, testador de assinatura e pointer scan usam o mesmo chunker.
- **Ponteiros** — `chain.rs`: `base → [base+offset] → deref → …`, com checagem de canonicidade e rastreamento de hops; `bind_preset` falha no primeiro item quebrado, nomeando papel (`entityList`/`localPlayer`/`viewMatrix`) e assinatura. A chain `entityList` aceita dois campos opcionais para lista dinâmica: `countOffset` (offset assinado a partir da base da lista de um `u32` little-endian com o número de slots) e `maxSlots` (teto 1–4096; default `layout.entityCount`, obrigatório `countOffset` presente). Sem `countOffset` nada muda: valem os `layout.entityCount` slots fixos e os presets de seed serializam sem os campos novos. `bind_preset` rejeita `maxSlots` sem `countOffset`, fora de faixa, ou em chain que não seja `entityList`.
- **Leitura de alvo** — `runtime.rs::read_targets`: `entity_slots` decide quantos slots ler (fixo `layout.entityCount` ou o `u32` em `entity_list + countOffset`, relido a cada leitura sem rebind); count `0`, acima de `maxSlots` ou ilegível rejeita a leitura com `EngineError` nomeando endereço, base e limite — no `AimRuntime::tick` isso para o run com a mensagem, e o Inspetor de struct mostra o mesmo erro. Depois lê time local, view matrix 4×4, projeta cada osso (`project_point` com câmera FOV vertical/aspecto) e classifica `enemy`, `visible`, `in_fov`, `distancePx`. `TickOutput.slots` e `TargetRead.slots` informam quantos slots foram varridos. Cada `TargetView` traz `box` (cabeça → pés em píxeis de tela, `ScreenBox`) além da posição do osso escolhido.
- **Runtime de mira** — `AimRuntime::tick`: zona morta → FOV (`aim.fovPx` + `aim.fovYDeg`) → escolha do alvo elegível mais próximo → predição por velocidade (dt limitado a 1–250 ms, 4000 px/s) → ganho `1 - smoothing` → passo limitado por `maxStep`. A ordem é fixa e coberta por testes (`tests/aim_controller.rs`, `tests/projection_box.rs`).
- **Sinks** — `input.rs`: `virtual` (acumula deltas, para o simulador), `sendinput` (mouse relativo), `sendinput_absolute` (posição absoluta 0..65535 no monitor principal), `udp` (deltas i32 dx/dy para relay local), `serial` (ponte HID USB) e `hid` (stub: `create_sink` falha cedo com `SinkUnavailable`). O worker ainda aplica `clamp_tick_delta(dx, dy, aim.maxStep)` antes de qualquer saída e só envia quando `!paused && (!hold_aim_required || hold_active)`.
- **Visão** — `vision.rs`: `letterbox_to_tensor`, `decode_yolov8`, detecção ONNX atrás de `--features onnx` (exige `ort` + modelo; não habilitado por padrão).
- **Simulador** — `virtual_process.rs`: range 9 determinístico em memória (módulo 0x80000 com header PE mínimo e seções `.text`/`.rdata`, heap 2 MB, 24 entidades, view matrix, ossos) com as mesmas assinaturas/offsets de um jogo real; passa pelo mesmo scanner de seções PE. `range9.exe` nunca abre processo.

Preset (JSON, `crates/aim-engine/src/types.rs`):

```jsonc
{
  "schemaVersion": 1, "id": "preset_range9_default", "gameId": "range9",
  "name": "Range 9 · Default", "game": "Range 9", "build": "1.0.0-sim",
  "provider": "mem", "process": "range9.exe", "module": "range9.exe",
  "sigset": [{ "id": "sig_entity_list", "label": "Entity list",
              "pattern": "48 8B 05 ?? ?? ?? ?? 48 85 C0 74 12", "kind": "rip32", "xrefOffset": 3, "addend": 0 }],
  "chains": [{ "id": "entity-list", "role": "entityList", "label": "Entity list",
              "signatureId": "sig_entity_list", "baseOffset": 0,
              "steps": [{ "offset": 0, "deref": true }] }],
  "layout": { "stride": 448, "health": 0, "team": 4, "spotted": 8, "bonematrix": 16, "boneStride": 48, "entityCount": 24 },
  "bones": [{ "name": "pelvis", "index": 0 }, { "name": "head", "index": 6 }],
  "aim": { "smoothing": 0.35, "deadzonePx": 3, "fovPx": 240, "maxStep": 28, "predictMs": 40, "bone": "head" },
  "output": { "sink": "virtual", "port": "", "hz": 60 },
  "hotkeys": { "toggle": "F6", "panic": "F8", "cycleBone": "F7" },
  "createdAt": "…", "updatedAt": "…"
}
```

O backend valida antes de gravar (`db.rs::validate_preset`): id `[a-z0-9_-]{2,40}`, strides e contagens em faixa, `output.hz` 10–1000, `aim.bone` existente, assinaturas únicas, `countOffset`/`maxSlots` da chain `entityList` (`maxSlots` 1–4096, exige `countOffset`, proibidos nas outras chains) e — para `mem`/`hybrid` — os três papéis de chain presentes e apontando para assinaturas existentes. Presets de seed são `builtin` e não podem ser apagados.

**Add game** no cabeçalho do Catalog chama `catalog_add_game` (`name`, `process`, `module`, `provider`, `build`): o modal lista os **processos em execução** (`process_list`, com filtro por nome/caminho) e os **módulos** do processo escolhido (`module_list`), preenchendo Executável/Módulo/Nome; os campos continuam editáveis para um jogo fechado. O **build é automático** (`resolveAutoBuild`): usa o `build` da entrada de catálogo com o mesmo `process`, senão o maior `build` entre os presets desse processo (comparação numérica), senão `1.0.0`; o backend trima, rejeita > 32 caracteres e grava em `catalog.build` e `preset.build`. Cria a entrada com `signatureHealth: "unknown"` e um preset-rascunho (`sigset`/`chains` vazios, saída vinda das configurações) e salta para Dev Tools com o seletor de processo focado no executável novo. O rascunho não passa por `validate_preset` (é o estado "desconhecido"); o editor só grava depois de completar assinaturas e chains. **Import preset** (ação secundária do mesmo modal) migra o JSON (`migratePreset`), valida e chama `preset_import`: id repetido ganha um id novo, e um `gameId` sem catálogo cria uma entrada `unknown` na hora.

## AIMFORGE Arena — alvo de teste local (fase 1)

`crates/aimforge-arena` é um `.exe` Win32 puro (sem dependências, ~218 KB) que abre uma janela fullscreen borderless topmost chamada **AIMFORGE Arena**, desenha 8 inimigos à frente (z 560..1380) e 2 atrás da câmera, e publica na própria memória o mesmo contrato que o motor lê de um jogo:

- 3 âncoras em `.rdata` (`{magic[8], pad[8], ptr @ +16}`): `AFELIST1` → buffer de 8192 bytes com 10 entidades (stride 0x200: `health` i32@0 = 100, `team` i32@4 = 1, `spotted` u8@8 = 1, ponteiro de ossos u64@16 → array de 16 ossos, stride 0x300), `AFLOCAL1` → 64 bytes (vida 100, time 2, avistado 1), `AFVIEW01` → view matrix 4×4 só-leitura.
- ossos 3×4 f32 (translação +12/+28/+44): osso 6 = cabeça (origem + 40), osso 15 = pés (origem − 95).
- câmera em primeira pessoa: o mouse-look usa `GetCursorPos` + `SetCursorPos` para recentralizar, `yaw += dx*0.0022`, `pitch -= dy*0.0022` (clamp ±1.2), então **SendInput real do motor muda a view matrix** e o alvo projetado converge para a mira.
- `--auto-exit-ms N` fecha sozinho, `--capture PATH.bmp` salva um frame, `--help` lista as opções; ESC fecha; `[aimforge-arena] ready` no stdout.

Rodar: `crates/aimforge-arena/target/release/aimforge-arena.exe` (janela abre em tela cheia; ESC fecha). O preset semeado `preset_arena_default` (gameId `arena`, 3 assinaturas `direct`, chain `entityList` baseOffset 16 + deref 0, `fovYDeg 60`, ossos head 6 / feet 15, `sendinput` 60 Hz) já aponta para `aimforge-arena.exe`.

Aceitação (relatório em `docs/acceptance/fase1-arena.md`): `node tools/acceptance-fase1.mjs` copia os exes para `%TEMP%`, sobe arena + core com diretório de dados novo, anexa, inicia o preset do Arena, coleta ~6 s de telemetria e confere caixas, alvos, erros de leitura zero, tick ≥ 45 Hz (mediana ~56 Hz graças ao `timeBeginPeriod(1)`), 3/3 assinaturas e **convergência** — o alvo travado sai de ~83 px e chega a < 2 px da mira (mínimo ≤ 6, máximo ≥ 20), provando o laço fechado SendInput → câmera → leitura → projeção.

**Hotkeys globais** (substituem o `RegisterHotKey`): polling de 8 ms com `GetAsyncKeyState` em `crates/aimforge-core/src/hotkeys.rs`, ações `toggle`, `cycleBone`, `panic`, `hold_aim` (padrão `mouse5`, mouse4/mouse5 suportados) e `overlay_toggle` (padrão `F9`), aceitando `ctrl+shift+F6`, `Insert`, letras e botões laterais do mouse. Enquanto o AIMFORGE está em foco (`app_focus`), os atalhos não disparam e um `hold_aim` pressionado é solto. `hold_aim` vazio = mirar continuamente; preenchido = a saída só acontece enquanto o botão está pressionado (`hotkey://action` emite `hold_aim_down`/`hold_aim_up`; o overlay alterna com `overlay_toggle`).

## Fase 2 — onboarding, assistente, reparo e bandeja

- **Onboarding em 3 telas** (`src/screens/OnboardingScreen.tsx`) quando `settings.firstRunDone` é falso: boas-vindas → carregar o preset do Arena (grava `activeGameId`/`activePresetId` e mostra FOV, caixas, entidades e saída) → concluir e abrir o Radar. Uma ação primária por tela, indicador de pontos + "Etapa X de 3"; o app nunca abre o wizard sozinho.
- **Wizard guiado** (`src/screens/WizardScreen.tsx`, 5 passos: boas-vindas → processo → módulo → assinatura → revisão): lista processos e módulos reais (`process_list` / `module_list`), pré-preenche assinatura pelo preset do processo escolhido e exige **"teste 3x"** (3 varreduras seguidas da mesma assinatura; o passo só libera quando as 3 leem o mesmo endereço resolvido). No fim clona o template e salva o preset. Esc ou "Pular configuração" fecha sem gravar.
- **Reparo de assinatura** (`src/screens/devtools/SignatureTool.tsx`): o botão "Reparar assinatura" relê o padrão atual 3× contra o mesmo módulo e só o dá por reparado quando as 3 leituras resolvem para o mesmo endereço; falha na primeira leitura ou endereços divergentes mostram aviso (banner + toast). Aceitação de núcleo: `docs/acceptance/fase2-core.md` (2 âncoras × 3 leituras, endereços estáveis).
- **i18n** — pt-BR padrão, inglês como fallback (`src/i18n/index.ts`, `t("ns.chave", vars)`; `Settings.language`). Todas as telas, dev tools, diálogos, wizard, onboarding, erros de validação de preset (`src/i18n/issues.ts`), tempo relativo (`relativeTimeText`) e metadados de provider/sink passam por `t`; `tests/i18n.test.ts` garante paridade pt/en de todas as chaves.
- **Bandeja, minimizar no tray, janela e último preset lembrados** — descritos em *Shell desktop*. `Settings.startMinimized` (Rust + TS) controla o início oculto; o último preset/rota fica em `localStorage` (`aimforge:lastRoute`) e a geometria em `window-state.json`.
- **Executável portátil** — `npm run app:build` gera `release/AIMFORGE-0.1.0-portable.exe` (single-file, sem console), o instalador NSIS e `release/win-unpacked`; o core vai embutido em `resources/core/aimforge-core.exe`.

Aceitação de fase 2 no núcleo (`docs/acceptance/fase2-core.md`): diretório de dados novo → 7 jogos · 8 presets · `firstRunDone=false` · `language="pt-BR"`; onboarding grava `firstRunDone`/`activePresetId`; idioma alterna pt-BR→en→pt-BR; `startMinimized` ida e volta; `catalog_add_game` com build `"  2.4.1-beta  "` grava `2.4.1-beta` no catálogo e no rascunho; 3 scans de `AFLOCAL1` no arena dão o mesmo endereço; attach/start/stop com telemetria viva (56,8 Hz, 0 erros de leitura); sessão `completed`; **reinício do core com o mesmo data dir** preserva configurações, jogo/preset adicionados e a sessão.

## Dev tools na prática

Todas rodam em processos reais (abra o jogo, selecione o processo) ou no `range9.exe` simulado.

| Ferramenta | O que faz | Como usar |
|---|---|---|
| **Scanner de valores** | Primeira varredura (i32/u32/i64/f32/f64, alinhamento, só gravável) e refinos (`exact`/`changed`/`unchanged`/`increased`/`decreased`), até 200k candidatos, leitura em chunks de 1 MiB | Escolha processo + tipo + valor → varra → mude o valor no jogo → refine com `changed`/`increased` ou o novo valor → clique num endereço para inspecionar |
| **Pointer scan** | Acha cadeias estáticas que apontam para um endereço alvo, até 7 níveis, raiz dentro do módulo; lê as regiões no mesmo chunker de 8 MiB com 256 bytes de cauda | Cole o endereço do alvo (ex.: o que o scanner achou), escolha módulo e profundidade; o resultado vem como `[mod+0x…] → +0xD4 → +0x…` |
| **Testador de assinatura** | Varre as seções executáveis do módulo (PE parseado via RPM, `.rdata` como fallback) no mesmo caminho chunked da verificação, mostra até 8 matches com preview, `xref`/disp e endereço resolvido; **Testar padrão**, **teste 3x** e **Reparar assinatura** (3 leituras no mesmo módulo, só aceita com o mesmo endereço resolvido nas 3) | Escolha o processo/módulo, cole o pattern, `rip32` + xref para ponteiros RIP-relativos; confiança 1.0 para match único; os chips "Do preset" trazem as assinaturas do preset anexado |
| **Inspetor de struct** | Resolve o preset no processo alvo e desenha cada entidade do layout: hp, time, spotted, ponteiro de osso, posição no mundo, projeção em tela, distância, marca do alvo escolhido | Use um preset com `mem` ou `hybrid`; funciona no sandbox |
| **Memory peek** | Lê até 256 bytes de um endereço e mostra hex/ASCII e a região (`base`, tamanho, proteções) | Endereço em hex (`0x…`); útil para conferir o que a chain está lendo |
| **Export** | Grava `exports/<preset>.json` ou `exports/<sessão>.json` (JSON indentado, UTF-8) e mostra o caminho | Botão em Dev Tools ou o caminho completo na resposta |

## Hotkeys globais

Polling de 8 ms com `GetAsyncKeyState` (sem dependências): `toggle` pausa/retoma a saída de mira, `cycleBone` gira o osso de mira entre os ossos do preset, `panic` para o laço, libera o estado e marca a sessão como `aborted`, `hold_aim` só deixa a saída sair enquanto o botão está pressionado e `overlay_toggle` mostra/esconde o overlay. Configuráveis em Configurações (`F6`/`F8`/`F7`, `hold_aim` `mouse5`, `overlay_toggle` `F9`; aceita `ctrl+shift+F6`, `Insert`, letras e mouse4/mouse5). Com o AIMFORGE em foco (`app_focus`) nada dispara e um hold pressionado é solto; teclas sem modificador que o alvo já use não bloqueiam o app — por isso o polling substituiu o `RegisterHotKey`.

`Ctrl+K` abre a paleta de comandos (navegação, attach, start/stop, verificações).

## Sessões

Cada `engine_start` cria uma linha em `sessions` + linhas em `session_logs` (`lifecycle`, `signature`, `chain`, `target`, `sink`, `dropped_frame`). Contadores (ticks, locks, dropped, readErrors, avg/p95) são gravados a cada 500 ms e no stop. Retenção configurável (padrão 50, máximo 500), corte só em sessões encerradas. "Resetar dados de demonstração" para o run, solta o alvo, refaz o schema a partir do `seed.json` e devolve o bootstrap novo.

## Decisões

- **Um worker só** (leitor + bindings + runtime + sink + persistência) e comandos por canal `mpsc`: nada de lock global em volta do `ReadProcessMemory`, e stop/panic resolvem em até um tick. Trade-off: comandos do motor são assíncronos e respondem pelo canal, não direto na thread do shell.
- **Backend headless + JSON-RPC**: o core não conhece janela nem IPC de shell (`EventSink` genérico); o shell Electron só faz spawn e encaminha linhas. Trocar de shell (ou rodar por CLI/teste) não toca no backend; o custo é uma serialização JSON por chamada, irrelevante para a frequência de comandos.
- **`base: "./"` no Vite**: o bundle carrega por `file://` dentro do Electron; sem isso o `index.html` pede `/assets/...` na raiz do disco e a janela fica em branco.
- **Telemetria limitada a 30 Hz** fixa, independente do `output.hz`; o tick continua na frequência do preset (10–1000 Hz). UI estável, custo de IPC constante.
- **Seed single-source**: `seed.json` sai das fixtures TS (`npm run seed:dump`) e é embutido no binário; preview e desktop mostram o mesmo catálogo/sessões.
- **Sem CSP explícita**: a UI carrega só assets locais (`file://`, `base: "./"`) e não fala com a rede; o Electron mostra o aviso de CSP insegura no console apenas em modo dev.
- **Engine separado do shell** (`crates/aim-engine` não depende de Electron nem de Tauri): testável com `cargo test` e reutilizável em CLI/fuzzing.

## Limites conhecidos

- **Janela desktop validada no Electron**: o bridge responde `bootstrap` (`environment: "electron"`, 7 jogos / 8 presets), o onboarding de 3 telas abre em dados novos, `attach_game` + `engine_start` + telemetria + `engine_stop` funcionam. A UI das telas foi revisada em pré-visualização no navegador (bridge simulado) com capturas em 1920×1080; bandeja, iniciar minimizado, overlay e `window-state.json` dependem de uma janela Electron real e de um desktop interativo — ver a nota de verificação abaixo.
- O provider `cv` (ONNX) exige recompilar com `--features onnx` e um modelo YOLOv8; sem isso o start termina em `model_missing` com mensagem explícita. Nesta máquina o runtime ONNX disponível não rodou (crash 0xC000001D do binário pré-compilado), então o caminho de detecção não foi exercitado.
- Jogos reais: os 5 títulos do catálogo são exemplos. O único alvo real exercitado de ponta a ponta é o `aimforge-arena.exe` (memória + SendInput + câmera); contra um jogo vivo, `attach` termina em `game_not_found` / `signature_broken` com o motivo.
- Sinks: `virtual` e `sendinput` foram exercitados de ponta a ponta; `udp` e `serial` abrem o destino/dispositivo no start e falham com o erro do SO; `hid` é stub e recusa o start (`SinkUnavailable`); `sendinputAbsolute` está implementado e coberto só por teste unitário.
- Assinaturas/offsets mudam a cada patch do jogo: o testador (com teste 3x e reparo), o inspetor e o wizard existem para recalibrar; o catálogo guarda `build` e `signatureHealth` como registro.
- **Verificação real deste ambiente**: testes Rust (`aimforge-core` 28, `aim-engine` 104, `aimforge-arena` 24), front (68), `typecheck`, `npm run build` e as três aceitações rodaram aqui: `docs/acceptance/fase1-arena.md` (arena real, laço fechado), `docs/acceptance/fase2-core.md` (primeira execução, add game com build, reparo 3×, persistência após reinício) e `docs/acceptance/fase2-electron.md` (app empacotado copiado para `%TEMP%`: onboarding real em 3 telas até o Radar, `firstRunDone`/`activePresetId` gravados, reinício sem onboarding com Radar restaurado, janela oculta com `startMinimized`, `window-state.json` gravado; bandeja criada sem erro). A revisão visual das telas foi feita na pré-visualização web em 1920×1080. Não automatizado: clique no ícone da bandeja, alternância do overlay pelo F9 e leitura de eventos de blur/foco reais — o código desses caminhos foi revisado, mas não exercitado por um teste.

Feito por Stefany (stefystars).
