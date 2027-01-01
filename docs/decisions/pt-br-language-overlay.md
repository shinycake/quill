# Brazilian Portuguese (`pt-br`) interface overlay

## Summary

Adds a complete Brazilian Portuguese (`lang/pt-br/*.strings`) community overlay
covering 100% of Quill's `qll_*` interface strings across all 48 `.strings`
files (`6,578` entries including `#one` / `#other` plural forms).

- All `lng_*` keys continue to arrive from Telegram's official `pt-br`
  language pack via TDLib (`localization_target = "tdesktop"`), matching the
  other shipped overlays (`it`, `ru`, `zh-hans`, `zh-hant`).
- `src/lang/pack_id.rs` normalizes `_` to `-` when resolving shipped overlays
  so `pt-br`, `pt_BR`, `pt-br-raw`, and `pt-br-beta` all load `lang/pt-br/`.
- `build.rs` now emits `cargo:rerun-if-changed=lang` in `overlays()`, so
  incremental builds pick up newly added `lang/<code>/` overlay directories.
- CLDR cardinal plural rules for `pt-br` (`0` and `1` → `#one`, `>= 2` →
  `#other`) were already wired and unit-tested in `src/lang/plural.rs`.
- Terminology aligns with official Telegram Desktop PT-BR (Mensagens Salvas,
  Figurinhas, Pastas, Fórum/Tópico, Canal, Supergrupo, Estrelas, Impulsionar,
  Senha de bloqueio, Chave de acesso, Estilo personalizado).
