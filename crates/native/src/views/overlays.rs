//! Modal overlays and drawer: `Why?`, transactional `SettingsModal`, `ShortcutsModal`, `GlossaryDrawer`.

use egui::{
    Align, Area, ComboBox, CornerRadius, FontId, Id, Key, Layout, Margin, Order, Rect, Response,
    ScrollArea, Sense, Stroke, StrokeKind, TextEdit, UiBuilder, Vec2, pos2,
};
use processlens_core::{
    AppSettings, DensitySetting, MAX_ANCESTOR_DEPTH, MIN_ANCESTOR_DEPTH, RelationState,
    ThemeSetting, WhyTarget, filter_glossary, state_label,
};

use crate::a11y::annotate_named_button;
use crate::icons::{IconName, draw_icon};
use crate::os::format_time_local;
use crate::theme::{BadgeTone, ThemeTokens, bold_font, semibold_font, state_chip};

const INTERVAL_PRESETS_MS: &[(u32, &str)] = &[
    (500, "0.5 seconds"),
    (1_000, "1 second"),
    (2_000, "2 seconds"),
    (5_000, "5 seconds"),
];

enum KeyToken {
    Chip(&'static str),
    Sep(&'static str),
}

struct ShortcutRow {
    action: &'static str,
    tokens: &'static [KeyToken],
}

const SHORTCUT_ROWS: &[ShortcutRow] = &[
    ShortcutRow {
        action: "Focus search in active view",
        tokens: &[
            KeyToken::Chip("/"),
            KeyToken::Sep("or"),
            KeyToken::Chip("Ctrl+F"),
        ],
    },
    ShortcutRow {
        action: "Pause or resume live updates",
        tokens: &[KeyToken::Chip("Ctrl+R")],
    },
    ShortcutRow {
        action: "Open Process Graph for selected process",
        tokens: &[KeyToken::Chip("Ctrl+Enter")],
    },
    ShortcutRow {
        action: "Open “Why is this here?” evidence panel",
        tokens: &[KeyToken::Chip("W")],
    },
    ShortcutRow {
        action: "Go back in Process Graph history",
        tokens: &[
            KeyToken::Chip("Alt+Left"),
            KeyToken::Sep("or"),
            KeyToken::Chip("Backspace"),
        ],
    },
    ShortcutRow {
        action: "Close menu/dialog, blur search, clear highlight, or return to Explorer",
        tokens: &[KeyToken::Chip("Esc")],
    },
    ShortcutRow {
        action: "Navigate process rows or graph cards",
        tokens: &[KeyToken::Chip("Arrows")],
    },
    ShortcutRow {
        action: "Move through Process Graph search matches and reveal the active match",
        tokens: &[
            KeyToken::Chip("Up"),
            KeyToken::Sep("/"),
            KeyToken::Chip("Down"),
            KeyToken::Sep("+"),
            KeyToken::Chip("Enter"),
        ],
    },
    ShortcutRow {
        action: "Switch tabs when an Inspector tab is focused",
        tokens: &[
            KeyToken::Chip("Left"),
            KeyToken::Sep("/"),
            KeyToken::Chip("Right"),
            KeyToken::Sep("/"),
            KeyToken::Chip("Home"),
            KeyToken::Sep("/"),
            KeyToken::Chip("End"),
        ],
    },
    ShortcutRow {
        action: "Focus Process Graph on selected node",
        tokens: &[KeyToken::Chip("R")],
    },
    ShortcutRow {
        action: "Zoom Process Graph in or out",
        tokens: &[
            KeyToken::Chip("+"),
            KeyToken::Sep("or"),
            KeyToken::Chip("-"),
        ],
    },
    ShortcutRow {
        action: "Fit Process Graph to view",
        tokens: &[KeyToken::Chip("0")],
    },
    ShortcutRow {
        action: "Open card context menu on focused graph node",
        tokens: &[
            KeyToken::Chip("Shift+F10"),
            KeyToken::Sep("or"),
            KeyToken::Chip("ContextMenu"),
        ],
    },
    ShortcutRow {
        action: "Open this keyboard shortcuts sheet",
        tokens: &[KeyToken::Chip("?")],
    },
];

/// Strictly parses and range-checks `SettingsTransaction::depth_text`.
pub fn validate_ancestor_depth_text(raw: &str) -> Result<usize, String> {
    let err_msg = format!(
        "Default ancestor depth must be a whole number from {MIN_ANCESTOR_DEPTH} to {MAX_ANCESTOR_DEPTH}."
    );
    let parsed = raw.trim().parse::<usize>().map_err(|_| err_msg.clone())?;
    if (MIN_ANCESTOR_DEPTH..=MAX_ANCESTOR_DEPTH).contains(&parsed) {
        Ok(parsed)
    } else {
        Err(err_msg)
    }
}

/// Transactional edit buffer backing `SettingsModal`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SettingsTransaction {
    pub baseline: AppSettings,
    pub draft: AppSettings,
    pub error: Option<String>,
    pub depth_text: String,
    pub focus_initialized: bool,
}

impl SettingsTransaction {
    /// Starts a new transaction seeded from `current`.
    pub fn begin(current: &AppSettings) -> Self {
        Self {
            baseline: current.clone(),
            draft: current.clone(),
            error: None,
            depth_text: current.ancestor_depth.to_string(),
            focus_initialized: false,
        }
    }

    /// Cancels the transaction and returns the unedited `baseline`.
    pub fn cancel(self) -> AppSettings {
        self.baseline
    }

    /// Stages new draft values (e.g. defaults) while preserving `baseline` so Cancel can revert.
    pub fn reset_draft_to(&mut self, settings: &AppSettings) {
        self.draft = settings.clone();
        self.error = None;
        self.depth_text = settings.ancestor_depth.to_string();
    }
}

/// Actions emitted by [`render_settings_modal`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SettingsModalAction {
    None,
    PreviewChanged,
    Save,
    Cancel,
    ResetDefaults,
}

/// Persistent state for [`render_glossary_drawer`].
#[derive(Debug, Clone, Default)]
pub struct GlossaryDrawerState {
    pub query: String,
    pub focus_initialized: bool,
}

