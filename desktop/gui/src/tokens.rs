//! Design tokens of the native interface. **Generated** by `packaging/gen_tokens.py` from
//! glass-midas (`core/tokens.js`, `components/css/base.css`) and `desktop/ui/tokens.css`:
//! don't edit; change the source and run `python packaging/gen_tokens.py`
//! (`tests/test_design.py` fails while this file is stale).
//!
//! Lengths are logical px (`f32`, rem = 16 px), percentages factors, colors 0xRRGGBBAA.
//! Not representable as a constant (drawn by the components instead): GM_RIM (inset 0 0 0 0.5px var(--gm-highlight-edge, rgb(255 255 255 / 0.55))), GM_LIFT (0 8px 28px rgb(0 0 0 / 0.18)), GM_FOCUS (0 0 0 2px rgb(255 255 255 / 0.85)).

#![allow(dead_code)]

// ---- glass-midas core/tokens.js ----
/// `--gm-blur-sm: 8px`
pub const GM_BLUR_SM: f32 = 8.0;
/// `--gm-blur-md: 16px`
pub const GM_BLUR_MD: f32 = 16.0;
/// `--gm-blur-lg: 28px`
pub const GM_BLUR_LG: f32 = 28.0;
/// `--gm-thickness-thin: 12px`
pub const GM_THICKNESS_THIN: f32 = 12.0;
/// `--gm-thickness-md: 24px`
pub const GM_THICKNESS_MD: f32 = 24.0;
/// `--gm-thickness-thick: 40px`
pub const GM_THICKNESS_THICK: f32 = 40.0;
/// `--gm-saturation-md: 160%`
pub const GM_SATURATION_MD: f32 = 1.6;
/// `--gm-saturation-lg: 200%`
pub const GM_SATURATION_LG: f32 = 2.0;
/// `--gm-tint-light: rgb(255 255 255 / 0.18)`
pub const GM_TINT_LIGHT: u32 = 0xffffff2e;
/// `--gm-tint-dark: rgb(20 20 28 / 0.32)`
pub const GM_TINT_DARK: u32 = 0x14141c52;
/// `--gm-tint-solid: rgb(28 28 36 / 0.88)`
pub const GM_TINT_SOLID: u32 = 0x1c1c24e0;
/// `--gm-highlight-edge: rgb(255 255 255 / 0.55)`
pub const GM_HIGHLIGHT_EDGE: u32 = 0xffffff8c;
/// `--gm-highlight-glow: rgb(255 255 255 / 0.12)`
pub const GM_HIGHLIGHT_GLOW: u32 = 0xffffff1f;
/// `--gm-radius-sm: 10px`
pub const GM_RADIUS_SM: f32 = 10.0;
/// `--gm-radius-md: 18px`
pub const GM_RADIUS_MD: f32 = 18.0;
/// `--gm-radius-lg: 28px`
pub const GM_RADIUS_LG: f32 = 28.0;
/// `--gm-radius-pill: 999px`
pub const GM_RADIUS_PILL: f32 = 999.0;
/// `--gm-space-2xs: 2px`
pub const GM_SPACE_2XS: f32 = 2.0;
/// `--gm-space-xs: 4px`
pub const GM_SPACE_XS: f32 = 4.0;
/// `--gm-space-sm: 8px`
pub const GM_SPACE_SM: f32 = 8.0;
/// `--gm-space-md: 12px`
pub const GM_SPACE_MD: f32 = 12.0;
/// `--gm-space-lg: 16px`
pub const GM_SPACE_LG: f32 = 16.0;
/// `--gm-space-xl: 24px`
pub const GM_SPACE_XL: f32 = 24.0;
/// `--gm-space-2xl: 32px`
pub const GM_SPACE_2XL: f32 = 32.0;
/// `--gm-space-3xl: 48px`
pub const GM_SPACE_3XL: f32 = 48.0;
/// `--gm-space-4xl: 64px`
pub const GM_SPACE_4XL: f32 = 64.0;
/// `--gm-text-xs: 0.75rem`
pub const GM_TEXT_XS: f32 = 12.0;
/// `--gm-text-sm: 0.875rem`
pub const GM_TEXT_SM: f32 = 14.0;
/// `--gm-text-md: 1rem`
pub const GM_TEXT_MD: f32 = 16.0;
/// `--gm-text-lg: 1.125rem`
pub const GM_TEXT_LG: f32 = 18.0;
/// `--gm-text-xl: 1.375rem`
pub const GM_TEXT_XL: f32 = 22.0;
/// `--gm-text-2xl: 1.75rem`
pub const GM_TEXT_2XL: f32 = 28.0;
/// `--gm-text-3xl: 2.25rem`
pub const GM_TEXT_3XL: f32 = 36.0;
/// `--gm-text-4xl: 3rem`
pub const GM_TEXT_4XL: f32 = 48.0;
/// `--gm-status-info: rgb(120 170 255)`
pub const GM_STATUS_INFO: u32 = 0x78aaffff;
/// `--gm-status-success: rgb(90 210 150)`
pub const GM_STATUS_SUCCESS: u32 = 0x5ad296ff;
/// `--gm-status-warning: rgb(255 196 90)`
pub const GM_STATUS_WARNING: u32 = 0xffc45aff;
/// `--gm-status-danger: rgb(255 110 110)`
pub const GM_STATUS_DANGER: u32 = 0xff6e6eff;

