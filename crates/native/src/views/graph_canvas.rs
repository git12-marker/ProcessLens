//! Custom `egui::Painter` Process Graph canvas with minimap, controls, edge pills, and context menu.

use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::time::Duration;

use egui::{
    Color32, CornerRadius, CursorIcon, FontId, Key, Pos2, Rect, Sense, Shape, Stroke, StrokeKind,
    Vec2, pos2, vec2,
};
use processlens_core::{
    Field, GraphLayoutMode, HubKind, HubState, LayoutBounds, LayoutEdge, LayoutFilters, LayoutNode,
    LayoutNodeKind, NodeKind, ProcessKey, ProcessRecord, RelationState, ResourceHub, RoadmapMode,
    RoadmapModel, RoadmapNode, SensitiveKind, TimestampMs, WhyTarget, build_relationship_graph,
    compute_relationship_highlight, format_bytes, format_cpu, get_edge_by_id, get_node_by_id,
    layout_constants, layout_roadmap, mask_sensitive, resolve_highlight_anchor,
    search_roadmap_nodes,
};

use crate::a11y::{annotate_named_button, annotate_toggle_button};
use crate::icons::{IconName, draw_icon};
use crate::os::format_time_local;
use crate::theme::{ThemeTokens, semibold_font};

/// Minimum allowed interactive zoom factor.
pub const MIN_ZOOM: f32 = 0.35;
/// Maximum allowed interactive zoom factor.
pub const MAX_ZOOM: f32 = 1.85;
/// Minimum zoom allowed by [`compute_fit_view`].
pub const FIT_MIN_ZOOM: f32 = 0.04;
/// Internal floor guarding coordinate division when fitted below [`MIN_ZOOM`].
const MIN_EFFECTIVE_ZOOM: f32 = 0.01;
/// Maximum zoom allowed by [`compute_fit_view`].
pub const FIT_MAX_ZOOM: f32 = 1.04;
/// Margin in screen pixels around bounds for [`compute_fit_view`].
pub const FIT_PAD: f32 = 44.0;
/// Viewport clip margin in screen pixels triggering animated auto-fit on branch change.
pub const CLIP_MARGIN: f32 = 24.0;
/// Duration in seconds for cubic ease-out view transitions.
pub const VIEW_ANIM_DURATION_S: f64 = 0.200;
/// Scroll wheel zoom factor per notch.
pub const WHEEL_ZOOM_FACTOR: f32 = 1.12;
/// Button and keyboard zoom factor per step.
pub const BTN_ZOOM_FACTOR: f32 = 1.18;
/// Lower clamp for "Center on focus" zoom.
pub const CENTER_FOCUS_MIN_ZOOM: f32 = 0.85;
/// Upper clamp for "Center on focus" zoom.
pub const CENTER_FOCUS_MAX_ZOOM: f32 = 1.05;
/// Maximum pointer travel in screen pixels still treated as a background click.
pub const BG_CLICK_MAX_DRAG_PX: f32 = 4.0;
/// Screen-space half-width tolerance for edge hit-testing (`16 px` stroke width / 2).
pub const EDGE_HIT_SCREEN_RADIUS: f32 = 8.0;
/// Threshold in pixels from the viewport top where the node toolbar flips below the card.
pub const TOOLBAR_FLIP_TOP_PX: f32 = 42.0;
/// Gap between the selected node card and its floating toolbar.
pub const TOOLBAR_GAP_PX: f32 = 10.0;
/// Zoom level below which cards switch from `Full` to `Compact` LOD.
/// Visually validated across DX12 captures at `100%`, `72%`, `61%`, and `58%`.
pub const COMPACT_ZOOM_THRESHOLD: f32 = 0.72;
/// Zoom level below which cards switch from `Compact` to `Overview` LOD.
/// Visually validated across DX12 captures at `44%` and `37%` (raising from
/// provisional `0.42` avoids cramped two-line truncation on hubs/ghosts at `44%`).
pub const OVERVIEW_ZOOM_THRESHOLD: f32 = 0.46;
/// Minimum screen-space height (px) required to paint an `Overview` label.
pub const OVERVIEW_LABEL_MIN_HEIGHT_PX: f32 = 18.0;
/// Minimum screen-space width (px) required to paint an `Overview` label.
pub const OVERVIEW_LABEL_MIN_WIDTH_PX: f32 = 36.0;
/// Minimap width in screen pixels.
pub const MINI_W: f32 = 178.0;
/// Minimap height in screen pixels.
pub const MINI_H: f32 = 112.0;

/// Progressive card rendering level selected purely from viewport zoom.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CardLod {
    Full,
    Compact,
    Overview,
}

/// Returns the [`CardLod`] band for `zoom`.
pub fn card_lod(zoom: f32) -> CardLod {
    if zoom >= COMPACT_ZOOM_THRESHOLD {
        CardLod::Full
    } else if zoom >= OVERVIEW_ZOOM_THRESHOLD {
        CardLod::Compact
    } else {
        CardLod::Overview
    }
}

/// Shortens a process or module filename for `Overview` labels by stripping a
/// trailing `.exe` or `.dll` suffix (case-insensitively) when the stem is non-empty.
pub fn short_overview_label(label: &str) -> &str {
    for suffix in [".exe", ".dll"] {
        if label.len() > suffix.len()
            && label[label.len() - suffix.len()..].eq_ignore_ascii_case(suffix)
        {
            return &label[..label.len() - suffix.len()];
        }
    }
    label
}
const MINI_PAD: f64 = 48.0;
const OVERLAY_INSET: f32 = 15.0;
const CTRL_BTN_SIZE: f32 = 28.0;
const CONTEXT_MENU_W: f32 = 212.0;
const CONTEXT_MENU_H: f32 = 156.0;
const CONTEXT_MENU_PAD: f32 = 8.0;
const BEZIER_STEPS: usize = 28;
const HOVER_DASH_REPAINT: Duration = Duration::from_millis(33);
const ANIM_REPAINT: Duration = Duration::from_millis(16);
const HINT_BANNER_HEIGHT: f32 = 30.0;
const LEGEND_BAR_HEIGHT: f32 = 29.0;

struct CanvasPalette {
    bar: Color32,
    bar_line: Color32,
    card: Color32,
    card_border: Color32,
    card_line: Color32,
    panel: Color32,
    dot_major: Color32,
    dot_minor: Color32,
    handle: Color32,
    control_bg: Color32,
    control_bg_hover: Color32,
    control_fg: Color32,
    control_line: Color32,
    control_shadow: Color32,
    minimap_bg: Color32,
    mini_mask: Color32,
    mini_node: Color32,
    edge_reported: Color32,
    edge_inferred: Color32,
    edge_unavailable: Color32,
    overflow_bg: Color32,
    focus_halo_idle: Color32,
    focus_halo_hover: Color32,
    focus_halo_selected: Color32,
    handle_halo: Color32,
    on_accent: Color32,
}

impl CanvasPalette {
    fn from_tokens(tokens: &ThemeTokens) -> Self {
        if tokens.dark {
            Self {
                bar: Color32::from_rgb(0x11, 0x11, 0x11),
                bar_line: Color32::from_rgb(0x24, 0x24, 0x24),
                card: Color32::from_rgb(0x11, 0x11, 0x11),
                card_border: Color32::from_rgb(0x33, 0x33, 0x33),
                card_line: Color32::from_rgb(0x2c, 0x2c, 0x2c),
                panel: Color32::from_rgb(0x14, 0x14, 0x14),
                dot_major: Color32::from_rgb(0x4a, 0x4a, 0x4a),
                dot_minor: Color32::from_rgb(0x2e, 0x2e, 0x2e),
                handle: Color32::from_rgb(0x9a, 0x9a, 0xa2),
                control_bg: Color32::from_rgb(0x2b, 0x2b, 0x2b),
                control_bg_hover: Color32::from_rgb(0x3e, 0x3e, 0x3e),
                control_fg: Color32::from_rgb(0xf8, 0xf8, 0xf8),
                control_line: Color32::from_rgb(0x5b, 0x5b, 0x5b),
                control_shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 153),
                minimap_bg: Color32::from_rgb(0x14, 0x14, 0x14),
                mini_mask: Color32::from_rgba_unmultiplied(60, 60, 60, 153),
                mini_node: Color32::from_rgb(0x2b, 0x2b, 0x2b),
                edge_reported: Color32::from_rgb(0xa3, 0xa3, 0xa3),
                edge_inferred: Color32::from_rgb(0x7e, 0x7e, 0x7e),
                edge_unavailable: Color32::from_rgb(0x4d, 0x4d, 0x4d),
                overflow_bg: Color32::from_rgba_unmultiplied(59, 130, 246, 16),
                focus_halo_idle: Color32::from_rgba_unmultiplied(59, 130, 246, 31),
                focus_halo_hover: Color32::from_rgba_unmultiplied(59, 130, 246, 51),
                focus_halo_selected: Color32::from_rgba_unmultiplied(59, 130, 246, 72),
                handle_halo: Color32::from_rgba_unmultiplied(59, 130, 246, 56),
                on_accent: Color32::from_rgb(0x0b, 0x12, 0x20),
            }
        } else {
            Self {
                bar: Color32::from_rgb(0xff, 0xff, 0xff),
                bar_line: Color32::from_rgb(0xe6, 0xe6, 0xe9),
                card: Color32::from_rgb(0xff, 0xff, 0xff),
                card_border: Color32::from_rgb(0xd4, 0xd4, 0xd8),
                card_line: Color32::from_rgb(0xe8, 0xe8, 0xec),
                panel: Color32::from_rgb(0xff, 0xff, 0xff),
                dot_major: Color32::from_rgb(0xb4, 0xb4, 0xbd),
                dot_minor: Color32::from_rgb(0xdc, 0xdc, 0xe2),
                handle: Color32::from_rgb(0x71, 0x71, 0x7a),
                control_bg: Color32::from_rgb(0xfe, 0xfe, 0xfe),
                control_bg_hover: Color32::from_rgb(0xf4, 0xf4, 0xf4),
                control_fg: Color32::from_rgb(0x27, 0x27, 0x2a),
                control_line: Color32::from_rgb(0xee, 0xee, 0xee),
                control_shadow: Color32::from_rgba_unmultiplied(0, 0, 0, 56),
                minimap_bg: Color32::from_rgb(0xff, 0xff, 0xff),
                mini_mask: Color32::from_rgba_unmultiplied(240, 240, 240, 153),
                mini_node: Color32::from_rgb(0xe2, 0xe2, 0xe2),
                edge_reported: Color32::from_rgb(0x8a, 0x8a, 0x93),
                edge_inferred: Color32::from_rgb(0x7e, 0x7e, 0x7e),
                edge_unavailable: Color32::from_rgb(0x57, 0x57, 0x57),
                overflow_bg: Color32::from_rgba_unmultiplied(37, 99, 235, 16),
                focus_halo_idle: Color32::from_rgba_unmultiplied(37, 99, 235, 31),
                focus_halo_hover: Color32::from_rgba_unmultiplied(37, 99, 235, 51),
                focus_halo_selected: Color32::from_rgba_unmultiplied(37, 99, 235, 72),
                handle_halo: Color32::from_rgba_unmultiplied(37, 99, 235, 56),
                on_accent: Color32::from_rgb(0xff, 0xff, 0xff),
            }
        }
    }
}

/// Context menu popup state anchored in viewport-local coordinates.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphContextMenu {
    pub node_id: String,
    pub x: f32,
    pub y: f32,
}

/// Action descriptor rendered inside a node context menu.
#[derive(Debug, Clone, PartialEq)]
pub struct GraphContextMenuItem {
    pub label: String,
    pub icon: IconName,
    pub primary: bool,
    pub kind: GraphContextItemKind,
}

/// Semantic operation performed by a [`GraphContextMenuItem`].
#[derive(Debug, Clone, PartialEq)]
pub enum GraphContextItemKind {
    MakeFocus(ProcessKey, String),
    ToggleHub(String),
    CenterNode(String),
    OpenWhy(WhyTarget),
}

/// Active cubic ease-out pan/zoom transition state.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ViewAnimation {
    pub start_zoom: f32,
    pub start_pan: Vec2,
    pub target_zoom: f32,
    pub target_pan: Vec2,
    pub started_at_s: f64,
}

#[derive(Debug, Clone, PartialEq, Eq)]
enum PressTarget {
    FocusWhy,
    Recenter(ProcessKey, String),
    Node(String),
    Edge(String),
}

/// Persistent interactive viewport and overlay state for the Process Graph canvas.
#[derive(Debug, Clone)]
pub struct GraphCanvasState {
    pub pan: Vec2,
    pub zoom: f32,
    min_zoom_floor: f32,
    pub is_panning: bool,
    pub locked: bool,
    pub show_minimap: bool,
    pub hovered_node_id: Option<String>,
    pub hovered_edge_id: Option<String>,
    pub context_menu: Option<GraphContextMenu>,
    pub mini_dragging: bool,
    pub view_anim: Option<ViewAnimation>,
    pub hint_dismissed: bool,
    pub bg_press_start: Option<Pos2>,
    press_target: Option<PressTarget>,
    suppress_next_release: bool,
    pub drag_start_pos: Pos2,
    pub drag_start_pan: Vec2,
    pub last_focus_id: String,
    pub last_view_key: String,
    pub pending_center_node_id: Option<String>,
}

impl Default for GraphCanvasState {
    fn default() -> Self {
        Self {
            pan: Vec2::new(420.0, 320.0),
            zoom: 0.95,
            min_zoom_floor: MIN_ZOOM,
            is_panning: false,
            locked: false,
            show_minimap: true,
            hovered_node_id: None,
            hovered_edge_id: None,
            context_menu: None,
            mini_dragging: false,
            view_anim: None,
            hint_dismissed: false,
            bg_press_start: None,
            press_target: None,
            suppress_next_release: false,
            drag_start_pos: Pos2::ZERO,
            drag_start_pan: Vec2::ZERO,
            last_focus_id: String::new(),
            last_view_key: String::new(),
            pending_center_node_id: None,
        }
    }
}

impl GraphCanvasState {
    /// Closes any open node context menu, returning `true` if one was open.
    pub fn close_context_menu(&mut self) -> bool {
        self.context_menu.take().is_some()
    }

    /// Returns `true` when hover highlighting is active on a node or edge.
    pub fn has_highlight(&self) -> bool {
        self.hovered_node_id.is_some() || self.hovered_edge_id.is_some()
    }

    /// Clears transient hover highlight state on nodes and edges.
    pub fn clear_highlight(&mut self) {
        self.hovered_node_id = None;
        self.hovered_edge_id = None;
    }

    fn cancel_animation(&mut self) {
        self.view_anim = None;
    }

    fn set_view_or_animate(
        &mut self,
        target_zoom: f32,
        target_pan: Vec2,
        animate: bool,
        reduce_motion: bool,
        now_s: f64,
    ) {
        self.cancel_animation();
        self.min_zoom_floor = target_zoom.clamp(FIT_MIN_ZOOM, MIN_ZOOM);
        let unchanged = (target_zoom - self.zoom).abs() < 0.0005
            && (target_pan.x - self.pan.x).abs() < 0.5
            && (target_pan.y - self.pan.y).abs() < 0.5;
        if !animate || reduce_motion || unchanged {
            self.zoom = target_zoom;
            self.pan = target_pan;
            return;
        }
        self.view_anim = Some(ViewAnimation {
            start_zoom: self.zoom,
            start_pan: self.pan,
            target_zoom,
            target_pan,
            started_at_s: now_s,
        });
    }

    fn zoom_by(&mut self, factor: f32, anchor_local: Vec2) {
        self.cancel_animation();
        let prev_zoom = self.zoom.max(MIN_EFFECTIVE_ZOOM);
        self.min_zoom_floor = self
            .min_zoom_floor
            .min(prev_zoom)
            .clamp(FIT_MIN_ZOOM, MIN_ZOOM);
        let next_zoom = (prev_zoom * factor).clamp(self.min_zoom_floor, MAX_ZOOM);
        let world_x = (anchor_local.x - self.pan.x) / prev_zoom;
        let world_y = (anchor_local.y - self.pan.y) / prev_zoom;
        self.zoom = next_zoom;
        self.pan = vec2(
            anchor_local.x - world_x * next_zoom,
            anchor_local.y - world_y * next_zoom,
        );
    }

    fn reset_zoom(&mut self, focus_node: Option<&LayoutNode>, viewport: Vec2) {
        self.cancel_animation();
        let cx = focus_node.map_or(0.0, |n| n.x as f32);
        let cy = focus_node.map_or(0.0, |n| n.y as f32);
        self.zoom = 1.0;
        self.pan = vec2(viewport.x * 0.5 - cx, viewport.y * 0.5 - cy);
    }

    fn center_focus(&mut self, focus_node: Option<&LayoutNode>, viewport: Vec2) {
        let Some(node) = focus_node else {
            return;
        };
        self.cancel_animation();
        let target_zoom = self
            .zoom
            .clamp(CENTER_FOCUS_MIN_ZOOM, CENTER_FOCUS_MAX_ZOOM);
        self.zoom = target_zoom;
        self.pan = vec2(
            viewport.x * 0.5 - node.x as f32 * target_zoom,
            viewport.y * 0.5 - node.y as f32 * target_zoom,
        );
    }

    fn center_node(&mut self, node: &LayoutNode, viewport: Vec2) {
        self.cancel_animation();
        self.pan = vec2(
            viewport.x * 0.5 - node.x as f32 * self.zoom,
            viewport.y * 0.5 - node.y as f32 * self.zoom,
        );
    }

    fn open_context_menu_clamped(&mut self, node_id: String, local_pos: Vec2, viewport: Vec2) {
        let max_x = (viewport.x - CONTEXT_MENU_W - CONTEXT_MENU_PAD).max(CONTEXT_MENU_PAD);
        let max_y = (viewport.y - CONTEXT_MENU_H - CONTEXT_MENU_PAD).max(CONTEXT_MENU_PAD);
        self.context_menu = Some(GraphContextMenu {
            node_id,
            x: local_pos.x.clamp(CONTEXT_MENU_PAD, max_x),
            y: local_pos.y.clamp(CONTEXT_MENU_PAD, max_y),
        });
    }
}

/// Actions emitted by [`render_graph_canvas`].
#[derive(Debug, Clone, PartialEq)]
pub enum GraphCanvasAction {
    None,
    SelectNode(String),
    SelectHubItem {
        hub_id: String,
        filter_query: String,
    },
    ClearSelection,
    ToggleHub(String),
    Recenter(ProcessKey, String),
    OpenWhy(WhyTarget, egui::Id),
    DismissHint,
}

/// Inputs passed into [`render_graph_canvas`] for a single frame.
pub struct GraphCanvasParams<'a> {
    pub model: &'a RoadmapModel,
    pub selected_node_id: Option<&'a str>,
    pub expanded_hubs: &'a BTreeSet<String>,
    pub filters: LayoutFilters,
    pub layout_mode: GraphLayoutMode,
    pub search_query: &'a str,
    pub records_by_id: &'a BTreeMap<String, ProcessRecord>,
    pub hide_sensitive: bool,
    pub search_popover_rect: Option<Rect>,
    pub inspector_owns_arrows: bool,
    pub reduce_motion: bool,
}

/// Evaluates cubic ease-out `1 - (1 - t)^3` for `t` clamped to `[0, 1]`.
pub fn cubic_ease_out(t: f32) -> f32 {
    let u = 1.0 - t.clamp(0.0, 1.0);
    1.0 - u * u * u
}

/// Flattens a cubic Bézier curve into `steps + 1` polyline points.
pub fn flatten_cubic_bezier(p0: Pos2, c1: Pos2, c2: Pos2, p3: Pos2, steps: usize) -> Vec<Pos2> {
    let steps = steps.max(1);
    let mut pts = Vec::with_capacity(steps + 1);
    for i in 0..=steps {
        let t = i as f32 / steps as f32;
        let mt = 1.0 - t;
        let mt2 = mt * mt;
        let t2 = t * t;
        let x = mt2 * mt * p0.x + 3.0 * mt2 * t * c1.x + 3.0 * mt * t2 * c2.x + t2 * t * p3.x;
        let y = mt2 * mt * p0.y + 3.0 * mt2 * t * c1.y + 3.0 * mt * t2 * c2.y + t2 * t * p3.y;
        pts.push(pos2(x, y));
    }
    pts
}

/// Strokes a dashed/dotted polyline with optional arc-length `phase` offset.
pub fn stroke_dashed_polyline(
    painter: &egui::Painter,
    pts: &[Pos2],
    dash: f32,
    gap: f32,
    phase: f32,
    stroke: Stroke,
) {
    if pts.len() < 2 {
        return;
    }
    if dash <= 0.0 || gap <= 0.0 {
        painter.add(Shape::line(pts.to_vec(), stroke));
        return;
    }
    let period = dash + gap;
    // Track position within the dash pattern incrementally (never re-derived from absolute
    // arc length) so f32 rounding can't stall progress and emit unbounded tiny segments.
    const EPS: f32 = 1e-3;
    let mut pat = phase.rem_euclid(period);
    if !pat.is_finite() {
        pat = 0.0;
    }
    for pair in pts.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let delta = b - a;
        let seg_len = delta.length();
        if !seg_len.is_finite() || seg_len <= 1e-4 {
            continue;
        }
        let dir = delta / seg_len;
        let mut local = 0.0_f32;
        while seg_len - local > EPS {
            let remaining = seg_len - local;
            if dash - pat > EPS {
                let step = (dash - pat).min(remaining);
                painter.line_segment([a + dir * local, a + dir * (local + step)], stroke);
                local += step;
                pat += step;
            } else {
                let step = (period - pat).max(EPS).min(remaining);
                local += step;
                pat += step;
            }
            if period - pat <= EPS {
                pat = 0.0;
            }
        }
    }
}

/// Returns minimum Euclidean distance from `p` to any segment in `pts`.
pub fn distance_to_polyline(p: Pos2, pts: &[Pos2]) -> f32 {
    if pts.is_empty() {
        return f32::INFINITY;
    }
    if pts.len() == 1 {
        return p.distance(pts[0]);
    }
    let mut min_d = f32::INFINITY;
    for pair in pts.windows(2) {
        let a = pair[0];
        let b = pair[1];
        let ab = b - a;
        let len_sq = ab.length_sq();
        let proj = if len_sq <= 1e-8 {
            a
        } else {
            let t = ((p - a).dot(ab) / len_sq).clamp(0.0, 1.0);
            a + ab * t
        };
        min_d = min_d.min(p.distance(proj));
    }
    min_d
}

/// Hit-tests flattened world-space edges with zoom-normalized tolerance and node occlusion.
pub fn hit_test_edge(
    cursor_world: Pos2,
    zoom: f32,
    edges: &[(&LayoutEdge, Vec<Pos2>)],
    node_rects: &[Rect],
) -> Option<String> {
    if node_rects.iter().any(|rect| rect.contains(cursor_world)) {
        return None;
    }
    let tol_world = EDGE_HIT_SCREEN_RADIUS / zoom.max(MIN_EFFECTIVE_ZOOM);
    let mut best: Option<(&str, f32)> = None;
    for (edge, pts) in edges {
        let d = distance_to_polyline(cursor_world, pts);
        if d <= tol_world && best.is_none_or(|(_, bd)| d < bd) {
            best = Some((edge.id.as_str(), d));
        }
    }
    best.map(|(id, _)| id.to_string())
}

/// Computes `(zoom, pan)` fitting `bounds` inside `viewport` with `44 px` padding clamped to `[0.04, 1.04]`.
pub fn compute_fit_view(bounds: LayoutBounds, viewport: Vec2) -> (f32, Vec2) {
    let graph_w = (bounds.max_x - bounds.min_x).max(200.0) as f32;
    let graph_h = (bounds.max_y - bounds.min_y).max(160.0) as f32;
    let vw = viewport.x.max(1.0);
    let vh = viewport.y.max(1.0);
    let zx = (vw - FIT_PAD * 2.0).max(1.0) / graph_w;
    let zy = (vh - FIT_PAD * 2.0).max(1.0) / graph_h;
    let zoom = zx.min(zy).clamp(FIT_MIN_ZOOM, FIT_MAX_ZOOM);
    let center_x = ((bounds.min_x + bounds.max_x) * 0.5) as f32;
    let center_y = ((bounds.min_y + bounds.max_y) * 0.5) as f32;
    let pan = vec2(vw * 0.5 - center_x * zoom, vh * 0.5 - center_y * zoom);
    (zoom, pan)
}

/// Computes cubic Bézier endpoints, handles, and midpoint for direct node-to-node links.
fn edge_bezier_points(src: &LayoutNode, dst: &LayoutNode) -> (Pos2, Pos2, Pos2, Pos2, Pos2) {
    let x1 = src.x + src.width * 0.5;
    let y1 = src.y;
    let x2 = dst.x - dst.width * 0.5;
    let y2 = dst.y;
    let dir = if x2 >= x1 { 1.0 } else { -1.0 };
    let dx = (x2 - x1).abs() * 0.5;
    let dx = dx.max(18.0);
    let c1x = x1 + dir * dx;
    let c1y = y1;
    let c2x = x2 - dir * dx;
    let c2y = y2;
    let mx = (x1 + 3.0 * c1x + 3.0 * c2x + x2) / 8.0;
    let my = (y1 + 3.0 * c1y + 3.0 * c2y + y2) / 8.0;
    (
        pos2(x1 as f32, y1 as f32),
        pos2(c1x as f32, c1y as f32),
        pos2(c2x as f32, c2y as f32),
        pos2(x2 as f32, y2 as f32),
        pos2(mx as f32, my as f32),
    )
}

/// Builds flattened world-space polyline geometry `(pts, c2, p3, mid)` for an edge.
///
/// In `Standard` mode, edges from a hub to a Column-1 `HubItem` route cleanly through
/// the left gutter and horizontal row corridor so they never pass behind Column-0 cards.
fn build_edge_geometry(
    src: &LayoutNode,
    dst: &LayoutNode,
    layout_mode: GraphLayoutMode,
) -> (Vec<Pos2>, Pos2, Pos2, Pos2) {
    let is_standard_col1_hub_item = layout_mode == GraphLayoutMode::Standard
        && src.kind == LayoutNodeKind::Hub
        && dst.kind == LayoutNodeKind::HubItem
        && dst.x > src.x + layout_constants::ITEM_OFFSET_X + 1.0;

    if is_standard_col1_hub_item {
        let x1 = (src.x + src.width * 0.5) as f32;
        let y1 = src.y as f32;
        let x2 = (dst.x - dst.width * 0.5) as f32;
        let y2 = dst.y as f32;
        let col0_left =
            (src.x + layout_constants::ITEM_OFFSET_X - layout_constants::ITEM_W * 0.5) as f32;
        let x_left_gutter = (x1 + col0_left) * 0.5;
        let x_right_gutter = x2 - 7.0;
        let corridor_y = (dst.y - layout_constants::ITEM_ROW_STEP_Y * 0.5) as f32;
        let mid_x = (x1 + x_left_gutter) * 0.5;
        let mut pts = flatten_cubic_bezier(
            pos2(x1, y1),
            pos2(mid_x, y1),
            pos2(mid_x, corridor_y),
            pos2(x_left_gutter, corridor_y),
            12,
        );
        pts.push(pos2(x_right_gutter, corridor_y));
        pts.push(pos2(x_right_gutter, y2));
        pts.push(pos2(x2, y2));
        let mid = pos2((x_left_gutter + x_right_gutter) * 0.5, corridor_y);
        return (pts, pos2(x_right_gutter, y2), pos2(x2, y2), mid);
    }

    let (p0, c1, c2, p3, mid) = edge_bezier_points(src, dst);
    let pts = flatten_cubic_bezier(p0, c1, c2, p3, BEZIER_STEPS);
    (pts, c2, p3, mid)
}

/// Returns the subtitle shown on a resource hub card, noting preview truncation when expanded.
pub fn hub_card_subtitle(hstate: HubState, count: usize, expanded: bool) -> String {
    if hstate == HubState::NotVisible {
        "Not visible".to_string()
    } else if hstate == HubState::NoneObserved {
        "None observed".to_string()
    } else if expanded && count > layout_constants::MAX_HUB_ITEMS {
        format!("{} of {count} · Inspector", layout_constants::MAX_HUB_ITEMS)
    } else if expanded {
        "Expanded".to_string()
    } else {
        "Click to expand".to_string()
    }
}

