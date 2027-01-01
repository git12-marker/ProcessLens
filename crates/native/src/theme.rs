//! React Flow-inspired design tokens, static Windows font loader, brand logo, and UI primitives.

use std::path::PathBuf;
use std::sync::Arc;

use egui::epaint::text::{FontInsert, FontPriority, InsertFontFamily};
use egui::{
    Color32, ColorImage, CornerRadius, FontData, FontFamily, FontId, Margin, Rect, Response, Sense,
    Stroke, StrokeKind, TextStyle, TextureHandle, TextureOptions, Vec2, Visuals,
};
use processlens_core::{DensitySetting, ThemeSetting};

const BRAND_ICON_PNG: &[u8] = include_bytes!("../icons/128x128.png");
const UNICODE_FALLBACK_LOADED_KEY: &str = "processlens_unicode_fallback_loaded";
const BRAND_TEXTURE_KEY: &str = "processlens_brand_texture";

/// Static sans-serif font filenames under `%SystemRoot%\Fonts` (never `SegUIVar.ttf`).
const SANS_FONT_FILES: &[&str] = &["segoeui.ttf", "seguisb.ttf", "segoeuib.ttf"];

/// Static monospace font filenames under `%SystemRoot%\Fonts`.
const MONO_FONT_FILES: &[&str] = &["CascadiaMono.ttf", "consola.ttf"];

/// Lazy Unicode/CJK/symbol fallback font filenames loaded only when non-ASCII glyphs appear.
const UNICODE_FALLBACK_FILES: &[(&str, &str)] = &[
    ("msyh", "msyh.ttc"),
    ("yugoth", "YuGothR.ttc"),
    ("malgun", "malgun.ttf"),
    ("seguisym", "seguisym.ttf"),
    ("seguiemj", "seguiemj.ttf"),
];

fn windows_fonts_dir_from(system_root: Option<&std::ffi::OsStr>) -> PathBuf {
    system_root
        .filter(|s| !s.is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(r"C:\Windows"))
        .join("Fonts")
}

/// Resolves the Windows Fonts directory from `%SystemRoot%`/`%WINDIR%`, defaulting to `C:\Windows\Fonts`.
pub fn windows_fonts_dir() -> PathBuf {
    let root = std::env::var_os("SystemRoot").or_else(|| std::env::var_os("WINDIR"));
    windows_fonts_dir_from(root.as_deref())
}

/// Complete token palette and layout metrics mirrored 1:1 from `ui/src/styles/tokens.css`.
#[derive(Debug, Clone, PartialEq)]
pub struct ThemeTokens {
    pub dark: bool,

    // Surfaces
    pub paper: Color32,
    pub paper_2: Color32,
    pub paper_3: Color32,
    pub paper_elevated: Color32,
    pub paper_hover: Color32,
    pub paper_selected: Color32,
    pub backdrop: Color32,

    // Borders
    pub rule: Color32,
    pub rule_strong: Color32,

    // Inks
    pub ink: Color32,
    pub ink_2: Color32,
    pub ink_3: Color32,
    pub ink_inverted: Color32,

    // Signal accent
    pub signal: Color32,
    pub signal_hover: Color32,
    pub signal_soft: Color32,
    pub signal_border: Color32,
    pub focus: Color32,

    // Semantic states (never color-only: always paired with icon + text)
    pub reported: Color32,
    pub reported_soft: Color32,
    pub reported_border: Color32,

    pub inferred: Color32,
    pub inferred_soft: Color32,
    pub inferred_border: Color32,

    pub unavailable: Color32,
    pub unavailable_soft: Color32,
    pub unavailable_border: Color32,

    pub exited: Color32,
    pub exited_soft: Color32,
    pub exited_border: Color32,

    pub danger: Color32,
    pub danger_soft: Color32,
    pub danger_border: Color32,

    pub cpu_bar: Color32,
    pub cpu_bar_high: Color32,

    // Spacing scale
    pub space_1: f32,
    pub space_2: f32,
    pub space_3: f32,
    pub space_4: f32,
    pub space_5: f32,
    pub space_6: f32,
    pub space_8: f32,

    // Radii
    pub radius_xs: f32,
    pub radius_sm: f32,
    pub radius_md: f32,
    pub radius_lg: f32,
    pub radius_full: f32,

    // Typography sizes (px)
    pub text_xs: f32,
    pub text_sm: f32,
    pub text_base: f32,
    pub text_md: f32,
    pub text_lg: f32,
    pub text_xl: f32,

    // Layout metrics
    pub topbar_h: f32,
    pub statusbar_h: f32,
    pub detail_w: f32,
    pub sidepanel_w: f32,
    pub row_height_compact: f32,
    pub row_height_comfortable: f32,
}

impl ThemeTokens {
    /// Returns the table/tree row height (`28.0` compact, `36.0` comfortable).
    pub fn row_height(&self, density: DensitySetting) -> f32 {
        match density {
            DensitySetting::Compact => self.row_height_compact,
            DensitySetting::Comfortable => self.row_height_comfortable,
        }
    }

    /// Returns panel spacing (`12.0` compact, `16.0` comfortable).
    pub fn panel_padding(&self, density: DensitySetting) -> f32 {
        match density {
            DensitySetting::Compact => self.space_3,
            DensitySetting::Comfortable => self.space_4,
        }
    }

