//! Focused regression tests for ProcessLens core Process History (`v0.2.0` Phase 3).

use std::collections::BTreeMap;

use processlens_core::{
    AccessStatus, Field, HistoryFilter, MAX_HISTORY_EVENTS, ProcessEventLog, ProcessKey,
    ProcessRecord, RemovedRow, SnapshotDiff, UnavailableReason, diff_rows, filter_history_events,
};

#[allow(clippy::too_many_arguments)]
fn make_record(
    pid: u32,
    creation_time_ms: Option<i64>,
    ppid: u32,
    name: &str,
    path: &str,
    pws_mb: u64,
    ws_mb: u64,
    cpu: f32,
) -> ProcessRecord {
    ProcessRecord {
        key: ProcessKey {
            pid,
            creation_time_ms,
        },
        ppid,
        name: name.to_string(),
        image_path: Field::Available(path.to_string()),
        private_working_set_bytes: Field::Available(pws_mb * 1_048_576),
        working_set_bytes: Field::Available(ws_mb * 1_048_576),
        cpu_percent: Field::Available(cpu),
        access: AccessStatus::Accessible,
        identity_verified: creation_time_ms.is_some(),
        thread_count: 6,
    }
}

fn to_map(rows: &[ProcessRecord]) -> BTreeMap<String, ProcessRecord> {
    rows.iter().map(|r| (r.key.id(), r.clone())).collect()
}

#[test]
fn history_log_suppresses_startup_baseline_flood() {
    let mut log = ProcessEventLog::new();
    let baseline_rows = vec![
        make_record(
            10,
            Some(100),
            4,
            "sys.exe",
            r"C:\Windows\sys.exe",
            5,
            10,
            0.1,
        ),
        make_record(
            20,
            Some(100),
            10,
            "svc.exe",
            r"C:\Windows\svc.exe",
            12,
            24,
            0.3,
        ),
        make_record(
            30,
            Some(100),
            10,
            "app.exe",
            r"C:\Apps\app.exe",
            40,
            80,
            1.5,
        ),
    ];
    let baseline_diff = diff_rows(&[], &baseline_rows);
    let recorded = log.ingest_diff(&baseline_diff, &BTreeMap::new(), 1_700_000_000_000);

    assert_eq!(recorded, 0, "startup baseline must emit zero events");
    assert!(log.is_baseline_initialized());
    assert_eq!(log.session_started_at_ms(), Some(1_700_000_000_000));
    assert!(log.is_empty());
    assert_eq!(log.total_recorded(), 0);
    assert_eq!(log.dropped_count(), 0);

    // An unchanged tick after baseline also records nothing.
    let same_diff = diff_rows(&baseline_rows, &baseline_rows);
    assert_eq!(
        log.ingest_diff(&same_diff, &to_map(&baseline_rows), 1_700_000_001_000),
        0
    );
    assert!(log.is_empty());
}