/// Returns full `(primary, secondary)` tooltip text for a `HubItem` card, respecting `hide_sensitive`.
pub fn hub_item_tooltip_text(
    model: &RoadmapModel,
    node: &LayoutNode,
    hide_sensitive: bool,
) -> Option<(String, String)> {
    if node.kind != LayoutNodeKind::HubItem {
        return None;
    }
    let secondary = if node.parent_hub_id.as_deref() == Some(model.modules_hub.id.as_str()) {
        module_preview_secondary(model, &node.id, &node.subtitle, hide_sensitive)
    } else {
        node.subtitle.clone()
    };
    Some((node.label.clone(), secondary))
}

/// Looks up a typed [`ResourceHub`] reference matching `hub_id`, if any.
pub fn hub_has_preview_items(model: &RoadmapModel, hub_id: &str) -> bool {
    if hub_id == model.modules_hub.id {
        !model.modules_hub.preview_items.is_empty()
    } else if hub_id == model.network_hub.id {
        !model.network_hub.preview_items.is_empty()
    } else if hub_id == model.services_hub.id {
        !model.services_hub.preview_items.is_empty()
    } else {
        false
    }
}

fn hub_meta_for(
    model: &RoadmapModel,
    hub_id: &str,
) -> Option<(HubKind, String, usize, HubState, bool)> {
    fn pack<T>(hub: &ResourceHub<T>) -> (HubKind, String, usize, HubState, bool) {
        (
            hub.kind,
            hub.label.clone(),
            hub.count,
            hub.state,
            !hub.preview_items.is_empty(),
        )
    }
    if hub_id == model.modules_hub.id {
        Some(pack(&model.modules_hub))
    } else if hub_id == model.network_hub.id {
        Some(pack(&model.network_hub))
    } else if hub_id == model.services_hub.id {
        Some(pack(&model.services_hub))
    } else {
        None
    }
}

fn roadmap_node_by_id<'a>(model: &'a RoadmapModel, id: &str) -> Option<&'a RoadmapNode> {
    if model.focus.id == id {
        return Some(&model.focus);
    }
    model
        .ancestors
        .iter()
        .find(|n| n.id == id)
        .or_else(|| model.children.iter().find(|n| n.id == id))
}

/// Builds a [`WhyTarget`] for any node ID including hubs (`NotVisible` mapped to `Unavailable`) and `overflow`.
pub fn why_target_for_node(
    model: &RoadmapModel,
    id: &str,
    format_time: &dyn Fn(TimestampMs) -> String,
) -> Option<WhyTarget> {
    let node = get_node_by_id(model, id, format_time)?;
    let mut target = WhyTarget::from_node(&node);
    if let Some((_, _, _, hub_state, _)) = hub_meta_for(model, id)
        && hub_state == HubState::NotVisible
    {
        target.state = RelationState::Unavailable;
        target.subtitle = Some("Not visible".to_string());
    }
    Some(target)
}

/// Builds context menu entries for a node while guarding empty/not-visible hubs.
pub fn build_context_menu_items(
    model: &RoadmapModel,
    node: &LayoutNode,
    format_time: &dyn Fn(TimestampMs) -> String,
) -> Vec<GraphContextMenuItem> {
    let mut items = Vec::new();
    if let Some(full) = roadmap_node_by_id(model, &node.id)
        && let Some(key) = full.key
        && full.kind == NodeKind::Process
        && full.id != model.focus.id
        && node.kind != LayoutNodeKind::HubItem
    {
        items.push(GraphContextMenuItem {
            label: "Make focus".to_string(),
            icon: IconName::Center,
            primary: true,
            kind: GraphContextItemKind::MakeFocus(key, full.label.clone()),
        });
    }
    if node.kind == LayoutNodeKind::Hub && hub_has_preview_items(model, &node.id) {
        let expanded = node.is_expanded.unwrap_or(false);
        items.push(GraphContextMenuItem {
            label: if expanded {
                "Collapse items".to_string()
            } else {
                "Expand items".to_string()
            },
            icon: if expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            },
            primary: false,
            kind: GraphContextItemKind::ToggleHub(node.id.clone()),
        });
    }
    items.push(GraphContextMenuItem {
        label: "Center in view".to_string(),
        icon: IconName::Fit,
        primary: false,
        kind: GraphContextItemKind::CenterNode(node.id.clone()),
    });
    if let Some(why) = why_target_for_node(model, &node.id, format_time) {
        items.push(GraphContextMenuItem {
            label: "Why is this here?".to_string(),
            icon: IconName::Help,
            primary: false,
            kind: GraphContextItemKind::OpenWhy(why),
        });
    }
    items
}

/// Computes the combined zoom multiplier for raw mouse-wheel events in a single frame.
///
/// Inspects raw [`egui::Event::MouseWheel`] events directly instead of
/// `InputState::smooth_scroll_delta`, which smears a single discrete wheel notch
/// across many animation frames and would otherwise multiply zoom repeatedly.
pub fn wheel_zoom_factor_from_events(events: &[egui::Event]) -> f32 {
    let mut factor = 1.0_f32;
    for ev in events {
        let egui::Event::MouseWheel {
            unit, delta, phase, ..
        } = ev
        else {
            continue;
        };
        if matches!(phase, egui::TouchPhase::End | egui::TouchPhase::Cancel)
            || delta.y.abs() <= 0.001
        {
            continue;
        }
        let step = match unit {
            egui::MouseWheelUnit::Line => {
                let notches = if delta.y.abs() >= 1.0 {
                    delta.y.signum()
                } else {
                    delta.y
                };
                WHEEL_ZOOM_FACTOR.powf(notches)
            }
            egui::MouseWheelUnit::Page => {
                if delta.y > 0.0 {
                    WHEEL_ZOOM_FACTOR
                } else {
                    1.0 / WHEEL_ZOOM_FACTOR
                }
            }
            egui::MouseWheelUnit::Point => {
                let notches = (delta.y / 40.0).clamp(-1.0, 1.0);
                WHEEL_ZOOM_FACTOR.powf(notches)
            }
        };
        factor *= step;
    }
    factor
}

fn module_preview_secondary(
    model: &RoadmapModel,
    item_id: &str,
    secondary: &str,
    hide_sensitive: bool,
) -> String {
    if !hide_sensitive {
        return secondary.to_string();
    }
    let idx = item_id
        .strip_prefix("mod:")
        .and_then(|raw| raw.parse::<usize>().ok());
    let has_company = idx
        .and_then(|i| model.modules_hub.items.get(i))
        .and_then(|m| m.company_name.as_deref())
        .is_some();
    if has_company {
        secondary.to_string()
    } else {
        mask_sensitive(secondary, SensitiveKind::Path, true)
    }
}

/// Computes node IDs matching `search_query`, including owning hub cards for matched preview items.
pub fn compute_search_match_ids(
    model: &RoadmapModel,
    query: &str,
    expanded_hubs: &BTreeSet<String>,
    hide_sensitive: bool,
) -> BTreeSet<String> {
    let mut ids = BTreeSet::new();
    let trimmed = query.trim();
    if trimmed.is_empty() {
        return ids;
    }
    for m in search_roadmap_nodes(model, trimmed, expanded_hubs, hide_sensitive) {
        ids.insert(m.id);
        if let Some(hub_id) = m.collapsed_hub_id {
            ids.insert(hub_id);
        }
    }
    let q = trimmed.to_lowercase();
    fn check_hub<T>(
        hub: &ResourceHub<T>,
        q: &str,
        ids: &mut BTreeSet<String>,
        format_secondary: impl Fn(&str, &str) -> String,
    ) {
        for item in &hub.preview_items {
            let hit = item.primary.to_lowercase().contains(q)
                || item
                    .secondary
                    .as_deref()
                    .is_some_and(|s| format_secondary(&item.id, s).to_lowercase().contains(q));
            if hit {
                ids.insert(item.id.clone());
                ids.insert(hub.id.clone());
            }
        }
    }
    check_hub(&model.modules_hub, &q, &mut ids, |id, s| {
        module_preview_secondary(model, id, s, hide_sensitive)
    });
    check_hub(&model.network_hub, &q, &mut ids, |_, s| s.to_string());
    check_hub(&model.services_hub, &q, &mut ids, |_, s| s.to_string());
    ids
}

fn hub_icon(kind: HubKind) -> IconName {
    match kind {
        HubKind::Modules => IconName::Layers,
        HubKind::Network => IconName::Globe,
        HubKind::Services => IconName::Server,
    }
}

fn fade(color: Color32, opacity: f32) -> Color32 {
    if opacity >= 0.999 {
        color
    } else {
        color.gamma_multiply(opacity.clamp(0.0, 1.0))
    }
}

fn make_view_key(layout_mode: GraphLayoutMode, expanded_hubs: &BTreeSet<String>) -> String {
    let mut key = format!("{layout_mode:?}:");
    for (idx, id) in expanded_hubs.iter().enumerate() {
        if idx > 0 {
            key.push(',');
        }
        key.push_str(id);
    }
    key
}

fn is_bounds_clipped(bounds: &LayoutBounds, pan: Vec2, zoom: f32, viewport: Vec2) -> bool {
    let left = bounds.min_x as f32 * zoom + pan.x;
    let right = bounds.max_x as f32 * zoom + pan.x;
    let top = bounds.min_y as f32 * zoom + pan.y;
    let bottom = bounds.max_y as f32 * zoom + pan.y;
    left < CLIP_MARGIN
        || right > viewport.x - CLIP_MARGIN
        || top < CLIP_MARGIN
        || bottom > viewport.y - CLIP_MARGIN
}

fn layout_truncated_text(
    painter: &egui::Painter,
    text: &str,
    font_id: FontId,
    color: Color32,
    max_width: f32,
) -> std::sync::Arc<egui::Galley> {
    let mut job = egui::text::LayoutJob::default();
    job.append(
        text,
        0.0,
        egui::TextFormat {
            font_id,
            color,
            ..Default::default()
        },
    );
    job.wrap.max_width = max_width.max(1.0);
    job.wrap.max_rows = 1;
    job.wrap.break_anywhere = true;
    painter.layout_job(job)
}

fn node_world_rect(node: &LayoutNode) -> Rect {
    Rect::from_center_size(
        pos2(node.x as f32, node.y as f32),
        vec2(node.width as f32, node.height as f32),
    )
}

fn world_to_screen(vp_origin: Pos2, pan: Vec2, zoom: f32, p: Pos2) -> Pos2 {
    pos2(
        vp_origin.x + pan.x + p.x * zoom,
        vp_origin.y + pan.y + p.y * zoom,
    )
}

fn screen_to_world(vp_origin: Pos2, pan: Vec2, zoom: f32, p: Pos2) -> Pos2 {
    let z = zoom.max(MIN_EFFECTIVE_ZOOM);
    pos2(
        (p.x - vp_origin.x - pan.x) / z,
        (p.y - vp_origin.y - pan.y) / z,
    )
}

fn world_rect_to_screen(vp_origin: Pos2, pan: Vec2, zoom: f32, rect: Rect) -> Rect {
    Rect::from_min_max(
        world_to_screen(vp_origin, pan, zoom, rect.min),
        world_to_screen(vp_origin, pan, zoom, rect.max),
    )
}

/// Renders the interactive Process Graph canvas stage (hint banner, viewport, overlays, legend bar).
pub fn render_graph_canvas(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    state: &mut GraphCanvasState,
    params: GraphCanvasParams<'_>,
) -> GraphCanvasAction {
    let mut action = GraphCanvasAction::None;
    let palette = CanvasPalette::from_tokens(tokens);
    let stage_rect = ui.max_rect();
    ui.painter()
        .rect_filled(stage_rect, CornerRadius::ZERO, palette.bar);

    let hint_h = if state.hint_dismissed {
        0.0
    } else {
        HINT_BANNER_HEIGHT
    };
    let legend_h = LEGEND_BAR_HEIGHT;
    let vp_rect = Rect::from_min_max(
        pos2(stage_rect.left(), stage_rect.top() + hint_h),
        pos2(
            stage_rect.right(),
            (stage_rect.bottom() - legend_h).max(stage_rect.top() + hint_h + 1.0),
        ),
    );
    let vp_size = vp_rect.size();

    if !state.hint_dismissed {
        let hint_rect = Rect::from_min_size(stage_rect.min, vec2(stage_rect.width(), hint_h));
        if render_hint_banner(ui, tokens, &palette, hint_rect) {
            action = GraphCanvasAction::DismissHint;
            ui.ctx().request_repaint();
        }
    }

    let layout = layout_roadmap(
        params.model,
        &processlens_core::LayoutOptions {
            expanded_hubs: params.expanded_hubs.clone(),
            filters: params.filters,
            layout_mode: params.layout_mode,
        },
    );
    let node_by_id: HashMap<&str, &LayoutNode> =
        layout.nodes.iter().map(|n| (n.id.as_str(), n)).collect();
    let focus_node = node_by_id.get(params.model.focus.id.as_str()).copied();

    // Auto-fit on focus switch (immediate) or branch/layout change clipping past 24 px margin (animated).
    let now_s = ui.ctx().input(|i| i.time);
    if vp_size.x > 4.0 && vp_size.y > 4.0 {
        let fid = params.model.focus.id.as_str();
        let view_key = make_view_key(params.layout_mode, params.expanded_hubs);
        if fid != state.last_focus_id {
            state.last_focus_id = fid.to_string();
            state.last_view_key = view_key;
            let (fit_z, fit_p) = compute_fit_view(layout.bounds.clone(), vp_size);
            state.set_view_or_animate(fit_z, fit_p, false, params.reduce_motion, now_s);
        } else if view_key != state.last_view_key {
            state.last_view_key = view_key;
            if is_bounds_clipped(&layout.bounds, state.pan, state.zoom, vp_size) {
                let (fit_z, fit_p) = compute_fit_view(layout.bounds.clone(), vp_size);
                state.set_view_or_animate(fit_z, fit_p, true, params.reduce_motion, now_s);
            }
        }
    }

    // Center on a node revealed from search if it is outside/clipped by the viewport.
    if let Some(target_id) = state.pending_center_node_id.take()
        && vp_size.x > 4.0
        && vp_size.y > 4.0
        && let Some(node) = node_by_id.get(target_id.as_str()).copied()
    {
        let sr = world_rect_to_screen(vp_rect.min, state.pan, state.zoom, node_world_rect(node));
        if !vp_rect.shrink(20.0).contains_rect(sr) {
            let target_pan = vec2(
                vp_size.x * 0.5 - node.x as f32 * state.zoom,
                vp_size.y * 0.5 - node.y as f32 * state.zoom,
            );
            state.set_view_or_animate(state.zoom, target_pan, true, params.reduce_motion, now_s);
        }
    }

    // Advance active cubic ease-out camera transition (only while animating & motion enabled).
    if let Some(anim) = state.view_anim {
        if params.reduce_motion {
            state.zoom = anim.target_zoom;
            state.pan = anim.target_pan;
            state.view_anim = None;
        } else {
            let t = ((now_s - anim.started_at_s) / VIEW_ANIM_DURATION_S).clamp(0.0, 1.0) as f32;
            let eased = cubic_ease_out(t);
            state.zoom = anim.start_zoom + (anim.target_zoom - anim.start_zoom) * eased;
            state.pan = anim.start_pan + (anim.target_pan - anim.start_pan) * eased;
            if t >= 1.0 {
                state.view_anim = None;
            } else {
                ui.ctx().request_repaint_after(ANIM_REPAINT);
            }
        }
    }

    // Relationship graph + highlight (hover overrides selection).
    let rel_graph = build_relationship_graph(&layout.nodes, &layout.edges);
    if state
        .hovered_node_id
        .as_deref()
        .is_some_and(|id| !rel_graph.node_ids.contains(id))
    {
        state.hovered_node_id = None;
    }
    if state
        .hovered_edge_id
        .as_deref()
        .is_some_and(|id| !layout.edges.iter().any(|e| e.id == id))
    {
        state.hovered_edge_id = None;
    }
    if state
        .context_menu
        .as_ref()
        .is_some_and(|m| !rel_graph.node_ids.contains(&m.node_id))
    {
        state.context_menu = None;
    }

    let search_active = !params.search_query.trim().is_empty();
    let search_match_ids = compute_search_match_ids(
        params.model,
        params.search_query,
        params.expanded_hubs,
        params.hide_sensitive,
    );

    // Precompute flattened world-space edges and node rects for rendering and hit-testing.
    let node_world_rects: Vec<Rect> = layout.nodes.iter().map(node_world_rect).collect();
    let flattened_edges: Vec<(&LayoutEdge, Vec<Pos2>, Pos2, Pos2, Pos2)> = layout
        .edges
        .iter()
        .filter_map(|edge| {
            let src = node_by_id.get(edge.source.as_str())?;
            let dst = node_by_id.get(edge.target.as_str())?;
            let (pts, c2, p3, mid) = build_edge_geometry(src, dst, params.layout_mode);
            Some((edge, pts, c2, p3, mid))
        })
        .collect();
    let edge_hit_pairs: Vec<(&LayoutEdge, Vec<Pos2>)> = flattened_edges
        .iter()
        .map(|(edge, pts, _, _, _)| (*edge, pts.clone()))
        .collect();

    // Compute overlay rects upfront so canvas hover/click/wheel cleanly yield to overlays.
    let controls_rect = Rect::from_min_size(
        pos2(
            vp_rect.left() + OVERLAY_INSET,
            vp_rect.bottom() - OVERLAY_INSET - CTRL_BTN_SIZE * 7.0,
        ),
        vec2(CTRL_BTN_SIZE, CTRL_BTN_SIZE * 7.0),
    );
    let minimap_rect = state.show_minimap.then(|| {
        Rect::from_min_size(
            pos2(
                vp_rect.right() - OVERLAY_INSET - MINI_W,
                vp_rect.bottom() - OVERLAY_INSET - MINI_H,
            ),
            vec2(MINI_W, MINI_H),
        )
    });
    let format_time = |ts: TimestampMs| format_time_local(Some(ts));
    let selected_layout_node = params
        .selected_node_id
        .and_then(|id| node_by_id.get(id).copied());
    let toolbar_layout = selected_layout_node
        .filter(|_| !state.is_panning)
        .and_then(|n| {
            compute_toolbar_layout(
                params.model,
                n,
                vp_rect,
                state.pan,
                state.zoom,
                &format_time,
            )
        });
    let context_menu_rect = state.context_menu.as_ref().map(|m| {
        Rect::from_min_size(
            pos2(vp_rect.left() + m.x, vp_rect.top() + m.y),
            vec2(
                CONTEXT_MENU_W,
                estimated_context_menu_height(params.model, &node_by_id, &m.node_id, &format_time),
            ),
        )
    });

    // Draw background + dual dot grid.
    let world_painter = ui.painter().with_clip_rect(vp_rect);
    world_painter.rect_filled(vp_rect, CornerRadius::ZERO, tokens.paper);
    draw_dot_grid(&world_painter, vp_rect, state.pan, state.zoom, &palette);

    // Early-gate all raw ctx.input() pointer/wheel/hover/key mutation blocks when disabled or modal open.
    let input_enabled = ui.is_enabled() && !crate::shortcuts::is_modal_open(ui.ctx());
    if !input_enabled {
        state.is_panning = false;
        state.mini_dragging = false;
        state.press_target = None;
        state.bg_press_start = None;
        state.hovered_node_id = None;
        state.hovered_edge_id = None;
    }

    // Canvas hover & input handling (yielding to overlays).
    let pointer_pos = input_enabled
        .then(|| ui.ctx().input(|i| i.pointer.hover_pos()))
        .flatten();
    let over_controls = pointer_pos.is_some_and(|p| controls_rect.contains(p));
    let over_minimap = pointer_pos
        .zip(minimap_rect)
        .is_some_and(|(p, r)| r.contains(p));
    let over_toolbar = pointer_pos
        .zip(toolbar_layout.as_ref())
        .is_some_and(|(p, tb)| tb.rect.contains(p));
    let over_menu = pointer_pos
        .zip(context_menu_rect)
        .is_some_and(|(p, r)| r.contains(p));
    let over_popover = pointer_pos
        .zip(params.search_popover_rect)
        .is_some_and(|(p, r)| r.contains(p));
    let over_any_overlay =
        over_controls || over_minimap || over_toolbar || over_menu || over_popover;

    let canvas_id = egui::Id::unique("pg_canvas_viewport");
    let canvas_resp = ui.interact(vp_rect, canvas_id, Sense::click_and_drag());
    ui.ctx().accesskit_node_builder(canvas_resp.id, |node| {
        node.set_role(egui::accesskit::Role::Image);
        node.set_label(
            "Interactive process graph canvas. Switch to Outline view for full screen-reader navigation.",
        );
    });

    // Close context menu when clicking anywhere outside it.
    let (primary_pressed, primary_released, secondary_released, double_clicked, wheel_factor) =
        if input_enabled {
            ui.ctx().input(|i| {
                (
                    i.pointer.primary_pressed(),
                    i.pointer.primary_released(),
                    i.pointer.secondary_released(),
                    i.pointer
                        .button_double_clicked(egui::PointerButton::Primary),
                    wheel_zoom_factor_from_events(&i.events),
                )
            })
        } else {
            (false, false, false, false, 1.0)
        };
    let menu_was_open_outside = state.context_menu.is_some() && !over_menu;
    if (primary_pressed || secondary_released) && menu_was_open_outside {
        state.context_menu = None;
        if primary_pressed {
            state.press_target = None;
            state.bg_press_start = None;
        }
        ui.ctx().request_repaint();
    }

    // Update hover state on nodes and edges.
    let mut hovered_micro_btn: Option<MicroButtonHit> = None;
    if let Some(pos) = pointer_pos
        && vp_rect.contains(pos)
        && !state.is_panning
        && !state.mini_dragging
        && !over_any_overlay
    {
        let mut found_node: Option<&LayoutNode> = None;
        for node in layout.nodes.iter().rev() {
            let sr =
                world_rect_to_screen(vp_rect.min, state.pan, state.zoom, node_world_rect(node));
            if sr.contains(pos) {
                found_node = Some(node);
                break;
            }
        }
        if let Some(node) = found_node {
            state.hovered_node_id = Some(node.id.clone());
            state.hovered_edge_id = None;
            if let Some(hit) =
                micro_button_at(params.model, node, vp_rect.min, state.pan, state.zoom, pos)
            {
                hovered_micro_btn = Some(hit);
            }
        } else {
            state.hovered_node_id = None;
            let cursor_world = screen_to_world(vp_rect.min, state.pan, state.zoom, pos);
            state.hovered_edge_id =
                hit_test_edge(cursor_world, state.zoom, &edge_hit_pairs, &node_world_rects);
        }
    } else if !state.is_panning
        && (over_any_overlay || pointer_pos.is_some_and(|p| !vp_rect.contains(p)))
    {
        state.hovered_node_id = None;
        state.hovered_edge_id = None;
    }

    // Wheel zoom (anchored to viewport center when hovering minimap, else pointer).
    if input_enabled
        && (wheel_factor - 1.0).abs() > 0.0001
        && !state.locked
        && !over_menu
        && !over_popover
        && pointer_pos.is_some_and(|p| vp_rect.contains(p))
    {
        let anchor = if over_minimap {
            vp_size * 0.5
        } else {
            pointer_pos.unwrap_or(vp_rect.center()) - vp_rect.min
        };
        state.zoom_by(wheel_factor, anchor);
        ui.ctx().request_repaint();
    }

    // Compute active relationship highlight AFTER hover update so hover feels instantaneous.
    let highlight_anchor = resolve_highlight_anchor(
        params.selected_node_id,
        state.hovered_node_id.as_deref(),
        &rel_graph.node_ids,
    );
    let rel_highlight = compute_relationship_highlight(&rel_graph, highlight_anchor);

    // Animate edge dash phase strictly when an edge is hovered and motion is enabled.
    let dash_phase = if state.hovered_edge_id.is_some() && !params.reduce_motion {
        ui.ctx().request_repaint_after(HOVER_DASH_REPAINT);
        -((now_s * 20.0) as f32).rem_euclid(10.0)
    } else {
        0.0
    };

    // World-space column labels.
    draw_column_labels(
        &world_painter,
        &layout,
        vp_rect.min,
        state.pan,
        state.zoom,
        tokens,
    );

    // Flattened cubic Bézier / routed edges + arrowheads.
    for (edge, pts_world, c2_world, p3_world, _) in &flattened_edges {
        let is_search_edge = search_active
            && search_match_ids.contains(&edge.source)
            && search_match_ids.contains(&edge.target);
        let is_highlighted = if search_active {
            is_search_edge
        } else {
            rel_highlight
                .as_ref()
                .is_some_and(|h| h.edge_ids.contains(&edge.id))
        };
        let is_hovered = state.hovered_edge_id.as_deref() == Some(edge.id.as_str());
        let is_dimmed = if search_active {
            !is_search_edge && !is_hovered
        } else {
            rel_highlight.is_some() && !is_highlighted && !is_hovered
        };
        let opacity = if is_dimmed { 0.35 } else { 1.0 };

        let base_color = if is_hovered || is_highlighted {
            tokens.signal
        } else {
            match edge.state {
                RelationState::ReportedByWindows => palette.edge_reported,
                RelationState::Inferred => palette.edge_inferred,
                RelationState::Unavailable => palette.edge_unavailable,
            }
        };
        let color = fade(base_color, opacity);
        let stroke_w = if is_hovered {
            2.25
        } else if is_highlighted {
            2.0
        } else {
            1.5
        } * state.zoom.max(0.5);
        let stroke = Stroke::new(stroke_w, color);

        let pts_screen: Vec<Pos2> = pts_world
            .iter()
            .map(|&p| world_to_screen(vp_rect.min, state.pan, state.zoom, p))
            .collect();
        let c2_screen = world_to_screen(vp_rect.min, state.pan, state.zoom, *c2_world);
        let p3_screen = world_to_screen(vp_rect.min, state.pan, state.zoom, *p3_world);
        let arrow_len = (7.5 * state.zoom).clamp(4.0, 10.0);
        let arrow_half_w = (3.4 * state.zoom).clamp(1.8, 4.8);
        let tangent = p3_screen - c2_screen;
        let dir = if tangent.length_sq() > 1e-4 {
            tangent.normalized()
        } else if pts_screen.len() >= 2 {
            let delta = *pts_screen.last().unwrap() - pts_screen[pts_screen.len() - 2];
            if delta.length_sq() > 1e-4 {
                delta.normalized()
            } else {
                vec2(1.0, 0.0)
            }
        } else {
            vec2(1.0, 0.0)
        };

        // Shorten line end slightly so stroke never pokes through arrowhead tip.
        let mut trimmed = pts_screen.clone();
        if let Some(last) = trimmed.last_mut() {
            *last -= dir * (arrow_len * 0.55);
        }

        if is_hovered {
            let dash = 5.0 * state.zoom.max(0.5);
            let gap = 5.0 * state.zoom.max(0.5);
            let phase = dash_phase * state.zoom.max(0.5);
            stroke_dashed_polyline(&world_painter, &trimmed, dash, gap, phase, stroke);
        } else {
            match edge.state {
                RelationState::ReportedByWindows => {
                    world_painter.add(Shape::line(trimmed, stroke));
                }
                RelationState::Inferred => {
                    let scale = state.zoom.max(0.5);
                    stroke_dashed_polyline(
                        &world_painter,
                        &trimmed,
                        5.0 * scale,
                        5.0 * scale,
                        0.0,
                        stroke,
                    );
                }
                RelationState::Unavailable => {
                    let scale = state.zoom.max(0.5);
                    stroke_dashed_polyline(
                        &world_painter,
                        &trimmed,
                        1.5 * scale,
                        4.0 * scale,
                        0.0,
                        stroke,
                    );
                }
            }
        }

        // Directional arrowhead.
        let perp = vec2(-dir.y, dir.x);
        let tip = p3_screen;
        let base = tip - dir * arrow_len;
        world_painter.add(Shape::convex_polygon(
            vec![tip, base + perp * arrow_half_w, base - perp * arrow_half_w],
            color,
            Stroke::NONE,
        ));
    }

    // Draw all 7 node card kinds.
    for node in &layout.nodes {
        let screen_rect =
            world_rect_to_screen(vp_rect.min, state.pan, state.zoom, node_world_rect(node));
        if !vp_rect.intersects(screen_rect.expand(12.0)) {
            continue;
        }
        let is_selected = params.selected_node_id == Some(node.id.as_str());
        let is_hovered = state.hovered_node_id.as_deref() == Some(node.id.as_str());
        let is_search_match = search_match_ids.contains(&node.id);
        let is_dimmed = if search_active {
            !is_search_match
        } else {
            rel_highlight
                .as_ref()
                .is_some_and(|h| !h.node_ids.contains(&node.id))
        };
        let live_proc = match node.kind {
            LayoutNodeKind::Focus | LayoutNodeKind::Ancestor | LayoutNodeKind::Child => {
                params.records_by_id.get(&node.id)
            }
            _ => None,
        };
        let full_node = roadmap_node_by_id(params.model, &node.id);
        draw_node_card(
            &world_painter,
            tokens,
            &palette,
            params.model,
            node,
            full_node,
            live_proc,
            screen_rect,
            state.zoom,
            NodeVisualFlags {
                is_selected,
                is_hovered,
                is_search_match,
                is_dimmed,
                hide_sensitive: params.hide_sensitive,
            },
            &format_time,
        );
    }

    // Pointer press/drag/release/double-click/right-click on viewport.
    let mut double_click_consumed = false;
    if primary_pressed {
        state.press_target = None;
        state.bg_press_start = None;
        if !double_clicked {
            state.suppress_next_release = false;
        }
    }
    if let Some(pos) = pointer_pos
        && vp_rect.contains(pos)
        && !over_any_overlay
        && !state.mini_dragging
    {
        if primary_pressed && !menu_was_open_outside {
            if let Some(hit) = hovered_micro_btn.as_ref() {
                state.press_target = Some(match hit {
                    MicroButtonHit::FocusWhy => PressTarget::FocusWhy,
                    MicroButtonHit::Recenter(key, label) => {
                        PressTarget::Recenter(*key, label.clone())
                    }
                });
            } else if let Some(hit_node_id) = state.hovered_node_id.clone() {
                state.press_target = Some(PressTarget::Node(hit_node_id));
            } else if let Some(hit_edge_id) = state.hovered_edge_id.clone() {
                state.press_target = Some(PressTarget::Edge(hit_edge_id));
            } else {
                state.bg_press_start = Some(pos);
                if !state.locked {
                    state.cancel_animation();
                    let was_panning = state.is_panning;
                    state.is_panning = true;
                    state.drag_start_pos = pos;
                    state.drag_start_pan = state.pan;
                    if !was_panning {
                        ui.ctx().request_repaint();
                    }
                }
            }
        }
        if secondary_released && let Some(node_id) = state.hovered_node_id.clone() {
            state.open_context_menu_clamped(node_id, pos - vp_rect.min, vp_size);
            ui.ctx().request_repaint();
        }
        if double_clicked && !menu_was_open_outside {
            if let Some(node_id) = state.hovered_node_id.clone() {
                if hovered_micro_btn.is_none()
                    && let Some(full) = roadmap_node_by_id(params.model, &node_id)
                    && let Some(key) = full.key
                    && full.kind == NodeKind::Process
                    && full.id != params.model.focus.id
                {
                    double_click_consumed = true;
                    state.press_target = None;
                    state.bg_press_start = None;
                    state.is_panning = false;
                    if !primary_released {
                        state.suppress_next_release = true;
                    }
                    action = GraphCanvasAction::Recenter(key, full.label.clone());
                    ui.ctx().request_repaint();
                }
            } else if state.hovered_edge_id.is_none() {
                double_click_consumed = true;
                state.press_target = None;
                state.bg_press_start = None;
                state.is_panning = false;
                if !primary_released {
                    state.suppress_next_release = true;
                }
                let (fit_z, fit_p) = compute_fit_view(layout.bounds.clone(), vp_size);
                state.set_view_or_animate(fit_z, fit_p, true, params.reduce_motion, now_s);
                ui.ctx().request_repaint();
            }
        }
    }

    if state.is_panning {
        let prev_pan = state.pan;
        if let Some(pos) = ui.ctx().input(|i| i.pointer.latest_pos()) {
            let delta = pos - state.drag_start_pos;
            state.pan = state.drag_start_pan + delta;
            if (state.pan - prev_pan).length_sq() > 0.001 {
                ui.ctx().request_repaint();
            }
        }
        if primary_released {
            let suppressed =
                double_click_consumed || std::mem::take(&mut state.suppress_next_release);
            state.is_panning = false;
            state.press_target = None;
            if let Some(start) = state.bg_press_start.take()
                && !suppressed
            {
                let end = ui.ctx().input(|i| i.pointer.latest_pos()).unwrap_or(start);
                if start.distance(end) <= BG_CLICK_MAX_DRAG_PX {
                    state.clear_highlight();
                    action = GraphCanvasAction::ClearSelection;
                }
            }
            ui.ctx().request_repaint();
        }
    } else if primary_released {
        let press_target = state.press_target.take();
        let suppressed = double_click_consumed || std::mem::take(&mut state.suppress_next_release);
        if let Some(start) = state.bg_press_start.take() {
            if !suppressed {
                let end = ui.ctx().input(|i| i.pointer.latest_pos()).unwrap_or(start);
                if start.distance(end) <= BG_CLICK_MAX_DRAG_PX {
                    state.clear_highlight();
                    action = GraphCanvasAction::ClearSelection;
                    ui.ctx().request_repaint();
                }
            }
        } else if !suppressed
            && action == GraphCanvasAction::None
            && let Some(target) = press_target
            && !over_any_overlay
            && !state.mini_dragging
            && pointer_pos.is_some_and(|p| vp_rect.contains(p))
        {
            match (target, hovered_micro_btn) {
                (PressTarget::FocusWhy, Some(MicroButtonHit::FocusWhy)) => {
                    let why = WhyTarget::from_node(&params.model.focus);
                    action = GraphCanvasAction::OpenWhy(
                        why,
                        egui::Id::unique(("pg_focus_why_btn", &params.model.focus.id)),
                    );
                    ui.ctx().request_repaint();
                }
                (PressTarget::Recenter(pk, pl), Some(MicroButtonHit::Recenter(hk, hl)))
                    if pk == hk && pl == hl =>
                {
                    action = GraphCanvasAction::Recenter(hk, hl);
                    ui.ctx().request_repaint();
                }
                (PressTarget::Node(pressed_id), None)
                    if state.hovered_node_id.as_deref() == Some(pressed_id.as_str()) =>
                {
                    if let Some(node) = node_by_id.get(pressed_id.as_str()).copied() {
                        state.context_menu = None;
                        match node.kind {
                            LayoutNodeKind::Hub => {
                                if hub_has_preview_items(params.model, &node.id) {
                                    action = GraphCanvasAction::ToggleHub(node.id.clone());
                                } else {
                                    action = GraphCanvasAction::SelectNode(node.id.clone());
                                }
                            }
                            LayoutNodeKind::HubItem => {
                                let target_id = node
                                    .parent_hub_id
                                    .clone()
                                    .unwrap_or_else(|| node.id.clone());
                                action = GraphCanvasAction::SelectHubItem {
                                    hub_id: target_id,
                                    filter_query: node.label.clone(),
                                };
                            }
                            _ => {
                                action = GraphCanvasAction::SelectNode(node.id.clone());
                            }
                        }
                        ui.ctx().request_repaint();
                    }
                }
                (PressTarget::Edge(pressed_id), None)
                    if state.hovered_edge_id.as_deref() == Some(pressed_id.as_str()) =>
                {
                    if let Some(edge) = get_edge_by_id(params.model, &pressed_id) {
                        state.context_menu = None;
                        action = GraphCanvasAction::OpenWhy(
                            WhyTarget::from_edge(&edge),
                            egui::Id::unique(("pg_edge_hit", pressed_id)),
                        );
                        ui.ctx().request_repaint();
                    }
                }
                _ => {}
            }
        }
    }

    // Cursor feedback.
    if state.is_panning || state.mini_dragging {
        ui.ctx().set_cursor_icon(CursorIcon::Grabbing);
    } else if !over_any_overlay && pointer_pos.is_some_and(|p| vp_rect.contains(p)) {
        if state.hovered_node_id.is_some() || state.hovered_edge_id.is_some() {
            ui.ctx().set_cursor_icon(CursorIcon::PointingHand);
        } else if !state.locked {
            ui.ctx().set_cursor_icon(CursorIcon::Grab);
        }
    }

    // Keyboard navigation and canvas actions when no text input, modal, or popup owns focus.
    if input_enabled && !ui.ctx().text_edit_focused() && !ui.ctx().any_popup_open() {
        let kb_action = handle_canvas_keys(
            ui.ctx(),
            state,
            params.model,
            &layout,
            params.selected_node_id,
            vp_size,
            params.inspector_owns_arrows,
            params.reduce_motion,
            now_s,
        );
        if action == GraphCanvasAction::None && kb_action != GraphCanvasAction::None {
            action = kb_action;
            ui.ctx().request_repaint();
        }
    }

    // Hover edge-label pill (unscaled, clamped inside viewport).
    if let Some(hovered_id) = state.hovered_edge_id.as_deref()
        && let Some((edge, _, _, _, mid)) = flattened_edges
            .iter()
            .find(|(e, _, _, _, _)| e.id == hovered_id)
    {
        draw_edge_label_pill(
            ui.painter(),
            tokens,
            &palette,
            vp_rect,
            state.pan,
            state.zoom,
            *mid,
            edge,
        );
    }

    // Unscaled hover tooltips: always shown for `HubItem` cards and also for
    // process/hub/ghost/overflow cards when rendered in `Compact` or `Overview` LOD.
    if !over_any_overlay
        && !state.is_panning
        && !state.mini_dragging
        && state.context_menu.is_none()
        && let Some(hovered_id) = state.hovered_node_id.as_deref()
        && let Some(node) = node_by_id.get(hovered_id).copied()
    {
        let full_node = roadmap_node_by_id(params.model, &node.id);
        let live_proc = match node.kind {
            LayoutNodeKind::Focus | LayoutNodeKind::Ancestor | LayoutNodeKind::Child => {
                params.records_by_id.get(&node.id)
            }
            _ => None,
        };
        if let Some((primary, secondary)) = node_tooltip_text(
            params.model,
            node,
            full_node,
            live_proc,
            card_lod(state.zoom),
            params.hide_sensitive,
            &format_time,
        ) {
            let sr =
                world_rect_to_screen(vp_rect.min, state.pan, state.zoom, node_world_rect(node));
            draw_node_tooltip(
                ui.painter(),
                tokens,
                &palette,
                vp_rect,
                sr,
                &primary,
                &secondary,
            );
        }
    }

    // Floating unscaled selected-card toolbar.
    if let Some(tb) = toolbar_layout {
        let tb_action = render_node_toolbar(ui, tokens, &palette, &tb);
        if action == GraphCanvasAction::None && tb_action != GraphCanvasAction::None {
            action = tb_action;
            ui.ctx().request_repaint();
        }
    }

    // Minimap overview (178×112, bottom-right).
    if let Some(mini_rect) = minimap_rect {
        render_minimap(
            ui,
            tokens,
            &palette,
            state,
            &layout,
            params.selected_node_id,
            search_active.then_some(&search_match_ids),
            vp_size,
            mini_rect,
            input_enabled,
        );
    }

    // Vertical viewport controls (bottom-left).
    render_viewport_controls(
        ui,
        tokens,
        &palette,
        state,
        &layout.bounds,
        focus_node,
        vp_size,
        controls_rect,
        params.reduce_motion,
        now_s,
    );

    // Clamped right-click / Shift+F10 context menu.
    if let Some(menu) = state.context_menu.clone()
        && let Some(node) = node_by_id.get(menu.node_id.as_str()).copied()
    {
        let items = build_context_menu_items(params.model, node, &format_time);
        if !items.is_empty() {
            let menu_action = render_context_menu(
                ui,
                tokens,
                &palette,
                state,
                &node_by_id,
                vp_size,
                pos2(vp_rect.left() + menu.x, vp_rect.top() + menu.y),
                &menu.node_id,
                &items,
            );
            if action == GraphCanvasAction::None && menu_action != GraphCanvasAction::None {
                action = menu_action;
                ui.ctx().request_repaint();
            }
        }
    }

    // Fixed legend bar outside pan/zoom.
    let legend_rect = Rect::from_min_size(
        pos2(stage_rect.left(), vp_rect.bottom()),
        vec2(stage_rect.width(), legend_h),
    );
    draw_legend_bar(ui.painter(), tokens, &palette, legend_rect);

    action
}

