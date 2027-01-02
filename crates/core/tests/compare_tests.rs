//! Focused regression tests for Phase 1 `v0.2.0` Snapshot Comparison.

use processlens_core::{
    AccessStatus, ByteDelta, CompareFilter, CompareSortColumn, CompareSortDirection, CpuDelta,
    Field, MAX_SNAPSHOT_LABEL_CHARS, MAX_SNAPSHOTS, MAX_TOTAL_SNAPSHOT_RECORDS, ProcessKey,
    ProcessRecord, SnapshotSource, SnapshotStore, SnapshotStoreError, UnavailableReason,
    compare_snapshots, filter_and_sort_comparison_rows, format_signed_bytes, format_signed_cpu,
};

fn rec(
    pid: u32,
    start_ms: Option<i64>,
    ppid: u32,
    name: &str,
    cpu: Field<f32>,
    pws: Field<u64>,
    ws: Field<u64>,
) -> ProcessRecord {
    ProcessRecord {
        key: ProcessKey {
            pid,
            creation_time_ms: start_ms,
        },
        ppid,
        name: name.to_string(),
        image_path: Field::Available(format!(r"C:\Users\alice\apps\{name}")),
        private_working_set_bytes: pws,
        working_set_bytes: ws,
        cpu_percent: cpu,
        access: AccessStatus::Accessible,
        identity_verified: start_ms.is_some(),
        thread_count: 4,
    }
}

#[test]
fn snapshot_store_enforces_max_snapshots_and_protects_pinned() {
    let mut store = SnapshotStore::new();
    let mut ids = Vec::new();
    for i in 0..MAX_SNAPSHOTS {
        let (id, evicted) = store
            .capture(
                format!("S{i}"),
                i as i64 * 1_000,
                SnapshotSource::Live,
                vec![rec(
                    100,
                    Some(1_000),
                    4,
                    "a.exe",
                    Field::Available(1.0),
                    Field::Available(1024),
                    Field::Available(2048),
                )],
                ids.first().copied(), // pin S0 as A
                ids.get(1).copied(),  // pin S1 as B
            )
            .expect("capture within limit");
        assert!(evicted.is_empty());
        ids.push(id);
    }
    assert_eq!(store.len(), MAX_SNAPSHOTS);

    // Capturing a 9th snapshot must evict S2 (oldest UNPINNED), never S0 or S1.
    let (_s8, evicted) = store
        .capture(
            "S8".to_string(),
            9_000,
            SnapshotSource::Live,
            vec![],
            Some(ids[0]),
            Some(ids[1]),
        )
        .expect("evict oldest unpinned");
    assert_eq!(evicted, vec![ids[2]]);
    assert!(store.get(ids[0]).is_some());
    assert!(store.get(ids[1]).is_some());
    assert!(store.get(ids[2]).is_none());
    assert_eq!(store.len(), MAX_SNAPSHOTS);

    let cleared = store.clear_unpinned(Some(ids[0]), Some(ids[1]));
    assert_eq!(cleared, MAX_SNAPSHOTS - 2);
    assert_eq!(store.len(), 2);
}