    /// Returns control/cell padding (`(10.0, 4.0)` compact, `(12.0, 7.0)` comfortable).
    pub fn cell_padding(&self, density: DensitySetting) -> Vec2 {
        match density {
            DensitySetting::Compact => Vec2::new(10.0, 4.0),
            DensitySetting::Comfortable => Vec2::new(12.0, 7.0),
        }
    }
}

/// Resolves whether dark mode is active given a [`ThemeSetting`] and OS dark preference.
pub fn resolve_is_dark(setting: ThemeSetting, system_dark: bool) -> bool {
    match setting {
        ThemeSetting::Dark => true,
        ThemeSetting::Light => false,
        ThemeSetting::System => system_dark,
    }
}

/// Returns the React Flow-inspired token set for Dark or Light mode.
pub fn tokens_for(dark: bool) -> ThemeTokens {
    let base_metrics = (
        4.0, 8.0, 12.0, 16.0, 20.0, 24.0, 32.0, // spacing
        4.0, 6.0, 8.0, 10.0, 999.0, // radii
        11.5, 12.5, 13.5, 15.0, 17.0, 19.2, // typography
        46.0, 28.0, 348.0, 380.0, 28.0, 36.0, // layout
    );

    if dark {
        ThemeTokens {
            dark: true,
            paper: Color32::from_rgb(0x14, 0x14, 0x14),
            paper_2: Color32::from_rgb(0x11, 0x11, 0x11),
            paper_3: Color32::from_rgb(0x1e, 0x1e, 0x1e),
            paper_elevated: Color32::from_rgb(0x1a, 0x1a, 0x1a),
            paper_hover: Color32::from_rgb(0x2b, 0x2b, 0x2b),
            paper_selected: Color32::from_rgb(0x1a, 0x1a, 0x1a),
            backdrop: Color32::from_rgba_unmultiplied(0, 0, 0, 140),

            rule: Color32::from_rgb(0x26, 0x26, 0x26),
            rule_strong: Color32::from_rgb(0x3c, 0x3c, 0x3c),

            ink: Color32::from_rgb(0xf8, 0xf8, 0xf8),
            ink_2: Color32::from_rgb(0xb3, 0xb3, 0xb3),
            ink_3: Color32::from_rgb(0x8a, 0x8a, 0x93),
            ink_inverted: Color32::from_rgb(0x0b, 0x12, 0x20),

            signal: Color32::from_rgb(0x3b, 0x82, 0xf6),
            signal_hover: Color32::from_rgb(0x60, 0xa5, 0xfa),
            signal_soft: Color32::from_rgba_unmultiplied(59, 130, 246, 41),
            signal_border: Color32::from_rgba_unmultiplied(59, 130, 246, 128),
            focus: Color32::from_rgb(0x3b, 0x82, 0xf6),

            reported: Color32::from_rgb(0xa3, 0xa3, 0xa3),
            reported_soft: Color32::from_rgba_unmultiplied(163, 163, 163, 36),
            reported_border: Color32::from_rgba_unmultiplied(163, 163, 163, 115),

            inferred: Color32::from_rgb(0x8f, 0x8f, 0x8f),
            inferred_soft: Color32::from_rgba_unmultiplied(143, 143, 143, 36),
            inferred_border: Color32::from_rgba_unmultiplied(143, 143, 143, 115),

            unavailable: Color32::from_rgb(0x5f, 0x5f, 0x5f),
            unavailable_soft: Color32::from_rgba_unmultiplied(95, 95, 95, 41),
            unavailable_border: Color32::from_rgba_unmultiplied(120, 120, 120, 115),

            exited: Color32::from_rgb(0x7c, 0x7c, 0x7c),
            exited_soft: Color32::from_rgba_unmultiplied(124, 124, 124, 36),
            exited_border: Color32::from_rgba_unmultiplied(124, 124, 124, 115),

            danger: Color32::from_rgb(0xf8, 0x71, 0x71),
            danger_soft: Color32::from_rgba_unmultiplied(248, 113, 113, 38),
            danger_border: Color32::from_rgba_unmultiplied(248, 113, 113, 122),

            cpu_bar: Color32::from_rgba_unmultiplied(59, 130, 246, 41),
            cpu_bar_high: Color32::from_rgba_unmultiplied(96, 165, 250, 66),

            space_1: base_metrics.0,
            space_2: base_metrics.1,
            space_3: base_metrics.2,
            space_4: base_metrics.3,
            space_5: base_metrics.4,
            space_6: base_metrics.5,
            space_8: base_metrics.6,
            radius_xs: base_metrics.7,
            radius_sm: base_metrics.8,
            radius_md: base_metrics.9,
            radius_lg: base_metrics.10,
            radius_full: base_metrics.11,
            text_xs: base_metrics.12,
            text_sm: base_metrics.13,
            text_base: base_metrics.14,
            text_md: base_metrics.15,
            text_lg: base_metrics.16,
            text_xl: base_metrics.17,
            topbar_h: base_metrics.18,
            statusbar_h: base_metrics.19,
            detail_w: base_metrics.20,
            sidepanel_w: base_metrics.21,
            row_height_compact: base_metrics.22,
            row_height_comfortable: base_metrics.23,
        }
    } else {
        ThemeTokens {
            dark: false,
            paper: Color32::from_rgb(0xfa, 0xfa, 0xfa),
            paper_2: Color32::from_rgb(0xff, 0xff, 0xff),
            paper_3: Color32::from_rgb(0xf1, 0xf1, 0xf2),
            paper_elevated: Color32::from_rgb(0xff, 0xff, 0xff),
            paper_hover: Color32::from_rgb(0xf1, 0xf1, 0xf2),
            paper_selected: Color32::from_rgb(0xff, 0xff, 0xff),
            backdrop: Color32::from_rgba_unmultiplied(15, 15, 20, 46),

            rule: Color32::from_rgb(0xe6, 0xe6, 0xe9),
            rule_strong: Color32::from_rgb(0xd4, 0xd4, 0xd8),

            ink: Color32::from_rgb(0x18, 0x18, 0x1b),
            ink_2: Color32::from_rgb(0x52, 0x52, 0x5b),
            ink_3: Color32::from_rgb(0x66, 0x66, 0x6f),
            ink_inverted: Color32::from_rgb(0xff, 0xff, 0xff),

            signal: Color32::from_rgb(0x25, 0x63, 0xeb),
            signal_hover: Color32::from_rgb(0x1d, 0x4e, 0xd8),
            signal_soft: Color32::from_rgba_unmultiplied(37, 99, 235, 26),
            signal_border: Color32::from_rgba_unmultiplied(37, 99, 235, 115),
            focus: Color32::from_rgb(0x25, 0x63, 0xeb),

            reported: Color32::from_rgb(0x8a, 0x8a, 0x93),
            reported_soft: Color32::from_rgba_unmultiplied(138, 138, 147, 26),
            reported_border: Color32::from_rgba_unmultiplied(138, 138, 147, 115),

            inferred: Color32::from_rgb(0x7c, 0x7c, 0x85),
            inferred_soft: Color32::from_rgba_unmultiplied(124, 124, 133, 26),
            inferred_border: Color32::from_rgba_unmultiplied(124, 124, 133, 115),

            unavailable: Color32::from_rgb(0xa1, 0xa1, 0xaa),
            unavailable_soft: Color32::from_rgba_unmultiplied(161, 161, 170, 36),
            unavailable_border: Color32::from_rgba_unmultiplied(161, 161, 170, 115),

            exited: Color32::from_rgb(0x98, 0x98, 0xa0),
            exited_soft: Color32::from_rgba_unmultiplied(152, 152, 160, 31),
            exited_border: Color32::from_rgba_unmultiplied(152, 152, 160, 115),

            danger: Color32::from_rgb(0xdc, 0x26, 0x26),
            danger_soft: Color32::from_rgba_unmultiplied(220, 38, 38, 26),
            danger_border: Color32::from_rgba_unmultiplied(220, 38, 38, 107),

            cpu_bar: Color32::from_rgba_unmultiplied(37, 99, 235, 31),
            cpu_bar_high: Color32::from_rgba_unmultiplied(59, 130, 246, 51),

            space_1: base_metrics.0,
            space_2: base_metrics.1,
            space_3: base_metrics.2,
            space_4: base_metrics.3,
            space_5: base_metrics.4,
            space_6: base_metrics.5,
            space_8: base_metrics.6,
            radius_xs: base_metrics.7,
            radius_sm: base_metrics.8,
            radius_md: base_metrics.9,
            radius_lg: base_metrics.10,
            radius_full: base_metrics.11,
            text_xs: base_metrics.12,
            text_sm: base_metrics.13,
            text_base: base_metrics.14,
            text_md: base_metrics.15,
            text_lg: base_metrics.16,
            text_xl: base_metrics.17,
            topbar_h: base_metrics.18,
            statusbar_h: base_metrics.19,
            detail_w: base_metrics.20,
            sidepanel_w: base_metrics.21,
            row_height_compact: base_metrics.22,
            row_height_comfortable: base_metrics.23,
        }
    }
}

