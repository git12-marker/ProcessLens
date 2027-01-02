//! Global keyboard shortcut and 6-level `Escape` precedence router.

use egui::{Context, Id, Key, Modifiers};

use crate::views::top_bar::ActiveView;

const MODAL_OPEN_KEY: &str = "processlens_modal_open";

/// Sets whether a modal dialog or drawer currently blocks background view shortcuts.
pub fn set_modal_open(ctx: &Context, open: bool) {
    ctx.data_mut(|d| d.insert_temp(Id::unique(MODAL_OPEN_KEY), open));
}

/// Returns `true` when a modal dialog or drawer is open and owns keyboard focus.
pub fn is_modal_open(ctx: &Context) -> bool {
    ctx.data(|d| {
        d.get_temp::<bool>(Id::unique(MODAL_OPEN_KEY))
            .unwrap_or(false)
    })
}

/// Snapshot of UI focus and overlay state consulted by [`route_escape`] and [`route_shortcut`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct ShortcutContext {
    pub active_view: ActiveView,
    pub context_menu_open: bool,
    pub why_open: bool,
    pub settings_open: bool,
    pub glossary_open: bool,
    pub shortcuts_open: bool,
    pub search_focused: bool,
    pub text_input_focused: bool,
    pub has_graph_highlight: bool,
    pub can_go_back: bool,
}

impl ShortcutContext {
    /// Returns `true` when any modal dialog or drawer (`Why?`, Settings, Glossary, Shortcuts) is open.
    pub fn any_modal_open(&self) -> bool {
        self.why_open || self.settings_open || self.glossary_open || self.shortcuts_open
    }
}

/// Ordered action returned by [`route_escape`] and [`route_shortcut`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShortcutAction {
    CloseContextMenu,
    CloseWhy,
    CloseSettings,
    CloseGlossary,
    CloseShortcuts,
    BlurSearch,
    ClearGraphHighlight,
    ReturnToExplorer,
    FocusSearch,
    TogglePause,
    OpenRoadmapForSelected,
    OpenWhyForSelected,
    GoBack,
    ToggleShortcuts,
    RecenterSelected,
    ZoomIn,
    ZoomOut,
    FitGraph,
    OpenCardContextMenu,
}

/// Resolves the exact 6-level `Escape` precedence chain:
/// 1. Close graph context menu
/// 2. Close `Why?` modal (restoring focus ID to trigger)
/// 3. Close Settings / Glossary / Shortcuts
/// 4. Blur focused search input
/// 5. Clear graph highlight (selection/hover)
/// 6. Return from Process Graph to Explorer
pub fn route_escape(ctx: &ShortcutContext) -> Option<ShortcutAction> {
    if ctx.context_menu_open {
        Some(ShortcutAction::CloseContextMenu)
    } else if ctx.why_open {
        Some(ShortcutAction::CloseWhy)
    } else if ctx.settings_open {
        Some(ShortcutAction::CloseSettings)
    } else if ctx.glossary_open {
        Some(ShortcutAction::CloseGlossary)
    } else if ctx.shortcuts_open {
        Some(ShortcutAction::CloseShortcuts)
    } else if ctx.search_focused {
        Some(ShortcutAction::BlurSearch)
    } else if ctx.active_view == ActiveView::Roadmap && ctx.has_graph_highlight {
        Some(ShortcutAction::ClearGraphHighlight)
    } else if matches!(
        ctx.active_view,
        ActiveView::Roadmap | ActiveView::Compare | ActiveView::History
    ) {
        Some(ShortcutAction::ReturnToExplorer)
    } else {
        None
    }
}