// ---- glass-midas components/css/base.css (:root) ----
/// `--gm-ink: rgb(255 255 255 / 0.94)`
pub const GM_INK: u32 = 0xfffffff0;
/// `--gm-ink-muted: rgb(255 255 255 / 0.66)`
pub const GM_INK_MUTED: u32 = 0xffffffa8;
/// `--gm-ink-inverse: rgb(14 14 20)`
pub const GM_INK_INVERSE: u32 = 0x0e0e14ff;
/// `--gm-callout-note: var(--gm-status-info, rgb(120 170 255))`
pub const GM_CALLOUT_NOTE: u32 = 0x78aaffff;
/// `--gm-callout-tip: var(--gm-status-success, rgb(90 210 150))`
pub const GM_CALLOUT_TIP: u32 = 0x5ad296ff;
/// `--gm-callout-caution: var(--gm-status-warning, rgb(255 196 90))`
pub const GM_CALLOUT_CAUTION: u32 = 0xffc45aff;
/// `--gm-callout-danger: var(--gm-status-danger, rgb(255 110 110))`
pub const GM_CALLOUT_DANGER: u32 = 0xff6e6eff;
/// `--gm-frost-tint: var(--gm-tint-dark, rgb(20 20 28 / 0.32))`
pub const GM_FROST_TINT: u32 = 0x14141c52;
/// `--gm-chip-fill: rgb(255 255 255 / 0.1)`
pub const GM_CHIP_FILL: u32 = 0xffffff1a;
/// `--gm-chip-fill-hover: rgb(255 255 255 / 0.16)`
pub const GM_CHIP_FILL_HOVER: u32 = 0xffffff29;
/// `--gm-chip-fill-on: rgb(255 255 255 / 0.22)`
pub const GM_CHIP_FILL_ON: u32 = 0xffffff38;