#[derive(Debug, Clone, Copy)]
struct NodeVisualFlags {
    is_selected: bool,
    is_hovered: bool,
    is_search_match: bool,
    is_dimmed: bool,
    hide_sensitive: bool,
}

#[derive(Debug, Clone)]
enum MicroButtonHit {
    FocusWhy,
    Recenter(ProcessKey, String),
}

fn focus_why_btn_rect(card_rect: Rect, zoom: f32) -> Rect {
    let size = (22.0 * zoom).clamp(8.0, 26.0);
    let pad_x = (12.0 * zoom).clamp(4.0, 14.0);
    let hdr_h = (34.0 * zoom).min(card_rect.height() * 0.45);
    Rect::from_center_size(
        pos2(
            card_rect.right() - pad_x - size * 0.5,
            card_rect.top() + hdr_h * 0.5,
        ),
        Vec2::splat(size),
    )
}

fn proc_focus_btn_rect(card_rect: Rect, zoom: f32) -> Rect {
    let w = (46.0 * zoom).clamp(24.0, 56.0);
    let h = (22.0 * zoom).clamp(10.0, 26.0);
    let pad_x = (10.0 * zoom).clamp(4.0, 14.0);
    let hdr_h = (34.0 * zoom).min(card_rect.height() * 0.52);
    Rect::from_center_size(
        pos2(
            card_rect.right() - pad_x - w * 0.5,
            card_rect.top() + hdr_h * 0.5,
        ),
        vec2(w, h),
    )
}

fn micro_button_at(
    model: &RoadmapModel,
    node: &LayoutNode,
    vp_origin: Pos2,
    pan: Vec2,
    zoom: f32,
    pointer_pos: Pos2,
) -> Option<MicroButtonHit> {
    if card_lod(zoom) != CardLod::Full {
        return None;
    }
    let sr = world_rect_to_screen(vp_origin, pan, zoom, node_world_rect(node));
    match node.kind {
        LayoutNodeKind::Focus => {
            if focus_why_btn_rect(sr, zoom).contains(pointer_pos) {
                Some(MicroButtonHit::FocusWhy)
            } else {
                None
            }
        }
        LayoutNodeKind::Ancestor | LayoutNodeKind::Child => {
            let full = roadmap_node_by_id(model, &node.id)?;
            let key = full.key?;
            if full.kind == NodeKind::Process && proc_focus_btn_rect(sr, zoom).contains(pointer_pos)
            {
                Some(MicroButtonHit::Recenter(key, full.label.clone()))
            } else {
                None
            }
        }
        _ => None,
    }
}

fn draw_dot_grid(
    painter: &egui::Painter,
    vp_rect: Rect,
    pan: Vec2,
    zoom: f32,
    palette: &CanvasPalette,
) {
    let minor = (20.0 * zoom).max(10.0);
    let major = minor * 5.0;

    let start_x = vp_rect.left() + pan.x.rem_euclid(minor) - minor;
    let start_y = vp_rect.top() + pan.y.rem_euclid(minor) - minor;
    let minor_r = 1.0;
    let use_rect_minor = minor < 14.0;
    let mut y = start_y;
    while y <= vp_rect.bottom() + minor {
        if y >= vp_rect.top() - minor_r {
            let mut x = start_x;
            while x <= vp_rect.right() + minor {
                if x >= vp_rect.left() - minor_r {
                    if use_rect_minor {
                        painter.rect_filled(
                            Rect::from_center_size(pos2(x, y), Vec2::splat(1.8)),
                            CornerRadius::ZERO,
                            palette.dot_minor,
                        );
                    } else {
                        painter.circle_filled(pos2(x, y), minor_r, palette.dot_minor);
                    }
                }
                x += minor;
            }
        }
        y += minor;
    }

    let major_x0 = vp_rect.left() + pan.x.rem_euclid(major) - major;
    let major_y0 = vp_rect.top() + pan.y.rem_euclid(major) - major;
    let mut my = major_y0;
    while my <= vp_rect.bottom() + major {
        if my >= vp_rect.top() - 2.0 {
            let mut mx = major_x0;
            while mx <= vp_rect.right() + major {
                if mx >= vp_rect.left() - 2.0 {
                    painter.circle_filled(pos2(mx, my), 1.25, palette.dot_major);
                }
                mx += major;
            }
        }
        my += major;
    }
}