/// Applies ProcessLens tokens and density metrics to `egui::Context`.
///
/// Disables `egui`'s built-in `zoom_with_keyboard` (`Ctrl+=` / `Ctrl+-`) so ProcessLens's own
/// process-graph zoom shortcuts remain conflict-free.
pub fn apply_theme(ctx: &egui::Context, tokens: &ThemeTokens, density: DensitySetting) {
    ctx.options_mut(|o| {
        o.zoom_with_keyboard = false;
    });

    let egui_theme = if tokens.dark {
        egui::Theme::Dark
    } else {
        egui::Theme::Light
    };
    ctx.set_theme(egui_theme);

    let sm_radius = CornerRadius::same(tokens.radius_sm as u8);
    let md_radius = CornerRadius::same(tokens.radius_md as u8);

    let mut visuals = if tokens.dark {
        Visuals::dark()
    } else {
        Visuals::light()
    };
    visuals.dark_mode = tokens.dark;
    visuals.panel_fill = tokens.paper;
    visuals.window_fill = tokens.paper_elevated;
    visuals.extreme_bg_color = tokens.paper_2;
    visuals.faint_bg_color = tokens.paper_3;
    visuals.window_stroke = Stroke::new(1.0, tokens.rule);
    visuals.window_corner_radius = md_radius;
    visuals.menu_corner_radius = md_radius;
    visuals.override_text_color = Some(tokens.ink);
    visuals.weak_text_color = Some(tokens.ink_2);
    visuals.hyperlink_color = tokens.signal;
    visuals.error_fg_color = tokens.danger;

    visuals.selection.bg_fill = tokens.signal_soft;
    visuals.selection.stroke = Stroke::new(1.0, tokens.signal);

    visuals.widgets.noninteractive.bg_fill = tokens.paper_2;
    visuals.widgets.noninteractive.weak_bg_fill = tokens.paper_3;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0, tokens.rule);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0, tokens.ink_2);
    visuals.widgets.noninteractive.corner_radius = sm_radius;

    visuals.widgets.inactive.bg_fill = tokens.paper_3;
    visuals.widgets.inactive.weak_bg_fill = tokens.paper_2;
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0, tokens.rule);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0, tokens.ink);
    visuals.widgets.inactive.corner_radius = sm_radius;

    visuals.widgets.hovered.bg_fill = tokens.paper_hover;
    visuals.widgets.hovered.weak_bg_fill = tokens.paper_hover;
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0, tokens.rule_strong);
    visuals.widgets.hovered.fg_stroke = Stroke::new(1.0, tokens.ink);
    visuals.widgets.hovered.corner_radius = sm_radius;
    visuals.widgets.hovered.expansion = 0.0;

    visuals.widgets.active.bg_fill = tokens.paper_selected;
    visuals.widgets.active.weak_bg_fill = tokens.signal_soft;
    visuals.widgets.active.bg_stroke = Stroke::new(1.0, tokens.signal);
    visuals.widgets.active.fg_stroke = Stroke::new(1.0, tokens.ink);
    visuals.widgets.active.corner_radius = sm_radius;
    visuals.widgets.active.expansion = 0.0;

    visuals.widgets.open.bg_fill = tokens.paper_elevated;
    visuals.widgets.open.weak_bg_fill = tokens.paper_3;
    visuals.widgets.open.bg_stroke = Stroke::new(1.0, tokens.rule_strong);
    visuals.widgets.open.fg_stroke = Stroke::new(1.0, tokens.ink);
    visuals.widgets.open.corner_radius = sm_radius;

    ctx.style_mut_of(egui_theme, |style| {
        style.visuals = visuals;
        style.spacing.item_spacing = Vec2::new(tokens.space_2, tokens.space_2);
        style.spacing.button_padding = tokens.cell_padding(density);
        style.spacing.interact_size.y = tokens.row_height(density);
        style.spacing.window_margin = Margin::same(tokens.panel_padding(density) as i8);

        style
            .text_styles
            .insert(TextStyle::Small, FontId::proportional(tokens.text_xs));
        style
            .text_styles
            .insert(TextStyle::Body, FontId::proportional(tokens.text_base));
        style
            .text_styles
            .insert(TextStyle::Button, FontId::proportional(tokens.text_sm));
        style
            .text_styles
            .insert(TextStyle::Heading, FontId::proportional(tokens.text_lg));
        style
            .text_styles
            .insert(TextStyle::Monospace, FontId::monospace(tokens.text_sm));
    });
}

