# Fase F — evidência de aceitação: pipeline de apply (manifesto, dumper, cache, offline, checksum, attaches)

- Executado em: 2026-12-29T17:33Z (America/Sao_Paulo)
- Alvo: `aimforge-arena.exe` (descriptor AFMAP001 embutido), dumper real `aimforge-dump.exe`
- Servidor HTTP de teste embutido nos testes (std::net, sem dependências novas)
- Resultado: **PASSOU** — 6/6

## Testes (`crates/aimforge-core/tests/acceptance_f.rs`)

| # | Teste | Cenário | Verificação |
|---|-------|---------|-------------|
| F1 | `f1_manifest_hit_skips_dumper` | manifesto serve entry do hash, tools/dumps vazios | state green, `source=manifest`, manifesto buscado 1x, etapa `dumper` ausente, `DumpCache::lookup` → `Valid` com `source=manifest` |
| F2 | `f2_dumper_downloaded_checked_and_run` | manifesto sem entry + dumper spec (sha256 real) | state green, `source=dump`, 2 fetches (manifesto + binário), `aimforge-dump.exe` instalado em tools com bytes idênticos, etapa `dumper` ok |
| F3 | `f3_checksum_mismatch_retries_then_fails` | `ensure_dumper` direto com sha256 errado e depois certo | sha errado → Err citando `checksum`, nota de retry registrada, nada instalado; sha certo → Ok com bytes iguais ao original |
| F4 | `f4_second_apply_hits_cache_without_refetch` | dois `apply_game` no mesmo core | 1º `source=manifest` e 1 fetch; 2º `source=cache`, etapa `cache` ok=true, fetches continuam em 1 |
| F5 | `f5_offline_falls_back_to_local_dumper` | `AIMFORGE_MANIFEST_URL` vazio + dumper pré-instalado | state green, `source=dump`, etapa `manifesto` reporta modo offline |
| F6 | `f6_three_consecutive_attaches` | 3 ciclos attach/detach seguidos | `attach_game` ok=true e `detach_game` ok=true nos três ciclos |

## Suítes completas no mesmo estado

- `aimforge-core`: 33 unitários + 6 aceite F = **39/39**
- `aim-engine`: todas as suítes ok (fieldmap, entities, entity_list_dynamic, chain, aim_controller, input, module_scan, pattern_signature, pointer_scan, projection_box, runtime, sandbox, scan, serde_contract, vision)
- `aimforge-arena`: **26/26**
- frontend: `tsc --noEmit` sem erros; vitest **78/78** (7 arquivos)

## Observações

- O pipeline resolve por prioridade: cache → manifesto → dumper; F1/F2/F5 provam os três ramos com um só alvo.
- `ensure_dumper` baixa, verifica sha256 e reintenta uma vez em mismatch (F3 cobre mismatch e hit).
- Detecção de engine no alvo arena devolve `arena (descritor AFMAP001 embutido no módulo)`; a spec do dumper em F2 cobre as chaves de engine plausíveis para não depender do heurístico.
- Dirs de teste ficam em `crates/aimforge-core/target/acceptance-f-tmp/` (gravável dentro do sandbox, independente de %TEMP%).