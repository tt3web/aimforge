# Fase 2 — shell Electron empacotado (onboarding real, Radar, iniciar minimizado, rota lembrada)

- Executado em: 2026-12-26T21:38:37.483Z
- App: `C:\Users\ADMINI~1\AppData\Local\Temp\aimforge-run\AIMFORGE.exe` · data dir temporário `C:\Users\ADMINI~1\AppData\Local\Temp\aimforge-electron-smoke-data`
- Resultado: **PASSOU**

- PASSOU — `onboardingShownFresh`
- PASSOU — `arenaStepReached`
- PASSOU — `readyStepReached`
- PASSOU — `radarReached`
- PASSOU — `firstRunDoneSaved`
- PASSOU — `activePresetSaved`
- PASSOU — `startMinimizedPersists`
- PASSOU — `trayNoError`
- PASSOU — `secondLaunchSkipsOnboarding`
- PASSOU — `secondLaunchRestoresRadar`
- PASSOU — `startMinimizedHidesWindow`
- PASSOU — `windowStateSaved`
- PASSOU — `coreAlive`

```json
{
  "run1": {
    "step1": "AIMFORGE\n/ primeiros passos\nEtapa 1 de 3\n01\nBOAS-VINDAS\nMire com precisão. Sem endereços fixos.\n\nO AIMFORGE resolve cada alvo por assinaturas e cadeias de ponteiros, lê a memória somente para leitura e projeta as caixas ",
    "step2": "Ative o preset de teste do Arena",
    "step3": "Tudo pronto para o primeiro teste",
    "radarHead": [
      "Catálogo",
      "Radar",
      "Presets",
      "Dev",
      "Sessões",
      "Ajustes",
      "v0.1",
      "Ir para qualquer lugar…",
      "Ctrl",
      "K",
      "09",
      "AIMFORGE Arena"
    ],
    "radarHasArenaPreset": true,
    "radarNoOnboarding": true,
    "settingsAfterOnboarding": {
      "firstRunDone": true,
      "language": "pt-BR",
      "activeGameId": "arena",
      "activePresetId": "preset_arena_default",
      "startMinimized": false
    },
    "startMinimizedSaved": true,
    "stderrTail": [
      "DevTools listening on ws://127.0.0.1:9333/devtools/browser/b24a528e-b68e-4737-97e0-a6f2b4e64c9c",
      "[core] [aimforge-core] ready — data dir C:\\Users\\ADMINI~1\\AppData\\Local\\Temp\\aimforge-electron-smoke-data, pid 10092"
    ]
  },
  "run2": {
    "head": [
      "Catálogo",
      "Radar",
      "Presets",
      "Dev",
      "Sessões",
      "Ajustes",
      "v0.1",
      "Ir para qualquer lugar…",
      "Ctrl",
      "K"
    ],
    "hash": "",
    "visibility": "visible",
    "windowVisible": false,
    "hasRadar": true,
    "hasOnboarding": false,
    "stderrTail": [
      "DevTools listening on ws://127.0.0.1:9333/devtools/browser/e9462e68-6342-4c64-916e-dbbefb809f24",
      "[core] [aimforge-core] ready — data dir C:\\Users\\ADMINI~1\\AppData\\Local\\Temp\\aimforge-electron-smoke-data, pid 10496"
    ],
    "windowState": {
      "x": 240,
      "y": 90,
      "width": 1440,
      "height": 900,
      "maximized": false
    },
    "startMinimizedViaBridge": false
  }
}
```
