//! Pure Explorer projection, quick filters, tree mode, and snapshot diff helpers.

use crate::availability::{Field, TIMESTAMP_TOLERANCE_MS};
use crate::identity::{AccessStatus, ProcessKey, ProcessRecord, SnapshotDiff};
use crate::tree::build_pid_index;
use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::collections::{BTreeMap, BTreeSet, HashMap, HashSet};

/// Synthetic group row ID for processes whose parent exited or cannot be verified.
pub const ORPHAN_GROUP_ID: &str = "__group:orphans__";

const MAX_TREE_DEPTH: usize = 10;
const ACTIVE_CPU_THRESHOLD: f32 = 0.1;

/// Sortable columns in the Explorer process table.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortColumn {
    Name,
    Pid,
    Ppid,
    #[default]
    Cpu,
    Memory,
    StartTime,
}

/// Sort direction for Explorer columns.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum SortDirection {
    Asc,
    #[default]
    Desc,
}

/// Toolbar quick-filter presets in the Explorer view.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum QuickFilter {
    #[default]
    All,
    ActiveCpu,
    Inspectable,
    Protected,
}

/// Summary of changes applied by [`apply_diff_to_map`].
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct DiffApplyResult {
    pub topology_changed: bool,
    pub metrics_changed: bool,
    pub removed_ids: Vec<String>,
    pub added_ids: Vec<String>,
}

/// One visible row emitted by [`project_explorer_rows`] for the Explorer table.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum TableDisplayRow {
    Process {
        id: String,
        depth: usize,
        has_children: bool,
        expanded: bool,
        record: ProcessRecord,
    },
    Group {
        id: String,
        label: String,
        count: usize,
        expanded: bool,
    },
}

/// Summary counts computed alongside [`project_explorer_rows`].
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ExplorerCounts {
    pub total_count: usize,
    pub restricted_count: usize,
}

/// Iterative, cycle-safe process-family rollup metrics for one parent subtree.
///
/// Private Working Set and Working Set sums are tracked strictly separately and
/// never mixed. Unavailable or non-finite values increment `*_unavailable_count`
/// instead of being silently treated as zero.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FamilyRollup {
    /// Total processes in this subtree (`1` for self + `descendant_count`).
    pub member_count: usize,
    /// Descendant processes counted beneath this node.
    pub descendant_count: usize,
    /// Sum of finite `Field::Available` CPU percentages across the subtree.
    pub cpu_sum: f64,
    pub cpu_available_count: usize,
    pub cpu_unavailable_count: usize,
    /// Sum of `Field::Available` Private Working Set bytes only.
    pub private_ws_sum_bytes: u64,
    pub private_ws_available_count: usize,
    pub private_ws_unavailable_count: usize,
    /// Sum of `Field::Available` Working Set bytes only.
    pub working_set_sum_bytes: u64,
    pub working_set_available_count: usize,
    pub working_set_unavailable_count: usize,
    /// `true` when computed under a non-empty search filter (visible-family subtotal).
    pub is_filtered_subtotal: bool,
}

impl FamilyRollup {
    fn from_record(record: &ProcessRecord, is_filtered_subtotal: bool) -> Self {
        let mut r = Self {
            member_count: 1,
            descendant_count: 0,
            is_filtered_subtotal,
            ..Default::default()
        };
        match record.cpu_percent {
            Field::Available(v) if v.is_finite() => {
                r.cpu_sum = f64::from(v);
                r.cpu_available_count = 1;
            }
            _ => {
                r.cpu_unavailable_count = 1;
            }
        }
        match record.private_working_set_bytes {
            Field::Available(v) => {
                r.private_ws_sum_bytes = v;
                r.private_ws_available_count = 1;
            }
            Field::Unavailable(_) => {
                r.private_ws_unavailable_count = 1;
            }
        }
        match record.working_set_bytes {
            Field::Available(v) => {
                r.working_set_sum_bytes = v;
                r.working_set_available_count = 1;
            }
            Field::Unavailable(_) => {
                r.working_set_unavailable_count = 1;
            }
        }
        r
    }