/// Returns ordered static Windows font paths `(sans_candidates, mono_candidates)`.
///
/// Never includes `SegUIVar.ttf` so `egui`/`ab_glyph` render crisp static weights.
pub fn resolve_font_candidates() -> (Vec<String>, Vec<String>) {
    let dir = windows_fonts_dir();
    let sans = SANS_FONT_FILES
        .iter()
        .map(|f| dir.join(f).to_string_lossy().into_owned())
        .collect();
    let mono = MONO_FONT_FILES
        .iter()
        .map(|f| dir.join(f).to_string_lossy().into_owned())
        .collect();
    (sans, mono)
}

/// Loads static Windows UI and monospace fonts into `egui` if present on disk.
///
/// Missing optional font files are skipped gracefully without failing.
pub fn load_windows_fonts(ctx: &egui::Context) {
    let mut defs = egui::FontDefinitions::default();
    let (sans_candidates, mono_candidates) = resolve_font_candidates();

    let mut loaded_sans: Vec<String> = Vec::new();
    for path in &sans_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let key = if path.ends_with("segoeuib.ttf") {
                "segoeui_bold".to_string()
            } else if path.ends_with("seguisb.ttf") {
                "segoeui_semibold".to_string()
            } else {
                "segoeui_regular".to_string()
            };
            defs.font_data
                .insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
            loaded_sans.push(key);
        }
    }

    if loaded_sans.iter().any(|k| k == "segoeui_regular")
        && let Some(family) = defs.families.get_mut(&FontFamily::Proportional)
    {
        family.insert(0, "segoeui_regular".to_string());
    }

    let mut semibold_chain: Vec<String> = Vec::new();
    if loaded_sans.iter().any(|k| k == "segoeui_semibold") {
        semibold_chain.push("segoeui_semibold".to_string());
    }
    if loaded_sans.iter().any(|k| k == "segoeui_regular") {
        semibold_chain.push("segoeui_regular".to_string());
    }
    if let Some(default_prop) = defs.families.get(&FontFamily::Proportional).cloned() {
        for font in default_prop {
            if !semibold_chain.contains(&font) {
                semibold_chain.push(font);
            }
        }
    }
    defs.families
        .insert(FontFamily::Name("semibold".into()), semibold_chain);

    let mut bold_chain: Vec<String> = Vec::new();
    if loaded_sans.iter().any(|k| k == "segoeui_bold") {
        bold_chain.push("segoeui_bold".to_string());
    }
    if loaded_sans.iter().any(|k| k == "segoeui_semibold") {
        bold_chain.push("segoeui_semibold".to_string());
    }
    if loaded_sans.iter().any(|k| k == "segoeui_regular") {
        bold_chain.push("segoeui_regular".to_string());
    }
    if let Some(default_prop) = defs.families.get(&FontFamily::Proportional).cloned() {
        for font in default_prop {
            if !bold_chain.contains(&font) {
                bold_chain.push(font);
            }
        }
    }
    defs.families
        .insert(FontFamily::Name("bold".into()), bold_chain);

    let mut loaded_mono: Vec<String> = Vec::new();
    for path in &mono_candidates {
        if let Ok(bytes) = std::fs::read(path) {
            let key = if path.ends_with("CascadiaMono.ttf") {
                "cascadia_mono".to_string()
            } else {
                "consolas".to_string()
            };
            defs.font_data
                .insert(key.clone(), Arc::new(FontData::from_owned(bytes)));
            loaded_mono.push(key);
        }
    }

    if !loaded_mono.is_empty()
        && let Some(family) = defs.families.get_mut(&FontFamily::Monospace)
    {
        for (idx, key) in loaded_mono.into_iter().enumerate() {
            family.insert(idx, key);
        }
    }

    ctx.set_fonts(defs);
}

