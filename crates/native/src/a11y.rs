//! AccessKit helpers for discrete polite announcements and Explorer table semantics.

use egui::accesskit;
use processlens_core::SortDirection;

/// Discrete polite live-region announcer backed by AccessKit `Role::Status` + `Live::Polite`.
///
/// Each [`Self::announce`] call advances a monotonic `nonce` so repeating identical text
/// still creates a fresh AccessKit node ID and triggers `UIA_LiveRegionChangedEventId`
/// on Windows (`accesskit_windows` fires live-region events on `node_added` and name changes).
#[derive(Debug, Default, Clone)]
pub struct Announcer {
    message: String,
    nonce: u64,
}

impl Announcer {
    /// Creates an empty announcer with no pending live message.
    pub fn new() -> Self {
        Self::default()
    }

    /// Queues `msg` as the latest polite announcement, advancing `nonce` even if identical.
    pub fn announce(&mut self, msg: impl Into<String>) {
        self.message = msg.into();
        let next = self.nonce.wrapping_add(1);
        self.nonce = if next == 0 { 1 } else { next };
    }

    /// Returns the most recently announced text.
    pub fn last_message(&self) -> &str {
        &self.message
    }

    /// Returns the monotonic announcement counter.
    pub fn nonce(&self) -> u64 {
        self.nonce
    }

    /// Emits a `Live::Polite` `Role::Status` AccessKit node keyed by `nonce` when non-empty.
    pub fn render_live_region(&self, ui: &mut egui::Ui) {
        if self.nonce == 0 || self.message.is_empty() {
            return;
        }
        let id = egui::Id::unique(("processlens_live_announcer", self.nonce));
        // Keep the 1x1 anchor inside clip_rect with empty sense so it never steals pointer input
        // while staying visible to egui's AccessKit visibility filter.
        let rect = egui::Rect::from_min_size(ui.clip_rect().left_top(), egui::Vec2::splat(1.0));
        let response = ui.interact(rect, id, egui::Sense::empty());
        let message = self.message.clone();
        let author_id = format!("announcer-{}", self.nonce);
        ui.ctx().accesskit_node_builder(response.id, |node| {
            node.set_role(accesskit::Role::Status);
            node.set_live(accesskit::Live::Polite);
            node.set_live_atomic();
            node.set_label(message);
            node.set_author_id(author_id);
        });
    }
}

/// Formats a complete, readable screen-reader summary for a process table row.
#[allow(clippy::too_many_arguments)]
pub fn format_process_row_summary(
    name: &str,
    pid: u32,
    ppid: u32,
    cpu: &str,
    memory: &str,
    start_time: &str,
    access_denied: bool,
    selected: bool,
) -> String {
    let mut parts = vec![
        name.to_string(),
        format!("PID {pid}"),
        format!("PPID {ppid}"),
        format!("CPU {cpu}"),
        format!("Memory {memory}"),
        format!("Start time {start_time}"),
    ];
    if access_denied {
        parts.push("Limited visibility".to_string());
    }
    if selected {
        parts.push("selected".to_string());
    }
    parts.join(", ")
}

/// Annotates a table container node (`Ui::unique_id()`) with row and column counts.
pub fn annotate_table_container(
    ctx: &egui::Context,
    table_id: egui::Id,
    label: &str,
    row_count: usize,
    col_count: usize,
) {
    ctx.accesskit_node_builder(table_id, |node| {
        node.set_role(accesskit::Role::Table);
        node.set_label(label);
        node.set_row_count(row_count);
        node.set_column_count(col_count);
        node.set_size_of_set(row_count);
    });
}

/// Annotates a sortable column header widget with `Role::ColumnHeader` and sort direction.
pub fn annotate_table_header(response: &egui::Response, label: &str, sort: Option<SortDirection>) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(accesskit::Role::ColumnHeader);
        node.set_label(label);
        match sort {
            Some(SortDirection::Asc) => {
                node.set_sort_direction(accesskit::SortDirection::Ascending);
            }
            Some(SortDirection::Desc) => {
                node.set_sort_direction(accesskit::SortDirection::Descending);
            }
            None => {
                node.clear_sort_direction();
            }
        }
        node.add_action(accesskit::Action::Click);
    });
}