    fn absorb(&mut self, child: &FamilyRollup) {
        self.member_count = self.member_count.saturating_add(child.member_count);
        self.descendant_count = self.descendant_count.saturating_add(child.member_count);
        self.cpu_sum += child.cpu_sum;
        self.cpu_available_count = self
            .cpu_available_count
            .saturating_add(child.cpu_available_count);
        self.cpu_unavailable_count = self
            .cpu_unavailable_count
            .saturating_add(child.cpu_unavailable_count);
        self.private_ws_sum_bytes = self
            .private_ws_sum_bytes
            .saturating_add(child.private_ws_sum_bytes);
        self.private_ws_available_count = self
            .private_ws_available_count
            .saturating_add(child.private_ws_available_count);
        self.private_ws_unavailable_count = self
            .private_ws_unavailable_count
            .saturating_add(child.private_ws_unavailable_count);
        self.working_set_sum_bytes = self
            .working_set_sum_bytes
            .saturating_add(child.working_set_sum_bytes);
        self.working_set_available_count = self
            .working_set_available_count
            .saturating_add(child.working_set_available_count);
        self.working_set_unavailable_count = self
            .working_set_unavailable_count
            .saturating_add(child.working_set_unavailable_count);
    }

    pub fn has_descendants(&self) -> bool {
        self.descendant_count > 0
    }

    pub fn cpu_incomplete(&self) -> bool {
        self.cpu_unavailable_count > 0
    }

    pub fn private_ws_incomplete(&self) -> bool {
        self.private_ws_unavailable_count > 0
    }

    pub fn working_set_incomplete(&self) -> bool {
        self.working_set_unavailable_count > 0
    }

    pub fn any_incomplete(&self) -> bool {
        self.cpu_incomplete() || self.private_ws_incomplete() || self.working_set_incomplete()
    }
}

/// Cached family rollups indexed by [`ProcessKey::id()`].
#[derive(Debug, Clone, Default, PartialEq)]
pub struct TreeRollupMap {
    pub by_id: HashMap<String, FamilyRollup>,
    /// `true` when rollups represent visible-family subtotals under a search filter.
    pub is_filtered_subtotal: bool,
}

impl TreeRollupMap {
    pub fn get(&self, id: &str) -> Option<&FamilyRollup> {
        self.by_id.get(id)
    }

    pub fn is_empty(&self) -> bool {
        self.by_id.is_empty()
    }
}

/// Returns the default initial sort direction when switching to `col`.
pub fn default_sort_direction(col: SortColumn) -> SortDirection {
    match col {
        SortColumn::Name | SortColumn::Pid | SortColumn::Ppid => SortDirection::Asc,
        SortColumn::Cpu | SortColumn::Memory | SortColumn::StartTime => SortDirection::Desc,
    }
}

/// Applies a [`SnapshotDiff`] in place to `map` keyed by `ProcessKey::id()`.
pub fn apply_diff_to_map(
    map: &mut BTreeMap<String, ProcessRecord>,
    diff: &SnapshotDiff,
) -> DiffApplyResult {
    let mut result = DiffApplyResult::default();

    for rem in &diff.removed {
        if map.remove(&rem.id).is_some() {
            result.removed_ids.push(rem.id.clone());
            result.topology_changed = true;
        }
    }

    for rec in &diff.added {
        let id = rec.key.id();
        map.insert(id.clone(), rec.clone());
        result.added_ids.push(id);
        result.topology_changed = true;
    }

    for rec in &diff.topology_changed {
        let id = rec.key.id();
        map.insert(id, rec.clone());
        result.topology_changed = true;
    }

    for delta in &diff.metrics_updated {
        if let Some(existing) = map.get_mut(&delta.id) {
            existing.cpu_percent = delta.cpu_percent.clone();
            existing.private_working_set_bytes = delta.private_working_set_bytes.clone();
            existing.working_set_bytes = delta.working_set_bytes.clone();
            existing.thread_count = delta.thread_count;
            result.metrics_changed = true;
        }
    }

    result
}

/// Projects `by_id` into sorted flat or tree [`TableDisplayRow`]s plus counts.
///
/// When `quick_filter != QuickFilter::All`, rows are always flattened to
/// `depth = 0` with no synthetic group rows.
pub fn project_explorer_rows(
    by_id: &BTreeMap<String, ProcessRecord>,
    search_query: &str,
    quick_filter: QuickFilter,
    tree_mode: bool,
    sort_column: SortColumn,
    sort_direction: SortDirection,
    collapsed_groups: &BTreeSet<String>,
) -> (Vec<TableDisplayRow>, ExplorerCounts) {
    let (rows, counts, _) = project_explorer_with_rollups(
        by_id,
        search_query,
        quick_filter,
        tree_mode,
        false,
        sort_column,
        sort_direction,
        collapsed_groups,
    );
    (rows, counts)
}