/// Renders the `Why is this here?` modal. Returns `true` when closed and restores focus to `restore_focus_id`.
pub fn render_why_modal(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    target: &WhyTarget,
    restore_focus_id: Option<Id>,
    focus_initialized: &mut bool,
) -> bool {
    let ctx = ui.ctx().clone();
    let viewport = ctx.content_rect();
    let mut closed = render_backdrop(&ctx, tokens, "why_modal_backdrop", viewport);
    let modal_w = 440.0_f32.min((viewport.width() - 32.0).max(240.0));
    let mut focusable = Vec::new();
    let mut initial_focus = None;
    let tab_dir = take_tab_dir(&ctx, *focus_initialized);

    Area::new(Id::unique("why_modal_area"))
        .order(Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .constrain_to(viewport.shrink(12.0))
        .show(&ctx, |ui| {
            modal_frame(tokens, modal_w).show(ui, |ui| {
                ui.set_width(modal_w);
                ui.scope_builder(
                    UiBuilder::new()
                        .id_salt("why_modal_dialog")
                        .accessibility_role(egui::accesskit::Role::Dialog)
                        .accessibility_label("Why is this here?"),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let close_resp =
                            render_modal_header(ui, tokens, "Why is this here?", "Close");
                        initial_focus = Some(close_resp.id);
                        focusable.push(close_resp.id);
                        if close_resp.clicked() {
                            closed = true;
                        }

                        egui::Frame::new()
                            .inner_margin(Margin::same(16))
                            .show(ui, |ui| {
                                ui.spacing_mut().item_spacing.y = 10.0;

                                // Title + optional subtitle
                                ui.vertical(|ui| {
                                    ui.spacing_mut().item_spacing.y = 2.0;
                                    ui.add(
                                        egui::Label::new(
                                            egui::RichText::new(&target.title)
                                                .font(semibold_font(tokens.text_sm))
                                                .color(tokens.ink),
                                        )
                                        .wrap(),
                                    );
                                    if let Some(sub) = &target.subtitle
                                        && !sub.is_empty()
                                    {
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(sub)
                                                    .font(FontId::monospace(tokens.text_xs))
                                                    .color(tokens.ink_3),
                                            )
                                            .wrap(),
                                        );
                                    }
                                });

                                // State chip (icon + text, never color-only)
                                let (tone, icon, chip_text) = if let Some(ts) = target.exited_at_ms
                                {
                                    (
                                        BadgeTone::Exited,
                                        IconName::Clock,
                                        format!(
                                            "Exited at {} — last seen",
                                            format_time_local(Some(ts))
                                        ),
                                    )
                                } else if target.state == RelationState::ReportedByWindows {
                                    (
                                        BadgeTone::Reported,
                                        IconName::Check,
                                        state_label(target.state, target.inference),
                                    )
                                } else if target.state == RelationState::Inferred {
                                    (
                                        BadgeTone::Inferred,
                                        IconName::Help,
                                        state_label(target.state, target.inference),
                                    )
                                } else {
                                    (
                                        BadgeTone::Unavailable,
                                        IconName::Lock,
                                        state_label(target.state, target.inference),
                                    )
                                };
                                state_chip(ui, tokens, tone, Some(icon), &chip_text);

                                // Evidence note
                                ui.add(
                                    egui::Label::new(
                                        egui::RichText::new(&target.evidence.note)
                                            .font(FontId::proportional(tokens.text_sm))
                                            .color(tokens.ink),
                                    )
                                    .wrap(),
                                );

                                // Source / Observed key-value block
                                egui::Grid::new("why_kv_grid")
                                    .num_columns(2)
                                    .spacing(Vec2::new(14.0, 4.0))
                                    .show(ui, |ui| {
                                        ui.label(
                                            egui::RichText::new("Source")
                                                .font(FontId::proportional(tokens.text_xs))
                                                .color(tokens.ink_3),
                                        );
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(&target.evidence.source)
                                                    .font(FontId::monospace(tokens.text_xs))
                                                    .color(tokens.ink_2),
                                            )
                                            .wrap(),
                                        );
                                        ui.end_row();

                                        ui.label(
                                            egui::RichText::new("Observed")
                                                .font(FontId::proportional(tokens.text_xs))
                                                .color(tokens.ink_3),
                                        );
                                        ui.label(
                                            egui::RichText::new(format_time_local(Some(
                                                target.evidence.observed_at_ms,
                                            )))
                                            .font(FontId::monospace(tokens.text_xs))
                                            .color(tokens.ink_2),
                                        );
                                        ui.end_row();
                                    });

                                // Limit callout
                                egui::Frame::new()
                                    .fill(tokens.paper_3)
                                    .stroke(Stroke::new(1.0, tokens.rule))
                                    .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
                                    .inner_margin(Margin::symmetric(10, 8))
                                    .show(ui, |ui| {
                                        ui.set_width(ui.available_width());
                                        let mut job = egui::text::LayoutJob::default();
                                        job.append(
                                            "Limit: ",
                                            0.0,
                                            egui::TextFormat {
                                                font_id: bold_font(tokens.text_xs),
                                                color: tokens.ink,
                                                ..Default::default()
                                            },
                                        );
                                        job.append(
                                            &target.evidence.limit,
                                            0.0,
                                            egui::TextFormat {
                                                font_id: FontId::proportional(tokens.text_xs),
                                                color: tokens.ink_2,
                                                ..Default::default()
                                            },
                                        );
                                        ui.add(egui::Label::new(job).wrap());
                                    });

                                // Optional collapsible technical detail
                                if let Some(detail) = &target.evidence.technical_detail
                                    && !detail.is_empty()
                                {
                                    let coll = egui::CollapsingHeader::new(
                                        egui::RichText::new("Technical detail")
                                            .font(FontId::proportional(tokens.text_xs))
                                            .color(tokens.ink_2),
                                    )
                                    .id_salt("why_technical_detail")
                                    .show(ui, |ui| {
                                        egui::Frame::new()
                                            .fill(tokens.paper)
                                            .stroke(Stroke::new(1.0, tokens.rule))
                                            .corner_radius(CornerRadius::same(
                                                tokens.radius_xs as u8,
                                            ))
                                            .inner_margin(Margin::symmetric(8, 6))
                                            .show(ui, |ui| {
                                                ui.set_width(ui.available_width());
                                                ui.add(
                                                    egui::Label::new(
                                                        egui::RichText::new(detail)
                                                            .font(FontId::monospace(tokens.text_xs))
                                                            .color(tokens.ink_2),
                                                    )
                                                    .wrap(),
                                                );
                                            });
                                    });
                                    focusable.push(coll.header_response.id);
                                }
                            });
                    },
                );
            });
        });

    if closed {
        *focus_initialized = false;
        if let Some(id) = restore_focus_id {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        ctx.request_repaint();
    } else {
        apply_tab_trap(&ctx, &focusable, initial_focus, focus_initialized, tab_dir);
    }

    closed
}