#[test]
fn history_log_tracks_appeared_exited_topology_and_pid_reuse_lifetimes() {
    let mut log = ProcessEventLog::new();

    // Tick 0: baseline
    let t0 = vec![
        make_record(
            100,
            Some(1_000),
            4,
            "alpha.exe",
            r"C:\Apps\alpha.exe",
            30,
            50,
            2.0,
        ),
        make_record(
            200,
            Some(1_000),
            4,
            "beta.exe",
            r"C:\Apps\beta.exe",
            20,
            40,
            1.0,
        ),
        make_record(
            300,
            Some(1_000),
            4,
            "reused.exe",
            r"C:\Apps\old.exe",
            15,
            25,
            0.5,
        ),
    ];
    log.ingest_diff(&diff_rows(&[], &t0), &BTreeMap::new(), 10_000);

    // Tick 1:
    // - alpha.exe topology changes (PPID 4 -> 1000, image path changed)
    // - beta.exe exits (must preserve last observed PWS=20MB, WS=40MB, CPU=1.0%)
    // - PID 300 reused same-tick (old.exe 300:1000 -> new.exe 300:2000)
    // - gamma.exe appears (PID 400)
    let t1 = vec![
        make_record(
            100,
            Some(1_000),
            1_000,
            "alpha.exe",
            r"C:\Apps\v2\alpha.exe",
            30,
            50,
            2.0,
        ),
        make_record(
            300,
            Some(2_000),
            4,
            "new_reused.exe",
            r"C:\Apps\new.exe",
            60,
            90,
            4.0,
        ),
        make_record(
            400,
            Some(2_000),
            100,
            "gamma.exe",
            r"C:\Apps\gamma.exe",
            10,
            18,
            0.2,
        ),
    ];
    let diff1 = diff_rows(&t0, &t1);
    let recorded1 = log.ingest_diff(&diff1, &to_map(&t0), 11_000);
    assert_eq!(
        recorded1, 4,
        "expected reuse + appeared + exited + topology"
    );

    // Verify same-tick PID reuse event retains both lifetimes.
    let reuse_ev = log
        .events()
        .iter()
        .find(|e| e.flags.pid_reused)
        .expect("same-tick PID reuse event");
    assert!(reuse_ev.flags.appeared && reuse_ev.flags.exited && reuse_ev.flags.topology_changed);
    assert_eq!(reuse_ev.key.id(), "300:2000");
    assert_eq!(reuse_ev.previous_key.unwrap().id(), "300:1000");
    assert_eq!(reuse_ev.previous_name.as_deref(), Some("reused.exe"));
    assert_eq!(
        reuse_ev
            .previous_record
            .as_ref()
            .unwrap()
            .private_working_set_bytes,
        Field::Available(15 * 1_048_576)
    );
    assert_eq!(
        reuse_ev.last_record.private_working_set_bytes,
        Field::Available(60 * 1_048_576)
    );

    // Verify exited beta.exe retains last observed metrics (never zeroed!).
    let exit_ev = log
        .events()
        .iter()
        .find(|e| e.name == "beta.exe" && e.flags.exited)
        .expect("beta exit event");
    assert_eq!(exit_ev.observed_at_ms, 11_000);
    assert_eq!(
        exit_ev.last_record.private_working_set_bytes,
        Field::Available(20 * 1_048_576)
    );
    assert_eq!(
        exit_ev.last_record.working_set_bytes,
        Field::Available(40 * 1_048_576)
    );
    assert_eq!(exit_ev.last_record.cpu_percent, Field::Available(1.0));

    // Verify topology change note reports actual deltas.
    let topo_ev = log
        .events()
        .iter()
        .find(|e| e.name == "alpha.exe" && e.flags.topology_changed && !e.flags.pid_reused)
        .expect("alpha topology event");
    assert!(topo_ev.summary_note.contains("PPID 4"));
    assert!(topo_ev.summary_note.contains("1000"));
    assert!(topo_ev.summary_note.contains("image path updated"));
    assert_eq!(topo_ev.previous_record.as_ref().unwrap().ppid, 4);

    // Tick 2: cross-tick PID reuse — PID 200 (beta.exe 200:1000 exited at tick 1) comes back as 200:3000.
    let mut t2 = t1.clone();
    t2.push(make_record(
        200,
        Some(3_000),
        4,
        "beta_reborn.exe",
        r"C:\Apps\beta2.exe",
        5,
        9,
        0.1,
    ));
    let recorded2 = log.ingest_diff(&diff_rows(&t1, &t2), &to_map(&t1), 12_000);
    assert_eq!(recorded2, 1);
    let cross_ev = log.events().back().expect("cross-tick reuse event");
    assert!(cross_ev.flags.appeared && cross_ev.flags.pid_reused && !cross_ev.flags.exited);
    assert_eq!(cross_ev.key.id(), "200:3000");
    assert_eq!(cross_ev.previous_key.unwrap().id(), "200:1000");
    assert_eq!(cross_ev.previous_name.as_deref(), Some("beta.exe"));
    assert!(cross_ev.summary_note.contains("reused after exit"));
}

