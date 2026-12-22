# 雨燕 Apus brand sources

High-resolution brand artwork supplied by yan (2026-12-22). These are
the **sources**; everything the app and installer use is derived from
them by `scripts/brand/gen_brand_assets.py`:

| Source | Used for |
|---|---|
| `app-icon-rounded.jpeg` (1024²) | app/window/exe icon ≥ 48 px (`src/app_icon.rs` `ICON_PNG_B64`, `installer/apus.ico`) |
| `brand-mark.png` (transparent) | simplified ≤ 32 px icon (`ICON_SMALL_PNG_B64`), installer small wizard image |
| `logo-horizontal-hires.png` (transparent, white text) | start page / About lockup on a navy plate (`LOGO_PNG_B64`), README `../logo-horizontal.png` |
| `logo-vertical.png` (transparent, white text) | installer large wizard image (`installer/brand/wizard-*.png`) |

The white lettering needs a dark backdrop, so every derivative that
shows text composites it on the brand navy gradient.