/// Renders the transactional `SettingsModal` with live visual preview and Save/Cancel/Reset semantics.
pub fn render_settings_modal(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    tx: &mut SettingsTransaction,
) -> SettingsModalAction {
    let ctx = ui.ctx().clone();
    let viewport = ctx.content_rect();
    let mut action = if render_backdrop(&ctx, tokens, "settings_modal_backdrop", viewport) {
        SettingsModalAction::Cancel
    } else {
        SettingsModalAction::None
    };

    let modal_w = 540.0_f32.min((viewport.width() - 32.0).max(280.0));
    let mut focusable = Vec::new();
    let mut initial_focus = None;
    let tab_dir = take_tab_dir(&ctx, tx.focus_initialized);

    Area::new(Id::unique("settings_modal_area"))
        .order(Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .constrain_to(viewport.shrink(12.0))
        .show(&ctx, |ui| {
            modal_frame(tokens, modal_w).show(ui, |ui| {
                ui.set_width(modal_w);
                ui.scope_builder(
                    UiBuilder::new()
                        .id_salt("settings_modal_dialog")
                        .accessibility_role(egui::accesskit::Role::Dialog)
                        .accessibility_label("Settings"),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let close_resp = render_modal_header(ui, tokens, "Settings", "Close settings");
                        initial_focus = Some(close_resp.id);
                        focusable.push(close_resp.id);
                        if close_resp.clicked() {
                            action = SettingsModalAction::Cancel;
                        }

                        let max_body_h = (viewport.height() - 160.0).max(180.0);
                        ui.spacing_mut().scroll.floating = true;
                        ScrollArea::vertical()
                            .id_salt("settings_modal_scroll")
                            .max_height(max_body_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                egui::Frame::new()
                                    .inner_margin(Margin::same(16))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = 12.0;

                                        if let Some(err) = &tx.error {
                                            egui::Frame::new()
                                                .fill(tokens.danger_soft)
                                                .stroke(Stroke::new(1.0, tokens.danger_border))
                                                .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
                                                .inner_margin(Margin::symmetric(10, 7))
                                                .show(ui, |ui| {
                                                    ui.set_width(ui.available_width());
                                                    let resp = ui.add(
                                                        egui::Label::new(
                                                            egui::RichText::new(err)
                                                                .font(FontId::proportional(tokens.text_xs))
                                                                .color(tokens.danger),
                                                        )
                                                        .wrap(),
                                                    );
                                                    ctx.accesskit_node_builder(resp.id, |node| {
                                                        node.set_role(egui::accesskit::Role::Alert);
                                                    });
                                                });
                                        }

                                        // 1. Theme (live preview)
                                        let prev_theme = tx.draft.theme;
                                        let theme_id = render_setting_row(
                                            ui,
                                            tokens,
                                            "Theme",
                                            "Choose dark, light, or follow Windows system appearance.",
                                            |ui| {
                                                let selected = theme_label(tx.draft.theme);
                                                let r = ComboBox::from_id_salt("set_theme_combo")
                                                    .selected_text(selected)
                                                    .width(156.0)
                                                    .show_ui(ui, |ui| {
                                                        ui.selectable_value(&mut tx.draft.theme, ThemeSetting::Dark, "Dark");
                                                        ui.selectable_value(&mut tx.draft.theme, ThemeSetting::Light, "Light");
                                                        ui.selectable_value(&mut tx.draft.theme, ThemeSetting::System, "Follow Windows");
                                                    });
                                                ctx.accesskit_node_builder(r.response.id, |node| {
                                                    node.set_label(format!("Theme: {}", theme_label(tx.draft.theme)));
                                                });
                                                r.response.id
                                            },
                                        );
                                        focusable.push(theme_id);
                                        if tx.draft.theme != prev_theme {
                                            action = SettingsModalAction::PreviewChanged;
                                        }

                                        // 2. Density (live preview)
                                        let prev_density = tx.draft.density;
                                        let density_id = render_setting_row(
                                            ui,
                                            tokens,
                                            "Row density",
                                            "Minimum 28 px row height for comfortable scanning.",
                                            |ui| {
                                                let selected = density_label(tx.draft.density);
                                                let r = ComboBox::from_id_salt("set_density_combo")
                                                    .selected_text(selected)
                                                    .width(156.0)
                                                    .show_ui(ui, |ui| {
                                                        ui.selectable_value(
                                                            &mut tx.draft.density,
                                                            DensitySetting::Compact,
                                                            "Compact (28 px)",
                                                        );
                                                        ui.selectable_value(
                                                            &mut tx.draft.density,
                                                            DensitySetting::Comfortable,
                                                            "Comfortable (36 px)",
                                                        );
                                                    });
                                                ctx.accesskit_node_builder(r.response.id, |node| {
                                                    node.set_label(format!(
                                                        "Row density: {}",
                                                        density_label(tx.draft.density)
                                                    ));
                                                });
                                                r.response.id
                                            },
                                        );
                                        focusable.push(density_id);
                                        if tx.draft.density != prev_density {
                                            action = SettingsModalAction::PreviewChanged;
                                        }

                                        // 3. Default refresh interval (applied on Save)
                                        let interval_id = render_setting_row(
                                            ui,
                                            tokens,
                                            "Default refresh interval",
                                            "Live sampling rate for the Explorer process table.",
                                            |ui| {
                                                let current_label = format_settings_interval(tx.draft.refresh_interval_ms);
                                                let is_custom = tx.draft.refresh_interval_ms.is_some_and(|ms| {
                                                    !INTERVAL_PRESETS_MS.iter().any(|&(p, _)| p == ms)
                                                });
                                                let r = ComboBox::from_id_salt("set_interval_combo")
                                                    .selected_text(current_label.clone())
                                                    .width(156.0)
                                                    .show_ui(ui, |ui| {
                                                        for &(ms, label) in INTERVAL_PRESETS_MS {
                                                            ui.selectable_value(
                                                                &mut tx.draft.refresh_interval_ms,
                                                                Some(ms),
                                                                label,
                                                            );
                                                        }
                                                        if is_custom && let Some(custom_ms) = tx.draft.refresh_interval_ms {
                                                            ui.selectable_value(
                                                                &mut tx.draft.refresh_interval_ms,
                                                                Some(custom_ms),
                                                                format_settings_interval(Some(custom_ms)),
                                                            );
                                                        }
                                                        ui.selectable_value(
                                                            &mut tx.draft.refresh_interval_ms,
                                                            None,
                                                            "Paused",
                                                        );
                                                    });
                                                ctx.accesskit_node_builder(r.response.id, |node| {
                                                    node.set_label(format!(
                                                        "Default refresh interval: {current_label}"
                                                    ));
                                                });
                                                r.response.id
                                            },
                                        );
                                        focusable.push(interval_id);

                                        // 4. Default ancestor depth (3–10, applied on Save)
                                        let mut depth_ids = Vec::new();
                                        let _ = render_setting_row(
                                            ui,
                                            tokens,
                                            "Default ancestor depth",
                                            "How many parent hops the Process Graph fetches initially (3–10).",
                                            |ui| {
                                                ui.horizontal(|ui| {
                                                    ui.spacing_mut().item_spacing.x = 4.0;
                                                    let dec_enabled = tx.draft.ancestor_depth > MIN_ANCESTOR_DEPTH;
                                                    let dec = draw_small_btn(
                                                        ui,
                                                        tokens,
                                                        "-",
                                                        dec_enabled,
                                                    );
                                                    annotate_named_button(&dec, "Decrease ancestor depth");
                                                    if dec_enabled {
                                                        depth_ids.push(dec.id);
                                                    }
                                                    if dec.clicked() && dec_enabled {
                                                        tx.draft.ancestor_depth -= 1;
                                                        tx.depth_text = tx.draft.ancestor_depth.to_string();
                                                        tx.error = None;
                                                    }

                                                    let edit = ui.add_sized(
                                                        Vec2::new(44.0, 26.0),
                                                        TextEdit::singleline(&mut tx.depth_text)
                                                            .font(FontId::monospace(tokens.text_sm))
                                                            .align(egui::Align2::CENTER_CENTER),
                                                    );
                                                    ctx.accesskit_node_builder(edit.id, |node| {
                                                        node.set_label("Default ancestor depth");
                                                    });
                                                    depth_ids.push(edit.id);
                                                    if edit.changed() {
                                                        match validate_ancestor_depth_text(&tx.depth_text) {
                                                            Ok(parsed) => {
                                                                tx.draft.ancestor_depth = parsed;
                                                                tx.error = None;
                                                            }
                                                            Err(msg) => {
                                                                tx.error = Some(msg);
                                                            }
                                                        }
                                                    }

                                                    let inc_enabled = tx.draft.ancestor_depth < MAX_ANCESTOR_DEPTH;
                                                    let inc = draw_small_btn(
                                                        ui,
                                                        tokens,
                                                        "+",
                                                        inc_enabled,
                                                    );
                                                    annotate_named_button(&inc, "Increase ancestor depth");
                                                    if inc_enabled {
                                                        depth_ids.push(inc.id);
                                                    }
                                                    if inc.clicked() && inc_enabled {
                                                        tx.draft.ancestor_depth += 1;
                                                        tx.depth_text = tx.draft.ancestor_depth.to_string();
                                                        tx.error = None;
                                                    }
                                                });
                                                depth_ids[0]
                                            },
                                        );
                                        focusable.extend(depth_ids);

                                        // 5. Reduce motion (live preview)
                                        let prev_reduce = tx.draft.reduce_motion;
                                        let reduce_id = render_checkbox_setting_row(
                                            ui,
                                            tokens,
                                            "Reduce motion",
                                            "Disable short UI transitions (also respects OS setting).",
                                            &mut tx.draft.reduce_motion,
                                        );
                                        focusable.push(reduce_id);
                                        if tx.draft.reduce_motion != prev_reduce {
                                            action = SettingsModalAction::PreviewChanged;
                                        }

                                        // 6. Start paused (next launch only)
                                        let start_paused_id = render_checkbox_setting_row(
                                            ui,
                                            tokens,
                                            "Start paused",
                                            "Take one initial snapshot at launch without live polling.",
                                            &mut tx.draft.start_paused,
                                        );
                                        focusable.push(start_paused_id);

                                        // 7. Show exited children (applied on Save)
                                        let exited_id = render_checkbox_setting_row(
                                            ui,
                                            tokens,
                                            "Show exited children",
                                            "Keep exited child nodes dimmed until the map is refreshed.",
                                            &mut tx.draft.show_exited_children,
                                        );
                                        focusable.push(exited_id);

                                        // 8. Hide sensitive values (live preview)
                                        let prev_hide = tx.draft.hide_sensitive_values;
                                        let hide_id = render_checkbox_setting_row(
                                            ui,
                                            tokens,
                                            "Hide sensitive values",
                                            "Mask command lines, user names, and full paths for screen sharing.",
                                            &mut tx.draft.hide_sensitive_values,
                                        );
                                        focusable.push(hide_id);
                                        if tx.draft.hide_sensitive_values != prev_hide {
                                            action = SettingsModalAction::PreviewChanged;
                                        }
                                    });
                            });

                        // Footer
                        render_footer_sep(ui, tokens);
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    let reset_resp = draw_text_btn(ui, tokens, "Reset defaults", BtnVariant::Ghost);
                                    annotate_named_button(&reset_resp, "Reset defaults");
                                    focusable.push(reset_resp.id);
                                    if reset_resp.clicked() {
                                        action = SettingsModalAction::ResetDefaults;
                                    }

                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        ui.spacing_mut().item_spacing.x = 8.0;
                                        let save_resp = draw_text_btn(ui, tokens, "Save", BtnVariant::Primary);
                                        annotate_named_button(&save_resp, "Save");
                                        if save_resp.clicked() {
                                            match validate_ancestor_depth_text(&tx.depth_text) {
                                                Ok(parsed) => {
                                                    tx.draft.ancestor_depth = parsed;
                                                    tx.depth_text = parsed.to_string();
                                                    tx.error = None;
                                                    action = SettingsModalAction::Save;
                                                }
                                                Err(msg) => {
                                                    tx.error = Some(msg);
                                                }
                                            }
                                        }

                                        let cancel_resp = draw_text_btn(ui, tokens, "Cancel", BtnVariant::Secondary);
                                        annotate_named_button(&cancel_resp, "Cancel");
                                        if cancel_resp.clicked() {
                                            action = SettingsModalAction::Cancel;
                                        }

                                        focusable.push(cancel_resp.id);
                                        focusable.push(save_resp.id);
                                    });
                                });
                            });
                    },
                );
            });
        });

    if matches!(
        action,
        SettingsModalAction::Cancel | SettingsModalAction::Save
    ) {
        tx.focus_initialized = false;
        ctx.request_repaint();
    } else {
        apply_tab_trap(
            &ctx,
            &focusable,
            initial_focus,
            &mut tx.focus_initialized,
            tab_dir,
        );
        if action == SettingsModalAction::PreviewChanged {
            ctx.request_repaint();
        }
    }

    action
}