#[test]
fn snapshot_store_enforces_total_record_limit_under_large_process_counts() {
    let make_batch = |n: usize| -> Vec<ProcessRecord> {
        (0..n)
            .map(|i| {
                rec(
                    1_000 + i as u32,
                    Some(1_000),
                    4,
                    "p.exe",
                    Field::Available(0.1),
                    Field::Available(1_000),
                    Field::Available(2_000),
                )
            })
            .collect()
    };

    let mut store = SnapshotStore::new();
    // Single snapshot larger than MAX_TOTAL_SNAPSHOT_RECORDS is rejected explicitly.
    let err = store
        .capture(
            "Huge".to_string(),
            1_000,
            SnapshotSource::Live,
            make_batch(MAX_TOTAL_SNAPSHOT_RECORDS + 1),
            None,
            None,
        )
        .expect_err("must reject oversized single snapshot");
    assert_eq!(
        err,
        SnapshotStoreError::SnapshotExceedsLimit {
            count: MAX_TOTAL_SNAPSHOT_RECORDS + 1,
            limit: MAX_TOTAL_SNAPSHOT_RECORDS,
        }
    );

    // Fill with two pinned snapshots totaling 3,000 records.
    let (a_id, _) = store
        .capture(
            "A".into(),
            1_000,
            SnapshotSource::LaunchBaseline,
            make_batch(1_500),
            None,
            None,
        )
        .expect("capture A");
    let (b_id, _) = store
        .capture(
            "B".into(),
            2_000,
            SnapshotSource::Live,
            make_batch(1_500),
            Some(a_id),
            None,
        )
        .expect("capture B");
    assert_eq!(store.total_records(), 3_000);

    // A third 1,500-record snapshot cannot fit without evicting pinned A or B.
    let err2 = store
        .capture(
            "C".into(),
            3_000,
            SnapshotSource::Live,
            make_batch(1_500),
            Some(a_id),
            Some(b_id),
        )
        .expect_err("must not evict pinned snapshots");
    assert_eq!(
        err2,
        SnapshotStoreError::PinnedSnapshotsPreventEviction { needed: 1_500 }
    );
    assert_eq!(store.len(), 2);
    assert_eq!(store.total_records(), 3_000);

    // Without pinning A, A is evicted cleanly to fit C within MAX_TOTAL_SNAPSHOT_RECORDS.
    let (_c_id, evicted) = store
        .capture(
            "C".into(),
            3_000,
            SnapshotSource::Live,
            make_batch(1_500),
            None,
            Some(b_id),
        )
        .expect("evict unpinned A");
    assert_eq!(evicted, vec![a_id]);
    assert!(store.total_records() <= MAX_TOTAL_SNAPSHOT_RECORDS);
    assert_eq!(store.total_records(), 3_000);
}

#[test]
fn compare_snapshots_signed_memory_deltas_and_separate_bases() {
    let mut store = SnapshotStore::new();
    let baseline_recs = vec![
        // Decreased PWS (-20 MB) and WS (-10 MB)
        rec(
            100,
            Some(1_000),
            4,
            "shrink.exe",
            Field::Available(5.0),
            Field::Available(50 * 1_048_576),
            Field::Available(90 * 1_048_576),
        ),
        // Increased PWS (+30 MB) and WS (+40 MB)
        rec(
            101,
            Some(1_000),
            4,
            "grow.exe",
            Field::Available(1.0),
            Field::Available(20 * 1_048_576),
            Field::Available(30 * 1_048_576),
        ),
        // Win10 < 19041: PWS unsupported, WS available
        rec(
            102,
            Some(1_000),
            4,
            "legacy.exe",
            Field::Available(1.0),
            Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
            Field::Available(100 * 1_048_576),
        ),
    ];
    let (a_id, _) = store
        .capture(
            "A".into(),
            1_000,
            SnapshotSource::LaunchBaseline,
            baseline_recs,
            None,
            None,
        )
        .expect("cap A");
    let baseline = store.get(a_id).expect("baseline");

    let target_recs = vec![
        rec(
            100,
            Some(1_000),
            4,
            "shrink.exe",
            Field::Available(2.0),
            Field::Available(30 * 1_048_576),
            Field::Available(80 * 1_048_576),
        ),
        rec(
            101,
            Some(1_000),
            4,
            "grow.exe",
            Field::Available(4.5),
            Field::Available(50 * 1_048_576),
            Field::Available(70 * 1_048_576),
        ),
        rec(
            102,
            Some(1_000),
            4,
            "legacy.exe",
            Field::Available(1.0),
            Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
            Field::Available(115 * 1_048_576),
        ),
    ];

    let cmp = compare_snapshots(baseline, "B".into(), 2_000, &target_recs, false);
    // Net paired PWS: -20 + 30 = +10 MB (legacy excluded, never mixed with WS!)
    assert_eq!(cmp.summary.private_ws.paired_count, 2);
    assert_eq!(cmp.summary.private_ws.excluded_unavailable_count, 1);
    assert_eq!(cmp.summary.private_ws.net_delta_bytes, 10 * 1_048_576);
    // Net paired WS: -10 + 40 + 15 = +45 MB (all 3 paired!)
    assert_eq!(cmp.summary.working_set.paired_count, 3);
    assert_eq!(cmp.summary.working_set.excluded_unavailable_count, 0);
    assert_eq!(cmp.summary.working_set.net_delta_bytes, 45 * 1_048_576);

    let shrink = cmp.rows.iter().find(|r| r.key.pid == 100).expect("shrink");
    assert_eq!(
        shrink.private_ws_delta,
        ByteDelta::Paired {
            before: 50 * 1_048_576,
            after: 30 * 1_048_576,
            delta: -20 * 1_048_576,
        }
    );
    assert_eq!(
        shrink.cpu_delta,
        CpuDelta::Paired {
            before: 5.0,
            after: 2.0,
            delta: -3.0,
        }
    );

    assert_eq!(format_signed_bytes(-20 * 1_048_576), "-20.0 MB");
    assert_eq!(format_signed_bytes(10 * 1_048_576), "+10.0 MB");
    assert_eq!(format_signed_bytes(0), "0 B");
    assert_eq!(format_signed_cpu(-3.0), "-3.0%");
    assert_eq!(format_signed_cpu(3.5), "+3.5%");
    assert_eq!(format_signed_cpu(0.01), "0.0%");

    // Signed sort: Desc puts +30 MB first, -20 MB below, BothUnavailable last.
    let desc = filter_and_sort_comparison_rows(
        &cmp,
        "",
        CompareFilter::All,
        CompareSortColumn::PrivateWsDelta,
        CompareSortDirection::Desc,
    );
    assert_eq!(
        desc.iter().map(|r| r.key.pid).collect::<Vec<_>>(),
        vec![101, 100, 102]
    );
    let asc = filter_and_sort_comparison_rows(
        &cmp,
        "",
        CompareFilter::All,
        CompareSortColumn::PrivateWsDelta,
        CompareSortDirection::Asc,
    );
    assert_eq!(
        asc.iter().map(|r| r.key.pid).collect::<Vec<_>>(),
        vec![102, 100, 101]
    );

    // Signed CPU delta sort: Desc puts +3.5% (101) before 0.0% (102) before -3.0% (100).
    let cpu_desc = filter_and_sort_comparison_rows(
        &cmp,
        "",
        CompareFilter::All,
        CompareSortColumn::CpuDelta,
        CompareSortDirection::Desc,
    );
    assert_eq!(
        cpu_desc.iter().map(|r| r.key.pid).collect::<Vec<_>>(),
        vec![101, 102, 100]
    );
    let cpu_asc = filter_and_sort_comparison_rows(
        &cmp,
        "",
        CompareFilter::All,
        CompareSortColumn::CpuDelta,
        CompareSortDirection::Asc,
    );
    assert_eq!(
        cpu_asc.iter().map(|r| r.key.pid).collect::<Vec<_>>(),
        vec![100, 102, 101]
    );
}