#[test]
fn history_log_unverified_key_splits_without_fake_pid_reuse() {
    let mut log = ProcessEventLog::new();
    let t0 = vec![make_record(
        777,
        None,
        4,
        "mystery_a.exe",
        r"C:\Apps\a.exe",
        10,
        20,
        0.5,
    )];
    log.ingest_diff(&diff_rows(&[], &t0), &BTreeMap::new(), 1_000);

    let t1 = vec![make_record(
        777,
        None,
        4,
        "mystery_b.exe",
        r"C:\Apps\b.exe",
        12,
        22,
        0.7,
    )];
    let diff = diff_rows(&t0, &t1);
    assert_eq!(diff.removed.len(), 1);
    assert_eq!(diff.added.len(), 1);

    let recorded = log.ingest_diff(&diff, &to_map(&t0), 2_000);
    assert_eq!(
        recorded, 2,
        "unverified keys must stay split, not paired as PID reuse"
    );
    for ev in log.events() {
        assert!(
            !ev.flags.pid_reused,
            "must never fabricate pid_reused for unverified keys"
        );
        assert!(!ev.identity_verified);
        assert!(ev.summary_note.contains("unverified"));
    }

    // Defensive fallback when prev_records is missing a removed row.
    let missing_diff = SnapshotDiff {
        removed: vec![RemovedRow {
            id: "888:unknown".to_string(),
            key: ProcessKey {
                pid: 888,
                creation_time_ms: None,
            },
            name: "ghost.exe".to_string(),
        }],
        ..Default::default()
    };
    log.ingest_diff(&missing_diff, &BTreeMap::new(), 3_000);
    let ghost = log.events().back().expect("ghost exit");
    assert_eq!(
        ghost.last_record.private_working_set_bytes,
        Field::Unavailable(UnavailableReason::ProcessExited)
    );
    assert_eq!(
        ghost.last_record.working_set_bytes,
        Field::Unavailable(UnavailableReason::ProcessExited)
    );
}

#[test]
fn history_log_high_churn_overflow_caps_at_1000_and_tracks_dropped_count() {
    let mut log = ProcessEventLog::new();
    // Baseline tick
    log.ingest_diff(&SnapshotDiff::default(), &BTreeMap::new(), 1_000);

    let total_churn = 2_600usize;
    let mut prev_map = BTreeMap::new();
    for i in 0..total_churn {
        let pid = 10_000 + i as u32;
        let rec = make_record(
            pid,
            Some(5_000 + i as i64),
            4,
            &format!("churn_{i}.exe"),
            r"C:\Temp\churn.exe",
            1,
            2,
            0.1,
        );
        let diff = SnapshotDiff {
            added: vec![rec.clone()],
            ..Default::default()
        };
        log.ingest_diff(&diff, &prev_map, 2_000 + i as i64);
        prev_map.insert(rec.key.id(), rec);
    }

    assert_eq!(log.len(), MAX_HISTORY_EVENTS);
    assert_eq!(log.total_recorded(), total_churn as u64);
    assert_eq!(
        log.dropped_count(),
        (total_churn - MAX_HISTORY_EVENTS) as u64
    );
    // Oldest retained event must be churn_1600.exe, newest churn_2599.exe.
    assert_eq!(log.events().front().unwrap().name, "churn_1600.exe");
    assert_eq!(log.events().back().unwrap().name, "churn_2599.exe");
}