/// Returns a semibold [`FontId`] backed by `seguisb.ttf` when available.
pub fn semibold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("semibold".into()))
}

/// Returns a bold [`FontId`] backed by `segoeuib.ttf` when available.
pub fn bold_font(size: f32) -> FontId {
    FontId::new(size, FontFamily::Name("bold".into()))
}

pub(crate) fn unicode_fallback_families() -> Vec<InsertFontFamily> {
    vec![
        InsertFontFamily {
            family: FontFamily::Proportional,
            priority: FontPriority::Lowest,
        },
        InsertFontFamily {
            family: FontFamily::Monospace,
            priority: FontPriority::Lowest,
        },
        InsertFontFamily {
            family: FontFamily::Name("semibold".into()),
            priority: FontPriority::Lowest,
        },
        InsertFontFamily {
            family: FontFamily::Name("bold".into()),
            priority: FontPriority::Lowest,
        },
    ]
}

/// Lazily loads system Unicode/CJK/symbol fallback fonts only when non-ASCII glyphs appear.
pub fn ensure_unicode_fallback(ctx: &egui::Context, text: &str) {
    if text.is_ascii() {
        return;
    }

    let id = egui::Id::unique(UNICODE_FALLBACK_LOADED_KEY);
    let already_loaded = ctx.data(|d| d.get_temp::<bool>(id).unwrap_or(false));
    if already_loaded {
        return;
    }
    ctx.data_mut(|d| d.insert_temp(id, true));

    let families = unicode_fallback_families();
    let fonts_dir = windows_fonts_dir();
    for &(name, filename) in UNICODE_FALLBACK_FILES {
        let path = fonts_dir.join(filename);
        if let Ok(bytes) = std::fs::read(&path) {
            ctx.add_font(FontInsert {
                name: format!("fallback_{name}"),
                data: FontData::from_owned(bytes),
                families: families.clone(),
            });
        }
    }
}

/// Decodes the embedded 128x128 ProcessLens brand logo PNG into `(rgba_bytes, width, height)`.
pub fn load_brand_icon_rgba() -> (Vec<u8>, u32, u32) {
    let image = image::load_from_memory_with_format(BRAND_ICON_PNG, image::ImageFormat::Png)
        .expect("embedded 128x128 PNG icon should decode")
        .into_rgba8();
    let (width, height) = image.dimensions();
    (image.into_raw(), width, height)
}

/// Loads or retrieves the cached ProcessLens brand texture for top-bar rendering.
pub fn brand_texture(ctx: &egui::Context) -> TextureHandle {
    let id = egui::Id::unique(BRAND_TEXTURE_KEY);
    if let Some(handle) = ctx.data(|d| d.get_temp::<TextureHandle>(id)) {
        return handle;
    }
    let (rgba, w, h) = load_brand_icon_rgba();
    let color_image = ColorImage::from_rgba_unmultiplied([w as usize, h as usize], &rgba);
    let handle = ctx.load_texture(
        "processlens_brand_mark",
        color_image,
        TextureOptions::LINEAR,
    );
    ctx.data_mut(|d| d.insert_temp(id, handle.clone()));
    handle
}

/// Semantic visual tone for badges and state chips.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BadgeTone {
    Neutral,
    Reported,
    Inferred,
    Unavailable,
    Exited,
    Danger,
    Signal,
    Live,
    Paused,
}

impl BadgeTone {
    fn colors(self, tokens: &ThemeTokens) -> (Color32, Color32, Color32) {
        match self {
            BadgeTone::Neutral => (tokens.paper_3, tokens.rule, tokens.ink_2),
            BadgeTone::Reported | BadgeTone::Live => (
                tokens.reported_soft,
                tokens.reported_border,
                tokens.reported,
            ),
            BadgeTone::Inferred | BadgeTone::Paused => (
                tokens.inferred_soft,
                tokens.inferred_border,
                tokens.inferred,
            ),
            BadgeTone::Unavailable => (
                tokens.unavailable_soft,
                tokens.unavailable_border,
                tokens.unavailable,
            ),
            BadgeTone::Exited => (tokens.exited_soft, tokens.exited_border, tokens.exited),
            BadgeTone::Danger => (tokens.danger_soft, tokens.danger_border, tokens.danger),
            BadgeTone::Signal => (tokens.signal_soft, tokens.signal_border, tokens.signal),
        }
    }
}