/// Resolves global and view-level keyboard shortcuts, suppressing them while modals or popups are open.
pub fn route_shortcut(
    ctx: &ShortcutContext,
    key: Key,
    modifiers: Modifiers,
    has_selected_process: bool,
    popup_open: bool,
) -> Option<ShortcutAction> {
    let ctrl = modifiers.ctrl || modifiers.command;

    if key == Key::Escape {
        return (!ctrl && !modifiers.alt && !popup_open)
            .then(|| route_escape(ctx))
            .flatten();
    }

    if ctx.any_modal_open() || popup_open {
        return None;
    }

    // Ctrl/Alt global navigation shortcuts remain active even when a text input is focused.
    if ctrl && !modifiers.alt {
        return match key {
            Key::F => Some(ShortcutAction::FocusSearch),
            Key::R => Some(ShortcutAction::TogglePause),
            Key::Enter if ctx.active_view == ActiveView::Explorer && has_selected_process => {
                Some(ShortcutAction::OpenRoadmapForSelected)
            }
            _ => None,
        };
    }

    if modifiers.alt && !ctrl {
        return match key {
            Key::ArrowLeft if ctx.active_view == ActiveView::Roadmap && ctx.can_go_back => {
                Some(ShortcutAction::GoBack)
            }
            _ => None,
        };
    }

    if ctx.text_input_focused {
        return None;
    }

    match key {
        Key::Slash if !modifiers.shift => Some(ShortcutAction::FocusSearch),
        Key::Questionmark => Some(ShortcutAction::ToggleShortcuts),
        Key::Slash if modifiers.shift => Some(ShortcutAction::ToggleShortcuts),
        Key::W if ctx.active_view == ActiveView::Roadmap => {
            Some(ShortcutAction::OpenWhyForSelected)
        }
        Key::Backspace if ctx.active_view == ActiveView::Roadmap && ctx.can_go_back => {
            Some(ShortcutAction::GoBack)
        }
        Key::R if ctx.active_view == ActiveView::Roadmap => Some(ShortcutAction::RecenterSelected),
        Key::Plus | Key::Equals if ctx.active_view == ActiveView::Roadmap => {
            Some(ShortcutAction::ZoomIn)
        }
        Key::Minus if ctx.active_view == ActiveView::Roadmap => Some(ShortcutAction::ZoomOut),
        Key::Num0 if ctx.active_view == ActiveView::Roadmap => Some(ShortcutAction::FitGraph),
        Key::Menu if ctx.active_view == ActiveView::Roadmap => {
            Some(ShortcutAction::OpenCardContextMenu)
        }
        Key::F10 if modifiers.shift && ctx.active_view == ActiveView::Roadmap => {
            Some(ShortcutAction::OpenCardContextMenu)
        }
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escape_precedence_six_levels_including_search_blur() {
        let mut sc = ShortcutContext {
            active_view: ActiveView::Roadmap,
            context_menu_open: true,
            why_open: true,
            settings_open: true,
            glossary_open: true,
            shortcuts_open: true,
            search_focused: true,
            text_input_focused: true,
            has_graph_highlight: true,
            can_go_back: true,
        };

        // Level 1: close graph context menu
        assert_eq!(route_escape(&sc), Some(ShortcutAction::CloseContextMenu));
        sc.context_menu_open = false;

        // Level 2: close Why? modal
        assert_eq!(route_escape(&sc), Some(ShortcutAction::CloseWhy));
        sc.why_open = false;

        // Level 3: close Settings / Glossary / Shortcuts
        assert_eq!(route_escape(&sc), Some(ShortcutAction::CloseSettings));
        sc.settings_open = false;
        assert_eq!(route_escape(&sc), Some(ShortcutAction::CloseGlossary));
        sc.glossary_open = false;
        assert_eq!(route_escape(&sc), Some(ShortcutAction::CloseShortcuts));
        sc.shortcuts_open = false;

        // Level 4: blur focused search input
        assert_eq!(route_escape(&sc), Some(ShortcutAction::BlurSearch));
        sc.search_focused = false;
        sc.text_input_focused = false;

        // Level 5: clear graph highlight (selection/hover)
        assert_eq!(route_escape(&sc), Some(ShortcutAction::ClearGraphHighlight));
        sc.has_graph_highlight = false;

        // Level 6: return from Process Graph to Explorer
        assert_eq!(route_escape(&sc), Some(ShortcutAction::ReturnToExplorer));

        // Explorer with no overlay and unfocused search consumes nothing.
        sc.active_view = ActiveView::Explorer;
        assert_eq!(route_escape(&sc), None);

        // Explorer with focused search still blurs search at level 4.
        sc.search_focused = true;
        sc.text_input_focused = true;
        assert_eq!(route_escape(&sc), Some(ShortcutAction::BlurSearch));
    }

    #[test]
    fn modal_open_suppresses_global_view_shortcuts() {
        let base_cases = [
            ShortcutContext {
                active_view: ActiveView::Roadmap,
                why_open: true,
                can_go_back: true,
                ..Default::default()
            },
            ShortcutContext {
                active_view: ActiveView::Roadmap,
                settings_open: true,
                can_go_back: true,
                ..Default::default()
            },
            ShortcutContext {
                active_view: ActiveView::Roadmap,
                glossary_open: true,
                can_go_back: true,
                ..Default::default()
            },
            ShortcutContext {
                active_view: ActiveView::Roadmap,
                shortcuts_open: true,
                can_go_back: true,
                ..Default::default()
            },
        ];

        let ctrl = Modifiers {
            ctrl: true,
            command: true,
            ..Default::default()
        };
        let alt = Modifiers {
            alt: true,
            ..Default::default()
        };
        let shift = Modifiers {
            shift: true,
            ..Default::default()
        };
        let blocked = [
            (Key::Slash, Modifiers::NONE),
            (Key::F, ctrl),
            (Key::Enter, ctrl),
            (Key::ArrowLeft, alt),
            (Key::Slash, shift),
            (Key::Questionmark, Modifiers::NONE),
            (Key::W, Modifiers::NONE),
            (Key::R, Modifiers::NONE),
            (Key::R, ctrl),
            (Key::Plus, Modifiers::NONE),
            (Key::Equals, Modifiers::NONE),
            (Key::Minus, Modifiers::NONE),
            (Key::Num0, Modifiers::NONE),
            (Key::Backspace, Modifiers::NONE),
            (Key::F10, shift),
            (Key::Menu, Modifiers::NONE),
        ];

        for ctx in &base_cases {
            for &(key, mods) in &blocked {
                assert_eq!(
                    route_shortcut(ctx, key, mods, true, false),
                    None,
                    "expected {key:?} ({mods:?}) suppressed when modal open: {ctx:?}"
                );
            }
        }

        // With no modal open, `?` (Shift+Slash) opens ShortcutsModal while `/` focuses search,
        // and popup_open suppresses `/` and other shortcuts.
        let clean = ShortcutContext {
            active_view: ActiveView::Roadmap,
            can_go_back: true,
            ..Default::default()
        };
        assert_eq!(
            route_shortcut(&clean, Key::Slash, Modifiers::NONE, true, false),
            Some(ShortcutAction::FocusSearch)
        );
        assert_eq!(
            route_shortcut(&clean, Key::Slash, shift, true, false),
            Some(ShortcutAction::ToggleShortcuts)
        );
        assert_eq!(
            route_shortcut(&clean, Key::Questionmark, Modifiers::NONE, true, false),
            Some(ShortcutAction::ToggleShortcuts)
        );
        assert_eq!(
            route_shortcut(&clean, Key::Slash, Modifiers::NONE, true, true),
            None
        );
        assert_eq!(
            route_shortcut(&clean, Key::W, Modifiers::NONE, true, false),
            Some(ShortcutAction::OpenWhyForSelected)
        );
        assert_eq!(
            route_shortcut(&clean, Key::R, Modifiers::NONE, true, false),
            Some(ShortcutAction::RecenterSelected)
        );
        assert_eq!(
            route_shortcut(&clean, Key::Plus, Modifiers::NONE, true, false),
            Some(ShortcutAction::ZoomIn)
        );
        assert_eq!(
            route_shortcut(&clean, Key::Minus, Modifiers::NONE, true, false),
            Some(ShortcutAction::ZoomOut)
        );
        assert_eq!(
            route_shortcut(&clean, Key::Num0, Modifiers::NONE, true, false),
            Some(ShortcutAction::FitGraph)
        );
        assert_eq!(
            route_shortcut(&clean, Key::ArrowLeft, alt, true, false),
            Some(ShortcutAction::GoBack)
        );
        assert_eq!(route_shortcut(&clean, Key::Enter, ctrl, true, false), None);
        let explorer_clean = ShortcutContext {
            active_view: ActiveView::Explorer,
            ..Default::default()
        };
        assert_eq!(
            route_shortcut(&explorer_clean, Key::Enter, ctrl, true, false),
            Some(ShortcutAction::OpenRoadmapForSelected)
        );
        assert_eq!(
            route_shortcut(&clean, Key::F, ctrl, true, false),
            Some(ShortcutAction::FocusSearch)
        );
        assert_eq!(
            route_shortcut(&clean, Key::F10, shift, true, false),
            Some(ShortcutAction::OpenCardContextMenu)
        );
        assert_eq!(
            route_shortcut(&clean, Key::Menu, Modifiers::NONE, true, false),
            Some(ShortcutAction::OpenCardContextMenu)
        );

        // Single-char shortcuts stay suppressed while typing in a text input,
        // while Ctrl/Alt global navigation shortcuts continue to work.
        let typing = ShortcutContext {
            active_view: ActiveView::Roadmap,
            search_focused: true,
            text_input_focused: true,
            can_go_back: true,
            ..Default::default()
        };
        assert_eq!(
            route_shortcut(&typing, Key::Slash, Modifiers::NONE, true, false),
            None
        );
        assert_eq!(
            route_shortcut(&typing, Key::W, Modifiers::NONE, true, false),
            None
        );
        assert_eq!(
            route_shortcut(&typing, Key::R, Modifiers::NONE, true, false),
            None
        );
        assert_eq!(
            route_shortcut(&typing, Key::F, ctrl, true, false),
            Some(ShortcutAction::FocusSearch)
        );
        assert_eq!(
            route_shortcut(&typing, Key::R, ctrl, true, false),
            Some(ShortcutAction::TogglePause)
        );
    }
}