#[test]
fn history_log_clear_and_session_reset_behave_cleanly() {
    let mut log = ProcessEventLog::new();
    let t0 = vec![make_record(
        100,
        Some(1_000),
        4,
        "base.exe",
        r"C:\base.exe",
        5,
        10,
        0.1,
    )];
    log.ingest_diff(&diff_rows(&[], &t0), &BTreeMap::new(), 10_000);

    let mut t1 = t0.clone();
    t1.push(make_record(
        200,
        Some(2_000),
        4,
        "spawned.exe",
        r"C:\spawned.exe",
        5,
        10,
        0.1,
    ));
    log.ingest_diff(&diff_rows(&t0, &t1), &to_map(&t0), 11_000);
    assert_eq!(log.len(), 1);
    let seq_before_clear = log.events().back().unwrap().seq;

    // Clear preserves baseline_initialized so running processes do not re-flood.
    log.clear(Some(12_000));
    assert!(log.is_empty());
    assert_eq!(log.total_recorded(), 0);
    assert_eq!(log.dropped_count(), 0);
    assert!(log.is_baseline_initialized());
    assert_eq!(log.session_started_at_ms(), Some(12_000));

    // Next unchanged tick records 0 events.
    assert_eq!(
        log.ingest_diff(&diff_rows(&t1, &t1), &to_map(&t1), 13_000),
        0
    );
    assert!(log.is_empty());

    // New event gets a strictly higher monotonic seq than pre-clear events.
    let mut t2 = t1.clone();
    t2.push(make_record(
        300,
        Some(3_000),
        4,
        "after_clear.exe",
        r"C:\after.exe",
        5,
        10,
        0.1,
    ));
    assert_eq!(
        log.ingest_diff(&diff_rows(&t1, &t2), &to_map(&t1), 14_000),
        1
    );
    assert!(log.events().back().unwrap().seq > seq_before_clear);

    // Full session reset re-arms baseline suppression.
    log.reset_session();
    assert!(!log.is_baseline_initialized());
    assert_eq!(log.session_started_at_ms(), None);
    assert!(log.is_empty());
    assert_eq!(
        log.ingest_diff(&diff_rows(&[], &t2), &BTreeMap::new(), 20_000),
        0,
        "after reset_session, next tick acts as fresh baseline"
    );
    assert!(log.is_baseline_initialized());
    assert_eq!(log.session_started_at_ms(), Some(20_000));
}

#[test]
fn history_filter_masks_sensitive_paths_in_search_and_matches_simultaneous_flags() {
    let mut log = ProcessEventLog::new();
    let t0 = vec![make_record(
        500,
        Some(1_000),
        4,
        "old.exe",
        r"C:\Users\AliceHidden\old.exe",
        10,
        20,
        0.5,
    )];
    log.ingest_diff(&diff_rows(&[], &t0), &BTreeMap::new(), 1_000);

    let t1 = vec![make_record(
        500,
        Some(2_000),
        4,
        "new.exe",
        r"C:\Users\AliceHidden\new.exe",
        10,
        20,
        0.5,
    )];
    log.ingest_diff(&diff_rows(&t0, &t1), &to_map(&t0), 2_000);

    let all_ev: Vec<_> = log.events().iter().rev().collect();
    assert_eq!(all_ev.len(), 1);

    // Simultaneous flags match every applicable filter chip.
    for filt in HistoryFilter::ALL {
        let hits = filter_history_events(all_ev.iter().copied(), "", *filt, true);
        assert_eq!(hits.len(), 1, "expected event to match {filt:?}");
    }

    // Search must NOT leak hidden username when hide_sensitive=true.
    let hidden_hits = filter_history_events(
        all_ev.iter().copied(),
        "alicehidden",
        HistoryFilter::All,
        true,
    );
    assert!(
        hidden_hits.is_empty(),
        "hidden username must not match search"
    );

    // When hide_sensitive=false, full path is searchable.
    let visible_hits = filter_history_events(
        all_ev.iter().copied(),
        "alicehidden",
        HistoryFilter::All,
        false,
    );
    assert_eq!(visible_hits.len(), 1);

    // Searching previous_name finds the PID-reuse event.
    let prev_hits =
        filter_history_events(all_ev.iter().copied(), "old.exe", HistoryFilter::All, true);
    assert_eq!(prev_hits.len(), 1);
}
