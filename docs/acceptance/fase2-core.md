# Fase 2 — evidência de aceitação (núcleo): primeira execução, add game, reparo 3x, persistência

- Executado em: 2026-12-26T21:11:11.433Z
- Binários: `crates\aimforge-arena\target\release\aimforge-arena.exe`, `crates\aimforge-core\target\release\aimforge-core.exe` (copiados para `%TEMP%` antes de rodar)
- Resultado: **PASSOU**

## Passos observados

```json
{
  "fresh": {
    "games": 7,
    "presets": 8,
    "hasArena": true,
    "arenaPreset": true,
    "firstRunDone": false,
    "language": "pt-BR",
    "environment": "electron"
  },
  "settingsDefaults": {
    "language": "pt-BR",
    "startMinimized": false,
    "holdAim": "mouse5",
    "overlayToggle": "F9",
    "defaultSink": "sendinput"
  },
  "localeSwitch": {
    "firstRunDone": true,
    "language": "en",
    "activePresetId": "preset_arena_default"
  },
  "startMinimizedOn": {
    "language": "pt-BR",
    "startMinimized": true
  },
  "addGame": {
    "catalogId": "custom_arena_custom",
    "catalogBuild": "2.4.1-beta",
    "presetId": "preset_1a2b4317b7f0000",
    "presetBuild": "2.4.1-beta",
    "signatureHealth": "unknown",
    "presetCount": 1,
    "hasEmptySigset": true
  },
  "repair": {
    "pattern": "41 46 4C 4F 43 41 4C 31",
    "reads": [
      {
        "ok": true,
        "matchCount": 1,
        "resolvedHex": "0x7FF74A5B95A0",
        "tookMs": 8.465300000000001,
        "error": null
      },
      {
        "ok": true,
        "matchCount": 1,
        "resolvedHex": "0x7FF74A5B95A0",
        "tookMs": 8.221400000000001,
        "error": null
      },
      {
        "ok": true,
        "matchCount": 1,
        "resolvedHex": "0x7FF74A5B95A0",
        "tookMs": 9.8125,
        "error": null
      }
    ]
  },
  "nativeRepair": {
    "pattern": "41 46 45 4C 49 53 54 31",
    "reads": [
      {
        "ok": true,
        "matchCount": 1,
        "resolvedHex": "0x7FF74A5B9588",
        "error": null
      },
      {
        "ok": true,
        "matchCount": 1,
        "resolvedHex": "0x7FF74A5B9588",
        "error": null
      },
      {
        "ok": true,
        "matchCount": 1,
        "resolvedHex": "0x7FF74A5B9588",
        "error": null
      }
    ]
  },
  "attach": {
    "ok": true,
    "verifyOk": true,
    "firstFault": null
  },
  "start": {
    "ok": true,
    "error": null,
    "sessionId": "ses_1a2b4317e4c0001"
  },
  "stop": {
    "ok": true,
    "error": null
  },
  "session": {
    "id": "ses_1a2b4317e4c0001",
    "presetName": "AIMFORGE Arena · Default",
    "status": "completed",
    "targetLocks": 14,
    "durationMs": 3110
  },
  "persisted": {
    "firstRunDone": true,
    "language": "pt-BR",
    "activePresetId": "preset_arena_default",
    "startMinimized": false,
    "catalogHasCustom": true,
    "presetHasCustomDraft": true,
    "sessionPresent": true
  }
}
```

## Checagens

- PASSOU — `arenaReady`
- PASSOU — `seedsFresh`
- PASSOU — `firstRunFlagFresh`
- PASSOU — `languageDefaultPtBr`
- PASSOU — `startMinimizedDefaultFalse`
- PASSOU — `holdAimAndOverlayDefaults`
- PASSOU — `onboardingFlagPersists`
- PASSOU — `languageSwitchesToEn`
- PASSOU — `languageSwitchesBackToPtBr`
- PASSOU — `startMinimizedPersists`
- PASSOU — `addGameWithBuild`
- PASSOU — `repairStable3x`
- PASSOU — `nativeRepairStable3x`
- PASSOU — `attachOk`
- PASSOU — `startOk`
- PASSOU — `telemetryFlowing`
- PASSOU — `readErrorsZero`
- PASSOU — `tickRate`
- PASSOU — `stopOk`
- PASSOU — `sessionRecorded`
- PASSOU — `persistedAcrossRestart`
- PASSOU — `coreAliveOnRestart`

## Métricas

- `samples`: 24
- `tickHzMedian`: 56.8
- `maxReadErrors`: 0
- `finalSentPackets`: 134
- `repairAddress`: 0x7FF74A5B95A0
- `nativeAddress`: 0x7FF74A5B9588

Relatório completo: [fase2-core.json](<docs/acceptance/fase2-core.json>)