/// Renders the `Keyboard shortcuts` modal (including `Shift+F10` / `ContextMenu`). Returns `true` when closed.
pub fn render_shortcuts_modal(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    focus_initialized: &mut bool,
) -> bool {
    let ctx = ui.ctx().clone();
    let viewport = ctx.content_rect();
    let mut closed = render_backdrop(&ctx, tokens, "shortcuts_modal_backdrop", viewport);
    let modal_w = 560.0_f32.min((viewport.width() - 32.0).max(260.0));
    let mut focusable = Vec::new();
    let mut initial_focus = None;
    let tab_dir = take_tab_dir(&ctx, *focus_initialized);

    Area::new(Id::unique("shortcuts_modal_area"))
        .order(Order::Foreground)
        .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
        .default_size(Vec2::new(modal_w, (viewport.height() - 64.0).max(240.0)))
        .constrain_to(viewport.shrink(12.0))
        .show(&ctx, |ui| {
            modal_frame(tokens, modal_w).show(ui, |ui| {
                ui.set_width(modal_w);
                ui.scope_builder(
                    UiBuilder::new()
                        .id_salt("shortcuts_modal_dialog")
                        .accessibility_role(egui::accesskit::Role::Dialog)
                        .accessibility_label("Keyboard shortcuts"),
                    |ui| {
                        ui.spacing_mut().item_spacing.y = 0.0;
                        let close_resp = render_modal_header(
                            ui,
                            tokens,
                            "Keyboard shortcuts",
                            "Close shortcuts",
                        );
                        initial_focus = Some(close_resp.id);
                        focusable.push(close_resp.id);
                        if close_resp.clicked() {
                            closed = true;
                        }

                        let max_body_h = (viewport.height() - 160.0).max(160.0);
                        ui.spacing_mut().scroll.floating = true;
                        ScrollArea::vertical()
                            .id_salt("shortcuts_modal_scroll")
                            .max_height(max_body_h)
                            .auto_shrink([false, true])
                            .show(ui, |ui| {
                                egui::Frame::new()
                                    .inner_margin(Margin::same(16))
                                    .show(ui, |ui| {
                                        ui.spacing_mut().item_spacing.y = 8.0;
                                        for row in SHORTCUT_ROWS {
                                            ui.horizontal(|ui| {
                                                ui.set_width(ui.available_width());
                                                let keys_w = 216.0;
                                                let desc_w = (ui.available_width() - keys_w - 8.0)
                                                    .max(100.0);
                                                ui.allocate_ui_with_layout(
                                                    Vec2::new(desc_w, 0.0),
                                                    Layout::left_to_right(Align::Center),
                                                    |ui| {
                                                        ui.add(
                                                            egui::Label::new(
                                                                egui::RichText::new(row.action)
                                                                    .font(FontId::proportional(
                                                                        tokens.text_xs,
                                                                    ))
                                                                    .color(tokens.ink),
                                                            )
                                                            .wrap(),
                                                        );
                                                    },
                                                );
                                                ui.with_layout(
                                                    Layout::right_to_left(Align::Center),
                                                    |ui| {
                                                        ui.spacing_mut().item_spacing.x = 4.0;
                                                        for tok in row.tokens.iter().rev() {
                                                            match tok {
                                                                KeyToken::Chip(k) => {
                                                                    draw_kbd_chip(ui, tokens, k);
                                                                }
                                                                KeyToken::Sep(s) => {
                                                                    ui.label(
                                                                        egui::RichText::new(*s)
                                                                            .font(
                                                                                FontId::proportional(
                                                                                    tokens.text_xs,
                                                                                ),
                                                                            )
                                                                            .color(tokens.ink_3),
                                                                    );
                                                                }
                                                            }
                                                        }
                                                    },
                                                );
                                            });
                                        }
                                    });
                            });

                        render_footer_sep(ui, tokens);
                        egui::Frame::new()
                            .inner_margin(Margin::symmetric(16, 12))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                    let done_resp =
                                        draw_text_btn(ui, tokens, "Done", BtnVariant::Primary);
                                    annotate_named_button(&done_resp, "Done");
                                    focusable.push(done_resp.id);
                                    if done_resp.clicked() {
                                        closed = true;
                                    }
                                });
                            });
                    },
                );
            });
        });

    if closed {
        *focus_initialized = false;
        ctx.request_repaint();
    } else {
        apply_tab_trap(&ctx, &focusable, initial_focus, focus_initialized, tab_dir);
    }

    closed
}

/// Renders the right-side `Glossary` drawer backed by `processlens_core::filter_glossary`. Returns `true` when closed.
pub fn render_glossary_drawer(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    state: &mut GlossaryDrawerState,
) -> bool {
    let ctx = ui.ctx().clone();
    let viewport = ctx.content_rect();
    let mut closed = render_backdrop(&ctx, tokens, "glossary_drawer_backdrop", viewport);
    let drawer_w = 380.0_f32.min((viewport.width() - 32.0).max(240.0));
    let drawer_h = viewport.height();
    let mut focusable = Vec::new();
    let mut initial_focus = None;
    let tab_dir = take_tab_dir(&ctx, state.focus_initialized);

    Area::new(Id::unique("glossary_drawer_area"))
        .order(Order::Foreground)
        .fixed_pos(pos2(viewport.right() - drawer_w, viewport.top()))
        .default_size(Vec2::new(drawer_w, drawer_h))
        .show(&ctx, |ui| {
            let drawer_rect = Rect::from_min_size(
                pos2(viewport.right() - drawer_w, viewport.top()),
                Vec2::new(drawer_w, drawer_h),
            );
            ui.set_min_size(drawer_rect.size());
            ui.set_max_size(drawer_rect.size());
            ui.painter()
                .rect_filled(drawer_rect, CornerRadius::ZERO, tokens.paper_elevated);
            ui.painter().vline(
                drawer_rect.left() + 0.5,
                drawer_rect.y_range(),
                Stroke::new(1.0, tokens.rule_strong),
            );

            ui.scope_builder(
                UiBuilder::new()
                    .max_rect(drawer_rect)
                    .id_salt("glossary_drawer_dialog")
                    .accessibility_role(egui::accesskit::Role::Dialog)
                    .accessibility_label("Glossary"),
                |ui| {
                    ui.spacing_mut().item_spacing.y = 0.0;
                    let close_resp = render_modal_header(ui, tokens, "Glossary", "Close glossary");
                    initial_focus = Some(close_resp.id);
                    focusable.push(close_resp.id);
                    if close_resp.clicked() {
                        closed = true;
                    }

                    // Search bar
                    let search_frame = egui::Frame::new()
                        .inner_margin(Margin::symmetric(16, 12))
                        .show(ui, |ui| {
                            ui.set_width(ui.available_width());
                            let has_query = !state.query.is_empty();
                            egui::Frame::new()
                                .fill(tokens.paper)
                                .stroke(Stroke::new(1.0, tokens.rule))
                                .corner_radius(CornerRadius::same(tokens.radius_sm as u8))
                                .inner_margin(Margin::symmetric(8, 5))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    ui.horizontal(|ui| {
                                        ui.spacing_mut().item_spacing.x = 6.0;
                                        let (ic_r, _) = ui
                                            .allocate_exact_size(Vec2::splat(14.0), Sense::hover());
                                        draw_icon(
                                            ui.painter(),
                                            ic_r,
                                            IconName::Search,
                                            tokens.ink_3,
                                        );

                                        let edit_w = (ui.available_width()
                                            - if has_query { 22.0 } else { 0.0 })
                                        .max(80.0);
                                        let edit_resp = ui.add(
                                            TextEdit::singleline(&mut state.query)
                                                .desired_width(edit_w)
                                                .frame(egui::Frame::NONE)
                                                .font(FontId::proportional(tokens.text_sm))
                                                .hint_text("Search terms…"),
                                        );
                                        ctx.accesskit_node_builder(edit_resp.id, |node| {
                                            node.set_role(egui::accesskit::Role::SearchInput);
                                            node.set_label("Search glossary");
                                        });
                                        focusable.push(edit_resp.id);
                                        if edit_resp.changed() {
                                            ctx.request_repaint();
                                        }

                                        if has_query {
                                            let (cr, clear_resp) = ui.allocate_exact_size(
                                                Vec2::splat(18.0),
                                                Sense::click(),
                                            );
                                            if clear_resp.hovered() {
                                                ui.painter().rect_filled(
                                                    cr,
                                                    CornerRadius::same(4),
                                                    tokens.paper_hover,
                                                );
                                            }
                                            draw_icon(
                                                ui.painter(),
                                                Rect::from_center_size(
                                                    cr.center(),
                                                    Vec2::splat(12.0),
                                                ),
                                                IconName::Close,
                                                tokens.ink_2,
                                            );
                                            annotate_named_button(
                                                &clear_resp,
                                                "Clear glossary search",
                                            );
                                            focusable.push(clear_resp.id);
                                            if clear_resp
                                                .on_hover_text("Clear glossary search")
                                                .clicked()
                                            {
                                                state.query.clear();
                                                ctx.request_repaint();
                                            }
                                        }
                                    });
                                });
                        })
                        .response;
                    ui.painter().hline(
                        search_frame.rect.x_range(),
                        search_frame.rect.bottom() - 0.5,
                        Stroke::new(1.0, tokens.rule),
                    );

                    // Filtered list of entries
                    let entries = filter_glossary(&state.query);
                    let list_h = ui.available_height().max(80.0);
                    ui.spacing_mut().scroll.floating = true;
                    ScrollArea::vertical()
                        .id_salt("glossary_drawer_scroll")
                        .max_height(list_h)
                        .auto_shrink([false, false])
                        .show(ui, |ui| {
                            egui::Frame::new()
                                .inner_margin(Margin::symmetric(16, 8))
                                .show(ui, |ui| {
                                    ui.set_width(ui.available_width());
                                    if entries.is_empty() {
                                        ui.add_space(10.0);
                                        ui.add(
                                            egui::Label::new(
                                                egui::RichText::new(format!(
                                                    "No glossary terms match “{}”.",
                                                    state.query
                                                ))
                                                .font(FontId::proportional(tokens.text_xs))
                                                .color(tokens.ink_3),
                                            )
                                            .wrap(),
                                        );
                                    } else {
                                        for (idx, entry) in entries.iter().enumerate() {
                                            if idx > 0 {
                                                let r = ui.available_rect_before_wrap();
                                                ui.painter().hline(
                                                    r.x_range(),
                                                    r.top(),
                                                    Stroke::new(1.0, tokens.rule),
                                                );
                                            }
                                            ui.add_space(10.0);
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(entry.term)
                                                        .font(semibold_font(tokens.text_sm))
                                                        .color(tokens.ink),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(3.0);
                                            ui.add(
                                                egui::Label::new(
                                                    egui::RichText::new(entry.definition)
                                                        .font(FontId::proportional(tokens.text_xs))
                                                        .color(tokens.ink_2),
                                                )
                                                .wrap(),
                                            );
                                            ui.add_space(10.0);
                                        }
                                    }
                                });
                        });
                },
            );
        });

    if closed {
        state.focus_initialized = false;
        ctx.request_repaint();
    } else {
        apply_tab_trap(
            &ctx,
            &focusable,
            initial_focus,
            &mut state.focus_initialized,
            tab_dir,
        );
    }

    closed
}