/// Computes iterative, cycle-safe process-family rollups for `by_id`.
pub fn compute_tree_rollups(
    by_id: &BTreeMap<String, ProcessRecord>,
    search_query: &str,
) -> TreeRollupMap {
    let (_, _, rollups) = project_explorer_with_rollups(
        by_id,
        search_query,
        QuickFilter::All,
        true,
        true,
        SortColumn::StartTime,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    rollups
}

/// Projects `by_id` into Explorer rows, summary counts, and optional cached [`TreeRollupMap`].
///
/// Rollups are computed in one iterative `O(N)` post-order pass reusing the same
/// cycle-swept forest built for tree display, and ignore `collapsed_groups` so collapsed
/// parents always summarize their full subtree (or full visible subtree when searching).
#[allow(clippy::too_many_arguments)]
pub fn project_explorer_with_rollups(
    by_id: &BTreeMap<String, ProcessRecord>,
    search_query: &str,
    quick_filter: QuickFilter,
    tree_mode: bool,
    include_tree_totals: bool,
    sort_column: SortColumn,
    sort_direction: SortDirection,
    collapsed_groups: &BTreeSet<String>,
) -> (Vec<TableDisplayRow>, ExplorerCounts, TreeRollupMap) {
    let query_lower = search_query.trim().to_lowercase();
    let has_search = !query_lower.is_empty();

    let filtered: Vec<ProcessRecord> = by_id
        .values()
        .filter(|record| matches_search(record, &query_lower))
        .cloned()
        .collect();

    let restricted_count = filtered
        .iter()
        .filter(|record| record.access != AccessStatus::Accessible)
        .count();

    let counts = ExplorerCounts {
        total_count: by_id.len(),
        restricted_count,
    };

    if !tree_mode || quick_filter != QuickFilter::All {
        let mut flat: Vec<ProcessRecord> = filtered
            .into_iter()
            .filter(|record| matches_quick_filter(record, quick_filter))
            .collect();
        flat.sort_by(|a, b| compare_records(a, b, sort_column, sort_direction));

        let rows = flat
            .into_iter()
            .map(|record| TableDisplayRow::Process {
                id: record.key.id(),
                depth: 0,
                has_children: false,
                expanded: false,
                record,
            })
            .collect();
        return (rows, counts, TreeRollupMap::default());
    }

    let all_records: Vec<ProcessRecord> = by_id.values().cloned().collect();
    let by_pid = build_pid_index(&all_records);
    let filtered_ids: HashSet<String> = if has_search {
        filtered.iter().map(|record| record.key.id()).collect()
    } else {
        HashSet::new()
    };

    let pool: &[ProcessRecord] = if has_search { &filtered } else { &all_records };

    let mut children_map: HashMap<String, Vec<ProcessRecord>> = HashMap::new();
    let mut roots: Vec<ProcessRecord> = Vec::new();
    let mut orphans: Vec<ProcessRecord> = Vec::new();

    for record in pool {
        if record.ppid == 0 {
            roots.push(record.clone());
            continue;
        }
        let Some(&parent_idx) = by_pid.get(&record.ppid) else {
            orphans.push(record.clone());
            continue;
        };
        let parent = &all_records[parent_idx];
        if parent.pid() == record.pid() {
            orphans.push(record.clone());
            continue;
        }
        if let (Some(parent_start), Some(child_start)) =
            (parent.key.creation_time_ms, record.key.creation_time_ms)
            && parent_start > child_start + TIMESTAMP_TOLERANCE_MS
        {
            orphans.push(record.clone());
            continue;
        }
        let parent_id = parent.key.id();
        if has_search && !filtered_ids.contains(&parent_id) {
            roots.push(record.clone());
            continue;
        }
        children_map
            .entry(parent_id)
            .or_default()
            .push(record.clone());
    }

    let mut rows = Vec::with_capacity(pool.len() + usize::from(!orphans.is_empty()));
    let mut visited = HashSet::with_capacity(pool.len());

    // Sweep disconnected parent cycles (e.g. A -> B -> A) that are unreachable from roots/orphans.
    // Must run BEFORE `visit_tree_node` removes entries from `children_map`, and ignores
    // `collapsed_groups` so hidden children of collapsed nodes are never misclassified as orphans.
    let mut reachable: HashSet<String> = roots
        .iter()
        .chain(orphans.iter())
        .map(|r| r.key.id())
        .collect();
    let mut stack: Vec<String> = reachable.iter().cloned().collect();
    while let Some(parent_id) = stack.pop() {
        if let Some(kids) = children_map.get(&parent_id) {
            for kid in kids {
                let kid_id = kid.key.id();
                if reachable.insert(kid_id.clone()) {
                    stack.push(kid_id);
                }
            }
        }
    }
    let mut cycle_nodes: Vec<ProcessRecord> = pool
        .iter()
        .filter(|r| !reachable.contains(&r.key.id()))
        .cloned()
        .collect();
    if !cycle_nodes.is_empty() {
        cycle_nodes.sort_by(|a, b| compare_records(a, b, sort_column, sort_direction));
        orphans.extend(cycle_nodes);
    }

    roots.sort_by(|a, b| compare_records(a, b, sort_column, sort_direction));
    let rollups = if include_tree_totals {
        compute_spanning_rollups(pool, &roots, &orphans, &children_map, has_search)
    } else {
        TreeRollupMap::default()
    };

    let mut ctx = TreeVisitContext {
        children_map: &mut children_map,
        collapsed_groups,
        sort_column,
        sort_direction,
        visited: &mut visited,
        out: &mut rows,
    };

    for root in &roots {
        visit_tree_node(root, 0, &mut ctx);
    }

    if !orphans.is_empty() {
        let orphan_expanded = !collapsed_groups.contains(ORPHAN_GROUP_ID);
        ctx.out.push(TableDisplayRow::Group {
            id: ORPHAN_GROUP_ID.to_string(),
            label: "Parent exited or unknown".to_string(),
            count: orphans.len(),
            expanded: orphan_expanded,
        });
        if orphan_expanded {
            orphans.sort_by(|a, b| compare_records(a, b, sort_column, sort_direction));
            for orphan in &orphans {
                visit_tree_node(orphan, 1, &mut ctx);
            }
        }
    }

    (rows, counts, rollups)
}

/// Computes iterative `O(N)` post-order spanning-forest rollups without recursion.
///
/// Seeds `roots` first, then sweeps remaining `orphans` (which include disconnected cycles)
/// so every node enters the spanning forest at most once with zero double-counting.
fn compute_spanning_rollups(
    pool: &[ProcessRecord],
    roots: &[ProcessRecord],
    orphans: &[ProcessRecord],
    children_map: &HashMap<String, Vec<ProcessRecord>>,
    is_filtered_subtotal: bool,
) -> TreeRollupMap {
    let mut record_by_id: HashMap<String, &ProcessRecord> = HashMap::with_capacity(pool.len());
    for rec in pool {
        record_by_id.entry(rec.key.id()).or_insert(rec);
    }

    let mut visited: HashSet<String> = HashSet::with_capacity(pool.len());
    let mut span_children: HashMap<String, Vec<String>> = HashMap::new();
    let mut post_order: Vec<String> = Vec::with_capacity(pool.len());
    let mut stack: Vec<(String, bool)> = Vec::new();

    for seed in roots.iter().chain(orphans.iter()) {
        let seed_id = seed.key.id();
        if !visited.insert(seed_id.clone()) {
            continue;
        }
        stack.push((seed_id, false));
        while let Some((id, ready)) = stack.pop() {
            if ready {
                post_order.push(id);
                continue;
            }
            stack.push((id.clone(), true));
            if let Some(kids) = children_map.get(&id) {
                for kid in kids {
                    let kid_id = kid.key.id();
                    if visited.insert(kid_id.clone()) {
                        span_children
                            .entry(id.clone())
                            .or_default()
                            .push(kid_id.clone());
                        stack.push((kid_id, false));
                    }
                }
            }
        }
    }

    let mut by_id: HashMap<String, FamilyRollup> = HashMap::with_capacity(post_order.len());
    for id in post_order {
        let Some(&rec) = record_by_id.get(&id) else {
            continue;
        };
        let mut rollup = FamilyRollup::from_record(rec, is_filtered_subtotal);
        if let Some(kids) = span_children.get(&id) {
            for kid_id in kids {
                if let Some(kid_rollup) = by_id.get(kid_id) {
                    rollup.absorb(kid_rollup);
                }
            }
        }
        by_id.insert(id, rollup);
    }

    TreeRollupMap {
        by_id,
        is_filtered_subtotal,
    }
}

/// Picks the initial process selection from projected Explorer rows:
/// prefers the first [`AccessStatus::Accessible`] row with `pid > 4`, falling
/// back to the first process row.
pub fn pick_initial_selection(rows: &[TableDisplayRow]) -> Option<ProcessKey> {
    let mut first_process: Option<ProcessKey> = None;
    for row in rows {
        if let TableDisplayRow::Process { record, .. } = row {
            if first_process.is_none() {
                first_process = Some(record.key);
            }
            if record.access == AccessStatus::Accessible && record.pid() > 4 {
                return Some(record.key);
            }
        }
    }
    first_process
}

struct TreeVisitContext<'a> {
    children_map: &'a mut HashMap<String, Vec<ProcessRecord>>,
    collapsed_groups: &'a BTreeSet<String>,
    sort_column: SortColumn,
    sort_direction: SortDirection,
    visited: &'a mut HashSet<String>,
    out: &'a mut Vec<TableDisplayRow>,
}

