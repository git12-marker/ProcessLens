//! Focused regression tests for iterative, cycle-safe Explorer Tree Totals (`v0.2.0` Phase 5).

use std::collections::{BTreeMap, BTreeSet};

use processlens_core::{
    AccessStatus, Field, ProcessKey, ProcessRecord, QuickFilter, SortColumn, SortDirection,
    TIMESTAMP_TOLERANCE_MS, UnavailableReason, compute_tree_rollups, project_explorer_with_rollups,
};

#[allow(clippy::too_many_arguments)]
fn make_record(
    pid: u32,
    creation_time_ms: Option<i64>,
    ppid: u32,
    name: &str,
    cpu: Field<f32>,
    pws: Field<u64>,
    ws: Field<u64>,
) -> ProcessRecord {
    ProcessRecord {
        key: ProcessKey {
            pid,
            creation_time_ms,
        },
        ppid,
        name: name.to_string(),
        image_path: Field::Available(format!(r"C:\Apps\{name}")),
        private_working_set_bytes: pws,
        working_set_bytes: ws,
        cpu_percent: cpu,
        access: AccessStatus::Accessible,
        identity_verified: creation_time_ms.is_some(),
        thread_count: 2,
    }
}

#[test]
fn tree_totals_deep_chain_computes_iteratively_without_stack_overflow() {
    let n = 5_000_u32;
    let mut map = BTreeMap::new();
    for i in 0..n {
        let pid = 10_000 + i;
        let ppid = if i == 0 { 0 } else { 10_000 + i - 1 };
        let rec = make_record(
            pid,
            Some(1_000 + i as i64),
            ppid,
            &format!("node_{i}.exe"),
            Field::Available(0.25),
            Field::Available(1_024),
            Field::Available(2_048),
        );
        map.insert(rec.key.id(), rec);
    }

    let rollups = compute_tree_rollups(&map, "");
    let root = rollups.get("10000:1000").expect("root rollup");
    assert_eq!(root.member_count, n as usize);
    assert_eq!(root.descendant_count, (n - 1) as usize);
    assert!((root.cpu_sum - f64::from(n) * 0.25).abs() < 1e-6);
    assert_eq!(root.private_ws_sum_bytes, u64::from(n) * 1_024);
    assert_eq!(root.working_set_sum_bytes, u64::from(n) * 2_048);
    assert!(!root.any_incomplete());
    assert!(!root.is_filtered_subtotal);
}

#[test]
fn tree_totals_cycles_and_pid_reuse_never_loop_or_double_count() {
    let mut map = BTreeMap::new();
    // 3-node cycle: 10 -> 20 -> 30 -> 10
    let a = make_record(
        10,
        Some(1_000),
        30,
        "a.exe",
        Field::Available(1.0),
        Field::Available(100),
        Field::Available(200),
    );
    let b = make_record(
        20,
        Some(1_000),
        10,
        "b.exe",
        Field::Available(2.0),
        Field::Available(300),
        Field::Available(400),
    );
    let c = make_record(
        30,
        Some(1_000),
        20,
        "c.exe",
        Field::Available(3.0),
        Field::Available(500),
        Field::Available(600),
    );
    // Self-loop: 40 -> 40
    let self_loop = make_record(
        40,
        Some(1_000),
        40,
        "self.exe",
        Field::Available(4.0),
        Field::Available(700),
        Field::Available(800),
    );
    // PID reuse: newer parent (50 created at 10_000) MUST NOT absorb older child (60 created at 1_000).
    let newer_parent = make_record(
        50,
        Some(10_000 + TIMESTAMP_TOLERANCE_MS),
        0,
        "new_parent.exe",
        Field::Available(1.0),
        Field::Available(1_000),
        Field::Available(2_000),
    );
    let older_child = make_record(
        60,
        Some(1_000),
        50,
        "old_child.exe",
        Field::Available(9.0),
        Field::Available(9_000),
        Field::Available(10_000),
    );

    for rec in [a, b, c, self_loop, newer_parent, older_child] {
        map.insert(rec.key.id(), rec);
    }

    let rollups = compute_tree_rollups(&map, "");
    // Cycle root (first swept orphan node among 10, 20, 30) holds strictly 3 nodes once.
    let cycle_members: usize = ["10:1000", "20:1000", "30:1000"]
        .iter()
        .map(|id| rollups.get(id).unwrap().member_count)
        .max()
        .unwrap();
    assert_eq!(cycle_members, 3);
    let cycle_cpu: f64 = ["10:1000", "20:1000", "30:1000"]
        .iter()
        .map(|id| rollups.get(id).unwrap().cpu_sum)
        .fold(0.0, f64::max);
    assert!(
        (cycle_cpu - 6.0).abs() < 1e-6,
        "no double-counting in cycle"
    );

    let sl = rollups.get("40:1000").unwrap();
    assert_eq!(sl.member_count, 1);
    assert_eq!(sl.private_ws_sum_bytes, 700);

    let np = rollups
        .get(&format!("50:{}", 10_000 + TIMESTAMP_TOLERANCE_MS))
        .unwrap();
    assert_eq!(
        np.member_count, 1,
        "PID-reused parent must not absorb older child"
    );
    assert_eq!(np.cpu_sum, 1.0);
}