/// Annotates a virtualized process table row with `Role::Row`, index, count, selection, and summary.
pub fn annotate_table_row(
    response: &egui::Response,
    row_index: usize,
    row_count: usize,
    selected: bool,
    summary: &str,
) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(accesskit::Role::Row);
        node.set_label(summary);
        node.set_row_index(row_index);
        node.set_row_index_text(format!("{}", row_index + 1));
        node.set_row_count(row_count);
        node.set_position_in_set(row_index);
        node.set_size_of_set(row_count);
        node.set_selected(selected);
        node.add_action(accesskit::Action::Click);
        node.add_action(accesskit::Action::Focus);
    });
}

/// Annotates a collapsible synthetic group row (e.g., orphan group) inside the table.
pub fn annotate_group_row(
    response: &egui::Response,
    row_index: usize,
    row_count: usize,
    expanded: bool,
    label: &str,
) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(accesskit::Role::Row);
        node.set_label(label);
        node.set_expanded(expanded);
        node.set_row_index(row_index);
        node.set_row_index_text(format!("{}", row_index + 1));
        node.set_row_count(row_count);
        node.set_position_in_set(row_index);
        node.set_size_of_set(row_count);
        node.add_action(accesskit::Action::Click);
    });
}

/// Annotates an individual data cell with `Role::Cell` and row/column coordinates.
pub fn annotate_table_cell(
    response: &egui::Response,
    row_index: usize,
    col_index: usize,
    text: &str,
) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(accesskit::Role::Cell);
        node.set_label(text);
        node.set_row_index(row_index);
        node.set_column_index(col_index);
        node.set_column_index_text(format!("{}", col_index + 1));
    });
}

/// Annotates a top-bar navigation tab with `Role::Tab`, selection state, enabled state, and `aria-current=page`.
pub fn annotate_nav_tab(response: &egui::Response, label: &str, active: bool, enabled: bool) {
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(accesskit::Role::Tab);
        node.set_label(label);
        if enabled {
            node.set_selected(active);
            if active {
                node.set_aria_current(accesskit::AriaCurrent::Page);
            } else {
                node.clear_aria_current();
            }
            node.add_action(accesskit::Action::Click);
        } else {
            node.set_selected(false);
            node.clear_aria_current();
            node.set_disabled();
            node.remove_action(accesskit::Action::Click);
        }
    });
}

/// Annotates a pressed/unpressed toggle button (filter chip, hide-sensitive toggle).
pub fn annotate_toggle_button(response: &egui::Response, label: &str, pressed: bool) {
    let interactive = response.enabled() && response.sense.senses_click();
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(accesskit::Role::Button);
        node.set_label(label);
        node.set_toggled(if pressed {
            accesskit::Toggled::True
        } else {
            accesskit::Toggled::False
        });
        if interactive {
            node.add_action(accesskit::Action::Click);
        } else {
            node.set_disabled();
            node.remove_action(accesskit::Action::Click);
        }
    });
}