fn render_backdrop(
    ctx: &egui::Context,
    tokens: &ThemeTokens,
    id_salt: &str,
    viewport: Rect,
) -> bool {
    let mut clicked = false;
    Area::new(Id::unique(id_salt))
        .order(Order::Middle)
        .fixed_pos(viewport.min)
        .show(ctx, |ui| {
            let (rect, resp) = ui.allocate_exact_size(viewport.size(), Sense::click());
            ui.painter()
                .rect_filled(rect, CornerRadius::ZERO, tokens.backdrop);
            if resp.clicked() {
                clicked = true;
            }
        });
    clicked
}

fn modal_frame(tokens: &ThemeTokens, _width: f32) -> egui::Frame {
    egui::Frame::new()
        .fill(tokens.paper_elevated)
        .stroke(Stroke::new(1.0, tokens.rule_strong))
        .corner_radius(CornerRadius::same(tokens.radius_lg as u8))
        .shadow(egui::Shadow {
            offset: [0, 8],
            blur: 24,
            spread: 0,
            color: egui::Color32::from_rgba_unmultiplied(
                0,
                0,
                0,
                if tokens.dark { 140 } else { 42 },
            ),
        })
}

fn render_modal_header(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    title: &str,
    close_label: &str,
) -> Response {
    let mut close_resp = None;
    let hdr = egui::Frame::new()
        .inner_margin(Margin::symmetric(16, 12))
        .show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                ui.label(
                    egui::RichText::new(title)
                        .font(semibold_font(tokens.text_md))
                        .color(tokens.ink),
                );
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), Sense::click());
                    if ui.is_rect_visible(rect) {
                        if resp.hovered() {
                            ui.painter().rect_filled(
                                rect,
                                CornerRadius::same(tokens.radius_sm as u8),
                                tokens.paper_hover,
                            );
                        }
                        if resp.has_focus() {
                            ui.painter().rect_stroke(
                                rect,
                                CornerRadius::same(tokens.radius_sm as u8),
                                Stroke::new(2.0, tokens.focus),
                                StrokeKind::Inside,
                            );
                        }
                        draw_icon(
                            ui.painter(),
                            Rect::from_center_size(rect.center(), Vec2::splat(15.0)),
                            IconName::Close,
                            if resp.hovered() {
                                tokens.ink
                            } else {
                                tokens.ink_2
                            },
                        );
                    }
                    let resp = resp.on_hover_text(close_label);
                    annotate_named_button(&resp, close_label);
                    close_resp = Some(resp);
                });
            });
        })
        .response;
    ui.painter().hline(
        hdr.rect.x_range(),
        hdr.rect.bottom() - 0.5,
        Stroke::new(1.0, tokens.rule),
    );
    close_resp.expect("close button rendered")
}

fn render_footer_sep(ui: &mut egui::Ui, tokens: &ThemeTokens) -> Rect {
    let rect = ui.available_rect_before_wrap();
    ui.painter().hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(1.0, tokens.rule),
    );
    rect
}

fn render_setting_row(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    label: &str,
    desc: &str,
    control: impl FnOnce(&mut egui::Ui) -> Id,
) -> Id {
    let mut ctrl_id = Id::unique(("setting_row", label));
    ui.horizontal(|ui| {
        let ctrl_reserve = 172.0;
        let text_w = (ui.available_width() - ctrl_reserve).max(120.0);
        ui.allocate_ui_with_layout(Vec2::new(text_w, 0.0), Layout::top_down(Align::Min), |ui| {
            ui.spacing_mut().item_spacing.y = 2.0;
            ui.label(
                egui::RichText::new(label)
                    .font(semibold_font(tokens.text_sm))
                    .color(tokens.ink),
            );
            ui.add(
                egui::Label::new(
                    egui::RichText::new(desc)
                        .font(FontId::proportional(tokens.text_xs))
                        .color(tokens.ink_3),
                )
                .wrap(),
            );
        });
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ctrl_id = control(ui);
        });
    });
    ctrl_id
}

fn render_checkbox_setting_row(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    label: &str,
    desc: &str,
    checked: &mut bool,
) -> Id {
    let mut cb_id = Id::unique(("setting_cb", label));
    ui.horizontal(|ui| {
        let text_w = (ui.available_width() - 40.0).max(120.0);
        let text_resp = ui
            .allocate_ui_with_layout(Vec2::new(text_w, 0.0), Layout::top_down(Align::Min), |ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                ui.label(
                    egui::RichText::new(label)
                        .font(semibold_font(tokens.text_sm))
                        .color(tokens.ink),
                );
                ui.add(
                    egui::Label::new(
                        egui::RichText::new(desc)
                            .font(FontId::proportional(tokens.text_xs))
                            .color(tokens.ink_3),
                    )
                    .wrap(),
                );
            })
            .response
            .interact(Sense::click());
        if text_resp.clicked() {
            *checked = !*checked;
        }
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            let cb_resp = ui.checkbox(checked, "");
            ui.ctx().accesskit_node_builder(cb_resp.id, |node| {
                node.set_label(label);
            });
            cb_id = cb_resp.id;
        });
    });
    cb_id
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BtnVariant {
    Primary,
    Secondary,
    Ghost,
}

fn draw_text_btn(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    label: &str,
    variant: BtnVariant,
) -> Response {
    let font = semibold_font(tokens.text_xs);
    let galley = ui
        .painter()
        .layout_no_wrap(label.to_string(), font, tokens.ink);
    let size = Vec2::new((galley.size().x + 22.0).ceil(), 28.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    if ui.is_rect_visible(rect) {
        let hovered = resp.hovered();
        let (bg, border, fg) = match variant {
            BtnVariant::Primary => (
                if hovered {
                    tokens.signal_hover
                } else {
                    tokens.signal
                },
                egui::Color32::TRANSPARENT,
                tokens.ink_inverted,
            ),
            BtnVariant::Secondary => (
                if hovered {
                    tokens.paper_hover
                } else {
                    tokens.paper_3
                },
                if hovered {
                    tokens.rule_strong
                } else {
                    tokens.rule
                },
                tokens.ink,
            ),
            BtnVariant::Ghost => (
                if hovered {
                    tokens.paper_hover
                } else {
                    egui::Color32::TRANSPARENT
                },
                egui::Color32::TRANSPARENT,
                if hovered { tokens.ink } else { tokens.ink_2 },
            ),
        };
        let radius = CornerRadius::same(tokens.radius_sm as u8);
        ui.painter().rect(
            rect,
            radius,
            bg,
            Stroke::new(1.0, border),
            StrokeKind::Inside,
        );
        if resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Inside,
            );
        }
        ui.painter()
            .galley(rect.center() - galley.size() * 0.5, galley, fg);
    }
    resp
}