fn draw_column_labels(
    painter: &egui::Painter,
    layout: &processlens_core::LayoutResult,
    vp_origin: Pos2,
    pan: Vec2,
    zoom: f32,
    tokens: &ThemeTokens,
) {
    let labels = [
        layout.columns.origin_x.map(|x| (x, "ORIGIN")),
        Some((layout.columns.focus_x, "FOCUS")),
        Some((layout.columns.deps_x, "CHILDREN & DEPENDENCIES")),
    ];
    let font = semibold_font((10.0 * zoom).clamp(6.0, 14.0));
    let header_y = layout.columns.header_y;
    for entry in labels.into_iter().flatten() {
        let (wx, text) = entry;
        let center = world_to_screen(vp_origin, pan, zoom, pos2(wx as f32, header_y as f32));
        let galley = painter.layout_no_wrap(text.to_string(), font.clone(), tokens.ink_3);
        let pad_x = 8.0 * zoom.max(0.5);
        let pad_y = 3.0 * zoom.max(0.5);
        let bg = Rect::from_center_size(
            center,
            vec2(galley.size().x + pad_x * 2.0, galley.size().y + pad_y * 2.0),
        );
        painter.rect_filled(bg, CornerRadius::same(4), tokens.paper);
        painter.galley(center - galley.size() * 0.5, galley, tokens.ink_3);
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_node_card(
    painter: &egui::Painter,
    tokens: &ThemeTokens,
    palette: &CanvasPalette,
    model: &RoadmapModel,
    node: &LayoutNode,
    full_node: Option<&RoadmapNode>,
    live_proc: Option<&ProcessRecord>,
    rect: Rect,
    zoom: f32,
    flags: NodeVisualFlags,
    format_time: &dyn Fn(TimestampMs) -> String,
) {
    let opacity = if flags.is_dimmed {
        0.40
    } else if !node.is_alive {
        0.62
    } else {
        1.0
    };
    let base_radius = if node.kind == LayoutNodeKind::HubItem {
        12.0
    } else {
        16.0
    };
    let radius = CornerRadius::same((base_radius * zoom).round().clamp(2.0, 24.0) as u8);

    // Outer halos for focus card, selection, or search match.
    if node.kind == LayoutNodeKind::Focus {
        let halo = if flags.is_selected {
            palette.focus_halo_selected
        } else if flags.is_hovered {
            palette.focus_halo_hover
        } else {
            palette.focus_halo_idle
        };
        painter.rect_stroke(
            rect.expand(1.5),
            radius,
            Stroke::new(3.0, fade(halo, opacity)),
            StrokeKind::Outside,
        );
    } else if flags.is_selected {
        painter.rect_stroke(
            rect.expand(1.0),
            radius,
            Stroke::new(2.0, fade(tokens.signal, opacity)),
            StrokeKind::Outside,
        );
    }
    if flags.is_search_match {
        let search_expand = if node.kind == LayoutNodeKind::Focus || flags.is_selected {
            4.0
        } else {
            1.5
        };
        painter.rect_stroke(
            rect.expand(search_expand),
            radius,
            Stroke::new(2.5, tokens.signal),
            StrokeKind::Outside,
        );
    }

    let bg = match node.kind {
        LayoutNodeKind::Ghost => Color32::TRANSPARENT,
        LayoutNodeKind::Overflow => fade(palette.overflow_bg, opacity),
        _ => fade(palette.card, opacity),
    };
    let border_color =
        if node.kind == LayoutNodeKind::Focus || flags.is_selected || flags.is_search_match {
            tokens.signal
        } else if node.kind == LayoutNodeKind::Overflow {
            tokens.signal_border
        } else if node.kind == LayoutNodeKind::Ghost
            || (node.kind == LayoutNodeKind::Hub && node.state == RelationState::Unavailable)
        {
            tokens.rule_strong
        } else if flags.is_hovered {
            if tokens.dark {
                Color32::from_rgb(0x4a, 0x4a, 0x4a)
            } else {
                tokens.rule_strong
            }
        } else {
            palette.card_border
        };
    let border_stroke = Stroke::new(1.0, fade(border_color, opacity));

    if bg != Color32::TRANSPARENT {
        painter.rect_filled(rect, radius, bg);
    }
    let dashed_border = !node.is_alive
        || node.kind == LayoutNodeKind::Ghost
        || node.kind == LayoutNodeKind::Overflow
        || (node.kind == LayoutNodeKind::Hub && node.state == RelationState::Unavailable);
    if dashed_border {
        let pts = rounded_rect_outline(rect.shrink(0.5), (base_radius * zoom).clamp(2.0, 24.0));
        stroke_dashed_polyline(
            painter,
            &pts,
            4.5 * zoom.max(0.5),
            3.0 * zoom.max(0.5),
            0.0,
            border_stroke,
        );
    } else {
        painter.rect_stroke(rect, radius, border_stroke, StrokeKind::Inside);
    }

    // Connection port handles on focus, ancestor, child, and hub cards.
    if matches!(
        node.kind,
        LayoutNodeKind::Focus
            | LayoutNodeKind::Ancestor
            | LayoutNodeKind::Child
            | LayoutNodeKind::Hub
    ) {
        let hr = (5.0 * zoom).clamp(2.0, 6.5);
        let h_color = if flags.is_hovered || flags.is_selected {
            tokens.signal
        } else {
            palette.handle
        };
        let left_p = pos2(rect.left(), rect.center().y);
        let right_p = pos2(rect.right(), rect.center().y);
        for hp in [left_p, right_p] {
            if flags.is_hovered || flags.is_selected {
                painter.circle_filled(
                    hp,
                    hr + 3.0 * zoom.max(0.5),
                    fade(palette.handle_halo, opacity),
                );
            }
            painter.circle_filled(hp, hr + 1.8 * zoom.max(0.5), fade(palette.card, opacity));
            painter.circle_filled(hp, hr, fade(h_color, opacity));
        }
    }

    let card_painter = painter.with_clip_rect(rect.intersect(painter.clip_rect()));
    let line_col = fade(palette.card_line, opacity);
    let ink = fade(tokens.ink, opacity);
    let ink_2 = fade(tokens.ink_2, opacity);
    let ink_3 = fade(tokens.ink_3, opacity);

    match card_lod(zoom) {
        CardLod::Compact => {
            draw_node_card_compact(
                &card_painter,
                tokens,
                model,
                node,
                full_node,
                live_proc,
                rect,
                opacity,
                line_col,
                ink,
                ink_2,
                ink_3,
                format_time,
            );
            return;
        }
        CardLod::Overview => {
            draw_node_card_overview(
                &card_painter,
                tokens,
                model,
                node,
                rect,
                opacity,
                ink,
                ink_2,
            );
            return;
        }
        CardLod::Full => {}
    }

    let pad_x = (12.0 * zoom).clamp(4.0, 14.0);
    let hdr_h = (34.0 * zoom).min(rect.height() * 0.45);

    match node.kind {
        LayoutNodeKind::Focus => {
            card_painter.hline(
                rect.x_range(),
                rect.top() + hdr_h,
                Stroke::new(1.0, line_col),
            );
            let why_r = focus_why_btn_rect(rect, zoom);
            card_painter.rect(
                why_r,
                CornerRadius::same((why_r.width() * 0.5).round() as u8),
                fade(tokens.paper_3, opacity),
                Stroke::new(1.0, fade(tokens.rule, opacity)),
                StrokeKind::Inside,
            );
            draw_icon(
                &card_painter,
                Rect::from_center_size(why_r.center(), Vec2::splat((12.0 * zoom).clamp(5.0, 14.0))),
                IconName::Help,
                ink_2,
            );

            let pid_text = full_node.and_then(|n| n.pid).map(|p| format!("PID {p}"));
            let pid_w = if let Some(ref pt) = pid_text {
                let g = card_painter.layout_no_wrap(
                    pt.clone(),
                    FontId::monospace((10.0 * zoom).clamp(5.0, 12.0)),
                    ink_2,
                );
                g.size().x + (12.0 * zoom).clamp(4.0, 14.0) + (6.0 * zoom).clamp(2.0, 8.0)
            } else {
                0.0
            };
            let title_max_w = (why_r.left() - rect.left() - pad_x - pid_w - 6.0 * zoom).max(12.0);
            let title_g = layout_truncated_text(
                &card_painter,
                &node.label,
                FontId::monospace((13.0 * zoom).clamp(6.0, 16.0)),
                ink,
                title_max_w,
            );
            let title_pos = pos2(
                rect.left() + pad_x,
                rect.top() + hdr_h * 0.5 - title_g.size().y * 0.5,
            );
            let title_end_x = title_pos.x + title_g.size().x;
            card_painter.galley(title_pos, title_g, ink);

            if let Some(pt) = pid_text {
                let pg = card_painter.layout_no_wrap(
                    pt,
                    FontId::monospace((10.0 * zoom).clamp(5.0, 12.0)),
                    ink_2,
                );
                let chip_h = (18.0 * zoom).clamp(8.0, 22.0);
                let chip_w = pg.size().x + (10.0 * zoom).clamp(4.0, 12.0);
                let chip_r = Rect::from_min_size(
                    pos2(
                        title_end_x + (6.0 * zoom).clamp(2.0, 8.0),
                        rect.top() + hdr_h * 0.5 - chip_h * 0.5,
                    ),
                    vec2(chip_w, chip_h),
                );
                card_painter.rect(
                    chip_r,
                    CornerRadius::same((5.0 * zoom).round().clamp(2.0, 6.0) as u8),
                    fade(tokens.paper_3, opacity),
                    Stroke::new(1.0, fade(tokens.rule, opacity)),
                    StrokeKind::Inside,
                );
                card_painter.galley(chip_r.center() - pg.size() * 0.5, pg, ink_2);
            }

            // Live CPU + Memory (private -> working fallback) + mode badge.
            let cpu_text = format_cpu(live_proc.and_then(|r| match r.cpu_percent {
                Field::Available(v) => Some(v),
                Field::Unavailable(_) => None,
            }));
            let mem_bytes = live_proc.and_then(|r| match r.private_working_set_bytes {
                Field::Available(v) => Some(v),
                Field::Unavailable(_) => match r.working_set_bytes {
                    Field::Available(v) => Some(v),
                    Field::Unavailable(_) => None,
                },
            });
            let mem_text = format_bytes(mem_bytes);
            let mode_label = match model.mode {
                RoadmapMode::Historical => "EXITED",
                RoadmapMode::Paused => "PAUSED",
                RoadmapMode::Live => "LIVE",
            };

            let metrics_cy = rect.top() + hdr_h + (rect.bottom() - (rect.top() + hdr_h)) * 0.5;
            let pill_h = (24.0 * zoom).clamp(10.0, 28.0);
            let pill_font = FontId::monospace((11.0 * zoom).clamp(5.0, 13.0));
            let pill_pad = (8.0 * zoom).clamp(3.0, 10.0);
            let pill_r_rad = CornerRadius::same((7.0 * zoom).round().clamp(2.0, 8.0) as u8);

            let cpu_g = card_painter.layout_no_wrap(cpu_text, pill_font.clone(), ink);
            let cpu_ic = (11.0 * zoom).clamp(4.0, 13.0);
            let cpu_pill_w = pill_pad + cpu_ic + 4.0 * zoom + cpu_g.size().x + pill_pad;
            let cpu_rect = Rect::from_min_size(
                pos2(rect.left() + pad_x, metrics_cy - pill_h * 0.5),
                vec2(cpu_pill_w, pill_h),
            );
            card_painter.rect(
                cpu_rect,
                pill_r_rad,
                fade(tokens.paper_3, opacity),
                Stroke::new(1.0, fade(tokens.rule, opacity)),
                StrokeKind::Inside,
            );
            draw_icon(
                &card_painter,
                Rect::from_center_size(
                    pos2(
                        cpu_rect.left() + pill_pad + cpu_ic * 0.5,
                        cpu_rect.center().y,
                    ),
                    Vec2::splat(cpu_ic),
                ),
                IconName::Cpu,
                ink_2,
            );
            card_painter.galley(
                pos2(
                    cpu_rect.left() + pill_pad + cpu_ic + 4.0 * zoom,
                    cpu_rect.center().y - cpu_g.size().y * 0.5,
                ),
                cpu_g,
                ink,
            );

            let mem_g = card_painter.layout_no_wrap(mem_text, pill_font, ink);
            let mem_pill_w = pill_pad + mem_g.size().x + pill_pad;
            let mem_rect = Rect::from_min_size(
                pos2(
                    cpu_rect.right() + (7.0 * zoom).clamp(2.0, 8.0),
                    metrics_cy - pill_h * 0.5,
                ),
                vec2(mem_pill_w, pill_h),
            );
            card_painter.rect(
                mem_rect,
                pill_r_rad,
                fade(tokens.paper_3, opacity),
                Stroke::new(1.0, fade(tokens.rule, opacity)),
                StrokeKind::Inside,
            );
            card_painter.galley(mem_rect.center() - mem_g.size() * 0.5, mem_g, ink);

            let mode_g = card_painter.layout_no_wrap(
                mode_label.to_string(),
                FontId::monospace((10.0 * zoom).clamp(5.0, 12.0)),
                fade(tokens.signal, opacity),
            );
            card_painter.galley(
                pos2(
                    rect.right() - pad_x - mode_g.size().x,
                    metrics_cy - mode_g.size().y * 0.5,
                ),
                mode_g,
                fade(tokens.signal, opacity),
            );
        }
        LayoutNodeKind::Ancestor | LayoutNodeKind::Child => {
            let hdr_y = rect.top() + (34.0 * zoom).min(rect.height() * 0.52);
            card_painter.hline(rect.x_range(), hdr_y, Stroke::new(1.0, line_col));
            let show_focus_btn = (flags.is_hovered || flags.is_selected)
                && full_node.is_some_and(|n| n.key.is_some() && n.kind == NodeKind::Process);
            let title_right = if show_focus_btn {
                let fb = proc_focus_btn_rect(rect, zoom);
                card_painter.rect_filled(
                    fb,
                    CornerRadius::same((6.0 * zoom).round().clamp(2.0, 7.0) as u8),
                    fade(tokens.signal, opacity),
                );
                let fg = card_painter.layout_no_wrap(
                    "Focus".to_string(),
                    semibold_font((10.5 * zoom).clamp(5.0, 13.0)),
                    fade(palette.on_accent, opacity),
                );
                card_painter.galley(
                    fb.center() - fg.size() * 0.5,
                    fg,
                    fade(palette.on_accent, opacity),
                );
                fb.left() - 6.0 * zoom
            } else {
                rect.right() - pad_x
            };
            let title_g = layout_truncated_text(
                &card_painter,
                &node.label,
                FontId::monospace((12.0 * zoom).clamp(5.5, 14.0)),
                ink,
                (title_right - (rect.left() + pad_x)).max(12.0),
            );
            card_painter.galley(
                pos2(
                    rect.left() + pad_x,
                    rect.top() + (hdr_y - rect.top()) * 0.5 - title_g.size().y * 0.5,
                ),
                title_g,
                ink,
            );

            let sub_cy = hdr_y + (rect.bottom() - hdr_y) * 0.5;
            let sub_font = FontId::monospace((11.0 * zoom).clamp(5.0, 12.5));
            if let Some(exited_at) = full_node.and_then(|n| n.exited_at_ms) {
                let ic = (11.0 * zoom).clamp(4.0, 13.0);
                draw_icon(
                    &card_painter,
                    Rect::from_center_size(
                        pos2(rect.left() + pad_x + ic * 0.5, sub_cy),
                        Vec2::splat(ic),
                    ),
                    IconName::Clock,
                    ink_3,
                );
                let sg = layout_truncated_text(
                    &card_painter,
                    &format!("Exited {}", format_time(exited_at)),
                    sub_font,
                    ink_3,
                    (rect.right() - pad_x - (rect.left() + pad_x + ic + 4.0 * zoom)).max(10.0),
                );
                card_painter.galley(
                    pos2(
                        rect.left() + pad_x + ic + 4.0 * zoom,
                        sub_cy - sg.size().y * 0.5,
                    ),
                    sg,
                    ink_3,
                );
            } else {
                let mut left_text = match full_node.and_then(|n| n.pid) {
                    Some(pid) => format!("PID {pid}"),
                    None => "PID —".to_string(),
                };
                if let Some(Field::Available(cpu)) = live_proc.map(|r| &r.cpu_percent) {
                    left_text.push_str(&format!(" · {}", format_cpu(Some(*cpu))));
                }
                let state_tag = (node.kind == LayoutNodeKind::Ancestor)
                    .then(|| {
                        full_node.map(|n| {
                            if n.state == RelationState::ReportedByWindows {
                                "REPORTED"
                            } else {
                                "INFERRED"
                            }
                        })
                    })
                    .flatten();
                let state_w = if let Some(tag) = state_tag {
                    let tg = card_painter.layout_no_wrap(
                        tag.to_string(),
                        FontId::monospace((9.5 * zoom).clamp(4.5, 11.5)),
                        ink_3,
                    );
                    let w = tg.size().x + 6.0 * zoom;
                    card_painter.galley(
                        pos2(
                            rect.right() - pad_x - tg.size().x,
                            sub_cy - tg.size().y * 0.5,
                        ),
                        tg,
                        ink_3,
                    );
                    w
                } else {
                    0.0
                };
                let lg = layout_truncated_text(
                    &card_painter,
                    &left_text,
                    sub_font,
                    ink_3,
                    (rect.right() - pad_x - state_w - (rect.left() + pad_x)).max(10.0),
                );
                card_painter.galley(
                    pos2(rect.left() + pad_x, sub_cy - lg.size().y * 0.5),
                    lg,
                    ink_3,
                );
            }
        }
        LayoutNodeKind::Ghost => {
            let hdr_y = rect.top() + (34.0 * zoom).min(rect.height() * 0.52);
            card_painter.hline(
                rect.x_range(),
                hdr_y,
                Stroke::new(1.0, fade(tokens.rule, opacity)),
            );
            let ic = (13.0 * zoom).clamp(5.0, 15.0);
            draw_icon(
                &card_painter,
                Rect::from_center_size(
                    pos2(
                        rect.left() + pad_x + ic * 0.5,
                        rect.top() + (hdr_y - rect.top()) * 0.5,
                    ),
                    Vec2::splat(ic),
                ),
                IconName::Clock,
                ink_2,
            );
            let title_g = layout_truncated_text(
                &card_painter,
                &node.label,
                FontId::monospace((11.5 * zoom).clamp(5.5, 13.5)),
                ink_2,
                (rect.right() - pad_x - (rect.left() + pad_x + ic + 6.0 * zoom)).max(10.0),
            );
            card_painter.galley(
                pos2(
                    rect.left() + pad_x + ic + 6.0 * zoom,
                    rect.top() + (hdr_y - rect.top()) * 0.5 - title_g.size().y * 0.5,
                ),
                title_g,
                ink_2,
            );
            let sub = if node.subtitle.is_empty() {
                "Not in snapshot"
            } else {
                node.subtitle.as_str()
            };
            let sub_cy = hdr_y + (rect.bottom() - hdr_y) * 0.5;
            let sg = layout_truncated_text(
                &card_painter,
                sub,
                FontId::monospace((10.5 * zoom).clamp(5.0, 12.0)),
                ink_3,
                (rect.width() - pad_x * 2.0).max(10.0),
            );
            card_painter.galley(
                pos2(rect.left() + pad_x, sub_cy - sg.size().y * 0.5),
                sg,
                ink_3,
            );
        }
        LayoutNodeKind::Overflow => {
            let sig = fade(tokens.signal, opacity);
            let tg = layout_truncated_text(
                &card_painter,
                &node.label,
                FontId::monospace((11.0 * zoom).clamp(5.5, 13.0)),
                sig,
                (rect.width() - pad_x * 2.0).max(10.0),
            );
            let sg = layout_truncated_text(
                &card_painter,
                &node.subtitle,
                FontId::monospace((10.0 * zoom).clamp(5.0, 12.0)),
                sig,
                (rect.width() - pad_x * 2.0).max(10.0),
            );
            let total_h = tg.size().y + 2.0 * zoom + sg.size().y;
            let top = rect.center().y - total_h * 0.5;
            let tg_sz = tg.size();
            card_painter.galley(pos2(rect.center().x - tg_sz.x * 0.5, top), tg, sig);
            card_painter.galley(
                pos2(
                    rect.center().x - sg.size().x * 0.5,
                    top + tg_sz.y + 2.0 * zoom,
                ),
                sg,
                sig,
            );
        }
        LayoutNodeKind::Hub => {
            if let Some((hkind, label, count, hstate, has_items)) = hub_meta_for(model, &node.id) {
                let icon_box_sz = (34.0 * zoom).clamp(14.0, 38.0);
                let pad_h = (14.0 * zoom).clamp(5.0, 16.0);
                let icon_box = Rect::from_center_size(
                    pos2(rect.left() + pad_h + icon_box_sz * 0.5, rect.center().y),
                    Vec2::splat(icon_box_sz),
                );
                card_painter.rect(
                    icon_box,
                    CornerRadius::same((10.0 * zoom).round().clamp(2.0, 12.0) as u8),
                    fade(tokens.paper_3, opacity),
                    Stroke::new(
                        1.0,
                        fade(
                            if flags.is_hovered {
                                tokens.signal_border
                            } else {
                                tokens.rule
                            },
                            opacity,
                        ),
                    ),
                    StrokeKind::Inside,
                );
                let ic_col = if hstate == HubState::NotVisible {
                    fade(tokens.unavailable, opacity)
                } else if flags.is_hovered {
                    fade(tokens.signal, opacity)
                } else {
                    ink_2
                };
                draw_icon(
                    &card_painter,
                    Rect::from_center_size(
                        icon_box.center(),
                        Vec2::splat((15.0 * zoom).clamp(6.0, 18.0)),
                    ),
                    hub_icon(hkind),
                    ic_col,
                );

                let chev_reserve = if has_items {
                    let chev_sz = (14.0 * zoom).clamp(6.0, 16.0);
                    let chev_r = Rect::from_center_size(
                        pos2(rect.right() - pad_h - chev_sz * 0.5, rect.center().y),
                        Vec2::splat(chev_sz),
                    );
                    draw_icon(
                        &card_painter,
                        chev_r,
                        if node.is_expanded.unwrap_or(false) {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        },
                        ink_3,
                    );
                    chev_sz + 8.0 * zoom
                } else {
                    0.0
                };

                let text_left = icon_box.right() + (10.0 * zoom).clamp(4.0, 12.0);
                let text_right = rect.right() - pad_h - chev_reserve;
                let max_text_w = (text_right - text_left).max(12.0);

                let count_g = card_painter.layout_no_wrap(
                    count.to_string(),
                    FontId::monospace((10.0 * zoom).clamp(5.0, 12.0)),
                    ink_2,
                );
                let badge_w = count_g.size().x + (12.0 * zoom).clamp(4.0, 14.0);
                let badge_h = (18.0 * zoom).clamp(8.0, 22.0);
                let tg = layout_truncated_text(
                    &card_painter,
                    &label,
                    FontId::monospace((12.0 * zoom).clamp(5.5, 14.0)),
                    ink,
                    (max_text_w - badge_w - 6.0 * zoom).max(10.0),
                );
                let row1_y = rect.center().y - (10.0 * zoom).clamp(4.0, 12.0);
                let tg_w = tg.size().x;
                let tg_h = tg.size().y;
                card_painter.galley(pos2(text_left, row1_y - tg_h * 0.5), tg, ink);

                let badge_r = Rect::from_min_size(
                    pos2(
                        text_left + tg_w + (6.0 * zoom).clamp(2.0, 7.0),
                        row1_y - badge_h * 0.5,
                    ),
                    vec2(badge_w, badge_h),
                );
                card_painter.rect(
                    badge_r,
                    CornerRadius::same((6.0 * zoom).round().clamp(2.0, 7.0) as u8),
                    fade(tokens.paper_3, opacity),
                    Stroke::new(1.0, fade(tokens.rule, opacity)),
                    StrokeKind::Inside,
                );
                card_painter.galley(badge_r.center() - count_g.size() * 0.5, count_g, ink_2);

                let row2_y = rect.center().y + (11.0 * zoom).clamp(4.0, 13.0);
                let sub_font = FontId::monospace((10.5 * zoom).clamp(5.0, 12.0));
                if hstate == HubState::NotVisible {
                    let lk = (10.0 * zoom).clamp(4.0, 12.0);
                    draw_icon(
                        &card_painter,
                        Rect::from_center_size(pos2(text_left + lk * 0.5, row2_y), Vec2::splat(lk)),
                        IconName::Lock,
                        ink_3,
                    );
                    let sg = layout_truncated_text(
                        &card_painter,
                        "Not visible",
                        sub_font,
                        ink_3,
                        (max_text_w - lk - 4.0 * zoom).max(10.0),
                    );
                    card_painter.galley(
                        pos2(text_left + lk + 4.0 * zoom, row2_y - sg.size().y * 0.5),
                        sg,
                        ink_3,
                    );
                } else {
                    let sub_text =
                        hub_card_subtitle(hstate, count, node.is_expanded.unwrap_or(false));
                    let sg = layout_truncated_text(
                        &card_painter,
                        &sub_text,
                        sub_font,
                        ink_3,
                        max_text_w,
                    );
                    card_painter.galley(pos2(text_left, row2_y - sg.size().y * 0.5), sg, ink_3);
                }
            }
        }
        LayoutNodeKind::HubItem => {
            let ipx = (10.0 * zoom).clamp(4.0, 12.0);
            let max_w = (rect.width() - ipx * 2.0).max(10.0);
            let pg = layout_truncated_text(
                &card_painter,
                &node.label,
                FontId::monospace((11.0 * zoom).clamp(5.0, 13.0)),
                ink,
                max_w,
            );
            let subtitle = if node.parent_hub_id.as_deref() == Some(model.modules_hub.id.as_str()) {
                module_preview_secondary(model, &node.id, &node.subtitle, flags.hide_sensitive)
            } else {
                node.subtitle.clone()
            };
            if subtitle.is_empty() {
                card_painter.galley(
                    pos2(rect.left() + ipx, rect.center().y - pg.size().y * 0.5),
                    pg,
                    ink,
                );
            } else {
                let sg = layout_truncated_text(
                    &card_painter,
                    &subtitle,
                    FontId::monospace((10.0 * zoom).clamp(4.5, 11.5)),
                    ink_3,
                    max_w,
                );
                let total_h = pg.size().y + 1.0 * zoom + sg.size().y;
                let top = rect.center().y - total_h * 0.5;
                let pg_h = pg.size().y;
                card_painter.galley(pos2(rect.left() + ipx, top), pg, ink);
                card_painter.galley(pos2(rect.left() + ipx, top + pg_h + 1.0 * zoom), sg, ink_3);
            }
        }
    }
}

fn rounded_rect_outline(rect: Rect, radius: f32) -> Vec<Pos2> {
    let r = radius
        .min(rect.width() * 0.5)
        .min(rect.height() * 0.5)
        .max(0.0);
    let mut pts = Vec::with_capacity(28);
    let corners = [
        (
            pos2(rect.right() - r, rect.top() + r),
            -std::f32::consts::FRAC_PI_2,
            0.0,
        ),
        (
            pos2(rect.right() - r, rect.bottom() - r),
            0.0,
            std::f32::consts::FRAC_PI_2,
        ),
        (
            pos2(rect.left() + r, rect.bottom() - r),
            std::f32::consts::FRAC_PI_2,
            std::f32::consts::PI,
        ),
        (
            pos2(rect.left() + r, rect.top() + r),
            std::f32::consts::PI,
            std::f32::consts::PI * 1.5,
        ),
    ];
    for (center, a0, a1) in corners {
        for i in 0..=5 {
            let t = i as f32 / 5.0;
            let a = a0 + (a1 - a0) * t;
            pts.push(pos2(center.x + r * a.cos(), center.y + r * a.sin()));
        }
    }
    if let Some(first) = pts.first().copied() {
        pts.push(first);
    }
    pts
}

#[allow(clippy::too_many_arguments)]
fn draw_edge_label_pill(
    painter: &egui::Painter,
    tokens: &ThemeTokens,
    palette: &CanvasPalette,
    vp_rect: Rect,
    pan: Vec2,
    zoom: f32,
    mid_world: Pos2,
    edge: &LayoutEdge,
) {
    let label = if !edge.label.is_empty() {
        edge.label.as_str()
    } else {
        match edge.state {
            RelationState::ReportedByWindows => "Reported by Windows",
            RelationState::Inferred => "Inferred",
            RelationState::Unavailable => "Not visible",
        }
    };
    let screen_mid = world_to_screen(vp_rect.min, pan, zoom, mid_world);
    let galley = layout_truncated_text(painter, label, FontId::monospace(11.0), tokens.ink, 232.0);
    let pill_w = 8.0 + 7.0 + 6.0 + galley.size().x + 8.0;
    let pill_h = 24.0;
    let pad_x = (pill_w * 0.5).min(vp_rect.width() * 0.48);
    let pad_y = (18.0_f32).min(vp_rect.height() * 0.45);
    let cx = screen_mid.x.clamp(
        vp_rect.left() + pad_x,
        (vp_rect.right() - pad_x).max(vp_rect.left() + pad_x),
    );
    let cy = screen_mid.y.clamp(
        vp_rect.top() + pad_y,
        (vp_rect.bottom() - pad_y).max(vp_rect.top() + pad_y),
    );
    let pill_r = Rect::from_center_size(pos2(cx, cy), vec2(pill_w, pill_h));
    painter.rect(
        pill_r,
        CornerRadius::same(6),
        palette.panel,
        Stroke::new(1.0, palette.card_border),
        StrokeKind::Inside,
    );
    let dot_col = match edge.state {
        RelationState::ReportedByWindows => tokens.signal,
        RelationState::Inferred => palette.edge_inferred,
        RelationState::Unavailable => tokens.unavailable,
    };
    painter.circle_filled(pos2(pill_r.left() + 11.5, pill_r.center().y), 3.5, dot_col);
    painter.galley(
        pos2(
            pill_r.left() + 21.0,
            pill_r.center().y - galley.size().y * 0.5,
        ),
        galley,
        tokens.ink,
    );
}

/// Returns unscaled `(primary, secondary)` hover tooltip text for a graph node.
///
/// `HubItem` nodes always provide tooltips regardless of zoom level. All other
/// node kinds provide tooltips only in [`CardLod::Compact`] and [`CardLod::Overview`]
/// where full card details are condensed or hidden.
pub fn node_tooltip_text(
    model: &RoadmapModel,
    node: &LayoutNode,
    full_node: Option<&RoadmapNode>,
    live_proc: Option<&ProcessRecord>,
    lod: CardLod,
    hide_sensitive: bool,
    format_time: &dyn Fn(TimestampMs) -> String,
) -> Option<(String, String)> {
    if node.kind == LayoutNodeKind::HubItem {
        return hub_item_tooltip_text(model, node, hide_sensitive);
    }
    if lod == CardLod::Full {
        return None;
    }

    match node.kind {
        LayoutNodeKind::Focus | LayoutNodeKind::Ancestor | LayoutNodeKind::Child => {
            let primary = match full_node.and_then(|n| n.pid) {
                Some(pid) => format!("{} (PID {pid})", node.label),
                None => node.label.clone(),
            };
            let secondary = if let Some(exited_at) = full_node.and_then(|n| n.exited_at_ms) {
                format!("Exited {}", format_time(exited_at))
            } else {
                let mut parts: Vec<String> = Vec::new();
                if let Some(proc_rec) = live_proc {
                    if let Field::Available(cpu) = proc_rec.cpu_percent {
                        parts.push(format!("CPU {}", format_cpu(Some(cpu))));
                    }
                    match proc_rec.private_working_set_bytes {
                        Field::Available(pws) => {
                            parts.push(format!("PWS {}", format_bytes(Some(pws))));
                        }
                        Field::Unavailable(_) => {
                            if let Field::Available(ws) = proc_rec.working_set_bytes {
                                parts.push(format!("WS {}", format_bytes(Some(ws))));
                            }
                        }
                    }
                }
                if node.kind == LayoutNodeKind::Ancestor
                    && let Some(fn_node) = full_node
                {
                    parts.push(
                        if fn_node.state == RelationState::ReportedByWindows {
                            "Reported"
                        } else {
                            "Inferred"
                        }
                        .to_string(),
                    );
                }
                if node.kind == LayoutNodeKind::Focus && model.mode == RoadmapMode::Historical {
                    parts.push("Exited".to_string());
                }
                if parts.is_empty() {
                    node.subtitle.clone()
                } else {
                    parts.join(" · ")
                }
            };
            Some((primary, secondary))
        }
        LayoutNodeKind::Hub => {
            let (_, label, count, hstate, _) = hub_meta_for(model, &node.id)?;
            let primary = format!("{label} ({count})");
            let secondary = if hstate == HubState::NotVisible {
                "Not visible".to_string()
            } else {
                hub_card_subtitle(hstate, count, node.is_expanded.unwrap_or(false))
            };
            Some((primary, secondary))
        }
        LayoutNodeKind::Ghost => Some((
            node.label.clone(),
            if node.subtitle.is_empty() {
                "Not in snapshot".to_string()
            } else {
                node.subtitle.clone()
            },
        )),
        LayoutNodeKind::Overflow => Some((node.label.clone(), node.subtitle.clone())),
        LayoutNodeKind::HubItem => unreachable!(),
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_node_card_compact(
    card_painter: &egui::Painter,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    node: &LayoutNode,
    full_node: Option<&RoadmapNode>,
    live_proc: Option<&ProcessRecord>,
    rect: Rect,
    opacity: f32,
    line_col: Color32,
    ink: Color32,
    ink_2: Color32,
    ink_3: Color32,
    format_time: &dyn Fn(TimestampMs) -> String,
) {
    let pad_x = 6.0_f32.min((rect.width() * 0.12).max(2.0));
    let max_w = (rect.width() - pad_x * 2.0).max(8.0);
    let show_sub = rect.height() >= 30.0;

    match node.kind {
        LayoutNodeKind::Focus => {
            let split_y = rect.top() + rect.height() * 0.52;
            card_painter.hline(rect.x_range(), split_y, Stroke::new(1.0, line_col));
            let title_g =
                layout_truncated_text(card_painter, &node.label, semibold_font(11.5), ink, max_w);
            card_painter.galley(
                pos2(
                    rect.left() + pad_x,
                    rect.top() + (split_y - rect.top()) * 0.5 - title_g.size().y * 0.5,
                ),
                title_g,
                ink,
            );
            let cpu_text = format_cpu(live_proc.and_then(|r| match r.cpu_percent {
                Field::Available(v) => Some(v),
                Field::Unavailable(_) => None,
            }));
            let mem_text =
                format_bytes(live_proc.and_then(|r| match r.private_working_set_bytes {
                    Field::Available(v) => Some(v),
                    Field::Unavailable(_) => match r.working_set_bytes {
                        Field::Available(v) => Some(v),
                        Field::Unavailable(_) => None,
                    },
                }));
            let mut sub = format!("{cpu_text} · {mem_text}");
            if model.mode == RoadmapMode::Historical {
                sub.push_str(" · EXITED");
            }
            let sg =
                layout_truncated_text(card_painter, &sub, FontId::monospace(9.5), ink_2, max_w);
            card_painter.galley(
                pos2(
                    rect.left() + pad_x,
                    split_y + (rect.bottom() - split_y) * 0.5 - sg.size().y * 0.5,
                ),
                sg,
                ink_2,
            );
        }
        LayoutNodeKind::Ancestor | LayoutNodeKind::Child => {
            let title_g =
                layout_truncated_text(card_painter, &node.label, semibold_font(10.5), ink, max_w);
            if show_sub {
                let row1_y = rect.top() + rect.height() * 0.34;
                let row2_y = rect.top() + rect.height() * 0.72;
                card_painter.galley(
                    pos2(rect.left() + pad_x, row1_y - title_g.size().y * 0.5),
                    title_g,
                    ink,
                );
                let sub = if let Some(exited_at) = full_node.and_then(|n| n.exited_at_ms) {
                    format!("Exited {}", format_time(exited_at))
                } else {
                    let mut text = match full_node.and_then(|n| n.pid) {
                        Some(pid) => format!("PID {pid}"),
                        None => "PID —".to_string(),
                    };
                    if let Some(Field::Available(cpu)) = live_proc.map(|r| &r.cpu_percent) {
                        text.push_str(&format!(" · {}", format_cpu(Some(*cpu))));
                    }
                    text
                };
                let sg =
                    layout_truncated_text(card_painter, &sub, FontId::monospace(9.0), ink_3, max_w);
                card_painter.galley(
                    pos2(rect.left() + pad_x, row2_y - sg.size().y * 0.5),
                    sg,
                    ink_3,
                );
            } else {
                card_painter.galley(
                    pos2(
                        rect.left() + pad_x,
                        rect.center().y - title_g.size().y * 0.5,
                    ),
                    title_g,
                    ink,
                );
            }
        }
        LayoutNodeKind::Ghost => {
            let title_g =
                layout_truncated_text(card_painter, &node.label, semibold_font(10.0), ink_2, max_w);
            if show_sub {
                let row1_y = rect.top() + rect.height() * 0.34;
                let row2_y = rect.top() + rect.height() * 0.72;
                card_painter.galley(
                    pos2(rect.left() + pad_x, row1_y - title_g.size().y * 0.5),
                    title_g,
                    ink_2,
                );
                let sub = "Not in snapshot";
                let sg =
                    layout_truncated_text(card_painter, sub, FontId::monospace(9.0), ink_3, max_w);
                card_painter.galley(
                    pos2(rect.left() + pad_x, row2_y - sg.size().y * 0.5),
                    sg,
                    ink_3,
                );
            } else {
                card_painter.galley(
                    pos2(
                        rect.left() + pad_x,
                        rect.center().y - title_g.size().y * 0.5,
                    ),
                    title_g,
                    ink_2,
                );
            }
        }
        LayoutNodeKind::Overflow => {
            let sig = fade(tokens.signal, opacity);
            let tg =
                layout_truncated_text(card_painter, &node.label, semibold_font(10.0), sig, max_w);
            let sz = tg.size();
            card_painter.galley(
                pos2(rect.center().x - sz.x * 0.5, rect.center().y - sz.y * 0.5),
                tg,
                sig,
            );
        }
        LayoutNodeKind::Hub => {
            if let Some((_, label, count, hstate, _)) = hub_meta_for(model, &node.id) {
                let dot_r = 3.0;
                let dot_x = rect.left() + pad_x + dot_r;
                let dot_col = if hstate == HubState::NotVisible {
                    fade(tokens.unavailable, opacity)
                } else {
                    fade(tokens.signal, opacity)
                };
                let text_left = dot_x + dot_r + 5.0;
                let hub_max_w = (rect.right() - pad_x - text_left).max(8.0);
                let title = format!("{label} ({count})");
                let tg = layout_truncated_text(
                    card_painter,
                    &title,
                    semibold_font(10.5),
                    ink,
                    hub_max_w,
                );
                if show_sub {
                    let row1_y = rect.top() + rect.height() * 0.34;
                    let row2_y = rect.top() + rect.height() * 0.72;
                    card_painter.circle_filled(pos2(dot_x, row1_y), dot_r, dot_col);
                    card_painter.galley(pos2(text_left, row1_y - tg.size().y * 0.5), tg, ink);
                    let sub_text = if hstate == HubState::NotVisible {
                        "Not visible".to_string()
                    } else {
                        hub_card_subtitle(hstate, count, node.is_expanded.unwrap_or(false))
                    };
                    let sg = layout_truncated_text(
                        card_painter,
                        &sub_text,
                        FontId::monospace(9.0),
                        ink_3,
                        hub_max_w,
                    );
                    card_painter.galley(pos2(text_left, row2_y - sg.size().y * 0.5), sg, ink_3);
                } else {
                    card_painter.circle_filled(pos2(dot_x, rect.center().y), dot_r, dot_col);
                    card_painter.galley(
                        pos2(text_left, rect.center().y - tg.size().y * 0.5),
                        tg,
                        ink,
                    );
                }
            }
        }
        LayoutNodeKind::HubItem => {
            let tg = layout_truncated_text(
                card_painter,
                &node.label,
                FontId::monospace(9.5),
                ink,
                max_w,
            );
            card_painter.galley(
                pos2(rect.left() + pad_x, rect.center().y - tg.size().y * 0.5),
                tg,
                ink,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_node_card_overview(
    card_painter: &egui::Painter,
    tokens: &ThemeTokens,
    model: &RoadmapModel,
    node: &LayoutNode,
    rect: Rect,
    opacity: f32,
    ink: Color32,
    ink_2: Color32,
) {
    let strip_col = match node.kind {
        LayoutNodeKind::Focus | LayoutNodeKind::Overflow => Some(fade(tokens.signal, opacity)),
        LayoutNodeKind::Hub => hub_meta_for(model, &node.id).map(|(_, _, _, hstate, _)| {
            if hstate == HubState::NotVisible {
                fade(tokens.unavailable, opacity)
            } else {
                fade(tokens.signal_border, opacity)
            }
        }),
        _ => None,
    };
    if let Some(col) = strip_col {
        let strip = Rect::from_min_size(rect.min, vec2(3.0_f32.min(rect.width()), rect.height()));
        card_painter.rect_filled(strip, CornerRadius::ZERO, col);
    }

    if rect.height() < OVERVIEW_LABEL_MIN_HEIGHT_PX || rect.width() < OVERVIEW_LABEL_MIN_WIDTH_PX {
        return;
    }

    let (text, font, col) = match node.kind {
        LayoutNodeKind::Focus => (
            short_overview_label(&node.label).to_string(),
            semibold_font(10.0),
            ink,
        ),
        LayoutNodeKind::Hub => {
            let txt = hub_meta_for(model, &node.id)
                .map(|(_, label, count, _, _)| format!("{label} ({count})"))
                .unwrap_or_else(|| node.label.clone());
            (txt, semibold_font(9.5), ink)
        }
        LayoutNodeKind::Overflow => (
            node.label.clone(),
            semibold_font(9.5),
            fade(tokens.signal, opacity),
        ),
        LayoutNodeKind::Ghost => (
            short_overview_label(&node.label).to_string(),
            semibold_font(9.5),
            ink_2,
        ),
        _ => (
            short_overview_label(&node.label).to_string(),
            semibold_font(9.5),
            ink,
        ),
    };
    let max_w = (rect.width() - 10.0).max(8.0);
    let g = layout_truncated_text(card_painter, &text, font, col, max_w);
    let sz = g.size();
    card_painter.galley(
        pos2(rect.center().x - sz.x * 0.5, rect.center().y - sz.y * 0.5),
        g,
        col,
    );
}

fn draw_node_tooltip(
    painter: &egui::Painter,
    tokens: &ThemeTokens,
    palette: &CanvasPalette,
    vp_rect: Rect,
    card_rect: Rect,
    primary: &str,
    secondary: &str,
) {
    let max_text_w = (vp_rect.width() - 40.0).clamp(120.0, 360.0);
    let pg = layout_truncated_text(
        painter,
        primary,
        semibold_font(tokens.text_xs),
        tokens.ink,
        max_text_w,
    );
    let sg = (!secondary.is_empty()).then(|| {
        layout_truncated_text(
            painter,
            secondary,
            FontId::monospace(10.5),
            tokens.ink_3,
            max_text_w,
        )
    });
    let content_w = sg
        .as_ref()
        .map_or(pg.size().x, |s| pg.size().x.max(s.size().x));
    let content_h = pg.size().y + sg.as_ref().map_or(0.0, |s| 2.0 + s.size().y);
    let tip_w = content_w + 16.0;
    let tip_h = content_h + 12.0;

    let min_x = vp_rect.left() + 8.0;
    let max_x = (vp_rect.right() - tip_w - 8.0).max(min_x);
    let tx = (card_rect.center().x - tip_w * 0.5).clamp(min_x, max_x);
    let below_y = card_rect.bottom() + 6.0;
    let ty = if below_y + tip_h <= vp_rect.bottom() - 8.0 {
        below_y
    } else {
        (card_rect.top() - tip_h - 6.0).max(vp_rect.top() + 8.0)
    };
    let tip_r = Rect::from_min_size(pos2(tx, ty), vec2(tip_w, tip_h));
    painter.rect(
        tip_r,
        CornerRadius::same(6),
        palette.panel,
        Stroke::new(1.0, palette.card_border),
        StrokeKind::Inside,
    );
    let pg_h = pg.size().y;
    painter.galley(pos2(tip_r.left() + 8.0, tip_r.top() + 6.0), pg, tokens.ink);
    if let Some(sg) = sg {
        painter.galley(
            pos2(tip_r.left() + 8.0, tip_r.top() + 6.0 + pg_h + 2.0),
            sg,
            tokens.ink_3,
        );
    }
}

struct ToolbarLayout {
    rect: Rect,
    focus_key: Option<(ProcessKey, String)>,
    hub_toggle: Option<(String, bool)>,
    why: Option<WhyTarget>,
}

fn compute_toolbar_layout(
    model: &RoadmapModel,
    node: &LayoutNode,
    vp_rect: Rect,
    pan: Vec2,
    zoom: f32,
    format_time: &dyn Fn(TimestampMs) -> String,
) -> Option<ToolbarLayout> {
    let full = roadmap_node_by_id(model, &node.id);
    let focus_key = full
        .filter(|n| n.key.is_some() && n.kind == NodeKind::Process && n.id != model.focus.id)
        .and_then(|n| n.key.map(|k| (k, n.label.clone())));
    let hub_toggle = (node.kind == LayoutNodeKind::Hub && hub_has_preview_items(model, &node.id))
        .then(|| (node.id.clone(), node.is_expanded.unwrap_or(false)));
    let why = why_target_for_node(model, &node.id, format_time);

    if focus_key.is_none() && hub_toggle.is_none() && why.is_none() {
        return None;
    }

    let mut total_w = 8.0;
    if focus_key.is_some() {
        total_w += 66.0;
    }
    if let Some((_, expanded)) = &hub_toggle {
        total_w += if *expanded { 80.0 } else { 72.0 };
    }
    if why.is_some() {
        total_w += 58.0;
    }
    let btn_count = usize::from(focus_key.is_some())
        + usize::from(hub_toggle.is_some())
        + usize::from(why.is_some());
    total_w += (btn_count.saturating_sub(1) as f32) * 2.0;
    let total_h = 34.0;

    let sr = world_rect_to_screen(vp_rect.min, pan, zoom, node_world_rect(node));
    let half = (total_w * 0.5).min((vp_rect.width() * 0.5 - 8.0).max(32.0));
    let cx = sr.center().x.clamp(
        vp_rect.left() + half,
        (vp_rect.right() - half).max(vp_rect.left() + half),
    );
    let top_above = sr.top() - TOOLBAR_GAP_PX;
    let place_below = (top_above - vp_rect.top()) < TOOLBAR_FLIP_TOP_PX;
    let rect = if place_below {
        Rect::from_min_size(
            pos2(cx - total_w * 0.5, sr.bottom() + TOOLBAR_GAP_PX),
            vec2(total_w, total_h),
        )
    } else {
        Rect::from_min_size(
            pos2(cx - total_w * 0.5, top_above - total_h),
            vec2(total_w, total_h),
        )
    };
    Some(ToolbarLayout {
        rect,
        focus_key,
        hub_toggle,
        why,
    })
}

fn render_node_toolbar(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    palette: &CanvasPalette,
    tb: &ToolbarLayout,
) -> GraphCanvasAction {
    let mut action = GraphCanvasAction::None;
    ui.painter().rect(
        tb.rect,
        CornerRadius::same(8),
        palette.panel,
        Stroke::new(1.0, palette.card_border),
        StrokeKind::Inside,
    );
    let mut x = tb.rect.left() + 4.0;
    let h = 26.0;
    let y = tb.rect.center().y - h * 0.5;

    if let Some((key, label)) = &tb.focus_key {
        let r = Rect::from_min_size(pos2(x, y), vec2(66.0, h));
        let resp = ui
            .interact(r, egui::Id::unique("pg_tb_focus"), Sense::click())
            .on_hover_text("Make this the focus process (R)");
        let bg = if resp.hovered() {
            tokens.signal_hover
        } else {
            tokens.signal
        };
        ui.painter().rect_filled(r, CornerRadius::same(6), bg);
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), Vec2::splat(12.0)),
            IconName::Center,
            palette.on_accent,
        );
        let g = ui.painter().layout_no_wrap(
            "Focus".to_string(),
            semibold_font(tokens.text_xs),
            palette.on_accent,
        );
        ui.painter().galley(
            pos2(r.left() + 25.0, r.center().y - g.size().y * 0.5),
            g,
            palette.on_accent,
        );
        annotate_named_button(&resp, "Focus");
        if resp.clicked() {
            action = GraphCanvasAction::Recenter(*key, label.clone());
        }
        x = r.right() + 2.0;
    }
    if let Some((hub_id, expanded)) = &tb.hub_toggle {
        let w = if *expanded { 80.0 } else { 72.0 };
        let r = Rect::from_min_size(pos2(x, y), vec2(w, h));
        let lbl = if *expanded { "Collapse" } else { "Expand" };
        let resp = ui
            .interact(r, egui::Id::unique(("pg_tb_hub", hub_id)), Sense::click())
            .on_hover_text(if *expanded {
                "Collapse items"
            } else {
                "Expand items"
            });
        if resp.hovered() {
            ui.painter()
                .rect_filled(r, CornerRadius::same(6), tokens.paper_hover);
        }
        let fg = if resp.hovered() {
            tokens.ink
        } else {
            tokens.ink_2
        };
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), Vec2::splat(12.0)),
            if *expanded {
                IconName::ChevronDown
            } else {
                IconName::ChevronRight
            },
            fg,
        );
        let g = ui
            .painter()
            .layout_no_wrap(lbl.to_string(), semibold_font(tokens.text_xs), fg);
        ui.painter().galley(
            pos2(r.left() + 24.0, r.center().y - g.size().y * 0.5),
            g,
            fg,
        );
        annotate_named_button(&resp, lbl);
        if resp.clicked() {
            action = GraphCanvasAction::ToggleHub(hub_id.clone());
        }
        x = r.right() + 2.0;
    }
    if let Some(why) = &tb.why {
        let r = Rect::from_min_size(pos2(x, y), vec2(58.0, h));
        let id = egui::Id::unique("pg_tb_why");
        let resp = ui
            .interact(r, id, Sense::click())
            .on_hover_text("Why is this here?");
        if resp.hovered() {
            ui.painter()
                .rect_filled(r, CornerRadius::same(6), tokens.paper_hover);
        }
        let fg = if resp.hovered() {
            tokens.ink
        } else {
            tokens.ink_2
        };
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(r.left() + 14.0, r.center().y), Vec2::splat(12.0)),
            IconName::Help,
            fg,
        );
        let g = ui
            .painter()
            .layout_no_wrap("Why".to_string(), semibold_font(tokens.text_xs), fg);
        ui.painter().galley(
            pos2(r.left() + 25.0, r.center().y - g.size().y * 0.5),
            g,
            fg,
        );
        annotate_named_button(&resp, "Why");
        if resp.clicked() {
            action = GraphCanvasAction::OpenWhy(why.clone(), id);
        }
    }
    action
}