fn visit_tree_node(proc_record: &ProcessRecord, depth: usize, ctx: &mut TreeVisitContext<'_>) {
    let mut stack: Vec<(ProcessRecord, usize)> = vec![(proc_record.clone(), depth)];
    while let Some((record, cur_depth)) = stack.pop() {
        let id = record.key.id();
        if !ctx.visited.insert(id.clone()) {
            continue;
        }

        let kids = ctx.children_map.remove(&id);
        let has_children = kids.as_ref().is_some_and(|k| !k.is_empty());
        let expanded = !ctx.collapsed_groups.contains(&id);

        ctx.out.push(TableDisplayRow::Process {
            id,
            depth: cur_depth,
            has_children,
            expanded,
            record,
        });

        if has_children
            && expanded
            && let Some(mut kids) = kids
        {
            kids.sort_by(|a, b| compare_records(a, b, ctx.sort_column, ctx.sort_direction));
            let next_depth = (cur_depth + 1).min(MAX_TREE_DEPTH);
            for child in kids.into_iter().rev() {
                stack.push((child, next_depth));
            }
        }
    }
}

fn matches_search(record: &ProcessRecord, query_lower: &str) -> bool {
    if query_lower.is_empty() {
        return true;
    }
    if record.name.to_lowercase().contains(query_lower)
        || record.pid().to_string().contains(query_lower)
        || record.ppid.to_string().contains(query_lower)
    {
        return true;
    }
    matches!(&record.image_path, Field::Available(path) if path.to_lowercase().contains(query_lower))
}