/// Draws a rounded pill badge (`height: 22px`, full capsule radius) matching `.pill`.
pub fn pill_badge(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    tone: BadgeTone,
    icon: Option<crate::icons::IconName>,
    text: &str,
) -> Response {
    let (bg, border, fg) = tone.colors(tokens);
    let font = FontId::proportional(tokens.text_xs);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let icon_w = if icon.is_some() { 12.0 + 5.0 } else { 0.0 };
    let w = (8.0 + icon_w + galley.size().x + 8.0).ceil();
    let h = 22.0;

    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = CornerRadius::same(11);
        painter.rect(
            rect,
            radius,
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let mut cursor_x = rect.left() + 8.0;
        if let Some(icon_name) = icon {
            let icon_rect = Rect::from_center_size(
                egui::pos2(cursor_x + 6.0, rect.center().y),
                Vec2::splat(12.0),
            );
            crate::icons::draw_icon(painter, icon_rect, icon_name, fg);
            cursor_x += 17.0;
        }
        let text_pos = egui::pos2(cursor_x, rect.center().y - galley.size().y * 0.5);
        painter.galley(text_pos, galley, fg);
    }
    response
}

/// Draws a semantic state chip (`radius-xs`, solid/dashed/dotted border) matching `.state-chip`.
pub fn state_chip(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    tone: BadgeTone,
    icon: Option<crate::icons::IconName>,
    text: &str,
) -> Response {
    let (bg, border, fg) = tone.colors(tokens);
    let font = FontId::proportional(tokens.text_xs);
    let galley = ui.painter().layout_no_wrap(text.to_string(), font, fg);
    let icon_w = if icon.is_some() { 11.0 + 5.0 } else { 0.0 };
    let w = (7.0 + icon_w + galley.size().x + 7.0).ceil();
    let h = (galley.size().y + 4.0).max(20.0);

    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::hover());
    if ui.is_rect_visible(rect) {
        let painter = ui.painter();
        let radius = CornerRadius::same(tokens.radius_xs as u8);
        painter.rect_filled(rect, radius, bg);

        match tone {
            BadgeTone::Inferred => {
                draw_segmented_rect_border(painter, rect, Stroke::new(1.0, border), 4.0, 3.0);
            }
            BadgeTone::Unavailable => {
                draw_segmented_rect_border(painter, rect, Stroke::new(1.0, border), 1.5, 2.5);
            }
            _ => {
                painter.rect_stroke(rect, radius, Stroke::new(1.0, border), StrokeKind::Inside);
            }
        }

        let mut cursor_x = rect.left() + 7.0;
        if let Some(icon_name) = icon {
            let icon_rect = Rect::from_center_size(
                egui::pos2(cursor_x + 5.5, rect.center().y),
                Vec2::splat(11.0),
            );
            crate::icons::draw_icon(painter, icon_rect, icon_name, fg);
            cursor_x += 16.0;
        }
        let text_pos = egui::pos2(cursor_x, rect.center().y - galley.size().y * 0.5);
        painter.galley(text_pos, galley, fg);
    }
    ui.ctx().accesskit_node_builder(response.id, |node| {
        node.set_role(egui::accesskit::Role::Label);
        node.set_label(text);
    });
    response
}

fn draw_segmented_rect_border(
    painter: &egui::Painter,
    rect: Rect,
    stroke: Stroke,
    dash_len: f32,
    gap_len: f32,
) {
    let r = rect.shrink(0.5);
    let edges = [
        (r.left_top(), r.right_top()),
        (r.right_top(), r.right_bottom()),
        (r.right_bottom(), r.left_bottom()),
        (r.left_bottom(), r.left_top()),
    ];
    for (start, end) in edges {
        let delta = end - start;
        let len = delta.length();
        if len <= f32::EPSILON {
            continue;
        }
        let dir = delta / len;
        let mut offset = 0.0;
        while offset < len {
            let seg_end = (offset + dash_len).min(len);
            painter.line_segment([start + dir * offset, start + dir * seg_end], stroke);
            offset += dash_len + gap_len;
        }
    }
}

/// Renders a quiet section heading (`text-xs`, semibold `ink_2`) with an optional right-side label.
pub fn section_heading(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    title: &str,
    right_label: Option<&str>,
) {
    ui.horizontal(|ui| {
        ui.label(
            egui::RichText::new(title)
                .font(semibold_font(tokens.text_xs))
                .color(tokens.ink_2),
        );
        if let Some(right) = right_label {
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.label(
                    egui::RichText::new(right)
                        .font(FontId::monospace(tokens.text_xs))
                        .color(tokens.ink_3),
                );
            });
        }
    });
}