fn compute_minimap_viewport_rect(
    pan: Vec2,
    zoom: f32,
    vp_size: Vec2,
    mini_rect: Rect,
    tx: f64,
    ty: f64,
    scale: f64,
) -> Rect {
    let z = zoom.max(MIN_EFFECTIVE_ZOOM);
    let view_left = (-pan.x / z) as f64;
    let view_top = (-pan.y / z) as f64;
    let vx = mini_rect.left() + (tx + view_left * scale) as f32;
    let vy = mini_rect.top() + (ty + view_top * scale) as f32;
    let vw = ((vp_size.x / z) as f64 * scale).max(4.0) as f32;
    let vh = ((vp_size.y / z) as f64 * scale).max(4.0) as f32;
    Rect::from_min_size(pos2(vx, vy), vec2(vw, vh))
}

#[allow(clippy::too_many_arguments)]
fn render_minimap(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    palette: &CanvasPalette,
    state: &mut GraphCanvasState,
    layout: &processlens_core::LayoutResult,
    selected_node_id: Option<&str>,
    search_matches: Option<&BTreeSet<String>>,
    vp_size: Vec2,
    mini_rect: Rect,
    input_enabled: bool,
) {
    let id = egui::Id::unique("pg_minimap");
    let resp = ui
        .interact(mini_rect, id, Sense::click_and_drag())
        .on_hover_text("Overview map — click or drag to move");
    ui.ctx().accesskit_node_builder(resp.id, |node| {
        node.set_role(egui::accesskit::Role::Image);
        node.set_label("Graph overview map. Click or drag to move the view.");
    });

    let b = &layout.bounds;
    let min_x = b.min_x - MINI_PAD;
    let min_y = b.min_y - MINI_PAD;
    let max_x = b.max_x + MINI_PAD;
    let max_y = b.max_y + MINI_PAD;
    let w = (max_x - min_x).max(1.0);
    let h = (max_y - min_y).max(1.0);
    let scale = (MINI_W as f64 / w).min(MINI_H as f64 / h);
    let tx = (MINI_W as f64 - w * scale) * 0.5 - min_x * scale;
    let ty = (MINI_H as f64 - h * scale) * 0.5 - min_y * scale;

    if input_enabled {
        let was_dragging = state.mini_dragging;
        if resp.drag_started() || resp.clicked() {
            state.mini_dragging = true;
            if !was_dragging {
                ui.ctx().request_repaint();
            }
        }
        if state.mini_dragging
            && let Some(ptr) = ui.ctx().input(|i| i.pointer.latest_pos())
        {
            state.cancel_animation();
            let prev_pan = state.pan;
            let mx = (ptr.x - mini_rect.left()).clamp(0.0, MINI_W) as f64;
            let my = (ptr.y - mini_rect.top()).clamp(0.0, MINI_H) as f64;
            let wx = (mx - tx) / scale;
            let wy = (my - ty) / scale;
            state.pan = vec2(
                vp_size.x * 0.5 - wx as f32 * state.zoom,
                vp_size.y * 0.5 - wy as f32 * state.zoom,
            );
            if (state.pan - prev_pan).length_sq() > 0.001 {
                ui.ctx().request_repaint();
            }
        }
        if ui.ctx().input(|i| i.pointer.primary_released()) && state.mini_dragging {
            state.mini_dragging = false;
            ui.ctx().request_repaint();
        }
    }

    let mp = ui.painter().with_clip_rect(mini_rect);
    mp.rect_filled(mini_rect, CornerRadius::same(6), palette.minimap_bg);

    for n in &layout.nodes {
        let rx = mini_rect.left() + (tx + (n.x - n.width * 0.5) * scale) as f32;
        let ry = mini_rect.top() + (ty + (n.y - n.height * 0.5) * scale) as f32;
        let rw = (n.width * scale).max(2.0) as f32;
        let rh = (n.height * scale).max(2.0) as f32;
        let nr = Rect::from_min_size(pos2(rx, ry), vec2(rw, rh));
        let is_search_hit = search_matches.is_some_and(|set| set.contains(&n.id));
        let fill = if is_search_hit || n.kind == LayoutNodeKind::Focus {
            tokens.signal
        } else if search_matches.is_some() {
            fade(palette.mini_node, 0.35)
        } else if matches!(n.kind, LayoutNodeKind::Ancestor | LayoutNodeKind::Child)
            && n.is_alive
            && n.state == RelationState::ReportedByWindows
        {
            palette.mini_node
        } else {
            fade(palette.mini_node, 0.75)
        };
        mp.rect_filled(nr, CornerRadius::same(3), fill);
        if selected_node_id == Some(n.id.as_str()) || is_search_hit {
            mp.rect_stroke(
                nr,
                CornerRadius::same(3),
                Stroke::new(1.25, tokens.signal),
                StrokeKind::Inside,
            );
        }
    }

    let raw_vr =
        compute_minimap_viewport_rect(state.pan, state.zoom, vp_size, mini_rect, tx, ty, scale);
    let vr = raw_vr.intersect(mini_rect);

    // 4-strip mask outside the current viewport indicator (avoids winding-rule issues).
    let mask = palette.mini_mask;
    if vr.top() > mini_rect.top() {
        mp.rect_filled(
            Rect::from_min_max(mini_rect.left_top(), pos2(mini_rect.right(), vr.top())),
            CornerRadius::ZERO,
            mask,
        );
    }
    if vr.bottom() < mini_rect.bottom() {
        mp.rect_filled(
            Rect::from_min_max(
                pos2(mini_rect.left(), vr.bottom()),
                mini_rect.right_bottom(),
            ),
            CornerRadius::ZERO,
            mask,
        );
    }
    if vr.left() > mini_rect.left() {
        mp.rect_filled(
            Rect::from_min_max(
                pos2(mini_rect.left(), vr.top()),
                pos2(vr.left(), vr.bottom()),
            ),
            CornerRadius::ZERO,
            mask,
        );
    }
    if vr.right() < mini_rect.right() {
        mp.rect_filled(
            Rect::from_min_max(
                pos2(vr.right(), vr.top()),
                pos2(mini_rect.right(), vr.bottom()),
            ),
            CornerRadius::ZERO,
            mask,
        );
    }
    mp.rect_stroke(
        raw_vr,
        CornerRadius::same(4),
        Stroke::new(1.25, tokens.signal),
        StrokeKind::Inside,
    );
    ui.painter().rect_stroke(
        mini_rect,
        CornerRadius::same(6),
        Stroke::new(1.0, palette.control_shadow),
        StrokeKind::Outside,
    );
}

#[allow(clippy::too_many_arguments)]
fn render_viewport_controls(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    palette: &CanvasPalette,
    state: &mut GraphCanvasState,
    bounds: &LayoutBounds,
    focus_node: Option<&LayoutNode>,
    vp_size: Vec2,
    controls_rect: Rect,
    reduce_motion: bool,
    now_s: f64,
) {
    ui.painter().rect(
        controls_rect,
        CornerRadius::same(6),
        palette.control_bg,
        Stroke::new(1.0, palette.control_shadow),
        StrokeKind::Outside,
    );

    let zoom_pct = format!("{}%", (state.zoom * 100.0).round() as i32);
    let draw_slot = |ui: &mut egui::Ui,
                     idx: usize,
                     id_salt: &'static str,
                     label: &str,
                     tip: &str,
                     enabled: bool,
                     active: bool,
                     toggle: bool,
                     icon: Option<IconName>,
                     text: Option<&str>|
     -> bool {
        let r = Rect::from_min_size(
            pos2(
                controls_rect.left(),
                controls_rect.top() + idx as f32 * CTRL_BTN_SIZE,
            ),
            Vec2::splat(CTRL_BTN_SIZE),
        );
        let resp = ui
            .interact(
                r,
                egui::Id::unique(id_salt),
                if enabled {
                    Sense::click()
                } else {
                    Sense::hover()
                },
            )
            .on_hover_text(tip);
        let bg = if active {
            if enabled && resp.hovered() {
                tokens.signal_hover
            } else {
                tokens.signal
            }
        } else if enabled && resp.hovered() {
            palette.control_bg_hover
        } else {
            palette.control_bg
        };
        let fg = if active {
            palette.on_accent
        } else if enabled {
            palette.control_fg
        } else {
            fade(palette.control_fg, 0.4)
        };
        let rounding = if idx == 0 {
            CornerRadius {
                nw: 6,
                ne: 6,
                sw: 0,
                se: 0,
            }
        } else if idx == 6 {
            CornerRadius {
                nw: 0,
                ne: 0,
                sw: 6,
                se: 6,
            }
        } else {
            CornerRadius::ZERO
        };
        ui.painter().rect_filled(r, rounding, bg);
        if idx < 6 {
            ui.painter().hline(
                r.x_range(),
                r.bottom() - 0.5,
                Stroke::new(1.0, palette.control_line),
            );
        }
        if let Some(ic) = icon {
            draw_icon(
                ui.painter(),
                Rect::from_center_size(r.center(), Vec2::splat(12.0)),
                ic,
                fg,
            );
        } else if let Some(txt) = text {
            let g = ui
                .painter()
                .layout_no_wrap(txt.to_string(), FontId::monospace(8.5), fg);
            ui.painter().galley(r.center() - g.size() * 0.5, g, fg);
        }
        if toggle {
            annotate_toggle_button(&resp, label, active);
        } else {
            annotate_named_button(&resp, label);
        }
        enabled && resp.clicked()
    };

    if draw_slot(
        ui,
        0,
        "pg_ctrl_zoom_in",
        "Zoom in",
        "Zoom in (+)",
        !state.locked,
        false,
        false,
        Some(IconName::Plus),
        None,
    ) {
        state.zoom_by(BTN_ZOOM_FACTOR, vp_size * 0.5);
        ui.ctx().request_repaint();
    }
    if draw_slot(
        ui,
        1,
        "pg_ctrl_zoom_reset",
        &format!("Reset zoom to 100% (currently {zoom_pct})"),
        "Reset zoom to 100%",
        !state.locked,
        false,
        false,
        None,
        Some(&zoom_pct),
    ) {
        state.reset_zoom(focus_node, vp_size);
        ui.ctx().request_repaint();
    }
    if draw_slot(
        ui,
        2,
        "pg_ctrl_zoom_out",
        "Zoom out",
        "Zoom out (-)",
        !state.locked,
        false,
        false,
        Some(IconName::Minus),
        None,
    ) {
        state.zoom_by(1.0 / BTN_ZOOM_FACTOR, vp_size * 0.5);
        ui.ctx().request_repaint();
    }
    if draw_slot(
        ui,
        3,
        "pg_ctrl_fit",
        "Fit graph",
        "Fit graph (0)",
        true,
        false,
        false,
        Some(IconName::Fit),
        None,
    ) {
        let (fit_z, fit_p) = compute_fit_view(bounds.clone(), vp_size);
        state.set_view_or_animate(fit_z, fit_p, true, reduce_motion, now_s);
        ui.ctx().request_repaint();
    }
    if draw_slot(
        ui,
        4,
        "pg_ctrl_center",
        "Center on focus",
        "Center on focus",
        true,
        false,
        false,
        Some(IconName::Center),
        None,
    ) {
        state.center_focus(focus_node, vp_size);
        ui.ctx().request_repaint();
    }
    let lock_lbl = if state.locked {
        "Unlock pan and zoom"
    } else {
        "Lock pan and zoom"
    };
    if draw_slot(
        ui,
        5,
        "pg_ctrl_lock",
        lock_lbl,
        lock_lbl,
        true,
        state.locked,
        true,
        Some(if state.locked {
            IconName::Lock
        } else {
            IconName::Eye
        }),
        None,
    ) {
        state.locked = !state.locked;
        ui.ctx().request_repaint();
    }
    let map_lbl = if state.show_minimap {
        "Hide overview map"
    } else {
        "Show overview map"
    };
    if draw_slot(
        ui,
        6,
        "pg_ctrl_minimap",
        map_lbl,
        map_lbl,
        true,
        state.show_minimap,
        true,
        Some(IconName::Map),
        None,
    ) {
        state.show_minimap = !state.show_minimap;
        ui.ctx().request_repaint();
    }
}

fn estimated_context_menu_height(
    model: &RoadmapModel,
    node_by_id: &HashMap<&str, &LayoutNode>,
    node_id: &str,
    format_time: &dyn Fn(TimestampMs) -> String,
) -> f32 {
    let Some(node) = node_by_id.get(node_id).copied() else {
        return 40.0;
    };
    let count = build_context_menu_items(model, node, format_time)
        .len()
        .max(1);
    8.0 + count as f32 * 30.0 + (count.saturating_sub(1) as f32)
}

#[allow(clippy::too_many_arguments)]
fn render_context_menu(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    palette: &CanvasPalette,
    state: &mut GraphCanvasState,
    node_by_id: &HashMap<&str, &LayoutNode>,
    vp_size: Vec2,
    pos: Pos2,
    node_id: &str,
    items: &[GraphContextMenuItem],
) -> GraphCanvasAction {
    let mut action = GraphCanvasAction::None;
    let menu_h = 8.0 + items.len() as f32 * 30.0 + (items.len().saturating_sub(1) as f32);
    let menu_rect = Rect::from_min_size(pos, vec2(CONTEXT_MENU_W, menu_h));
    ui.painter().rect(
        menu_rect,
        CornerRadius::same(8),
        palette.panel,
        Stroke::new(1.0, palette.card_border),
        StrokeKind::Inside,
    );
    let mut y = menu_rect.top() + 4.0;
    for (idx, item) in items.iter().enumerate() {
        let r = Rect::from_min_size(
            pos2(menu_rect.left() + 4.0, y),
            vec2(CONTEXT_MENU_W - 8.0, 30.0),
        );
        let id = egui::Id::unique(("pg_ctx_item", node_id, idx));
        let resp = ui.interact(r, id, Sense::click());
        if resp.hovered() {
            ui.painter()
                .rect_filled(r, CornerRadius::same(6), tokens.paper_hover);
        }
        let fg = if item.primary {
            tokens.signal
        } else {
            tokens.ink
        };
        draw_icon(
            ui.painter(),
            Rect::from_center_size(pos2(r.left() + 15.5, r.center().y), Vec2::splat(13.0)),
            item.icon,
            fg,
        );
        let g = ui
            .painter()
            .layout_no_wrap(item.label.clone(), FontId::monospace(11.0), fg);
        ui.painter().galley(
            pos2(r.left() + 30.0, r.center().y - g.size().y * 0.5),
            g,
            fg,
        );
        ui.ctx().accesskit_node_builder(resp.id, |node| {
            node.set_role(egui::accesskit::Role::MenuItem);
            node.set_label(item.label.clone());
            node.add_action(egui::accesskit::Action::Click);
        });
        if resp.clicked() {
            state.context_menu = None;
            match &item.kind {
                GraphContextItemKind::MakeFocus(k, lbl) => {
                    action = GraphCanvasAction::Recenter(*k, lbl.clone());
                }
                GraphContextItemKind::ToggleHub(hid) => {
                    action = GraphCanvasAction::ToggleHub(hid.clone());
                }
                GraphContextItemKind::CenterNode(nid) => {
                    if let Some(n) = node_by_id.get(nid.as_str()).copied() {
                        state.center_node(n, vp_size);
                    }
                    ui.ctx().request_repaint();
                }
                GraphContextItemKind::OpenWhy(why) => {
                    action = GraphCanvasAction::OpenWhy(why.clone(), id);
                }
            }
        }
        y = r.bottom() + 1.0;
    }
    action
}