// ---- Bakin desktop/ui/tokens.css ----
/// `--sp-2: 2px`
pub const SP_2: f32 = 2.0;
/// `--sp-4: 4px`
pub const SP_4: f32 = 4.0;
/// `--sp-6: 6px`
pub const SP_6: f32 = 6.0;
/// `--sp-8: 8px`
pub const SP_8: f32 = 8.0;
/// `--sp-10: 10px`
pub const SP_10: f32 = 10.0;
/// `--sp-12: 12px`
pub const SP_12: f32 = 12.0;
/// `--sp-16: 16px`
pub const SP_16: f32 = 16.0;
/// `--sp-20: 20px`
pub const SP_20: f32 = 20.0;
/// `--sp-24: 24px`
pub const SP_24: f32 = 24.0;
/// `--sp-32: 32px`
pub const SP_32: f32 = 32.0;
/// `--fs-10: 0.625rem`
pub const FS_10: f32 = 10.0;
/// `--fs-11: 0.6875rem`
pub const FS_11: f32 = 11.0;
/// `--fs-12: 0.75rem`
pub const FS_12: f32 = 12.0;
/// `--fs-13: 0.8125rem`
pub const FS_13: f32 = 13.0;
/// `--fs-14: 0.875rem`
pub const FS_14: f32 = 14.0;
/// `--fs-16: 1rem`
pub const FS_16: f32 = 16.0;
/// `--fs-18: 1.125rem`
pub const FS_18: f32 = 18.0;
/// `--fs-22: 1.375rem`
pub const FS_22: f32 = 22.0;
/// `--fs-32: 2rem`
pub const FS_32: f32 = 32.0;
/// `--r-4: 4px`
pub const R_4: f32 = 4.0;
/// `--r-8: 8px`
pub const R_8: f32 = 8.0;
/// `--r-12: 12px`
pub const R_12: f32 = 12.0;
/// `--r-16: 16px`
pub const R_16: f32 = 16.0;
/// `--r-24: 24px`
pub const R_24: f32 = 24.0;
/// `--r-pill: 999px`
pub const R_PILL: f32 = 999.0;
/// `--c-base: #0d0c14`
pub const C_BASE: u32 = 0x0d0c14ff;
/// `--c-base-2: #121118`
pub const C_BASE_2: u32 = 0x121118ff;
/// `--c-base-glass: rgb(14 13 22 / 0.86)`
pub const C_BASE_GLASS: u32 = 0x0e0d16db;
/// `--c-fill-1: rgb(255 255 255 / 0.04)`
pub const C_FILL_1: u32 = 0xffffff0a;
/// `--c-fill-2: rgb(255 255 255 / 0.06)`
pub const C_FILL_2: u32 = 0xffffff0f;
/// `--c-fill-3: rgb(255 255 255 / 0.1)`
pub const C_FILL_3: u32 = 0xffffff1a;
/// `--c-line: rgb(255 255 255 / 0.15)`
pub const C_LINE: u32 = 0xffffff26;
/// `--c-line-strong: rgb(255 255 255 / 0.25)`
pub const C_LINE_STRONG: u32 = 0xffffff40;
/// `--c-ink-faint: rgb(255 255 255 / 0.4)`
pub const C_INK_FAINT: u32 = 0xffffff66;
/// `--c-ink-dim: rgb(255 255 255 / 0.6)`
pub const C_INK_DIM: u32 = 0xffffff99;
/// `--c-ink-soft: rgb(255 255 255 / 0.82)`
pub const C_INK_SOFT: u32 = 0xffffffd1;
/// `--c-ink-strong: rgb(255 255 255 / 0.94)`
pub const C_INK_STRONG: u32 = 0xfffffff0;
/// `--c-white: #fff`
pub const C_WHITE: u32 = 0xffffffff;
/// `--c-shade-1: rgb(0 0 0 / 0.2)`
pub const C_SHADE_1: u32 = 0x00000033;
/// `--c-shade-2: rgb(0 0 0 / 0.36)`
pub const C_SHADE_2: u32 = 0x0000005c;
/// `--c-shade-3: rgb(0 0 0 / 0.58)`
pub const C_SHADE_3: u32 = 0x00000094;
/// `--c-shade-4: rgb(0 0 0 / 0.8)`
pub const C_SHADE_4: u32 = 0x000000cc;
/// `--c-ok: rgb(90 210 150)`
pub const C_OK: u32 = 0x5ad296ff;
/// `--c-fav: rgb(255 120 150)`
pub const C_FAV: u32 = 0xff7896ff;
/// `--c-warn: rgb(255 196 90)`
pub const C_WARN: u32 = 0xffc45aff;
/// `--c-warn-soft: rgb(255 205 120)`
pub const C_WARN_SOFT: u32 = 0xffcd78ff;
/// `--c-on-warn: #241703`
pub const C_ON_WARN: u32 = 0x241703ff;
/// `--c-danger: rgb(255 110 110)`
pub const C_DANGER: u32 = 0xff6e6eff;
/// `--c-danger-soft: rgb(255 145 145)`
pub const C_DANGER_SOFT: u32 = 0xff9191ff;
/// `--c-danger-strong: rgb(204 51 51)`
pub const C_DANGER_STRONG: u32 = 0xcc3333ff;
/// `--c-close: #c42b1c`
pub const C_CLOSE: u32 = 0xc42b1cff;
/// `--c-info: rgb(150 170 255)`
pub const C_INFO: u32 = 0x96aaffff;
/// `--hit-min: 1.5rem`
pub const HIT_MIN: f32 = 24.0;
/// `--hit: 2rem`
pub const HIT: f32 = 32.0;
/// `--icon: 16px`
pub const ICON: f32 = 16.0;