#[test]
fn compare_snapshots_preserves_simultaneous_topology_and_metrics_flags() {
    let mut store = SnapshotStore::new();
    let old = rec(
        500,
        Some(1_000),
        4,
        "helper.exe",
        Field::Available(0.5),
        Field::Available(10 * 1_048_576),
        Field::Available(15 * 1_048_576),
    );
    let (a_id, _) = store
        .capture(
            "A".into(),
            1_000,
            SnapshotSource::Live,
            vec![old],
            None,
            None,
        )
        .expect("cap A");

    let mut new = rec(
        500,
        Some(1_000),
        88, // PPID changed -> topology_changed
        "helper.exe",
        Field::Available(4.2),            // CPU changed -> metrics_changed
        Field::Available(28 * 1_048_576), // PWS changed -> metrics_changed
        Field::Available(32 * 1_048_576),
    );
    new.access = AccessStatus::AccessDenied;

    let cmp = compare_snapshots(store.get(a_id).unwrap(), "B".into(), 2_000, &[new], false);
    assert_eq!(cmp.rows.len(), 1);
    let row = &cmp.rows[0];
    assert!(row.flags.topology_changed);
    assert!(row.flags.metrics_changed);
    assert_eq!(cmp.summary.topology_changed_count, 1);
    assert_eq!(cmp.summary.metrics_changed_count, 1);
    assert_eq!(
        filter_and_sort_comparison_rows(
            &cmp,
            "",
            CompareFilter::Topology,
            CompareSortColumn::Name,
            CompareSortDirection::Asc
        )
        .len(),
        1
    );
    assert_eq!(
        filter_and_sort_comparison_rows(
            &cmp,
            "",
            CompareFilter::Metrics,
            CompareSortColumn::Name,
            CompareSortDirection::Asc
        )
        .len(),
        1
    );
}