#[allow(clippy::too_many_arguments)]
fn handle_canvas_keys(
    ctx: &egui::Context,
    state: &mut GraphCanvasState,
    model: &RoadmapModel,
    layout: &processlens_core::LayoutResult,
    selected_node_id: Option<&str>,
    vp_size: Vec2,
    inspector_owns_arrows: bool,
    reduce_motion: bool,
    now_s: f64,
) -> GraphCanvasAction {
    let mut action = GraphCanvasAction::None;
    let events = ctx.input(|i| i.events.clone());
    let order = &layout.nav_order;

    for ev in events {
        let egui::Event::Key {
            key,
            pressed: true,
            modifiers,
            ..
        } = ev
        else {
            continue;
        };
        if modifiers.ctrl || modifiers.alt || modifiers.command {
            continue;
        }
        match key {
            Key::Escape if state.context_menu.is_some() => {
                state.context_menu = None;
                ctx.input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
                ctx.request_repaint();
            }
            Key::Menu => {
                if let Some(sel) = selected_node_id
                    && let Some(node) = layout.nodes.iter().find(|n| n.id == sel)
                {
                    let local = vec2(
                        state.pan.x + node.x as f32 * state.zoom,
                        state.pan.y + node.y as f32 * state.zoom,
                    );
                    state.open_context_menu_clamped(node.id.clone(), local, vp_size);
                    ctx.request_repaint();
                }
            }
            Key::F10 if modifiers.shift => {
                if let Some(sel) = selected_node_id
                    && let Some(node) = layout.nodes.iter().find(|n| n.id == sel)
                {
                    let local = vec2(
                        state.pan.x + node.x as f32 * state.zoom,
                        state.pan.y + node.y as f32 * state.zoom,
                    );
                    state.open_context_menu_clamped(node.id.clone(), local, vp_size);
                    ctx.request_repaint();
                }
            }
            Key::ArrowRight if !order.is_empty() && !inspector_owns_arrows => {
                state.hovered_node_id = None;
                let idx = selected_node_id.and_then(|s| order.iter().position(|id| id == s));
                let next = idx.map_or(0, |i| (i + 1) % order.len());
                action = GraphCanvasAction::SelectNode(order[next].clone());
            }
            Key::ArrowDown if !order.is_empty() => {
                state.hovered_node_id = None;
                let idx = selected_node_id.and_then(|s| order.iter().position(|id| id == s));
                let next = idx.map_or(0, |i| (i + 1) % order.len());
                action = GraphCanvasAction::SelectNode(order[next].clone());
            }
            Key::ArrowLeft if !order.is_empty() && !inspector_owns_arrows => {
                state.hovered_node_id = None;
                let idx = selected_node_id.and_then(|s| order.iter().position(|id| id == s));
                let next = idx.map_or(0, |i| (i + order.len() - 1) % order.len());
                action = GraphCanvasAction::SelectNode(order[next].clone());
            }
            Key::ArrowUp if !order.is_empty() => {
                state.hovered_node_id = None;
                let idx = selected_node_id.and_then(|s| order.iter().position(|id| id == s));
                let next = idx.map_or(0, |i| (i + order.len() - 1) % order.len());
                action = GraphCanvasAction::SelectNode(order[next].clone());
            }
            Key::Plus | Key::Equals if !state.locked => {
                state.zoom_by(BTN_ZOOM_FACTOR, vp_size * 0.5);
                ctx.request_repaint();
            }
            Key::Minus if !state.locked => {
                state.zoom_by(1.0 / BTN_ZOOM_FACTOR, vp_size * 0.5);
                ctx.request_repaint();
            }
            Key::Num0 => {
                let (fit_z, fit_p) = compute_fit_view(layout.bounds.clone(), vp_size);
                state.set_view_or_animate(fit_z, fit_p, true, reduce_motion, now_s);
                ctx.request_repaint();
            }
            Key::R => {
                if let Some(sel) = selected_node_id
                    && let Some(proc_node) = roadmap_node_by_id(model, sel)
                    && let Some(k) = proc_node.key
                    && proc_node.kind == NodeKind::Process
                    && proc_node.id != model.focus.id
                {
                    action = GraphCanvasAction::Recenter(k, proc_node.label.clone());
                }
            }
            Key::Enter | Key::Space => {
                if let Some(sel) = selected_node_id
                    && hub_has_preview_items(model, sel)
                {
                    action = GraphCanvasAction::ToggleHub(sel.to_string());
                }
            }
            _ => {}
        }
    }
    action
}

fn render_hint_banner(
    ui: &mut egui::Ui,
    tokens: &ThemeTokens,
    palette: &CanvasPalette,
    rect: Rect,
) -> bool {
    let p = ui.painter();
    p.rect_filled(rect, CornerRadius::ZERO, palette.bar);
    p.hline(
        rect.x_range(),
        rect.bottom() - 0.5,
        Stroke::new(1.0, palette.bar_line),
    );
    let close_rect = Rect::from_center_size(
        pos2(rect.right() - 22.0, rect.center().y),
        Vec2::splat(20.0),
    );
    let text_max_w = (close_rect.left() - rect.left() - 20.0).max(40.0);
    let text = "Drag to pan · scroll to zoom · right-click a card for actions · click an edge for evidence · double-click a process to focus · ? for shortcuts.";
    let g = layout_truncated_text(p, text, FontId::monospace(11.0), tokens.ink_3, text_max_w);
    p.galley(
        pos2(rect.left() + 12.0, rect.center().y - g.size().y * 0.5),
        g,
        tokens.ink_3,
    );
    let close_resp = ui
        .interact(
            close_rect,
            egui::Id::unique("pg_hint_dismiss"),
            Sense::click(),
        )
        .on_hover_text("Dismiss hint");
    if close_resp.hovered() {
        p.rect_filled(close_rect, CornerRadius::same(4), tokens.paper_hover);
    }
    draw_icon(
        p,
        Rect::from_center_size(close_rect.center(), Vec2::splat(12.0)),
        IconName::Close,
        tokens.ink_2,
    );
    annotate_named_button(&close_resp, "Dismiss hint");
    close_resp.clicked()
}