/// Renders an interactive filter/toolbar chip matching `.filter-chip` (`height: 26px`).
pub fn toolbar_chip(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    icon: Option<crate::icons::IconName>,
    label: &str,
    count: Option<usize>,
    active: bool,
) -> Response {
    let label_font = FontId::proportional(tokens.text_xs);
    let count_font = FontId::monospace(11.0);
    let count_text = count.map(|c| c.to_string());

    let prelim_fg = if active { tokens.signal } else { tokens.ink_2 };
    let label_galley =
        ui.painter()
            .layout_no_wrap(label.to_string(), label_font.clone(), prelim_fg);
    let count_galley = count_text.as_ref().map(|txt| {
        ui.painter()
            .layout_no_wrap(txt.clone(), count_font.clone(), prelim_fg)
    });

    let icon_w = if icon.is_some() { 12.0 + 5.0 } else { 0.0 };
    let count_w = count_galley.as_ref().map_or(0.0, |g| 5.0 + g.size().x);
    let w = (9.0 + icon_w + label_galley.size().x + count_w + 9.0).ceil();
    let h = 26.0;

    let (rect, response) = ui.allocate_exact_size(Vec2::new(w, h), Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = response.hovered();
        let (bg, border, fg) = if active {
            (tokens.signal_soft, tokens.signal_border, tokens.signal)
        } else if hovered {
            (tokens.paper_hover, tokens.rule, tokens.ink)
        } else {
            (tokens.paper, tokens.rule, tokens.ink_2)
        };

        let painter = ui.painter();
        painter.rect(
            rect,
            CornerRadius::same(13),
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );

        let mut cursor_x = rect.left() + 9.0;
        if let Some(icon_name) = icon {
            let icon_rect = Rect::from_center_size(
                egui::pos2(cursor_x + 6.0, rect.center().y),
                Vec2::splat(12.0),
            );
            crate::icons::draw_icon(painter, icon_rect, icon_name, fg);
            cursor_x += 17.0;
        }

        let label_galley = painter.layout_no_wrap(label.to_string(), label_font, fg);
        let label_pos = egui::pos2(cursor_x, rect.center().y - label_galley.size().y * 0.5);
        cursor_x += label_galley.size().x;
        painter.galley(label_pos, label_galley, fg);

        if let Some(txt) = count_text {
            cursor_x += 5.0;
            let count_fg = Color32::from_rgba_unmultiplied(
                fg.r(),
                fg.g(),
                fg.b(),
                ((fg.a() as f32) * 0.8).round() as u8,
            );
            let count_galley = painter.layout_no_wrap(txt, count_font, count_fg);
            let count_pos = egui::pos2(cursor_x, rect.center().y - count_galley.size().y * 0.5);
            painter.galley(count_pos, count_galley, count_fg);
        }
    }
    response
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tokens_match_css_hex_values() {
        let dark = tokens_for(true);
        assert!(dark.dark);
        assert_eq!(dark.paper, Color32::from_rgb(0x14, 0x14, 0x14));
        assert_eq!(dark.paper_2, Color32::from_rgb(0x11, 0x11, 0x11));
        assert_eq!(dark.paper_3, Color32::from_rgb(0x1e, 0x1e, 0x1e));
        assert_eq!(dark.paper_elevated, Color32::from_rgb(0x1a, 0x1a, 0x1a));
        assert_eq!(dark.rule, Color32::from_rgb(0x26, 0x26, 0x26));
        assert_eq!(dark.ink, Color32::from_rgb(0xf8, 0xf8, 0xf8));
        assert_eq!(dark.ink_2, Color32::from_rgb(0xb3, 0xb3, 0xb3));
        assert_eq!(dark.ink_3, Color32::from_rgb(0x8a, 0x8a, 0x93));
        assert_eq!(dark.signal, Color32::from_rgb(0x3b, 0x82, 0xf6));
        assert_eq!(dark.danger, Color32::from_rgb(0xf8, 0x71, 0x71));
        assert_eq!(dark.topbar_h, 46.0);
        assert_eq!(dark.statusbar_h, 28.0);
        assert_eq!(dark.row_height(DensitySetting::Compact), 28.0);
        assert_eq!(dark.row_height(DensitySetting::Comfortable), 36.0);

        let light = tokens_for(false);
        assert!(!light.dark);
        assert_eq!(light.paper, Color32::from_rgb(0xfa, 0xfa, 0xfa));
        assert_eq!(light.paper_2, Color32::from_rgb(0xff, 0xff, 0xff));
        assert_eq!(light.paper_3, Color32::from_rgb(0xf1, 0xf1, 0xf2));
        assert_eq!(light.paper_elevated, Color32::from_rgb(0xff, 0xff, 0xff));
        assert_eq!(light.rule, Color32::from_rgb(0xe6, 0xe6, 0xe9));
        assert_eq!(light.ink, Color32::from_rgb(0x18, 0x18, 0x1b));
        assert_eq!(light.ink_2, Color32::from_rgb(0x52, 0x52, 0x5b));
        assert_eq!(light.ink_3, Color32::from_rgb(0x66, 0x66, 0x6f));
        assert_eq!(light.signal, Color32::from_rgb(0x25, 0x63, 0xeb));
        assert_eq!(light.danger, Color32::from_rgb(0xdc, 0x26, 0x26));
        assert_eq!(light.topbar_h, 46.0);
        assert_eq!(light.statusbar_h, 28.0);
    }

    #[test]
    fn brand_icon_decodes_128x128() {
        let (rgba, w, h) = load_brand_icon_rgba();
        assert_eq!(w, 128);
        assert_eq!(h, 128);
        assert_eq!(rgba.len(), 128 * 128 * 4);
    }

    #[test]
    fn font_loader_handles_missing_optional_files() {
        let (sans, mono) = resolve_font_candidates();
        assert!(sans.iter().any(|p| p.ends_with("segoeui.ttf")));
        assert!(sans.iter().any(|p| p.ends_with("segoeuib.ttf")));
        assert!(sans.iter().any(|p| p.ends_with("seguisb.ttf")));
        assert!(!sans.iter().any(|p| p.contains("SegUIVar")));
        assert_eq!(mono.len(), 2);
        assert!(mono[0].ends_with("CascadiaMono.ttf"));
        assert!(mono[1].ends_with("consola.ttf"));

        let ctx = egui::Context::default();
        load_windows_fonts(&ctx);
        ensure_unicode_fallback(&ctx, "ascii-only");
        ensure_unicode_fallback(&ctx, "日本語・中文・한국어");
    }

    #[test]
    fn windows_fonts_dir_respects_custom_system_root_and_fallback() {
        let custom = windows_fonts_dir_from(Some(std::ffi::OsStr::new(r"D:\WinCustom")));
        assert_eq!(custom, PathBuf::from(r"D:\WinCustom").join("Fonts"));
        let fallback = windows_fonts_dir_from(None);
        assert_eq!(fallback, PathBuf::from(r"C:\Windows").join("Fonts"));
        let empty = windows_fonts_dir_from(Some(std::ffi::OsStr::new("")));
        assert_eq!(empty, PathBuf::from(r"C:\Windows").join("Fonts"));
    }

    #[test]
    fn apply_theme_disables_keyboard_zoom_and_sets_visuals() {
        let ctx = egui::Context::default();
        let dark = tokens_for(true);
        apply_theme(&ctx, &dark, DensitySetting::Compact);
        assert!(!ctx.options(|o| o.zoom_with_keyboard));
        assert_eq!(ctx.theme(), egui::Theme::Dark);
        let dark_style = ctx.style_of(egui::Theme::Dark);
        assert_eq!(dark_style.visuals.panel_fill, dark.paper);
        assert_eq!(dark_style.spacing.interact_size.y, 28.0);

        let light = tokens_for(false);
        apply_theme(&ctx, &light, DensitySetting::Comfortable);
        assert!(!ctx.options(|o| o.zoom_with_keyboard));
        assert_eq!(ctx.theme(), egui::Theme::Light);
        let light_style = ctx.style_of(egui::Theme::Light);
        assert_eq!(light_style.visuals.panel_fill, light.paper);
        assert_eq!(light_style.spacing.interact_size.y, 36.0);
    }

    #[test]
    fn primitives_render_headlessly() {
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        apply_theme(&ctx, &tokens, DensitySetting::Compact);
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let tex = brand_texture(ui.ctx());
            assert_eq!(tex.resolution(), [128, 128]);
            pill_badge(
                ui,
                &tokens,
                BadgeTone::Live,
                Some(crate::icons::IconName::ShieldOff),
                "No network",
            );
            state_chip(
                ui,
                &tokens,
                BadgeTone::Inferred,
                Some(crate::icons::IconName::Info),
                "Inferred",
            );
            state_chip(
                ui,
                &tokens,
                BadgeTone::Unavailable,
                Some(crate::icons::IconName::Lock),
                "Unavailable",
            );
            section_heading(ui, &tokens, "Parent link", Some("1"));
            let resp = toolbar_chip(
                ui,
                &tokens,
                Some(crate::icons::IconName::Filter),
                "Running",
                Some(42),
                true,
            );
            assert!(resp.rect.height() >= 26.0);
        });
        out.textures_delta.clear();
    }

    #[test]
    fn unicode_fallback_registers_custom_weight_families() {
        let families = unicode_fallback_families();
        let has_family = |target: FontFamily| {
            families
                .iter()
                .any(|f| f.family == target && f.priority == FontPriority::Lowest)
        };
        assert!(has_family(FontFamily::Proportional));
        assert!(has_family(FontFamily::Monospace));
        assert!(has_family(FontFamily::Name("semibold".into())));
        assert!(has_family(FontFamily::Name("bold".into())));

        let ctx = egui::Context::default();
        load_windows_fonts(&ctx);
        ensure_unicode_fallback(&ctx, "日本語");
        let mut out = ctx.run_ui(egui::RawInput::default(), |_| {});
        out.textures_delta.clear();

        let fonts_dir = windows_fonts_dir();
        let has_any_font_on_disk = UNICODE_FALLBACK_FILES
            .iter()
            .any(|&(_, filename)| fonts_dir.join(filename).exists());
        if has_any_font_on_disk {
            let prop_has_fallback = ctx.fonts(|f| {
                f.definitions()
                    .families
                    .get(&FontFamily::Proportional)
                    .is_some_and(|list| list.iter().any(|n| n.starts_with("fallback_")))
            });
            if prop_has_fallback {
                for name in ["semibold", "bold"] {
                    let has_fallback = ctx.fonts(|f| {
                        f.definitions()
                            .families
                            .get(&FontFamily::Name(name.into()))
                            .is_some_and(|list| list.iter().any(|n| n.starts_with("fallback_")))
                    });
                    assert!(
                        has_fallback,
                        "expected fallback font registered in custom family '{name}'"
                    );
                }
            }
        }
    }
}