fn matches_quick_filter(record: &ProcessRecord, quick_filter: QuickFilter) -> bool {
    match quick_filter {
        QuickFilter::All => true,
        QuickFilter::ActiveCpu => {
            matches!(record.cpu_percent, Field::Available(v) if !v.is_nan() && v >= ACTIVE_CPU_THRESHOLD)
        }
        QuickFilter::Inspectable => record.access == AccessStatus::Accessible,
        QuickFilter::Protected => record.access != AccessStatus::Accessible,
    }
}

fn memory_sort_value(record: &ProcessRecord) -> i128 {
    match record.private_working_set_bytes {
        Field::Available(v) => i128::from(v),
        Field::Unavailable(_) => match record.working_set_bytes {
            Field::Available(v) => i128::from(v),
            Field::Unavailable(_) => -1,
        },
    }
}

fn compare_ascii_ignore_case(a: &str, b: &str) -> Ordering {
    a.bytes()
        .map(|c| c.to_ascii_lowercase())
        .cmp(b.bytes().map(|c| c.to_ascii_lowercase()))
}

fn compare_records(
    a: &ProcessRecord,
    b: &ProcessRecord,
    sort_column: SortColumn,
    sort_direction: SortDirection,
) -> Ordering {
    let primary = match sort_column {
        SortColumn::Name => compare_ascii_ignore_case(&a.name, &b.name),
        SortColumn::Pid => a.pid().cmp(&b.pid()),
        SortColumn::Ppid => a.ppid.cmp(&b.ppid),
        SortColumn::Cpu => {
            let av = match a.cpu_percent {
                Field::Available(v) if !v.is_nan() => v,
                _ => -1.0,
            };
            let bv = match b.cpu_percent {
                Field::Available(v) if !v.is_nan() => v,
                _ => -1.0,
            };
            av.total_cmp(&bv)
        }
        SortColumn::Memory => memory_sort_value(a).cmp(&memory_sort_value(b)),
        SortColumn::StartTime => a
            .key
            .creation_time_ms
            .unwrap_or(i64::MAX)
            .cmp(&b.key.creation_time_ms.unwrap_or(i64::MAX)),
    };

    let directed = match sort_direction {
        SortDirection::Asc => primary,
        SortDirection::Desc => primary.reverse(),
    };

    directed
        .then_with(|| a.pid().cmp(&b.pid()))
        .then_with(|| a.key.creation_time_ms.cmp(&b.key.creation_time_ms))
}