fn draw_small_btn(ui: &mut egui::Ui, tokens: &ThemeTokens, label: &str, enabled: bool) -> Response {
    let sense = if enabled {
        Sense::click()
    } else {
        Sense::hover()
    };
    let (rect, resp) = ui.allocate_exact_size(Vec2::splat(26.0), sense);
    if ui.is_rect_visible(rect) {
        let hovered = enabled && resp.hovered();
        let radius = CornerRadius::same(tokens.radius_sm as u8);
        ui.painter().rect(
            rect,
            radius,
            if hovered {
                tokens.paper_hover
            } else {
                tokens.paper_3
            },
            Stroke::new(1.0, tokens.rule),
            StrokeKind::Inside,
        );
        if enabled && resp.has_focus() {
            ui.painter().rect_stroke(
                rect,
                radius,
                Stroke::new(2.0, tokens.focus),
                StrokeKind::Inside,
            );
        }
        let fg = if enabled { tokens.ink } else { tokens.ink_3 };
        let g = ui
            .painter()
            .layout_no_wrap(label.to_string(), bold_font(tokens.text_sm), fg);
        ui.painter().galley(rect.center() - g.size() * 0.5, g, fg);
    }
    resp
}

fn draw_kbd_chip(ui: &mut egui::Ui, tokens: &ThemeTokens, key: &str) {
    let font = FontId::monospace(10.5);
    let g = ui
        .painter()
        .layout_no_wrap(key.to_string(), font, tokens.ink_2);
    let size = Vec2::new((g.size().x + 10.0).ceil(), 20.0);
    let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
    if ui.is_rect_visible(rect) {
        ui.painter().rect(
            rect,
            CornerRadius::same(tokens.radius_xs as u8),
            tokens.paper_3,
            Stroke::new(1.0, tokens.rule_strong),
            StrokeKind::Inside,
        );
        ui.painter()
            .galley(rect.center() - g.size() * 0.5, g, tokens.ink_2);
    }
}

fn take_tab_dir(ctx: &egui::Context, initialized: bool) -> Option<isize> {
    if !initialized || ctx.any_popup_open() {
        return None;
    }
    let dir = ctx.input_mut(|i| {
        let idx = i.events.iter().position(|ev| {
            matches!(
                ev,
                egui::Event::Key {
                    key: Key::Tab,
                    pressed: true,
                    modifiers,
                    ..
                } if !modifiers.ctrl && !modifiers.alt && !modifiers.command
            )
        });
        idx.and_then(|idx| match i.events.remove(idx) {
            egui::Event::Key { modifiers, .. } => {
                Some(if modifiers.shift { -1isize } else { 1isize })
            }
            _ => None,
        })
    });
    if dir.is_some() {
        // Prevent egui's begin_pass FocusDirection from double-stepping alongside our trap ring.
        ctx.memory_mut(|m| m.move_focus(egui::FocusDirection::None));
    }
    dir
}

fn apply_tab_trap(
    ctx: &egui::Context,
    focusable: &[Id],
    initial_focus: Option<Id>,
    initialized: &mut bool,
    tab_dir: Option<isize>,
) {
    if focusable.is_empty() || ctx.any_popup_open() {
        return;
    }
    if !*initialized {
        *initialized = true;
        if let Some(id) = initial_focus.or_else(|| focusable.first().copied()) {
            ctx.memory_mut(|m| m.request_focus(id));
        }
        return;
    }

    let current = ctx.memory(|m| m.focused());
    if let Some(dir) = tab_dir {
        let len = focusable.len() as isize;
        let cur_idx = current
            .and_then(|fid| focusable.iter().position(|&id| id == fid))
            .map(|i| i as isize);
        let next_idx = match cur_idx {
            Some(i) => (i + dir).rem_euclid(len) as usize,
            None if dir > 0 => 0,
            None => (len - 1) as usize,
        };
        let next_id = focusable[next_idx];
        ctx.memory_mut(|m| m.request_focus(next_id));
        ctx.request_repaint();
    } else if current.is_none_or(|fid| !focusable.contains(&fid)) {
        let target = focusable[0];
        ctx.memory_mut(|m| m.request_focus(target));
        ctx.request_repaint();
    }
}

fn theme_label(theme: ThemeSetting) -> &'static str {
    match theme {
        ThemeSetting::Dark => "Dark",
        ThemeSetting::Light => "Light",
        ThemeSetting::System => "Follow Windows",
    }
}

fn density_label(density: DensitySetting) -> &'static str {
    match density {
        DensitySetting::Compact => "Compact (28 px)",
        DensitySetting::Comfortable => "Comfortable (36 px)",
    }
}