#[test]
fn tree_totals_tracks_missing_metrics_as_incomplete_and_keeps_pws_ws_separate() {
    let mut map = BTreeMap::new();
    let parent = make_record(
        100,
        Some(1_000),
        0,
        "parent.exe",
        Field::Available(1.5),
        Field::Available(10 * 1_048_576),
        Field::Available(20 * 1_048_576),
    );
    let c1 = make_record(
        101,
        Some(2_000),
        100,
        "c1.exe",
        Field::Unavailable(UnavailableReason::AccessDenied),
        Field::Available(5 * 1_048_576),
        Field::Available(15 * 1_048_576),
    );
    let c2 = make_record(
        102,
        Some(2_000),
        100,
        "c2.exe",
        Field::Available(f32::NAN),
        Field::Unavailable(UnavailableReason::AccessDenied),
        Field::Available(30 * 1_048_576), // Must NEVER leak into Private WS sum!
    );
    let c3 = make_record(
        103,
        Some(2_000),
        100,
        "c3.exe",
        Field::Available(2.5),
        Field::Available(12 * 1_048_576),
        Field::Available(18 * 1_048_576),
    );
    for rec in [parent, c1, c2, c3] {
        map.insert(rec.key.id(), rec);
    }

    let rollups = compute_tree_rollups(&map, "");
    let r = rollups.get("100:1000").expect("parent rollup");
    assert_eq!(r.member_count, 4);
    assert_eq!(r.descendant_count, 3);
    assert!((r.cpu_sum - 4.0).abs() < 1e-6);
    assert_eq!(r.cpu_available_count, 2);
    assert_eq!(r.cpu_unavailable_count, 2);
    assert!(r.cpu_incomplete());

    assert_eq!(r.private_ws_sum_bytes, 27 * 1_048_576);
    assert_eq!(r.private_ws_available_count, 3);
    assert_eq!(r.private_ws_unavailable_count, 1);
    assert!(r.private_ws_incomplete());

    assert_eq!(r.working_set_sum_bytes, 83 * 1_048_576);
    assert_eq!(r.working_set_available_count, 4);
    assert_eq!(r.working_set_unavailable_count, 0);
    assert!(!r.working_set_incomplete());
}