/// Annotates an icon-only or custom-drawn action button with an explicit accessible name.
pub fn annotate_named_button(response: &egui::Response, label: &str) {
    let interactive = response.enabled() && response.sense.senses_click();
    response.ctx.accesskit_node_builder(response.id, |node| {
        node.set_role(accesskit::Role::Button);
        node.set_label(label);
        if interactive {
            node.add_action(accesskit::Action::Click);
        } else {
            node.set_disabled();
            node.remove_action(accesskit::Action::Click);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn find_live_nodes(output: &egui::FullOutput) -> Vec<(accesskit::NodeId, accesskit::Node)> {
        output
            .platform_output
            .accesskit_update
            .as_ref()
            .map(|update| {
                update
                    .nodes
                    .iter()
                    .filter(|(_, node)| node.live() == Some(accesskit::Live::Polite))
                    .cloned()
                    .collect()
            })
            .unwrap_or_default()
    }

    #[test]
    fn announcer_emits_polite_live_node_and_reannounces_same_message() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let mut announcer = Announcer::new();
        announcer.announce("Monitoring paused.");
        let first_nonce = announcer.nonce();
        let mut first_out = ctx.run_ui(egui::RawInput::default(), |ui| {
            announcer.render_live_region(ui);
        });
        first_out.textures_delta.clear();
        let first_live = find_live_nodes(&first_out);
        assert_eq!(first_live.len(), 1, "expected 1 polite live node");
        assert_eq!(first_live[0].1.role(), accesskit::Role::Status);
        assert_eq!(first_live[0].1.live(), Some(accesskit::Live::Polite));
        assert!(first_live[0].1.is_live_atomic());
        assert_eq!(first_live[0].1.label(), Some("Monitoring paused."));

        // Repeating the exact same message must still emit a distinct NodeId / update.
        announcer.announce("Monitoring paused.");
        assert!(announcer.nonce() > first_nonce);
        let mut second_out = ctx.run_ui(egui::RawInput::default(), |ui| {
            announcer.render_live_region(ui);
        });
        second_out.textures_delta.clear();
        let second_live = find_live_nodes(&second_out);
        assert_eq!(second_live.len(), 1, "expected 1 polite live node");
        assert_eq!(second_live[0].1.label(), Some("Monitoring paused."));
        assert_ne!(
            first_live[0].0, second_live[0].0,
            "repeated identical announcement must emit a distinct AccessKit NodeId"
        );
    }

    #[test]
    fn table_accessibility_annotations_set_role_sort_and_selection() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();

        let summary = format_process_row_summary(
            "explorer.exe",
            4200,
            1800,
            "12.3%",
            "140 MB",
            "09:15",
            false,
            true,
        );
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let hdr_asc = ui.button("CPU %");
            annotate_table_header(&hdr_asc, "CPU %", Some(SortDirection::Asc));

            let hdr_none = ui.button("PID");
            annotate_table_header(&hdr_none, "PID", None);

            let row_sel = ui.button("explorer.exe");
            annotate_table_row(&row_sel, 2, 25, true, &summary);
        });
        out.textures_delta.clear();

        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update present");

        let cpu_hdr = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::ColumnHeader && n.label() == Some("CPU %"))
            .map(|(_, n)| n)
            .expect("CPU % ColumnHeader node");
        assert_eq!(
            cpu_hdr.sort_direction(),
            Some(accesskit::SortDirection::Ascending)
        );

        let pid_hdr = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::ColumnHeader && n.label() == Some("PID"))
            .map(|(_, n)| n)
            .expect("PID ColumnHeader node");
        assert_eq!(pid_hdr.sort_direction(), None);

        let row_node = update
            .nodes
            .iter()
            .find(|(_, n)| n.role() == accesskit::Role::Row)
            .map(|(_, n)| n)
            .expect("Row node");
        assert_eq!(row_node.is_selected(), Some(true));
        assert_eq!(row_node.row_index(), Some(2));
        assert_eq!(row_node.row_count(), Some(25));
        assert_eq!(row_node.position_in_set(), Some(2));
        assert_eq!(row_node.size_of_set(), Some(25));
        let label = row_node.label().expect("row label summary");
        for expected in ["explorer.exe", "4200", "1800", "12.3%", "140 MB", "09:15"] {
            assert!(
                label.contains(expected),
                "expected row summary '{label}' to contain '{expected}'"
            );
        }
    }

    #[test]
    fn annotate_named_and_toggle_button_disable_hover_only_controls() {
        let ctx = egui::Context::default();
        ctx.enable_accesskit();
        let mut out = ctx.run_ui(egui::RawInput::default(), |ui| {
            let enabled_btn = ui.allocate_response(egui::vec2(40.0, 20.0), egui::Sense::click());
            annotate_named_button(&enabled_btn, "Enabled action");

            let disabled_btn = ui.allocate_response(egui::vec2(40.0, 20.0), egui::Sense::hover());
            annotate_named_button(&disabled_btn, "Disabled action");

            let disabled_toggle =
                ui.allocate_response(egui::vec2(40.0, 20.0), egui::Sense::hover());
            annotate_toggle_button(&disabled_toggle, "Disabled toggle", true);
        });
        out.textures_delta.clear();

        let update = out
            .platform_output
            .accesskit_update
            .as_ref()
            .expect("accesskit update");
        let find = |label: &str| {
            update
                .nodes
                .iter()
                .find(|(_, n)| n.label() == Some(label))
                .map(|(_, n)| n)
                .unwrap_or_else(|| panic!("missing node '{label}'"))
        };

        let en = find("Enabled action");
        assert!(!en.is_disabled());
        assert!(en.supports_action(accesskit::Action::Click));

        let dis = find("Disabled action");
        assert!(dis.is_disabled());
        assert!(!dis.supports_action(accesskit::Action::Click));

        let dis_tog = find("Disabled toggle");
        assert!(dis_tog.is_disabled());
        assert!(!dis_tog.supports_action(accesskit::Action::Click));
    }
}