#[test]
fn compare_snapshots_pairs_pid_reuse_and_excludes_from_paired_net_delta() {
    let mut store = SnapshotStore::new();
    let old = rec(
        900,
        Some(1_000),
        4,
        "old-worker.exe",
        Field::Available(2.0),
        Field::Available(100 * 1_048_576),
        Field::Available(120 * 1_048_576),
    );
    let (a_id, _) = store
        .capture(
            "A".into(),
            1_000,
            SnapshotSource::Live,
            vec![old],
            None,
            None,
        )
        .expect("cap A");

    let new = rec(
        900,
        Some(9_000), // different start time -> PID reused!
        4,
        "new-worker.exe",
        Field::Available(1.0),
        Field::Available(20 * 1_048_576),
        Field::Available(25 * 1_048_576),
    );

    let cmp = compare_snapshots(store.get(a_id).unwrap(), "B".into(), 10_000, &[new], true);
    assert_eq!(cmp.rows.len(), 1);
    let row = &cmp.rows[0];
    assert!(row.flags.pid_reused);
    assert!(row.flags.added);
    assert!(row.flags.removed);
    assert!(row.flags.topology_changed);
    assert!(
        !row.flags.metrics_changed,
        "distinct PID-reuse lifetimes must not be treated as a same-process metric delta"
    );
    assert_eq!(row.thread_delta, None);
    assert!(row.prev.is_some());
    assert!(row.next.is_some());
    assert_eq!(
        row.private_ws_delta,
        ByteDelta::BecameAvailable(20 * 1_048_576)
    );
    assert_eq!(
        row.working_set_delta,
        ByteDelta::BecameAvailable(25 * 1_048_576)
    );
    assert_eq!(row.cpu_delta, CpuDelta::BecameAvailable(1.0));
    assert_eq!(cmp.summary.pid_reused_count, 1);
    assert_eq!(cmp.summary.added_count, 1);
    assert_eq!(cmp.summary.removed_count, 1);
    assert_eq!(cmp.summary.metrics_changed_count, 0);
    // Distinct PID lifetimes MUST NOT be counted as a paired net memory delta.
    assert_eq!(cmp.summary.private_ws.paired_count, 0);
    assert_eq!(cmp.summary.private_ws.net_delta_bytes, 0);
    assert_eq!(cmp.summary.working_set.paired_count, 0);
    assert_eq!(cmp.summary.working_set.net_delta_bytes, 0);
    assert!(
        row.image_path_display
            .as_deref()
            .is_some_and(|p| !p.contains("alice"))
    );
}

#[test]
fn snapshot_store_rename_trims_clamps_and_rejects_empty() {
    let mut store = SnapshotStore::new();
    let (id, _) = store
        .capture(
            "Launch".into(),
            1_000,
            SnapshotSource::LaunchBaseline,
            vec![],
            None,
            None,
        )
        .expect("cap");

    assert_eq!(
        store.rename(id, "   \t  ".into()),
        Err(SnapshotStoreError::EmptyLabel)
    );
    assert_eq!(store.get(id).unwrap().label, "Launch");

    let long_label = format!("  {}  ", "X".repeat(MAX_SNAPSHOT_LABEL_CHARS + 20));
    assert_eq!(store.rename(id, long_label), Ok(true));
    assert_eq!(
        store.get(id).unwrap().label.chars().count(),
        MAX_SNAPSHOT_LABEL_CHARS
    );

    assert_eq!(
        store.rename(processlens_core::SnapshotId(999), "Ghost".into()),
        Ok(false)
    );
}

#[test]
fn compare_snapshots_unverified_key_name_change_splits_without_fake_pid_reuse() {
    let mut store = SnapshotStore::new();
    let old = rec(
        500,
        None,
        4,
        "alpha.exe",
        Field::Available(1.0),
        Field::Available(10 * 1_048_576),
        Field::Available(15 * 1_048_576),
    );
    let (a_id, _) = store
        .capture(
            "A".into(),
            1_000,
            SnapshotSource::Live,
            vec![old],
            None,
            None,
        )
        .expect("cap A");

    let new = rec(
        500,
        None,
        4,
        "beta.exe",
        Field::Available(2.0),
        Field::Available(20 * 1_048_576),
        Field::Available(25 * 1_048_576),
    );

    let cmp = compare_snapshots(store.get(a_id).unwrap(), "B".into(), 2_000, &[new], false);
    assert_eq!(cmp.rows.len(), 2);
    assert_eq!(cmp.summary.added_count, 1);
    assert_eq!(cmp.summary.removed_count, 1);
    assert_eq!(cmp.summary.pid_reused_count, 0);
    assert_eq!(cmp.summary.unchanged_count, 0);
    assert!(cmp.rows.iter().all(|r| !r.identity_verified));
    assert!(cmp.rows.iter().all(|r| !r.flags.pid_reused));
}