#[test]
fn tree_totals_filtered_search_marks_visible_family_subtotals_and_ignores_collapsed_state() {
    let mut map = BTreeMap::new();
    let parent = make_record(
        100,
        Some(1_000),
        0,
        "alpha_parent.exe",
        Field::Available(1.0),
        Field::Available(10_000),
        Field::Available(20_000),
    );
    let child_match = make_record(
        101,
        Some(2_000),
        100,
        "alpha_child.exe",
        Field::Available(2.0),
        Field::Available(30_000),
        Field::Available(40_000),
    );
    let child_hidden = make_record(
        102,
        Some(2_000),
        100,
        "beta_child.exe",
        Field::Available(5.0),
        Field::Available(50_000),
        Field::Available(60_000),
    );
    for rec in [parent, child_match, child_hidden] {
        map.insert(rec.key.id(), rec);
    }

    // Collapsing parent must NOT drop its descendants from its rollup!
    let mut collapsed = BTreeSet::new();
    collapsed.insert("100:1000".to_string());
    let (rows_col, _, rollups_col) = project_explorer_with_rollups(
        &map,
        "",
        QuickFilter::All,
        true,
        true,
        SortColumn::StartTime,
        SortDirection::Asc,
        &collapsed,
    );
    assert_eq!(rows_col.len(), 1);
    let r_col = rollups_col.get("100:1000").unwrap();
    assert_eq!(r_col.member_count, 3);
    assert!((r_col.cpu_sum - 8.0).abs() < 1e-6);
    assert_eq!(r_col.private_ws_sum_bytes, 90_000);
    assert!(!r_col.is_filtered_subtotal);

    // Search filter marks visible-family subtotal and excludes non-matching child.
    let rollups_filt = compute_tree_rollups(&map, "alpha");
    assert!(rollups_filt.is_filtered_subtotal);
    let r_filt = rollups_filt.get("100:1000").unwrap();
    assert!(r_filt.is_filtered_subtotal);
    assert_eq!(r_filt.member_count, 2);
    assert!((r_filt.cpu_sum - 3.0).abs() < 1e-6);
    assert_eq!(r_filt.private_ws_sum_bytes, 40_000);
}

#[test]
fn tree_totals_large_process_count_and_flat_mode_skips_rollups() {
    let mut map = BTreeMap::new();
    let root = make_record(
        1,
        Some(1_000),
        0,
        "root.exe",
        Field::Available(0.5),
        Field::Available(1_000),
        Field::Available(2_000),
    );
    map.insert(root.key.id(), root);
    for branch in 0..20_u32 {
        let b_pid = 100 + branch;
        let b_rec = make_record(
            b_pid,
            Some(2_000),
            1,
            "branch.exe",
            Field::Available(0.1),
            Field::Available(100),
            Field::Available(200),
        );
        map.insert(b_rec.key.id(), b_rec);
        for leaf in 0..99_u32 {
            let l_pid = 1_000 + branch * 100 + leaf;
            let l_rec = make_record(
                l_pid,
                Some(3_000),
                b_pid,
                "leaf.exe",
                Field::Available(0.1),
                Field::Available(10),
                Field::Available(20),
            );
            map.insert(l_rec.key.id(), l_rec);
        }
    }
    let expected_total = 1 + 20 + 20 * 99; // 2,001 processes
    assert_eq!(map.len(), expected_total);

    let rollups = compute_tree_rollups(&map, "");
    let r = rollups.get("1:1000").unwrap();
    assert_eq!(r.member_count, expected_total);
    assert_eq!(r.private_ws_sum_bytes, 1_000 + 20 * 100 + 20 * 99 * 10);
    assert_eq!(r.working_set_sum_bytes, 2_000 + 20 * 200 + 20 * 99 * 20);

    // Flat mode, quick-filtered mode, and include_tree_totals=false all skip rollups.
    let (_, _, flat_r) = project_explorer_with_rollups(
        &map,
        "",
        QuickFilter::All,
        false,
        true,
        SortColumn::Cpu,
        SortDirection::Desc,
        &BTreeSet::new(),
    );
    assert!(flat_r.is_empty());

    let (_, _, quick_r) = project_explorer_with_rollups(
        &map,
        "",
        QuickFilter::ActiveCpu,
        true,
        true,
        SortColumn::Cpu,
        SortDirection::Desc,
        &BTreeSet::new(),
    );
    assert!(quick_r.is_empty());

    let (_, _, disabled_r) = project_explorer_with_rollups(
        &map,
        "",
        QuickFilter::All,
        true,
        false,
        SortColumn::StartTime,
        SortDirection::Asc,
        &BTreeSet::new(),
    );
    assert!(disabled_r.is_empty());
}