fn format_settings_interval(interval_ms: Option<u32>) -> String {
    let Some(ms) = interval_ms else {
        return "Paused".to_string();
    };
    if let Some(&(_, label)) = INTERVAL_PRESETS_MS.iter().find(|&&(p, _)| p == ms) {
        return label.to_string();
    }
    if ms.is_multiple_of(1_000) {
        format!("{} seconds", ms / 1_000)
    } else {
        let secs = ms as f64 / 1_000.0;
        let trimmed = format!("{secs:.1}");
        format!("{} seconds", trimmed.trim_end_matches(".0"))
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::sync::Arc;
    use std::sync::atomic::{AtomicU64, Ordering};
    use std::time::{Duration, Instant};

    use processlens_core::{AppSettings, DensitySetting, ThemeSetting};

    use crate::CliArgs;
    use crate::app::ProcessLensApp;
    use crate::demo_mock::DemoMockInspector;
    use crate::persistence::{load_from_path, save_to_path};
    use crate::theme::tokens_for;
    use crate::views::overlays::{
        SettingsModalAction, SettingsTransaction, render_settings_modal,
        validate_ancestor_depth_text,
    };

    fn unique_settings_path(tag: &str) -> std::path::PathBuf {
        static NEXT: AtomicU64 = AtomicU64::new(1);
        let id = NEXT.fetch_add(1, Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!(
            "processlens_task12_{tag}_{}_{id}",
            std::process::id()
        ));
        let _ = fs::remove_dir_all(&dir);
        fs::create_dir_all(&dir).expect("create test dir");
        dir.join("settings.json")
    }

    #[test]
    fn settings_cancel_restores_visual_preview_and_save_applies_live() {
        let path = unique_settings_path("tx");
        let initial = AppSettings {
            theme: ThemeSetting::Dark,
            density: DensitySetting::Compact,
            reduce_motion: false,
            refresh_interval_ms: Some(1_000),
            start_paused: false,
            ancestor_depth: 5,
            show_exited_children: true,
            hide_sensitive_values: false,
            ..AppSettings::default()
        };
        save_to_path(&path, &initial).expect("seed settings");
        let disk_before = fs::read_to_string(&path).expect("read seed");

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            initial.clone(),
            path.clone(),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.0),
                ..Default::default()
            },
            |ui| app.render_ui(ui),
        );
        out.textures_delta.clear();

        // 1. Open Settings, change visual preview fields, verify live preview without disk write.
        app.open_settings(&ctx);
        app.preview_settings_visual(
            &ctx,
            ThemeSetting::Light,
            DensitySetting::Comfortable,
            true,
            true,
        );
        assert_eq!(app.settings().theme, ThemeSetting::Light);
        assert_eq!(app.settings().density, DensitySetting::Comfortable);
        assert!(app.settings().reduce_motion);
        assert!(app.settings().hide_sensitive_values);
        assert_eq!(
            fs::read_to_string(&path).expect("read during preview"),
            disk_before,
            "live visual preview must not write to disk before Save"
        );

        // 2. Cancel restores baseline cleanly with zero disk write.
        app.cancel_settings(&ctx);
        assert_eq!(app.settings(), &initial);
        assert_eq!(
            fs::read_to_string(&path).expect("read after cancel"),
            disk_before,
            "Cancel must not touch disk"
        );

        // 3. Open an active roadmap and mark a child exited so Save verifies live depth + exited-child visibility.
        let code_rec = app.find_record_by_name("Code.exe").expect("Code.exe");
        app.open_roadmap_for_test(&ctx, code_rec);
        for step in 0..40 {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(step as f64 * 0.05),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            o.textures_delta.clear();
            if app.has_roadmap_model() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.has_roadmap_model());
        assert!(!app.is_paused());
        assert!(app.simulate_first_child_exited_for_test(1_700_000_020_000));
        assert!(
            app.roadmap_has_exited_children(),
            "exited child must remain visible when show_exited_children=true"
        );

        // 4. Open Settings, modify runtime + next-launch fields, and Save.
        app.open_settings(&ctx);
        app.edit_settings_draft(|d| {
            d.refresh_interval_ms = Some(2_000);
            d.ancestor_depth = 8;
            d.show_exited_children = false;
            d.start_paused = true;
        });
        assert!(app.save_settings(&ctx).is_ok());

        let persisted = load_from_path(&path);
        assert_eq!(persisted.refresh_interval_ms, Some(2_000));
        assert_eq!(persisted.ancestor_depth, 8);
        assert!(!persisted.show_exited_children);
        assert!(persisted.start_paused);
        assert_eq!(app.active_interval_ms(), Some(2_000));
        assert!(
            !app.is_paused(),
            "start_paused must only affect next launch, not pause running session"
        );
        assert_eq!(app.effective_roadmap_depth(), 8);
        assert!(
            !app.roadmap_has_exited_children(),
            "Save with show_exited_children=false must immediately prune exited children"
        );

        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn settings_reset_stages_defaults_until_save_and_cancel_restores_original() {
        let path = unique_settings_path("reset_tx");
        let initial = AppSettings {
            theme: ThemeSetting::Light,
            density: DensitySetting::Comfortable,
            reduce_motion: true,
            refresh_interval_ms: Some(2_000),
            start_paused: true,
            ancestor_depth: 8,
            show_exited_children: false,
            hide_sensitive_values: true,
            ..AppSettings::default()
        };
        save_to_path(&path, &initial).expect("seed non-default settings");
        let disk_before = fs::read_to_string(&path).expect("read seed");

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            initial.clone(),
            path.clone(),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        // 1. Open Settings and click Reset defaults -> stages defaults in draft, previews visuals, leaves disk untouched.
        app.open_settings(&ctx);
        app.reset_settings_defaults_for_test(&ctx);
        let defaults = AppSettings::default();
        assert_eq!(app.settings().theme, defaults.theme);
        assert_eq!(app.settings().density, defaults.density);
        assert_eq!(app.settings().reduce_motion, defaults.reduce_motion);
        assert_eq!(
            app.settings().hide_sensitive_values,
            defaults.hide_sensitive_values
        );
        // Non-preview runtime settings remain at baseline until Save.
        assert_eq!(
            app.settings().refresh_interval_ms,
            initial.refresh_interval_ms
        );
        assert_eq!(app.settings().ancestor_depth, initial.ancestor_depth);
        assert_eq!(
            app.settings().show_exited_children,
            initial.show_exited_children
        );
        assert_eq!(app.settings().start_paused, initial.start_paused);
        assert_eq!(
            fs::read_to_string(&path).expect("read after reset"),
            disk_before,
            "Reset defaults must not delete or modify settings.json before Save"
        );

        // 2. Cancel restores original baseline and leaves disk file untouched.
        app.cancel_settings(&ctx);
        assert_eq!(app.settings(), &initial);
        assert_eq!(
            fs::read_to_string(&path).expect("read after cancel"),
            disk_before,
            "Cancel after Reset must keep original settings.json intact"
        );

        // 3. Reopen, Reset defaults, then Save -> persists defaults to disk and applies live.
        app.open_settings(&ctx);
        app.reset_settings_defaults_for_test(&ctx);
        assert!(app.save_settings(&ctx).is_ok());
        assert_eq!(app.settings(), &defaults);
        assert_eq!(load_from_path(&path), defaults);
        assert_eq!(app.active_interval_ms(), defaults.refresh_interval_ms);

        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn shortcuts_modal_documents_context_menu_and_glossary_filters_entries() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = crate::theme::tokens_for(true);
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));

        let mut init = false;
        let mut full_text = String::new();
        for frame in 0..2 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                },
                |ui| {
                    assert!(!super::render_shortcuts_modal(ui, &tokens, &mut init));
                },
            );
            out.textures_delta.clear();
            full_text = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
        assert!(
            full_text.contains("Shift+F10"),
            "expected Shift+F10 in shortcuts modal text, got: {full_text}"
        );
        assert!(
            full_text.contains("ContextMenu"),
            "expected ContextMenu in shortcuts modal text, got: {full_text}"
        );

        let mut gs = super::GlossaryDrawerState {
            query: "svchost".to_string(),
            focus_initialized: false,
        };
        let mut gtext = String::new();
        for frame in 0..2 {
            let mut gout = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                },
                |ui| {
                    assert!(!super::render_glossary_drawer(ui, &tokens, &mut gs));
                },
            );
            gout.textures_delta.clear();
            gtext = gout
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => Some(t.galley.job.text.as_str()),
                    _ => None,
                })
                .collect::<Vec<_>>()
                .join(" ");
        }
        assert!(
            gtext.contains("Shared service host (svchost)"),
            "expected svchost entry in glossary text, got: {gtext}"
        );
        assert!(!gtext.contains("Catalog signature"));
    }

    #[test]
    fn shortcuts_modal_renders_cleanly_at_min_window_1024x640() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = crate::theme::tokens_for(true);
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1024.0, 640.0));

        let mut init = false;
        let mut text_items: Vec<(String, egui::Rect)> = Vec::new();
        for frame in 0..2 {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                },
                |ui| {
                    assert!(!super::render_shortcuts_modal(ui, &tokens, &mut init));
                },
            );
            out.textures_delta.clear();
            text_items = out
                .shapes
                .iter()
                .filter_map(|s| match &s.shape {
                    egui::Shape::Text(t) => {
                        Some((t.galley.job.text.clone(), t.visual_bounding_rect()))
                    }
                    _ => None,
                })
                .collect();
        }

        let joined = text_items
            .iter()
            .map(|(t, _)| t.as_str())
            .collect::<Vec<_>>()
            .join(" ");
        assert!(joined.contains("Up"), "missing Up: {joined}");
        assert!(joined.contains("Down"), "missing Down: {joined}");
        assert!(joined.contains("+"), "missing + separator: {joined}");
        assert!(joined.contains("Enter"), "missing Enter: {joined}");
        assert!(
            !joined.contains("Down or Up") && !joined.contains("Enter or Down"),
            "search row must not use 'or' separators: {joined}"
        );

        // Verify description and key chips on the Inspector-tab row do not overlap and stay inside 1024x640.
        let tab_desc = text_items
            .iter()
            .find(|(t, _)| t.contains("Switch tabs when an Inspector tab is focused"))
            .expect("tab switching row description");
        let left_chip = text_items
            .iter()
            .find(|(t, _)| t == "Left")
            .expect("Left chip");
        assert!(
            tab_desc.1.right() <= left_chip.1.left(),
            "description {:?} overlapped Left chip {:?}",
            tab_desc.1,
            left_chip.1
        );
        for (txt, rect) in &text_items {
            assert!(
                rect.left() >= -1.0
                    && rect.top() >= -1.0
                    && rect.right() <= 1025.0
                    && rect.bottom() <= 641.0,
                "text '{txt}' rect {rect:?} escaped 1024x640 viewport"
            );
        }
    }

    #[test]
    fn shortcuts_and_settings_modals_stay_within_high_dpi_960x520_viewport() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = crate::theme::tokens_for(true);
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(960.0, 520.0));

        // Shortcuts modal at 960x520 (1080p @ 200% DPI logical work area).
        let mut init = false;
        let mut out_sc = egui::FullOutput::default();
        for frame in 0..2 {
            out_sc = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                },
                |ui| {
                    assert!(!super::render_shortcuts_modal(ui, &tokens, &mut init));
                },
            );
            out_sc.textures_delta.clear();
        }
        assert!(
            out_sc.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text.contains("Done"))
            ),
            "shortcuts Done button must remain visible at 960x520"
        );
        for s in &out_sc.shapes {
            if let egui::Shape::Text(t) = &s.shape {
                let r = t.visual_bounding_rect();
                assert!(
                    r.left() >= -1.0
                        && r.top() >= -1.0
                        && r.right() <= 961.0
                        && r.bottom() <= 521.0,
                    "shortcuts text '{}' rect {r:?} escaped 960x520",
                    t.galley.job.text
                );
            }
        }

        // Settings modal at 960x520.
        let mut tx = super::SettingsTransaction::begin(&AppSettings::default());
        let mut out_set = egui::FullOutput::default();
        for frame in 0..2 {
            out_set = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(frame as f64 * 0.05),
                    ..Default::default()
                },
                |ui| {
                    assert_eq!(
                        super::render_settings_modal(ui, &tokens, &mut tx),
                        super::SettingsModalAction::None
                    );
                },
            );
            out_set.textures_delta.clear();
        }
        assert!(
            out_set.shapes.iter().any(
                |s| matches!(&s.shape, egui::Shape::Text(t) if t.galley.job.text.contains("Save"))
            ),
            "settings Save button must remain visible at 960x520"
        );
        for s in &out_set.shapes {
            if let egui::Shape::Text(t) = &s.shape
                && !t.galley.job.text.is_empty()
            {
                let r = t.visual_bounding_rect();
                assert!(
                    r.left() >= -1.0
                        && r.top() >= -1.0
                        && r.right() <= 961.0
                        && r.bottom() <= 521.0,
                    "settings text '{}' rect {r:?} escaped 960x520",
                    t.galley.job.text
                );
            }
        }
    }

    #[test]
    fn settings_tab_trap_skips_disabled_depth_buttons() {
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        let tokens = crate::theme::tokens_for(true);

        for (depth, forbidden_label, expected_label) in [
            (
                3_usize,
                "Decrease ancestor depth",
                "Increase ancestor depth",
            ),
            (
                10_usize,
                "Increase ancestor depth",
                "Decrease ancestor depth",
            ),
        ] {
            let ctx = egui::Context::default();
            ctx.enable_accesskit();
            let mut tx = super::SettingsTransaction::begin(&AppSettings {
                ancestor_depth: depth,
                ..AppSettings::default()
            });
            let mut visited_labels = Vec::new();
            let mut t = 0.0_f64;

            // Initial settle so focus_initialized seeds Close settings.
            for _ in 0..2 {
                t += 0.05;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(t),
                        ..Default::default()
                    },
                    |ui| {
                        assert_eq!(
                            super::render_settings_modal(ui, &tokens, &mut tx),
                            super::SettingsModalAction::None
                        );
                    },
                );
                out.textures_delta.clear();
            }

            // Tab around the entire SettingsModal ring and inspect AccessKit focus labels.
            let mut label_by_id = std::collections::HashMap::new();
            for _ in 0..16 {
                t += 0.05;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(t),
                        events: vec![egui::Event::Key {
                            key: egui::Key::Tab,
                            physical_key: Some(egui::Key::Tab),
                            pressed: true,
                            repeat: false,
                            modifiers: egui::Modifiers::NONE,
                        }],
                        ..Default::default()
                    },
                    |ui| {
                        assert_eq!(
                            super::render_settings_modal(ui, &tokens, &mut tx),
                            super::SettingsModalAction::None
                        );
                    },
                );
                out.textures_delta.clear();
                let update = out
                    .platform_output
                    .accesskit_update
                    .as_ref()
                    .expect("accesskit update");
                for (id, node) in &update.nodes {
                    if let Some(lbl) = node.label() {
                        label_by_id.insert(*id, lbl.to_string());
                    }
                }
                let focus_id = update.focus;
                let lbl = label_by_id
                    .get(&focus_id)
                    .cloned()
                    .unwrap_or_else(|| format!("<unknown:{focus_id:?}>"));
                assert!(
                    ctx.memory(|m| m.focused()).is_some(),
                    "focus must never become None while tabbing SettingsModal at depth={depth}"
                );
                visited_labels.push(lbl);
            }

            assert!(
                !visited_labels.iter().any(|l| l == forbidden_label),
                "disabled button {forbidden_label:?} must be skipped at depth={depth}; visited={visited_labels:?}"
            );
            assert!(
                visited_labels.iter().any(|l| l == expected_label),
                "enabled button {expected_label:?} should be reachable at depth={depth}; visited={visited_labels:?}"
            );
            assert!(
                visited_labels.iter().any(|l| l == "Default ancestor depth"),
                "depth TextEdit should be reachable at depth={depth}; visited={visited_labels:?}"
            );
        }
    }

    #[test]
    fn historical_roadmap_ignores_show_exited_children_reenable() {
        let path = unique_settings_path("hist_show_exited");
        let initial = AppSettings {
            start_paused: true,
            show_exited_children: false,
            ..AppSettings::default()
        };
        save_to_path(&path, &initial).expect("seed settings");

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut app = ProcessLensApp::new_with_wake(
            Arc::new(DemoMockInspector::with_now_ms(1_700_000_000_000)),
            false,
            None,
            Instant::now(),
            initial,
            path.clone(),
            CliArgs::default(),
            ctx.clone(),
            Arc::new(|| {}),
        );

        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        let code_rec = app.find_record_by_name("Code.exe").expect("Code.exe");
        app.open_roadmap_for_test(&ctx, code_rec);
        for step in 0..40 {
            let mut o = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(step as f64 * 0.05),
                    ..Default::default()
                },
                |ui| app.render_ui(ui),
            );
            o.textures_delta.clear();
            if app.has_roadmap_model() {
                break;
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        assert!(app.has_roadmap_model());
        assert!(app.mark_roadmap_historical_for_test());
        let gen_before = app.pending_roadmap_gen();

        app.open_settings(&ctx);
        app.edit_settings_draft(|d| {
            d.show_exited_children = true;
        });
        assert!(app.save_settings(&ctx).is_ok());
        assert_eq!(
            app.pending_roadmap_gen(),
            gen_before,
            "re-enabling show_exited_children on a Historical roadmap must not dispatch a refetch"
        );
        assert!(
            !app.is_roadmap_loading(),
            "Historical roadmap must not enter loading state on show_exited_children toggle"
        );

        let _ = fs::remove_dir_all(path.parent().expect("parent"));
    }

    #[test]
    fn settings_depth_text_rejects_invalid_and_out_of_range_and_blocks_save() {
        assert_eq!(validate_ancestor_depth_text("3"), Ok(3));
        assert_eq!(validate_ancestor_depth_text(" 10 "), Ok(10));
        assert!(validate_ancestor_depth_text("2").is_err());
        assert!(validate_ancestor_depth_text("11").is_err());
        assert!(validate_ancestor_depth_text("abc").is_err());
        assert!(validate_ancestor_depth_text("").is_err());

        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let screen = egui::Rect::from_min_size(egui::pos2(0.0, 0.0), egui::vec2(1360.0, 880.0));
        let mut tx = SettingsTransaction::begin(&AppSettings::default());
        tx.depth_text = "99".to_string();

        let run = |tx: &mut SettingsTransaction, events: Vec<egui::Event>| {
            let mut action = SettingsModalAction::None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = render_settings_modal(ui, &tokens, tx);
                },
            );
            out.textures_delta.clear();
            let update = out.platform_output.accesskit_update.expect("accesskit");
            (action, update)
        };

        // Warm one frame so Area::anchor(CENTER_CENTER) settles its final AccessKit bounds.
        let _ = run(&mut tx, vec![]);
        let (_, u1) = run(&mut tx, vec![]);
        let save_bounds = u1
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Save"))
            .and_then(|(_, n)| n.bounds())
            .expect("Save button bounds");
        let save_pos = egui::pos2(
            ((save_bounds.x0 + save_bounds.x1) * 0.5) as f32,
            ((save_bounds.y0 + save_bounds.y1) * 0.5) as f32,
        );

        let (save_act, _) = run(
            &mut tx,
            vec![
                egui::Event::PointerMoved(save_pos),
                egui::Event::PointerButton {
                    pos: save_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: save_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert_eq!(save_act, SettingsModalAction::None);
        assert!(
            tx.error
                .as_deref()
                .is_some_and(|e| e.contains("3") && e.contains("10")),
            "expected bounds error, got {:?}",
            tx.error
        );
        assert_eq!(tx.depth_text, "99", "invalid text must remain visible");

        // Re-read `+` bounds after the error banner shifts layout vertically.
        let _ = run(&mut tx, vec![]);
        let (_, u2) = run(&mut tx, vec![]);
        let inc_bounds = u2
            .nodes
            .iter()
            .find(|(_, n)| n.label() == Some("Increase ancestor depth"))
            .and_then(|(_, n)| n.bounds())
            .expect("Increase button bounds");
        let inc_pos = egui::pos2(
            ((inc_bounds.x0 + inc_bounds.x1) * 0.5) as f32,
            ((inc_bounds.y0 + inc_bounds.y1) * 0.5) as f32,
        );
        let _ = run(
            &mut tx,
            vec![
                egui::Event::PointerMoved(inc_pos),
                egui::Event::PointerButton {
                    pos: inc_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos: inc_pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
        );
        assert!(tx.error.is_none());
        assert_eq!(tx.depth_text, tx.draft.ancestor_depth.to_string());
    }
}