fn draw_legend_bar(
    painter: &egui::Painter,
    tokens: &ThemeTokens,
    palette: &CanvasPalette,
    rect: Rect,
) {
    painter.rect_filled(rect, CornerRadius::ZERO, palette.bar);
    painter.hline(
        rect.x_range(),
        rect.top() + 0.5,
        Stroke::new(1.0, palette.bar_line),
    );
    let mut x = rect.left() + 12.0;
    let cy = rect.center().y;
    let font = FontId::monospace(11.0);

    let draw_line_item =
        |painter: &egui::Painter, x: &mut f32, label: &str, col: Color32, mode: u8| {
            let p0 = pos2(*x, cy);
            let p1 = pos2(*x + 20.0, cy);
            let stroke = Stroke::new(2.0, col);
            match mode {
                0 => {
                    painter.line_segment([p0, p1], stroke);
                }
                1 => {
                    stroke_dashed_polyline(painter, &[p0, p1], 5.0, 4.0, 0.0, stroke);
                }
                _ => {
                    stroke_dashed_polyline(painter, &[p0, p1], 1.5, 3.5, 0.0, stroke);
                }
            }
            *x += 26.0;
            let g = painter.layout_no_wrap(label.to_string(), font.clone(), tokens.ink_3);
            let w = g.size().x;
            painter.galley(pos2(*x, cy - g.size().y * 0.5), g, tokens.ink_3);
            *x += w + 16.0;
        };

    draw_line_item(
        painter,
        &mut x,
        "Reported by Windows",
        palette.edge_reported,
        0,
    );
    draw_line_item(painter, &mut x, "Inferred", palette.edge_inferred, 1);
    draw_line_item(painter, &mut x, "Not visible", palette.edge_unavailable, 2);

    draw_icon(
        painter,
        Rect::from_center_size(pos2(x + 6.0, cy), Vec2::splat(12.0)),
        IconName::Clock,
        tokens.ink_3,
    );
    x += 18.0;
    let exited_g =
        painter.layout_no_wrap("Exited (last seen)".to_string(), font.clone(), tokens.ink_3);
    let exited_end = x + exited_g.size().x;
    painter.galley(
        pos2(x, cy - exited_g.size().y * 0.5),
        exited_g,
        tokens.ink_3,
    );

    let right_hint = "Click edge or press W for evidence · right-click a card for actions";
    let avail_right = rect.right() - 12.0 - (exited_end + 16.0);
    if avail_right > 180.0 {
        let rg = layout_truncated_text(painter, right_hint, font, tokens.ink_3, avail_right);
        painter.galley(
            pos2(rect.right() - 12.0 - rg.size().x, cy - rg.size().y * 0.5),
            rg,
            tokens.ink_3,
        );
    }
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use egui::{pos2, vec2};
    use processlens_core::{
        AccessStatus, ElevationLevel, EndpointList, Field, LayoutOptions, ModuleEntry, ModuleList,
        ProcessKey, ProcessRecord, QuickDetail, RelationState, RoadmapInputs, RoadmapMode,
        RoadmapOptions, UnavailableReason, build_roadmap, layout_roadmap,
    };

    use crate::theme::tokens_for;

    use super::*;

    fn test_key(pid: u32, started: i64) -> ProcessKey {
        ProcessKey {
            pid,
            creation_time_ms: Some(started),
        }
    }

    fn test_rec(pid: u32, ppid: u32, started: i64, name: &str) -> ProcessRecord {
        ProcessRecord {
            key: test_key(pid, started),
            ppid,
            name: name.to_string(),
            image_path: Field::Available(format!(r"C:\Test\{name}")),
            private_working_set_bytes: Field::Available(12 * 1024 * 1024),
            working_set_bytes: Field::Available(24 * 1024 * 1024),
            cpu_percent: Field::Available(3.5),
            access: AccessStatus::Accessible,
            identity_verified: true,
            thread_count: 6,
        }
    }

    fn test_detail(k: ProcessKey) -> QuickDetail {
        QuickDetail {
            key: k,
            observed_at_ms: 1_700_000_010_000,
            image_path: Field::Available(r"C:\Test\focus.exe".to_string()),
            command_line: Field::Available("focus.exe".to_string()),
            user: Field::Available(r"HOST\dev".to_string()),
            session_id: Field::Available(1),
            elevation: Field::Available(ElevationLevel::Standard),
            parent_link: None,
            signature: None,
            file_metadata: Field::Unavailable(UnavailableReason::AccessDenied),
            working_set_bytes: Field::Available(24 * 1024 * 1024),
            private_working_set_bytes: Field::Available(12 * 1024 * 1024),
            commit_bytes: Field::Available(16 * 1024 * 1024),
        }
    }

    fn sample_model_with_empty_and_filled_hubs(child_count: usize) -> RoadmapModel {
        let focus_k = test_key(200, 2_000);
        let mut records = vec![
            test_rec(100, 0, 1_000, "parent.exe"),
            test_rec(200, 100, 2_000, "focus.exe"),
        ];
        for i in 0..child_count {
            records.push(test_rec(
                1000 + i as u32,
                200,
                3_000 + i as i64,
                &format!("child-{i}.exe"),
            ));
        }
        build_roadmap(RoadmapInputs {
            records,
            focus_key: focus_k,
            options: RoadmapOptions {
                ancestor_depth: 5,
                max_children: 8,
            },
            mode: RoadmapMode::Live,
            observed_at_ms: 1_700_000_010_000,
            monitoring_started_at_ms: 1_700_000_000_000,
            detail: test_detail(focus_k),
            modules: Field::Available(ModuleList {
                items: vec![ModuleEntry {
                    name: "kernel32.dll".to_string(),
                    path: r"C:\Windows\System32\kernel32.dll".to_string(),
                    base_address: 0x7ffb_1000_0000,
                    size_bytes: 512 * 1024,
                    company_name: Some("Microsoft".to_string()),
                }],
                checked_at_ms: 1_700_000_010_000,
                source: "test".to_string(),
            }),
            endpoints: Field::Available(EndpointList {
                items: Vec::new(),
                checked_at_ms: 1_700_000_010_000,
                source: "test".to_string(),
            }),
            services: Field::Unavailable(UnavailableReason::AccessDenied),
        })
        .expect("build roadmap")
    }

    #[test]
    fn bezier_hit_test_respects_zoom_and_node_occlusion() {
        let curve = flatten_cubic_bezier(
            pos2(0.0, 0.0),
            pos2(100.0, 0.0),
            pos2(100.0, 100.0),
            pos2(200.0, 100.0),
            24,
        );
        assert_eq!(curve.len(), 25);
        assert_eq!(curve.first().copied(), Some(pos2(0.0, 0.0)));
        assert_eq!(curve.last().copied(), Some(pos2(200.0, 100.0)));

        let edge = LayoutEdge {
            id: "e:test".to_string(),
            source: "a".to_string(),
            target: "b".to_string(),
            state: RelationState::ReportedByWindows,
            label: "Reported".to_string(),
        };
        let edges = vec![(&edge, curve)];
        let mid = pos2(100.0, 50.0);

        // At zoom = 0.5, 8 px screen tolerance equals 16 world px -> 12 px away hits.
        assert_eq!(
            hit_test_edge(mid + vec2(0.0, 12.0), 0.5, &edges, &[]),
            Some("e:test".to_string())
        );
        // At zoom = 1.0, 8 px screen tolerance equals 8 world px -> 12 px away misses.
        assert_eq!(hit_test_edge(mid + vec2(0.0, 12.0), 1.0, &edges, &[]), None);
        // At zoom = 2.0, 8 px screen tolerance equals 4 world px -> 6 px away misses.
        assert_eq!(hit_test_edge(mid + vec2(0.0, 6.0), 2.0, &edges, &[]), None);

        // Point inside a node card rect never hits an edge underneath it.
        let card = Rect::from_center_size(mid, vec2(40.0, 40.0));
        assert_eq!(hit_test_edge(mid, 0.5, &edges, &[card]), None);
    }

    #[test]
    fn fit_view_clamps_zoom_and_centers_bounds() {
        // Huge bounds clamp down to FIT_MIN_ZOOM (0.04), below interactive MIN_ZOOM (0.35).
        let huge = LayoutBounds {
            min_x: -12_000.0,
            min_y: -8_000.0,
            max_x: 12_000.0,
            max_y: 8_000.0,
        };
        let (z_min, p_min) = compute_fit_view(huge, vec2(800.0, 600.0));
        assert!((z_min - FIT_MIN_ZOOM).abs() < 1e-4);
        assert!(z_min < MIN_ZOOM);
        assert!((p_min.x - 400.0).abs() < 1e-3);
        assert!((p_min.y - 300.0).abs() < 1e-3);

        // Tiny bounds clamp up to FIT_MAX_ZOOM (1.04) and center midpoint.
        let tiny = LayoutBounds {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 200.0,
            max_y: 100.0,
        };
        let (z_max, p_max) = compute_fit_view(tiny, vec2(1000.0, 700.0));
        assert!((z_max - FIT_MAX_ZOOM).abs() < 1e-4);
        let screen_cx = p_max.x + 100.0 * z_max;
        let screen_cy = p_max.y + 50.0 * z_max;
        assert!((screen_cx - 500.0).abs() < 1e-3);
        assert!((screen_cy - 350.0).abs() < 1e-3);

        // Mid-sized bounds respect exact 44 px padding.
        let mid = LayoutBounds {
            min_x: 0.0,
            min_y: 0.0,
            max_x: 1000.0,
            max_y: 400.0,
        };
        let (z_mid, _) = compute_fit_view(mid, vec2(888.0, 600.0));
        assert!((z_mid - 0.8).abs() < 1e-4);

        // Cubic ease-out endpoints and monotonicity.
        assert!((cubic_ease_out(0.0) - 0.0).abs() < 1e-6);
        assert!((cubic_ease_out(0.5) - 0.875).abs() < 1e-6);
        assert!((cubic_ease_out(1.0) - 1.0).abs() < 1e-6);
    }

    #[test]
    fn hub_click_and_context_menu_guard_empty_hubs() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let layout = layout_roadmap(&model, &LayoutOptions::default());
        let mod_node = layout
            .nodes
            .iter()
            .find(|n| n.id == model.modules_hub.id)
            .expect("modules hub");
        let net_node = layout
            .nodes
            .iter()
            .find(|n| n.id == model.network_hub.id)
            .expect("network hub (none observed)");
        let svc_node = layout
            .nodes
            .iter()
            .find(|n| n.id == model.services_hub.id)
            .expect("services hub (not visible)");

        let mod_items = build_context_menu_items(&model, mod_node, &|_| "10:00".to_string());
        assert!(mod_items.iter().any(|i| i.label == "Expand items"));

        let net_items = build_context_menu_items(&model, net_node, &|_| "10:00".to_string());
        assert!(
            !net_items
                .iter()
                .any(|i| i.label == "Expand items" || i.label == "Collapse items")
        );

        let svc_items = build_context_menu_items(&model, svc_node, &|_| "10:00".to_string());
        assert!(
            !svc_items
                .iter()
                .any(|i| i.label == "Expand items" || i.label == "Collapse items")
        );

        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let mut state = GraphCanvasState::default();
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));

        let mut warm = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut state,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: Some(&model.focus.id),
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
            },
        );
        warm.textures_delta.clear();

        let click_pos = pos2(
            state.pan.x + net_node.x as f32 * state.zoom,
            HINT_BANNER_HEIGHT + state.pan.y + net_node.y as f32 * state.zoom,
        );
        let mut action = GraphCanvasAction::None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(click_pos),
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: click_pos,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                action = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut state,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: Some(&model.focus.id),
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
            },
        );
        out.textures_delta.clear();
        assert_ne!(
            action,
            GraphCanvasAction::ToggleHub(model.network_hub.id.clone()),
            "empty hub click must never emit ToggleHub"
        );
        assert_eq!(
            action,
            GraphCanvasAction::SelectNode(model.network_hub.id.clone())
        );
    }

    #[test]
    fn hover_dash_animation_only_requests_repaint_when_hovered_and_motion_enabled() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let tokens = tokens_for(true);
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));
        let edge_id = model.child_edges[0].id.clone();

        let run_frame = |hovered_edge: Option<String>, reduce_motion: bool| -> (Duration, String) {
            let ctx = egui::Context::default();
            let mut state = GraphCanvasState {
                hint_dismissed: true,
                hovered_edge_id: hovered_edge,
                ..Default::default()
            };
            let mut last_delay = Duration::MAX;
            for step in 0..4 {
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(step as f64 * 0.5),
                        ..Default::default()
                    },
                    |ui| {
                        let _ = render_graph_canvas(
                            ui,
                            &tokens,
                            &mut state,
                            GraphCanvasParams {
                                model: &model,
                                selected_node_id: Some(&model.focus.id),
                                expanded_hubs: &expanded,
                                filters: LayoutFilters::default(),
                                layout_mode: GraphLayoutMode::Standard,
                                search_query: "",
                                records_by_id: &live,
                                hide_sensitive: false,
                                search_popover_rect: None,
                                inspector_owns_arrows: false,
                                reduce_motion,
                            },
                        );
                    },
                );
                out.textures_delta.clear();
                last_delay = out
                    .viewport_output
                    .get(&egui::ViewportId::ROOT)
                    .map(|v| v.repaint_delay)
                    .unwrap_or(Duration::MAX);
                if step >= 1 && last_delay == Duration::MAX {
                    break;
                }
            }
            (last_delay, format!("{:?}", ctx.repaint_causes()))
        };

        let (d0, c0) = run_frame(None, false);
        assert_eq!(d0, Duration::MAX, "idle !reduce_motion causes={c0}");
        let (d1, c1) = run_frame(None, true);
        assert_eq!(d1, Duration::MAX, "idle reduce_motion causes={c1}");
        let (d2, c2) = run_frame(Some(edge_id.clone()), true);
        assert_eq!(d2, Duration::MAX, "hovered reduce_motion causes={c2}");
        let (d3, c3) = run_frame(Some(edge_id), false);
        assert!(
            d3 <= Duration::from_millis(33),
            "hovered !reduce_motion must request <= 33ms, got {d3:?} causes={c3}"
        );
    }

    #[test]
    fn search_matches_include_owning_hub_and_overflow_exposes_why_target() {
        let model = sample_model_with_empty_and_filled_hubs(10);
        let mut expanded = BTreeSet::new();
        expanded.insert(model.modules_hub.id.clone());
        let matches = compute_search_match_ids(&model, "kernel32", &expanded, false);
        assert!(matches.contains(&model.modules_hub.id));
        assert!(matches.contains(&model.modules_hub.preview_items[0].id));

        let overflow_id = format!("overflow:{}", model.focus.id);
        let why = why_target_for_node(&model, &overflow_id, &|_| "10:00".to_string());
        assert!(why.is_some(), "overflow node must resolve a WhyTarget");
        assert!(why.unwrap().evidence.note.contains("children observed"));

        // Services hub is NotVisible -> WhyTarget state must be Unavailable.
        let svc_why = why_target_for_node(&model, &model.services_hub.id, &|_| "10:00".to_string())
            .expect("services hub why target");
        assert_eq!(svc_why.state, RelationState::Unavailable);
    }

    #[test]
    fn toolbar_flips_below_near_top_and_context_menu_clamps() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let layout = layout_roadmap(&model, &LayoutOptions::default());
        let focus = layout
            .nodes
            .iter()
            .find(|n| n.id == model.focus.id)
            .expect("focus node");
        let vp_rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(800.0, 600.0));
        let tb = compute_toolbar_layout(&model, focus, vp_rect, vec2(400.0, 60.0), 1.0, &|_| {
            "10:00".to_string()
        })
        .expect("toolbar layout");
        // Focus top is at 60 - 52 = 8 px -> topAbove = -2 px < 42 px -> must flip below!
        assert!(tb.rect.top() > 60.0 + 52.0);

        let mut state = GraphCanvasState::default();
        state.open_context_menu_clamped(model.focus.id.clone(), vec2(790.0, 590.0), vp_rect.size());
        let menu = state.context_menu.as_ref().expect("context menu");
        assert!(menu.x + CONTEXT_MENU_W <= vp_rect.width() - CONTEXT_MENU_PAD + 0.01);
        assert!(menu.y + CONTEXT_MENU_H <= vp_rect.height() - CONTEXT_MENU_PAD + 0.01);
        assert!(state.close_context_menu());
        assert!(!state.close_context_menu());
    }

    #[test]
    fn double_click_and_release_preserves_recenter() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let layout = layout_roadmap(&model, &LayoutOptions::default());
        let child_node = layout
            .nodes
            .iter()
            .find(|n| n.id == model.children[0].id)
            .expect("child node");
        let child_key = model.children[0].key.expect("child key");
        let child_label = model.children[0].label.clone();

        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let mut state = GraphCanvasState {
            hint_dismissed: true,
            ..Default::default()
        };
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));

        // Warm frame for initial fit.
        let mut warm = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                time: Some(0.0),
                ..Default::default()
            },
            |ui| {
                let _ = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut state,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: Some(&model.focus.id),
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
            },
        );
        warm.textures_delta.clear();

        let pos = pos2(
            state.pan.x + child_node.x as f32 * state.zoom,
            state.pan.y + child_node.y as f32 * state.zoom,
        );
        let run_step = |t: f64, events: Vec<egui::Event>, state: &mut GraphCanvasState| {
            let mut action = GraphCanvasAction::None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = render_graph_canvas(
                        ui,
                        &tokens,
                        state,
                        GraphCanvasParams {
                            model: &model,
                            selected_node_id: Some(&model.focus.id),
                            expanded_hubs: &expanded,
                            filters: LayoutFilters::default(),
                            layout_mode: GraphLayoutMode::Standard,
                            search_query: "",
                            records_by_id: &live,
                            hide_sensitive: false,
                            search_popover_rect: None,
                            inspector_owns_arrows: false,
                            reduce_motion: true,
                        },
                    );
                },
            );
            out.textures_delta.clear();
            action
        };

        // Click 1 press + release.
        let _ = run_step(
            0.1,
            vec![
                egui::Event::PointerMoved(pos),
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut state,
        );
        // Click 2 press (triggers double-click) with release on the SAME frame.
        let dbl_same_frame = run_step(
            0.2,
            vec![
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut state,
        );
        assert_eq!(
            dbl_same_frame,
            GraphCanvasAction::Recenter(child_key, child_label.clone())
        );

        // Adjacent-frame double-click: egui emits `button_double_clicked` on the 2nd release.
        let _ = run_step(
            1.1,
            vec![
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
                egui::Event::PointerButton {
                    pos,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut state,
        );
        let dbl_press = run_step(
            1.2,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut state,
        );
        assert_eq!(dbl_press, GraphCanvasAction::None);
        let dbl_release = run_step(
            1.25,
            vec![egui::Event::PointerButton {
                pos,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut state,
        );
        assert_eq!(
            dbl_release,
            GraphCanvasAction::Recenter(child_key, child_label)
        );
    }

    #[test]
    fn cross_node_drag_and_overlay_drag_release_do_not_click() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let layout = layout_roadmap(&model, &LayoutOptions::default());
        let node_a = layout
            .nodes
            .iter()
            .find(|n| n.id == model.focus.id)
            .expect("focus node");
        let node_b = layout
            .nodes
            .iter()
            .find(|n| n.id == model.children[0].id)
            .expect("child node");

        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let mut state = GraphCanvasState {
            hint_dismissed: true,
            ..Default::default()
        };
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));

        let run_step = |t: f64, events: Vec<egui::Event>, state: &mut GraphCanvasState| {
            let mut action = GraphCanvasAction::None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    action = render_graph_canvas(
                        ui,
                        &tokens,
                        state,
                        GraphCanvasParams {
                            model: &model,
                            selected_node_id: Some(&model.focus.id),
                            expanded_hubs: &expanded,
                            filters: LayoutFilters::default(),
                            layout_mode: GraphLayoutMode::Standard,
                            search_query: "",
                            records_by_id: &live,
                            hide_sensitive: false,
                            search_popover_rect: None,
                            inspector_owns_arrows: false,
                            reduce_motion: true,
                        },
                    );
                },
            );
            out.textures_delta.clear();
            action
        };

        let _ = run_step(0.0, Vec::new(), &mut state);
        let pos_a = pos2(
            state.pan.x + node_a.x as f32 * state.zoom,
            state.pan.y + node_a.y as f32 * state.zoom,
        );
        let pos_b = pos2(
            state.pan.x + node_b.x as f32 * state.zoom,
            state.pan.y + node_b.y as f32 * state.zoom,
        );

        // Press on node A, drag to node B, release on node B -> no click emitted.
        let _ = run_step(
            0.1,
            vec![
                egui::Event::PointerMoved(pos_a),
                egui::Event::PointerButton {
                    pos: pos_a,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut state,
        );
        let drag_release = run_step(
            0.2,
            vec![
                egui::Event::PointerMoved(pos_b),
                egui::Event::PointerButton {
                    pos: pos_b,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut state,
        );
        assert_eq!(drag_release, GraphCanvasAction::None);

        // Press on minimap overlay, drag off onto node A, release -> no click emitted.
        let minimap_pos = pos2(
            1200.0 - OVERLAY_INSET - 40.0,
            800.0 - LEGEND_BAR_HEIGHT - OVERLAY_INSET - 40.0,
        );
        let _ = run_step(
            0.3,
            vec![
                egui::Event::PointerMoved(minimap_pos),
                egui::Event::PointerButton {
                    pos: minimap_pos,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut state,
        );
        let overlay_release = run_step(
            0.4,
            vec![
                egui::Event::PointerMoved(pos_a),
                egui::Event::PointerButton {
                    pos: pos_a,
                    button: egui::PointerButton::Primary,
                    pressed: false,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut state,
        );
        assert_eq!(overlay_release, GraphCanvasAction::None);
    }

    #[test]
    fn escape_consumes_key_for_live_context_menu_and_prunes_stale_menu() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));

        // 1. Live context menu closes AND consumes Escape so outer routers don't fall through.
        let mut state = GraphCanvasState {
            hint_dismissed: true,
            context_menu: Some(GraphContextMenu {
                node_id: model.focus.id.clone(),
                x: 100.0,
                y: 100.0,
            }),
            ..Default::default()
        };
        let mut escape_left_after_live = true;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                let _ = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut state,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: Some(&model.focus.id),
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
                escape_left_after_live = ui
                    .ctx()
                    .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
            },
        );
        out.textures_delta.clear();
        assert!(state.context_menu.is_none());
        assert!(
            !escape_left_after_live,
            "Escape closing a live context menu must be consumed"
        );

        // 2. Stale context menu for a vanished node is pruned and does NOT swallow Escape.
        state.context_menu = Some(GraphContextMenu {
            node_id: "missing:99999".to_string(),
            x: 100.0,
            y: 100.0,
        });
        let mut escape_left_after_stale = false;
        let mut out_stale = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![egui::Event::Key {
                    key: Key::Escape,
                    physical_key: Some(Key::Escape),
                    pressed: true,
                    repeat: false,
                    modifiers: egui::Modifiers::NONE,
                }],
                ..Default::default()
            },
            |ui| {
                let _ = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut state,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: Some(&model.focus.id),
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
                escape_left_after_stale = ui
                    .ctx()
                    .input_mut(|i| i.consume_key(egui::Modifiers::NONE, Key::Escape));
            },
        );
        out_stale.textures_delta.clear();
        assert!(state.context_menu.is_none());
        assert!(
            escape_left_after_stale,
            "stale pruned context menu must not swallow Escape"
        );
    }

    #[test]
    fn space_key_toggles_non_empty_hub_and_ignores_empty_hub() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let mut state = GraphCanvasState {
            hint_dismissed: true,
            ..Default::default()
        };
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));

        let send_space = |selected: &str, state: &mut GraphCanvasState| {
            let mut action = GraphCanvasAction::None;
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    events: vec![egui::Event::Key {
                        key: Key::Space,
                        physical_key: Some(Key::Space),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    }],
                    ..Default::default()
                },
                |ui| {
                    action = render_graph_canvas(
                        ui,
                        &tokens,
                        state,
                        GraphCanvasParams {
                            model: &model,
                            selected_node_id: Some(selected),
                            expanded_hubs: &expanded,
                            filters: LayoutFilters::default(),
                            layout_mode: GraphLayoutMode::Standard,
                            search_query: "",
                            records_by_id: &live,
                            hide_sensitive: false,
                            search_popover_rect: None,
                            inspector_owns_arrows: false,
                            reduce_motion: true,
                        },
                    );
                },
            );
            out.textures_delta.clear();
            action
        };

        assert_eq!(
            send_space(&model.modules_hub.id, &mut state),
            GraphCanvasAction::ToggleHub(model.modules_hub.id.clone())
        );
        assert_eq!(
            send_space(&model.network_hub.id, &mut state),
            GraphCanvasAction::None
        );
    }

    #[test]
    fn canvas_gates_raw_input_and_clears_transients_when_disabled_or_modal_open() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));

        let mut state = GraphCanvasState {
            hint_dismissed: true,
            is_panning: true,
            mini_dragging: true,
            press_target: Some(PressTarget::Node(model.focus.id.clone())),
            bg_press_start: Some(pos2(100.0, 100.0)),
            hovered_node_id: Some(model.focus.id.clone()),
            hovered_edge_id: Some(model.child_edges[0].id.clone()),
            pan: vec2(50.0, 40.0),
            zoom: 1.0,
            last_focus_id: model.focus.id.clone(),
            last_view_key: make_view_key(GraphLayoutMode::Standard, &expanded),
            context_menu: Some(GraphContextMenu {
                node_id: model.focus.id.clone(),
                x: 120.0,
                y: 120.0,
            }),
            ..Default::default()
        };

        // 1. Disabled UI clears transients without mutating pan/zoom/context menu.
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pos2(400.0, 300.0)),
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, 120.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::Key {
                        key: Key::ArrowRight,
                        physical_key: Some(Key::ArrowRight),
                        pressed: true,
                        repeat: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                ui.disable();
                let _ = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut state,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: Some(&model.focus.id),
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
            },
        );
        out.textures_delta.clear();
        assert!(!state.is_panning);
        assert!(!state.mini_dragging);
        assert!(state.press_target.is_none());
        assert!(state.bg_press_start.is_none());
        assert!(state.hovered_node_id.is_none());
        assert!(state.hovered_edge_id.is_none());
        assert_eq!(state.pan, vec2(50.0, 40.0));
        assert_eq!(state.zoom, 1.0);
        assert!(state.context_menu.is_some());

        // 2. Modal open also clears transients and blocks wheel/pointer/key mutations.
        state.is_panning = true;
        state.mini_dragging = true;
        state.hovered_node_id = Some(model.focus.id.clone());
        crate::shortcuts::set_modal_open(&ctx, true);
        let mut out_modal = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(pos2(1150.0, 740.0)),
                    egui::Event::PointerButton {
                        pos: pos2(1150.0, 740.0),
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, 120.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                let _ = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut state,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: Some(&model.focus.id),
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
            },
        );
        out_modal.textures_delta.clear();
        crate::shortcuts::set_modal_open(&ctx, false);
        assert!(!state.is_panning);
        assert!(!state.mini_dragging);
        assert!(state.hovered_node_id.is_none());
        assert_eq!(state.pan, vec2(50.0, 40.0));
        assert_eq!(state.zoom, 1.0);
    }

    #[test]
    fn canvas_yields_to_search_popover_rect() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let layout = layout_roadmap(&model, &LayoutOptions::default());
        let focus = layout
            .nodes
            .iter()
            .find(|n| n.id == model.focus.id)
            .expect("focus node");
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));
        let mut state = GraphCanvasState {
            hint_dismissed: true,
            ..Default::default()
        };

        let mut warm = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut state,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: None,
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
            },
        );
        warm.textures_delta.clear();

        let focus_screen = pos2(
            state.pan.x + focus.x as f32 * state.zoom,
            state.pan.y + focus.y as f32 * state.zoom,
        );
        let pop_rect = Rect::from_center_size(focus_screen, vec2(200.0, 120.0));
        let zoom_before = state.zoom;
        let mut action = GraphCanvasAction::None;
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                events: vec![
                    egui::Event::PointerMoved(focus_screen),
                    egui::Event::PointerButton {
                        pos: focus_screen,
                        button: egui::PointerButton::Primary,
                        pressed: true,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::PointerButton {
                        pos: focus_screen,
                        button: egui::PointerButton::Primary,
                        pressed: false,
                        modifiers: egui::Modifiers::NONE,
                    },
                    egui::Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Point,
                        delta: vec2(0.0, 120.0),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Wheel,
                        modifiers: egui::Modifiers::NONE,
                    },
                ],
                ..Default::default()
            },
            |ui| {
                action = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut state,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: None,
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: Some(pop_rect),
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
            },
        );
        out.textures_delta.clear();
        assert_eq!(action, GraphCanvasAction::None);
        assert_eq!(state.zoom, zoom_before);
    }

    #[test]
    fn canvas_idle_hold_during_pan_and_minimap_drag_requests_zero_repaints() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));
        let mut state = GraphCanvasState {
            hint_dismissed: true,
            ..Default::default()
        };

        let run = |t: f64, events: Vec<egui::Event>, state: &mut GraphCanvasState| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(screen),
                    time: Some(t),
                    events,
                    ..Default::default()
                },
                |ui| {
                    let _ = render_graph_canvas(
                        ui,
                        &tokens,
                        state,
                        GraphCanvasParams {
                            model: &model,
                            selected_node_id: Some(&model.focus.id),
                            expanded_hubs: &expanded,
                            filters: LayoutFilters::default(),
                            layout_mode: GraphLayoutMode::Standard,
                            search_query: "",
                            records_by_id: &live,
                            hide_sensitive: false,
                            search_popover_rect: None,
                            inspector_owns_arrows: false,
                            reduce_motion: true,
                        },
                    );
                },
            );
            out.textures_delta.clear();
            out.viewport_output
                .get(&egui::ViewportId::ROOT)
                .map(|v| v.repaint_delay)
                .unwrap_or(Duration::MAX)
        };

        // Warm initial fit.
        let _ = run(0.0, vec![], &mut state);
        let _ = run(0.05, vec![], &mut state);

        // Press on empty background -> starts panning.
        let bg = pos2(30.0, 30.0);
        let _ = run(
            0.1,
            vec![
                egui::Event::PointerMoved(bg),
                egui::Event::PointerButton {
                    pos: bg,
                    button: egui::PointerButton::Primary,
                    pressed: true,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            &mut state,
        );
        assert!(state.is_panning);
        // Settle pass with stationary pointer -> must stop requesting repaints.
        let _ = run(0.2, vec![], &mut state);
        let hold_delay = run(0.3, vec![], &mut state);
        assert_eq!(
            hold_delay,
            Duration::MAX,
            "stationary hold while panning must not leak repaints"
        );
        // Release.
        let _ = run(
            0.4,
            vec![egui::Event::PointerButton {
                pos: bg,
                button: egui::PointerButton::Primary,
                pressed: false,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut state,
        );
        assert!(!state.is_panning);

        // Hover minimap, press, then drag across separate frames -> mini_dragging.
        let mini_pt = pos2(
            1200.0 - OVERLAY_INSET - 60.0,
            800.0 - LEGEND_BAR_HEIGHT - OVERLAY_INSET - 50.0,
        );
        let mini_drag = mini_pt + vec2(12.0, 6.0);
        let _ = run(0.45, vec![egui::Event::PointerMoved(mini_pt)], &mut state);
        let _ = run(
            0.5,
            vec![egui::Event::PointerButton {
                pos: mini_pt,
                button: egui::PointerButton::Primary,
                pressed: true,
                modifiers: egui::Modifiers::NONE,
            }],
            &mut state,
        );
        let _ = run(0.55, vec![egui::Event::PointerMoved(mini_drag)], &mut state);
        assert!(state.mini_dragging);
        // Advance past the hover tooltip timer so egui's tooltip container settles.
        let _ = run(0.8, vec![], &mut state);
        let _ = run(1.5, vec![], &mut state);
        let mini_hold = run(1.6, vec![], &mut state);
        assert_eq!(
            mini_hold,
            Duration::MAX,
            "stationary hold while mini_dragging must not leak repaints; causes={:?}",
            ctx.repaint_causes()
        );
    }

    #[test]
    fn edge_label_pill_clamps_using_measured_width() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let mut edge = LayoutEdge {
            id: model.child_edges[0].id.clone(),
            source: model.child_edges[0].source.clone(),
            target: model.child_edges[0].target.clone(),
            state: RelationState::ReportedByWindows,
            label: "Reported by Windows — very long descriptive edge pill text".to_string(),
        };
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let palette = CanvasPalette::from_tokens(&tokens);
        let vp_rect = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0));

        for mid_x in [-500.0_f32, 900.0_f32] {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(vp_rect),
                    ..Default::default()
                },
                |ui| {
                    draw_edge_label_pill(
                        ui.painter(),
                        &tokens,
                        &palette,
                        vp_rect,
                        Vec2::ZERO,
                        1.0,
                        pos2(mid_x, 100.0),
                        &edge,
                    );
                },
            );
            out.textures_delta.clear();
            let rect_shape = out
                .shapes
                .iter()
                .find_map(|cs| match &cs.shape {
                    Shape::Rect(r) => Some(r.rect),
                    _ => None,
                })
                .expect("pill rect shape");
            assert!(
                rect_shape.left() >= vp_rect.left() - 0.5
                    && rect_shape.right() <= vp_rect.right() + 0.5,
                "mid_x={mid_x}: pill rect {rect_shape:?} clipped outside {vp_rect:?}"
            );
            edge.state = RelationState::Inferred;
        }
    }

    #[test]
    fn module_preview_items_mask_path_in_search_and_card_subtitle_when_hide_sensitive() {
        let mut model = sample_model_with_empty_and_filled_hubs(2);
        model.modules_hub.items.push(ModuleEntry {
            name: "alias_mod".to_string(),
            path: r"C:\Users\SecretAlice\plugins\secretmod.dll".to_string(),
            base_address: 0x3000_0000,
            size_bytes: 8192,
            company_name: None,
        });
        let raw_idx = model.modules_hub.items.len() - 1;
        let raw_id = format!("mod:{raw_idx}");
        model
            .modules_hub
            .preview_items
            .push(processlens_core::HubPreviewItem {
                id: raw_id.clone(),
                primary: "alias_mod".to_string(),
                secondary: Some(r"C:\Users\SecretAlice\plugins\secretmod.dll".to_string()),
            });
        model.modules_hub.items.push(ModuleEntry {
            name: "signed_mod.dll".to_string(),
            path: r"C:\Users\SecretBob\bin\signed_mod.dll".to_string(),
            base_address: 0x4000_0000,
            size_bytes: 4096,
            company_name: Some("Acme Corp".to_string()),
        });
        let co_idx = model.modules_hub.items.len() - 1;
        let co_id = format!("mod:{co_idx}");
        model
            .modules_hub
            .preview_items
            .push(processlens_core::HubPreviewItem {
                id: co_id.clone(),
                primary: "signed_mod.dll".to_string(),
                secondary: Some("Acme Corp".to_string()),
            });
        let expanded = BTreeSet::from([model.modules_hub.id.clone()]);

        // Masked folder/username segment must NOT match item or owning hub when hide_sensitive is true.
        let hidden_secret = compute_search_match_ids(&model, "SecretAlice", &expanded, true);
        assert!(
            !hidden_secret.contains(&raw_id) && !hidden_secret.contains(&model.modules_hub.id),
            "hide_sensitive=true must not match masked path segment; got {hidden_secret:?}"
        );

        // Visible filename (primary) and masked path basename (secondary) still match when hide_sensitive is true.
        let by_primary = compute_search_match_ids(&model, "alias_mod", &expanded, true);
        assert!(by_primary.contains(&raw_id));
        assert!(by_primary.contains(&model.modules_hub.id));

        let by_basename = compute_search_match_ids(&model, "secretmod.dll", &expanded, true);
        assert!(by_basename.contains(&raw_id));
        assert!(by_basename.contains(&model.modules_hub.id));

        // Company name secondary is preserved verbatim even when hide_sensitive is true.
        let by_company = compute_search_match_ids(&model, "Acme Corp", &expanded, true);
        assert!(by_company.contains(&co_id));
        assert!(by_company.contains(&model.modules_hub.id));

        // Raw path segment still matches when hide_sensitive is false.
        let visible_secret = compute_search_match_ids(&model, "SecretAlice", &expanded, false);
        assert!(visible_secret.contains(&raw_id));
        assert!(visible_secret.contains(&model.modules_hub.id));

        // draw_node_card masks module preview subtitle when hide_sensitive is true, preserves raw when false.
        let layout = layout_roadmap(
            &model,
            &LayoutOptions {
                expanded_hubs: expanded,
                ..Default::default()
            },
        );
        let mod_node = layout
            .nodes
            .iter()
            .find(|n| n.id == raw_id)
            .expect("raw module preview node");
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let palette = CanvasPalette::from_tokens(&tokens);
        let card_rect = Rect::from_min_size(pos2(10.0, 10.0), vec2(260.0, 56.0));
        let rendered_texts = |hide_sensitive: bool| {
            let mut out = ctx.run_ui(
                egui::RawInput {
                    screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                    ..Default::default()
                },
                |ui| {
                    draw_node_card(
                        ui.painter(),
                        &tokens,
                        &palette,
                        &model,
                        mod_node,
                        None,
                        None,
                        card_rect,
                        1.0,
                        NodeVisualFlags {
                            is_selected: false,
                            is_hovered: false,
                            is_search_match: false,
                            is_dimmed: false,
                            hide_sensitive,
                        },
                        &|_| "10:00".to_string(),
                    );
                },
            );
            out.textures_delta.clear();
            out.shapes
                .into_iter()
                .filter_map(|cs| match cs.shape {
                    Shape::Text(t) => Some(t.galley.text().to_string()),
                    _ => None,
                })
                .collect::<Vec<_>>()
        };

        let masked_texts = rendered_texts(true);
        assert!(
            masked_texts.iter().all(|t| !t.contains("SecretAlice")),
            "masked HubItem card must not render SecretAlice; got {masked_texts:?}"
        );
        let raw_texts = rendered_texts(false);
        assert!(
            raw_texts.iter().any(|t| t.contains("SecretAlice")),
            "unmasked HubItem card should render SecretAlice; got {raw_texts:?}"
        );
    }

    #[test]
    fn single_mouse_wheel_tick_zooms_once_across_smooth_scroll_frames() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1200.0, 800.0));
        let mut state = GraphCanvasState {
            hint_dismissed: true,
            ..Default::default()
        };
        let mut time = 0.0_f64;

        let render_frame =
            |state: &mut GraphCanvasState, events: Vec<egui::Event>, t: f64| -> Vec2 {
                let mut smooth = Vec2::ZERO;
                let mut out = ctx.run_ui(
                    egui::RawInput {
                        screen_rect: Some(screen),
                        time: Some(t),
                        predicted_dt: 1.0 / 60.0,
                        events,
                        ..Default::default()
                    },
                    |ui| {
                        smooth = ui.ctx().input(|i| i.smooth_scroll_delta);
                        let _ = render_graph_canvas(
                            ui,
                            &tokens,
                            state,
                            GraphCanvasParams {
                                model: &model,
                                selected_node_id: Some(&model.focus.id),
                                expanded_hubs: &expanded,
                                filters: LayoutFilters::default(),
                                layout_mode: GraphLayoutMode::Standard,
                                search_query: "",
                                records_by_id: &live,
                                hide_sensitive: false,
                                search_popover_rect: None,
                                inspector_owns_arrows: false,
                                reduce_motion: true,
                            },
                        );
                    },
                );
                out.textures_delta.clear();
                smooth
            };

        // Warm up initial auto-fit, then set zoom explicitly to 165%.
        let _ = render_frame(&mut state, vec![], time);
        time += 0.016;
        state.zoom = 1.65;
        let cursor = pos2(600.0, 400.0);

        // One discrete Windows 3-line wheel-down tick at 165%.
        let _ = render_frame(
            &mut state,
            vec![
                egui::Event::PointerMoved(cursor),
                egui::Event::MouseWheel {
                    unit: egui::MouseWheelUnit::Line,
                    delta: vec2(0.0, -3.0),
                    phase: egui::TouchPhase::Move,
                    source: egui::MouseWheelSource::Wheel,
                    modifiers: egui::Modifiers::NONE,
                },
            ],
            time,
        );
        let expected_after_down = 1.65 / WHEEL_ZOOM_FACTOR;
        assert!(
            (state.zoom - expected_after_down).abs() < 1e-4,
            "expected one wheel-down notch -> {expected_after_down}, got {}",
            state.zoom
        );

        // Subsequent 15 frames emit non-zero smooth_scroll_delta in egui 0.38.1
        // and must NOT zoom further.
        let mut saw_nonzero_smooth = false;
        for _ in 0..15 {
            time += 0.016;
            let smooth = render_frame(&mut state, vec![], time);
            if smooth.y.abs() > 0.01 {
                saw_nonzero_smooth = true;
            }
            assert!(
                (state.zoom - expected_after_down).abs() < 1e-4,
                "zoom drifted on smoothed frame (smooth_y={}): got {}, expected {expected_after_down}",
                smooth.y,
                state.zoom
            );
        }
        assert!(
            saw_nonzero_smooth,
            "expected egui WheelState to emit non-zero smooth_scroll_delta across follow-up frames"
        );

        // One discrete wheel-up tick returns cleanly to 165%.
        time += 0.016;
        let _ = render_frame(
            &mut state,
            vec![egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, 3.0),
                phase: egui::TouchPhase::Move,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            }],
            time,
        );
        assert!(
            (state.zoom - 1.65).abs() < 1e-4,
            "expected one wheel-up notch -> 1.65, got {}",
            state.zoom
        );

        // Pure helper checks for fractional Line, Point, Page, and End/Cancel phases.
        let frac_line = wheel_zoom_factor_from_events(&[egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Line,
            delta: vec2(0.0, -0.25),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!((frac_line - WHEEL_ZOOM_FACTOR.powf(-0.25)).abs() < 1e-5);

        let point_step = wheel_zoom_factor_from_events(&[egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Point,
            delta: vec2(0.0, -20.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!((point_step - WHEEL_ZOOM_FACTOR.powf(-0.5)).abs() < 1e-5);

        let page_up = wheel_zoom_factor_from_events(&[egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Page,
            delta: vec2(0.0, 1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!((page_up - WHEEL_ZOOM_FACTOR).abs() < 1e-5);

        let page_down = wheel_zoom_factor_from_events(&[egui::Event::MouseWheel {
            unit: egui::MouseWheelUnit::Page,
            delta: vec2(0.0, -1.0),
            phase: egui::TouchPhase::Move,
            source: egui::MouseWheelSource::Wheel,
            modifiers: egui::Modifiers::NONE,
        }]);
        assert!((page_down - 1.0 / WHEEL_ZOOM_FACTOR).abs() < 1e-5);

        let ignored = wheel_zoom_factor_from_events(&[
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, -3.0),
                phase: egui::TouchPhase::End,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
            egui::Event::MouseWheel {
                unit: egui::MouseWheelUnit::Line,
                delta: vec2(0.0, -3.0),
                phase: egui::TouchPhase::Cancel,
                source: egui::MouseWheelSource::Wheel,
                modifiers: egui::Modifiers::NONE,
            },
        ]);
        assert!((ignored - 1.0).abs() < 1e-6);
    }

    #[test]
    fn dashed_polyline_segment_count_is_bounded_for_far_offset_long_paths() {
        let ctx = egui::Context::default();
        // Far-from-origin, many short segments: worst case for f32 rounding.
        let pts: Vec<Pos2> = (0..400)
            .map(|i| {
                pos2(
                    100_000.0 + i as f32 * 3.7,
                    50_000.0 + (i as f32 * 0.3).sin() * 40.0,
                )
            })
            .collect();
        let total: f32 = pts.windows(2).map(|w| w[0].distance(w[1])).sum();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let painter = ui.painter().clone();
            let stroke = Stroke::new(1.0, Color32::WHITE);
            stroke_dashed_polyline(&painter, &pts, 7.425, 7.425, -3.3, stroke);
            stroke_dashed_polyline(&painter, &pts, 2.2275, 5.94, 0.0, stroke);
        });
        out.textures_delta.clear();
        let segments = out
            .shapes
            .iter()
            .filter(|cs| matches!(cs.shape, Shape::LineSegment { .. }))
            .count();
        // Each dash may split at polyline vertices: bound by dashes + vertices per call.
        let bound = (total / 14.85) as usize + (total / 8.1675) as usize + 2 * pts.len() + 4;
        assert!(segments > 0);
        assert!(
            segments <= bound,
            "dashed polyline emitted {segments} segments, expected <= {bound}"
        );
    }

    fn build_expanded_chain_layout(ancestor_count: u32) -> processlens_core::LayoutResult {
        let mut records = Vec::new();
        let mut prev_pid = 0;
        for i in 0..ancestor_count {
            let pid = 100 + i;
            records.push(test_rec(
                pid,
                prev_pid,
                1_000 + i64::from(i),
                &format!("anc_{i}.exe"),
            ));
            prev_pid = pid;
        }
        let focus_k = test_key(1000, 5_000);
        records.push(test_rec(1000, prev_pid, 5_000, "focus.exe"));
        for i in 0..8 {
            records.push(test_rec(
                2000 + i,
                1000,
                6_000 + i64::from(i),
                &format!("child_{i}.exe"),
            ));
        }

        let modules = (0..12_u64)
            .map(|i| ModuleEntry {
                name: format!("mod_{i}.dll"),
                path: format!(r"C:\Test\mod_{i}.dll"),
                base_address: 0x1000_0000 + i * 0x10000,
                size_bytes: 64 * 1024,
                company_name: Some("Test".to_string()),
            })
            .collect();
        let endpoints = (0..12)
            .map(|i| processlens_core::NetworkEndpoint {
                protocol: processlens_core::NetProtocol::Tcp4,
                local_addr: "127.0.0.1".to_string(),
                local_port: 8000 + i as u16,
                remote_addr: Some("10.0.0.1".to_string()),
                remote_port: Some(443),
                state: Some("ESTABLISHED".to_string()),
            })
            .collect();
        let services = (0..12)
            .map(|i| processlens_core::ServiceEntry {
                service_name: format!("svc_{i}"),
                display_name: format!("Service {i}"),
                state: "Running".to_string(),
                start_type: Some("Automatic".to_string()),
            })
            .collect();

        let model = build_roadmap(RoadmapInputs {
            records,
            focus_key: focus_k,
            options: RoadmapOptions {
                ancestor_depth: ancestor_count as usize,
                max_children: 8,
            },
            mode: RoadmapMode::Live,
            observed_at_ms: 1_700_000_010_000,
            monitoring_started_at_ms: 1_700_000_000_000,
            detail: test_detail(focus_k),
            modules: Field::Available(ModuleList {
                items: modules,
                checked_at_ms: 1_700_000_010_000,
                source: "Test".to_string(),
            }),
            endpoints: Field::Available(EndpointList {
                items: endpoints,
                checked_at_ms: 1_700_000_010_000,
                source: "Test".to_string(),
            }),
            services: Field::Available(processlens_core::ServiceList {
                items: services,
                checked_at_ms: 1_700_000_010_000,
                source: "Test".to_string(),
            }),
        })
        .expect("build large roadmap");

        let mut expanded_hubs = BTreeSet::new();
        expanded_hubs.insert(model.modules_hub.id.clone());
        expanded_hubs.insert(model.network_hub.id.clone());
        expanded_hubs.insert(model.services_hub.id.clone());
        layout_roadmap(
            &model,
            &LayoutOptions {
                expanded_hubs,
                filters: LayoutFilters::default(),
                layout_mode: GraphLayoutMode::Standard,
            },
        )
    }

    #[test]
    fn large_expanded_graph_fits_inside_small_viewport_below_min_zoom() {
        let layout = build_expanded_chain_layout(12);
        let vp = vec2(600.0, 480.0);
        let (zoom, pan) = compute_fit_view(layout.bounds.clone(), vp);
        assert!(
            (FIT_MIN_ZOOM..MIN_ZOOM).contains(&zoom),
            "expected zoom in [{FIT_MIN_ZOOM}, {MIN_ZOOM}), got {zoom}"
        );

        let left = layout.bounds.min_x as f32 * zoom + pan.x;
        let right = layout.bounds.max_x as f32 * zoom + pan.x;
        let top = layout.bounds.min_y as f32 * zoom + pan.y;
        let bottom = layout.bounds.max_y as f32 * zoom + pan.y;
        assert!(left >= FIT_PAD - 0.5, "left {left} clipped past FIT_PAD");
        assert!(
            right <= vp.x - FIT_PAD + 0.5,
            "right {right} clipped past vp.x - FIT_PAD"
        );
        assert!(top >= FIT_PAD - 0.5, "top {top} clipped past FIT_PAD");
        assert!(
            bottom <= vp.y - FIT_PAD + 0.5,
            "bottom {bottom} clipped past vp.y - FIT_PAD"
        );
    }

    #[test]
    fn max_32_ancestor_graph_fits_at_min_window_with_inspector_open() {
        let layout = build_expanded_chain_layout(32);

        // Min window (1024x640) with default Inspector (380 px) and max Inspector (520 px) open.
        for vp in [vec2(639.0, 450.0), vec2(499.0, 430.0)] {
            let (zoom, pan) = compute_fit_view(layout.bounds.clone(), vp);
            assert!(
                (FIT_MIN_ZOOM..MIN_ZOOM).contains(&zoom),
                "expected 32-ancestor graph in {vp:?} to fit in [{FIT_MIN_ZOOM}, {MIN_ZOOM}), got {zoom}"
            );
            let left = layout.bounds.min_x as f32 * zoom + pan.x;
            let right = layout.bounds.max_x as f32 * zoom + pan.x;
            let top = layout.bounds.min_y as f32 * zoom + pan.y;
            let bottom = layout.bounds.max_y as f32 * zoom + pan.y;
            assert!(left >= FIT_PAD - 0.5, "vp {vp:?}: left {left} clipped");
            assert!(
                right <= vp.x - FIT_PAD + 0.5,
                "vp {vp:?}: right {right} clipped"
            );
            assert!(top >= FIT_PAD - 0.5, "vp {vp:?}: top {top} clipped");
            assert!(
                bottom <= vp.y - FIT_PAD + 0.5,
                "vp {vp:?}: bottom {bottom} clipped"
            );

            // Verify coordinate round-trip, edge hit tolerance, and minimap math stay consistent at this low zoom.
            let vp_origin = pos2(16.0, 72.0);
            let world_pt = pos2(-8_200.0, 0.0);
            let screen_pt = world_to_screen(vp_origin, pan, zoom, world_pt);
            let recovered = screen_to_world(vp_origin, pan, zoom, screen_pt);
            assert!((recovered.x - world_pt.x).abs() < 1e-2);
            assert!((recovered.y - world_pt.y).abs() < 1e-2);

            let edge = LayoutEdge {
                id: "e:lowz".to_string(),
                source: "a".to_string(),
                target: "b".to_string(),
                state: RelationState::ReportedByWindows,
                label: String::new(),
            };
            let curve = vec![pos2(0.0, 0.0), pos2(200.0, 0.0)];
            let edges = vec![(&edge, curve)];
            let within = (EDGE_HIT_SCREEN_RADIUS / zoom) * 0.85;
            let outside = (EDGE_HIT_SCREEN_RADIUS / zoom) * 1.15;
            assert_eq!(
                hit_test_edge(pos2(100.0, within), zoom, &edges, &[]),
                Some("e:lowz".to_string())
            );
            assert_eq!(hit_test_edge(pos2(100.0, outside), zoom, &edges, &[]), None);

            let mini_rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(MINI_W, MINI_H));
            let scale = 0.015_f64;
            let tx = 140.0_f64;
            let ty = 56.0_f64;
            let vr = compute_minimap_viewport_rect(pan, zoom, vp, mini_rect, tx, ty, scale);
            let expected_vw = ((vp.x / zoom) as f64 * scale).max(4.0);
            let expected_vh = ((vp.y / zoom) as f64 * scale).max(4.0);
            assert!((f64::from(vr.width()) - expected_vw).abs() < 1e-2);
            assert!((f64::from(vr.height()) - expected_vh).abs() < 1e-2);
        }
    }

    #[test]
    fn zoom_in_from_fitted_sub_min_zoom_allows_zooming_back_out_without_ratchet() {
        let fit_zoom = 0.06_f32;
        let fit_pan = vec2(520.0, 225.0);
        let mut st = GraphCanvasState::default();
        st.set_view_or_animate(fit_zoom, fit_pan, false, true, 0.0);
        assert!((st.zoom - fit_zoom).abs() < 1e-5);

        let anchor = vec2(300.0, 200.0);
        let world_before = screen_to_world(Pos2::ZERO, st.pan, st.zoom, anchor.to_pos2());

        // Zoom out immediately at fitted floor stays at fitted floor.
        st.zoom_by(1.0 / BTN_ZOOM_FACTOR, anchor);
        assert!((st.zoom - fit_zoom).abs() < 1e-5);

        // Zoom in repeatedly until crossing well above MIN_ZOOM (0.35).
        let mut steps = 0;
        while st.zoom < 0.50 {
            st.zoom_by(BTN_ZOOM_FACTOR, anchor);
            steps += 1;
            assert!(steps < 30);
        }
        assert!(st.zoom > MIN_ZOOM);

        // Zoom back out the same number of steps -> returns smoothly to fit_zoom without ratcheting.
        for _ in 0..steps {
            st.zoom_by(1.0 / BTN_ZOOM_FACTOR, anchor);
        }
        assert!(
            (st.zoom - fit_zoom).abs() < 1e-4,
            "expected zoom-out to return to fitted floor {fit_zoom}, got {}",
            st.zoom
        );
        let world_after = screen_to_world(Pos2::ZERO, st.pan, st.zoom, anchor.to_pos2());
        assert!((world_after.x - world_before.x).abs() < 1e-2);
        assert!((world_after.y - world_before.y).abs() < 1e-2);

        // Refitting a normal graph (>= MIN_ZOOM) restores MIN_ZOOM as the interactive zoom-out floor.
        st.set_view_or_animate(0.85, vec2(200.0, 200.0), false, true, 1.0);
        for _ in 0..10 {
            st.zoom_by(1.0 / BTN_ZOOM_FACTOR, anchor);
        }
        assert!(
            (st.zoom - MIN_ZOOM).abs() < 1e-4,
            "expected normal fit to restore MIN_ZOOM ({MIN_ZOOM}) floor, got {}",
            st.zoom
        );
    }

    #[test]
    fn hub_card_subtitle_reports_preview_truncation_when_expanded() {
        assert_eq!(
            hub_card_subtitle(HubState::NotVisible, 0, false),
            "Not visible"
        );
        assert_eq!(
            hub_card_subtitle(HubState::NoneObserved, 0, false),
            "None observed"
        );
        assert_eq!(
            hub_card_subtitle(HubState::Observed, 5, false),
            "Click to expand"
        );
        assert_eq!(hub_card_subtitle(HubState::Observed, 12, true), "Expanded");
        assert_eq!(
            hub_card_subtitle(HubState::Observed, 142, true),
            "12 of 142 · Inspector"
        );
        // Verify subtitle fits without ellipsis inside a 236 px hub card text slot at zoom=1.0.
        let ctx = egui::Context::default();
        let tokens = tokens_for(true);
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 200.0))),
                ..Default::default()
            },
            |ui| {
                // 236 card - 2*12 pad - 30 icon - 10 icon gap - (14 chev + 8 gap) = 150 px.
                let max_text_w = 150.0;
                let g = layout_truncated_text(
                    ui.painter(),
                    &hub_card_subtitle(HubState::Observed, 142, true),
                    FontId::monospace(10.5),
                    tokens.ink_3,
                    max_text_w,
                );
                assert!(
                    !g.job.text.contains('…') && g.size().x <= max_text_w,
                    "subtitle '{}' truncated or overflowed max_text_w={max_text_w} (galley width={})",
                    g.job.text,
                    g.size().x
                );
            },
        );
        out.textures_delta.clear();
    }

    #[test]
    fn hub_item_tooltip_masks_module_paths_when_hide_sensitive() {
        let focus_k = test_key(100, 1_000);
        let records = vec![test_rec(100, 0, 1_000, "focus.exe")];
        let model = build_roadmap(RoadmapInputs {
            records,
            focus_key: focus_k,
            options: RoadmapOptions::default(),
            mode: RoadmapMode::Live,
            observed_at_ms: 1_700_000_010_000,
            monitoring_started_at_ms: 1_700_000_000_000,
            detail: test_detail(focus_k),
            modules: Field::Available(ModuleList {
                items: vec![ModuleEntry {
                    name: "secret.dll".to_string(),
                    path: r"C:\Users\Alice\AppData\Local\secret.dll".to_string(),
                    base_address: 0x1000_0000,
                    size_bytes: 4096,
                    company_name: None,
                }],
                checked_at_ms: 1_700_000_010_000,
                source: "Test".to_string(),
            }),
            endpoints: Field::Available(EndpointList {
                items: Vec::new(),
                checked_at_ms: 1_700_000_010_000,
                source: "Test".to_string(),
            }),
            services: Field::Available(processlens_core::ServiceList {
                items: Vec::new(),
                checked_at_ms: 1_700_000_010_000,
                source: "Test".to_string(),
            }),
        })
        .expect("build model");

        let mut expanded_hubs = BTreeSet::new();
        expanded_hubs.insert(model.modules_hub.id.clone());
        let layout = layout_roadmap(
            &model,
            &LayoutOptions {
                expanded_hubs,
                filters: LayoutFilters::default(),
                layout_mode: GraphLayoutMode::Standard,
            },
        );
        let mod_item = layout
            .nodes
            .iter()
            .find(|n| n.kind == LayoutNodeKind::HubItem)
            .expect("module preview item");

        let (p_shown, s_shown) = hub_item_tooltip_text(&model, mod_item, false).expect("tooltip");
        assert_eq!(p_shown, "secret.dll");
        assert!(s_shown.contains("Alice"));

        let (p_hidden, s_hidden) = hub_item_tooltip_text(&model, mod_item, true).expect("tooltip");
        assert_eq!(p_hidden, "secret.dll");
        assert!(!s_hidden.contains("Alice"));
        assert!(s_hidden.contains("secret.dll"));
    }

    #[test]
    fn standard_mode_col1_hub_item_edges_do_not_intersect_col0_cards() {
        let layout = build_expanded_chain_layout(2);
        let node_by_id: HashMap<&str, &LayoutNode> =
            layout.nodes.iter().map(|n| (n.id.as_str(), n)).collect();

        // Check every Hub -> Col-1 HubItem edge against every Col-0 HubItem card rect in the same hub.
        let mut checked_edges = 0usize;
        for edge in &layout.edges {
            let src = node_by_id[edge.source.as_str()];
            let dst = node_by_id[edge.target.as_str()];
            if src.kind == LayoutNodeKind::Hub
                && dst.kind == LayoutNodeKind::HubItem
                && dst.x > src.x + layout_constants::ITEM_OFFSET_X + 1.0
            {
                checked_edges += 1;
                let (pts, _, _, _) = build_edge_geometry(src, dst, GraphLayoutMode::Standard);
                let col0_rects: Vec<Rect> = layout
                    .nodes
                    .iter()
                    .filter(|n| {
                        n.kind == LayoutNodeKind::HubItem
                            && n.parent_hub_id == dst.parent_hub_id
                            && (n.x - (src.x + layout_constants::ITEM_OFFSET_X)).abs() < 1.0
                    })
                    .map(node_world_rect)
                    .collect();
                assert!(!col0_rects.is_empty());

                for pair in pts.windows(2) {
                    let seg_min_x = pair[0].x.min(pair[1].x);
                    let seg_max_x = pair[0].x.max(pair[1].x);
                    let seg_min_y = pair[0].y.min(pair[1].y);
                    let seg_max_y = pair[0].y.max(pair[1].y);
                    let seg_bbox =
                        Rect::from_min_max(pos2(seg_min_x, seg_min_y), pos2(seg_max_x, seg_max_y));
                    for rect in &col0_rects {
                        assert!(
                            !rect.intersects(seg_bbox),
                            "edge {} segment {:?}->{:?} intersected Col-0 card {:?}",
                            edge.id,
                            pair[0],
                            pair[1],
                            rect
                        );
                    }
                }
            }
        }
        assert_eq!(checked_edges, 18, "expected 3 hubs * 6 Col-1 edges");
    }

    #[test]
    fn active_search_dims_non_matching_nodes_and_highlights_matching_focus() {
        let model = sample_model_with_empty_and_filled_hubs(2);
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let tokens = tokens_for(true);
        let screen = Rect::from_min_size(pos2(0.0, 0.0), vec2(1000.0, 700.0));
        let expanded = BTreeSet::new();
        let live = BTreeMap::new();
        let mut st = GraphCanvasState::default();

        // Focus is selected AND matches "focus".
        let mut out_search = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut st,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: Some(&model.focus.id),
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "focus",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
            },
        );
        out_search.textures_delta.clear();
        let expected_search_stroke = Stroke::new(2.5, tokens.signal);
        let has_search_ring = out_search.shapes.iter().any(|cs| {
            matches!(
                &cs.shape,
                Shape::Rect(r) if r.stroke == expected_search_stroke
            )
        });
        assert!(
            has_search_ring,
            "matched Focus/selected node must render a dedicated search-match ring"
        );
        // Non-matching child cards are dimmed to opacity 0.40 even when Focus is selected.
        let dimmed_card_fill = fade(CanvasPalette::from_tokens(&tokens).card, 0.40);
        let has_dimmed_card = out_search.shapes.iter().any(|cs| {
            matches!(
                &cs.shape,
                Shape::Rect(r) if r.fill == dimmed_card_fill
            )
        });
        assert!(
            has_dimmed_card,
            "non-matching cards must dim during active search even when Focus is selected"
        );

        // Clearing search removes the search-match ring.
        let mut out_clear = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(screen),
                ..Default::default()
            },
            |ui| {
                let _ = render_graph_canvas(
                    ui,
                    &tokens,
                    &mut st,
                    GraphCanvasParams {
                        model: &model,
                        selected_node_id: Some(&model.focus.id),
                        expanded_hubs: &expanded,
                        filters: LayoutFilters::default(),
                        layout_mode: GraphLayoutMode::Standard,
                        search_query: "",
                        records_by_id: &live,
                        hide_sensitive: false,
                        search_popover_rect: None,
                        inspector_owns_arrows: false,
                        reduce_motion: true,
                    },
                );
            },
        );
        out_clear.textures_delta.clear();
        assert!(!out_clear.shapes.iter().any(|cs| {
            matches!(
                &cs.shape,
                Shape::Rect(r) if r.stroke == expected_search_stroke
            )
        }));
    }

    #[test]
    fn sub_min_zoom_coordinates_edges_zoom_and_minimap_stay_consistent() {
        let vp_origin = pos2(40.0, 60.0);
        let vp_size = vec2(640.0, 480.0);
        let zoom = 0.2_f32;
        assert!((FIT_MIN_ZOOM..MIN_ZOOM).contains(&zoom));
        let pan = vec2(320.0, 240.0);

        // 1. world_to_screen / screen_to_world round-trips accurately below MIN_ZOOM.
        let world_pt = pos2(-1250.0, 480.0);
        let screen_pt = world_to_screen(vp_origin, pan, zoom, world_pt);
        let recovered = screen_to_world(vp_origin, pan, zoom, screen_pt);
        assert!((recovered.x - world_pt.x).abs() < 1e-3);
        assert!((recovered.y - world_pt.y).abs() < 1e-3);

        // 2. hit_test_edge scales tolerance by true zoom (8 / 0.2 = 40 world px), not MIN_ZOOM (8 / 0.35 ≈ 22.86 px).
        let edge = LayoutEdge {
            id: "e:wide".to_string(),
            source: "a".to_string(),
            target: "b".to_string(),
            state: RelationState::ReportedByWindows,
            label: String::new(),
        };
        let curve = vec![pos2(0.0, 0.0), pos2(200.0, 0.0)];
        let edges = vec![(&edge, curve)];
        assert_eq!(
            hit_test_edge(pos2(100.0, 32.0), zoom, &edges, &[]),
            Some("e:wide".to_string())
        );
        assert_eq!(hit_test_edge(pos2(100.0, 45.0), zoom, &edges, &[]), None);

        // 3. zoom_by from a fitted zoom < MIN_ZOOM preserves anchor and does not jump up when zooming out.
        let mut st = GraphCanvasState {
            pan,
            zoom,
            ..Default::default()
        };
        let anchor_local = vec2(200.0, 150.0);
        let world_before = screen_to_world(Pos2::ZERO, st.pan, st.zoom, anchor_local.to_pos2());
        st.zoom_by(1.0 / BTN_ZOOM_FACTOR, anchor_local);
        assert!(
            (st.zoom - zoom).abs() < 1e-5,
            "zooming out below MIN_ZOOM must stay at current fitted zoom {zoom}, got {}",
            st.zoom
        );
        st.zoom_by(BTN_ZOOM_FACTOR, anchor_local);
        let expected_in = zoom * BTN_ZOOM_FACTOR;
        assert!(
            (st.zoom - expected_in).abs() < 1e-5,
            "zooming in from {zoom} should step smoothly to {expected_in}, got {}",
            st.zoom
        );
        let world_after = screen_to_world(Pos2::ZERO, st.pan, st.zoom, anchor_local.to_pos2());
        assert!((world_after.x - world_before.x).abs() < 1e-3);
        assert!((world_after.y - world_before.y).abs() < 1e-3);

        // 4. Minimap viewport rect uses the true zoom instead of clamping to MIN_ZOOM.
        let mini_rect = Rect::from_min_size(pos2(10.0, 20.0), vec2(MINI_W, MINI_H));
        let scale = 0.05_f64;
        let tx = 89.0_f64;
        let ty = 56.0_f64;
        let vr = compute_minimap_viewport_rect(pan, zoom, vp_size, mini_rect, tx, ty, scale);
        let expected_vw = (vp_size.x / zoom) as f64 * scale;
        let expected_vh = (vp_size.y / zoom) as f64 * scale;
        let expected_vx = mini_rect.left() as f64 + tx + (-pan.x / zoom) as f64 * scale;
        let expected_vy = mini_rect.top() as f64 + ty + (-pan.y / zoom) as f64 * scale;
        assert!((f64::from(vr.width()) - expected_vw).abs() < 1e-2);
        assert!((f64::from(vr.height()) - expected_vh).abs() < 1e-2);
        assert!((f64::from(vr.left()) - expected_vx).abs() < 1e-2);
        assert!((f64::from(vr.top()) - expected_vy).abs() < 1e-2);
    }

    #[test]
    fn card_lod_transitions_and_short_overview_label() {
        assert_eq!(card_lod(1.0), CardLod::Full);
        assert_eq!(card_lod(COMPACT_ZOOM_THRESHOLD), CardLod::Full);
        assert_eq!(card_lod(0.719), CardLod::Compact);
        assert_eq!(card_lod(0.58), CardLod::Compact);
        assert_eq!(card_lod(OVERVIEW_ZOOM_THRESHOLD), CardLod::Compact);
        assert_eq!(card_lod(0.459), CardLod::Overview);
        assert_eq!(card_lod(0.44), CardLod::Overview);
        assert_eq!(card_lod(0.14), CardLod::Overview);

        assert_eq!(short_overview_label("chrome.exe"), "chrome");
        assert_eq!(short_overview_label("KERNEL32.DLL"), "KERNEL32");
        assert_eq!(short_overview_label("System"), "System");
        assert_eq!(short_overview_label(".exe"), ".exe");
        assert_eq!(short_overview_label("Modules"), "Modules");
    }

    #[test]
    fn compact_mode_at_58_percent_enlarges_titles_and_clips_inside_cards() {
        let mut model = sample_model_with_empty_and_filled_hubs(10);
        let mut opts = LayoutOptions::default();
        opts.expanded_hubs.insert(model.modules_hub.id.clone());
        let layout_before = layout_roadmap(&model, &opts);
        let layout_after = layout_roadmap(&model, &opts);
        assert_eq!(
            layout_before, layout_after,
            "LOD must never alter layout geometry"
        );

        model.mode = RoadmapMode::Live;
        let records: BTreeMap<String, ProcessRecord> = BTreeMap::new();
        let tokens = crate::theme::tokens_for(true);
        let palette = CanvasPalette::from_tokens(&tokens);
        let ctx = egui::Context::default();
        let vp_rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0));
        let zoom = 0.58_f32;
        let (_, pan) = compute_fit_view(layout_before.bounds.clone(), vp_rect.size());

        let mut focus_title_px = 0.0_f32;
        let mut other_title_min_px = f32::INFINITY;
        let mut saw_text = false;

        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(vp_rect),
                ..Default::default()
            },
            |ui| {
                for node in &layout_before.nodes {
                    let sr = world_rect_to_screen(vp_rect.min, pan, zoom, node_world_rect(node));
                    let start_idx = ui.painter().clip_rect();
                    let _ = start_idx;
                    draw_node_card(
                        ui.painter(),
                        &tokens,
                        &palette,
                        &model,
                        node,
                        roadmap_node_by_id(&model, &node.id),
                        records.get(&node.id),
                        sr,
                        zoom,
                        NodeVisualFlags {
                            is_selected: false,
                            is_hovered: false,
                            is_search_match: false,
                            is_dimmed: false,
                            hide_sensitive: false,
                        },
                        &|_| "09:00".to_string(),
                    );
                    let _ = sr;
                }
            },
        );
        out.textures_delta.clear();

        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape
                && !t.galley.job.text.is_empty()
            {
                saw_text = true;
                let text = t.galley.job.text.as_str();
                let font_px = t
                    .galley
                    .job
                    .sections
                    .first()
                    .map_or(0.0, |sec| sec.format.font_id.size);
                if text == model.focus.label {
                    focus_title_px = focus_title_px.max(font_px);
                } else if font_px >= 9.5 {
                    other_title_min_px = other_title_min_px.min(font_px);
                }
                let vis = t.visual_bounding_rect().intersect(s.clip_rect);
                if vis.is_positive() {
                    assert!(
                        vis.left() >= s.clip_rect.left() - 1.0
                            && vis.top() >= s.clip_rect.top() - 1.0
                            && vis.right() <= s.clip_rect.right() + 1.0
                            && vis.bottom() <= s.clip_rect.bottom() + 1.0,
                        "compact text '{text}' escaped card clip rect: vis={vis:?} clip={:?}",
                        s.clip_rect
                    );
                }
            }
        }
        assert!(saw_text);
        assert!(
            focus_title_px >= 11.0,
            "expected Focus title >= 11 px at 58% zoom, got {focus_title_px}"
        );
        assert!(
            other_title_min_px >= 9.5,
            "expected non-focus card titles >= 9.5 px at 58% zoom, got {other_title_min_px}"
        );
    }

    #[test]
    fn overview_mode_and_extreme_fit_suppress_tiny_text_and_stay_within_bounds() {
        let model = sample_model_with_empty_and_filled_hubs(10);
        let mut opts = LayoutOptions::default();
        opts.expanded_hubs.insert(model.modules_hub.id.clone());
        let layout = layout_roadmap(&model, &opts);
        let records: BTreeMap<String, ProcessRecord> = BTreeMap::new();
        let tokens = crate::theme::tokens_for(true);
        let palette = CanvasPalette::from_tokens(&tokens);
        let ctx = egui::Context::default();
        let vp_rect = Rect::from_min_size(Pos2::ZERO, vec2(1280.0, 800.0));

        // At 0.36 zoom: cards >= 18x36 px show short labels clipped strictly to their card rects.
        let mut out_36 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(vp_rect),
                ..Default::default()
            },
            |ui| {
                for node in &layout.nodes {
                    let sr = world_rect_to_screen(
                        vp_rect.min,
                        vec2(600.0, 400.0),
                        0.36,
                        node_world_rect(node),
                    );
                    draw_node_card(
                        ui.painter(),
                        &tokens,
                        &palette,
                        &model,
                        node,
                        roadmap_node_by_id(&model, &node.id),
                        records.get(&node.id),
                        sr,
                        0.36,
                        NodeVisualFlags {
                            is_selected: false,
                            is_hovered: false,
                            is_search_match: false,
                            is_dimmed: false,
                            hide_sensitive: false,
                        },
                        &|_| "09:00".to_string(),
                    );
                }
            },
        );
        out_36.textures_delta.clear();
        let mut saw_overview_label = false;
        for s in &out_36.shapes {
            if let egui::Shape::Text(t) = &s.shape
                && !t.galley.job.text.is_empty()
            {
                saw_overview_label = true;
                let vis = t.visual_bounding_rect().intersect(s.clip_rect);
                if vis.is_positive() {
                    assert!(
                        vis.left() >= s.clip_rect.left() - 1.0
                            && vis.top() >= s.clip_rect.top() - 1.0
                            && vis.right() <= s.clip_rect.right() + 1.0
                            && vis.bottom() <= s.clip_rect.bottom() + 1.0,
                        "overview text '{}' escaped clip rect",
                        t.galley.job.text
                    );
                }
            }
        }
        assert!(saw_overview_label, "expected short labels at 0.36 zoom");

        // At 0.14 extreme fit zoom: every card is < 18 px tall -> zero text shapes painted.
        let mut out_14 = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(vp_rect),
                ..Default::default()
            },
            |ui| {
                for node in &layout.nodes {
                    let sr = world_rect_to_screen(
                        vp_rect.min,
                        vec2(600.0, 400.0),
                        0.14,
                        node_world_rect(node),
                    );
                    draw_node_card(
                        ui.painter(),
                        &tokens,
                        &palette,
                        &model,
                        node,
                        roadmap_node_by_id(&model, &node.id),
                        records.get(&node.id),
                        sr,
                        0.14,
                        NodeVisualFlags {
                            is_selected: false,
                            is_hovered: false,
                            is_search_match: false,
                            is_dimmed: false,
                            hide_sensitive: false,
                        },
                        &|_| "09:00".to_string(),
                    );
                }
            },
        );
        out_14.textures_delta.clear();
        let tiny_texts = out_14
            .shapes
            .iter()
            .filter(|s| matches!(&s.shape, egui::Shape::Text(t) if !t.galley.job.text.is_empty()))
            .count();
        assert_eq!(
            tiny_texts, 0,
            "extreme fit zoom (0.14) must suppress unreadable sub-18px labels"
        );
    }

    #[test]
    fn compact_and_overview_cards_show_unscaled_clamped_hover_tooltips() {
        let model = sample_model_with_empty_and_filled_hubs(4);
        let mut opts = LayoutOptions::default();
        opts.expanded_hubs.insert(model.modules_hub.id.clone());
        let layout = layout_roadmap(&model, &opts);
        let focus_node = layout
            .nodes
            .iter()
            .find(|n| n.kind == LayoutNodeKind::Focus)
            .expect("focus layout node");
        let hub_item = layout
            .nodes
            .iter()
            .find(|n| n.kind == LayoutNodeKind::HubItem)
            .expect("hub item node");

        // Non-HubItem returns None in Full, Some in Compact/Overview.
        assert!(
            node_tooltip_text(
                &model,
                focus_node,
                Some(&model.focus),
                None,
                CardLod::Full,
                false,
                &|_| "09:00".to_string()
            )
            .is_none()
        );
        let compact_tip = node_tooltip_text(
            &model,
            focus_node,
            Some(&model.focus),
            None,
            CardLod::Compact,
            false,
            &|_| "09:00".to_string(),
        )
        .expect("compact focus tooltip");
        assert!(compact_tip.0.contains(&model.focus.label));
        assert!(
            node_tooltip_text(
                &model,
                focus_node,
                Some(&model.focus),
                None,
                CardLod::Overview,
                false,
                &|_| "09:00".to_string()
            )
            .is_some()
        );

        // HubItem provides tooltip at ALL zoom levels (including Full).
        assert!(
            node_tooltip_text(&model, hub_item, None, None, CardLod::Full, true, &|_| {
                "09:00".to_string()
            })
            .is_some()
        );

        // Rendered tooltip stays clamped strictly inside viewport bounds even near bottom-right corner.
        let ctx = egui::Context::default();
        let tokens = crate::theme::tokens_for(true);
        let palette = CanvasPalette::from_tokens(&tokens);
        let vp_rect = Rect::from_min_size(Pos2::ZERO, vec2(400.0, 260.0));
        let corner_card = Rect::from_min_size(pos2(360.0, 220.0), vec2(80.0, 40.0));
        let mut out = ctx.run_ui(
            egui::RawInput {
                screen_rect: Some(vp_rect),
                ..Default::default()
            },
            |ui| {
                draw_node_tooltip(
                    ui.painter(),
                    &tokens,
                    &palette,
                    vp_rect,
                    corner_card,
                    &compact_tip.0,
                    "CPU 7.8% · PWS 420 MB · Reported",
                );
            },
        );
        out.textures_delta.clear();
        for s in &out.shapes {
            if let egui::Shape::Text(t) = &s.shape
                && !t.galley.job.text.is_empty()
            {
                let r = t.visual_bounding_rect();
                assert!(
                    r.left() >= vp_rect.left() - 1.0
                        && r.top() >= vp_rect.top() - 1.0
                        && r.right() <= vp_rect.right() + 1.0
                        && r.bottom() <= vp_rect.bottom() + 1.0,
                    "tooltip text '{}' rect {r:?} escaped vp {vp_rect:?}",
                    t.galley.job.text
                );
            }
        }
    }

    #[test]
    fn micro_buttons_disabled_outside_full_lod_while_card_hit_testing_preserved() {
        let model = sample_model_with_empty_and_filled_hubs(4);
        let layout = layout_roadmap(&model, &LayoutOptions::default());
        let focus = layout
            .nodes
            .iter()
            .find(|n| n.kind == LayoutNodeKind::Focus)
            .expect("focus");

        let pan = vec2(500.0, 350.0);
        for zoom in [0.58_f32, 0.30_f32] {
            let sr = world_rect_to_screen(Pos2::ZERO, pan, zoom, node_world_rect(focus));
            let why_pos = focus_why_btn_rect(sr, zoom).center();
            assert!(
                micro_button_at(&model, focus, Pos2::ZERO, pan, zoom, why_pos).is_none(),
                "micro-button must be disabled outside Full LOD at zoom {zoom}"
            );
            let cursor_world = screen_to_world(Pos2::ZERO, pan, zoom, sr.center());
            assert!(
                node_world_rect(focus).contains(cursor_world),
                "normal card hit-testing must remain preserved at zoom {zoom}"
            );
        }
    }
}
