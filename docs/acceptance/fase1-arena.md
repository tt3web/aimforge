# Fase 1 — evidência de aceitação com `aimforge-arena.exe`

- Executado em: 2026-12-26T20:58:38.407Z
- Binários: `crates\aimforge-arena\target\release\aimforge-arena.exe`, `crates\aimforge-core\target\release\aimforge-core.exe` (copiados para `%TEMP%` antes de rodar)
- Resultado: **PASSOU**

## Anexo e verificação

- attach ok: true · verify ok: true · fault: —
  - `sig_entity_list`: ok @ 0x7FF600F29588
  - `sig_local_player`: ok @ 0x7FF600F295A0
  - `sig_view_matrix`: ok @ 0x7FF600F295B8

## Métricas do loop fechado (SendInput real → câmera do arena → leitura)

| métrica | valor |
|---|---|
| samples | 48 |
| lockedSamples | 48 |
| initialLockedDist | 83.26 |
| finalLockedDist | 35.35 |
| minLockedDist | 1.73 |
| maxLockedDist | 92.81 |
| movedSamples | 43 |
| sentPackets | 305 |
| tickHzMedian | 56.1 |
| p95TickMsMax | 0.19 |
| maxReadErrors | 0 |

Primeiras/últimas amostras do alvo travado:

| t (ms) | tick | alvo | x | y | dist | caixa | dx | dy | sent |
|---|---|---|---|---|---|---|---|---|---|
| 1 | 0 | — | — | — | — | não | 0 | 0 | 0 |
| 130 | 7 | 2 | -20.23 | -80.77 | 83.26 | sim | -13.15 | -40 | 7 |
| 253 | 15 | 2 | -22.74 | -80.75 | 83.89 | sim | -14.78 | -40 | 15 |
| 377 | 21 | 7 | 39.23 | -64.32 | 75.34 | sim | 25.5 | -40 | 21 |
| 501 | 27 | 2 | -22.6 | -80.71 | 83.82 | sim | -14.69 | -40 | 27 |
| 624 | 35 | 2 | -23.11 | -80.69 | 83.94 | sim | -15.02 | -40 | 35 |
| 5358 | 299 | 3 | 8.05 | -13.01 | 15.3 | sim | -40 | -40 | 269 |
| 5482 | 307 | 3 | 12.41 | -12.97 | 17.95 | sim | -40 | -40 | 277 |
| 5607 | 313 | 3 | 15.46 | -12.95 | 20.16 | sim | -40 | -40 | 283 |
| 5728 | 321 | 3 | 17.98 | -12.92 | 22.14 | sim | -40 | -40 | 291 |
| 5854 | 327 | 3 | 19.31 | -12.91 | 23.23 | sim | -40 | -40 | 297 |
| 5980 | 335 | 2 | 27.45 | 22.28 | 35.35 | sim | 40 | -40 | 305 |

## Checagens

- PASSOU — `arenaReady`
- PASSOU — `attachOk`
- PASSOU — `verifyOk`
- PASSOU — `signaturesAllOk`
- PASSOU — `startOk`
- PASSOU — `samples`
- PASSOU — `targetsPresent`
- PASSOU — `boxesPresent`
- PASSOU — `lockedTargetPresent`
- PASSOU — `lockedHasBox`
- PASSOU — `sentPackets`
- PASSOU — `movedSamples`
- PASSOU — `readErrorsZero`
- PASSOU — `converged`
- PASSOU — `tickRate`
- PASSOU — `stopOk`
- PASSOU — `coreAlive`

Relatório completo: [fase1-arena.json](<docs/acceptance/fase1-arena.json>)
