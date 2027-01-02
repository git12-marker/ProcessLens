//! Focused regression tests for `MetricSeriesStore` (`v0.2.0` Phase 4).

use processlens_core::{
    AccessStatus, Field, MAX_EXITED_SERIES, MAX_LIVE_SERIES, MemorySeriesBasis, MetricSeriesStore,
    ProcessKey, ProcessMetricSeries, ProcessRecord, SPARKLINE_WINDOW, UnavailableReason,
    format_elapsed_duration,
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
        thread_count: 4,
    }
}

#[test]
fn metric_series_records_unchanged_samples_and_caps_at_60_window() {
    let mut store = MetricSeriesStore::new();
    let rec = make_record(
        100,
        Some(1_000),
        4,
        "steady.exe",
        Field::Available(1.5),
        Field::Available(24 * 1_048_576),
        Field::Available(48 * 1_048_576),
    );

    // 75 identical ticks (all below any diff deadband).
    for i in 0..75_i64 {
        store.record_snapshot(std::slice::from_ref(&rec), 10_000 + i * 1_000, &[]);
    }

    let series = store.get("100:1000").expect("steady series");
    assert_eq!(series.sample_count(), SPARKLINE_WINDOW);
    assert!(!series.is_collecting());
    // Oldest 15 ticks (10_000..=24_000) dropped -> front is tick 15 (25_000), back is tick 74 (84_000).
    assert_eq!(series.samples().front().unwrap().observed_at_ms, 25_000);
    assert_eq!(series.samples().back().unwrap().observed_at_ms, 84_000);
    assert_eq!(series.elapsed_ms(), 59_000);
    assert_eq!(series.current_cpu(), Some(1.5));
    assert_eq!(series.peak_cpu(), Some(1.5));

    assert_eq!(format_elapsed_duration(0), "0 s");
    assert_eq!(format_elapsed_duration(450), "<1 s");
    assert_eq!(format_elapsed_duration(42_000), "42 s");
    assert_eq!(format_elapsed_duration(135_000), "2m 15s");
    assert_eq!(format_elapsed_duration(3_720_000), "1h 02m");
}

#[test]
fn metric_series_bounds_live_at_1024_protects_selected_and_avoids_thrashing() {
    let mut store = MetricSeriesStore::new();
    let mut rows: Vec<ProcessRecord> = (0..1_200_u32)
        .map(|i| {
            make_record(
                1_000 + i,
                Some(1_000),
                4,
                "proc.exe",
                Field::Available(0.5),
                Field::Available(10 * 1_048_576),
                Field::Available(20 * 1_048_576),
            )
        })
        .collect();

    let protected_id = rows[1_199].key.id(); // Latecomer past the 1,024 cap!
    for tick in 0..3_i64 {
        store.record_snapshot(&rows, 5_000 + tick * 1_000, &[protected_id.as_str()]);
    }

    assert_eq!(store.live_len(), MAX_LIVE_SERIES);
    assert!(store.live_overflow_skipped() > 0);
    assert_eq!(store.live_evicted_for_protected(), 1);

    // Protected latecomer was admitted and received all 3 samples.
    let prot = store
        .get_live(&protected_id)
        .expect("protected live series");
    assert_eq!(prot.sample_count(), 3);

    // Already-tracked processes keep receiving samples without thrashing.
    let first_tracked = store.get_live(&rows[1].key.id()).expect("tracked series");
    assert_eq!(first_tracked.sample_count(), 3);

    // When some live processes exit, previously skipped newcomers can enter naturally.
    rows.truncate(1_000);
    store.record_snapshot(&rows, 8_000, &[]);
    assert_eq!(store.live_len(), 1_000);
}

#[test]
fn metric_series_high_churn_caps_exited_at_128_and_protects_pinned_selection() {
    let mut store = MetricSeriesStore::new();

    // First process starts, gets 2 samples, then exits early and stays pinned/protected.
    let pinned = make_record(
        9_001,
        Some(1_000),
        4,
        "pinned_exit.exe",
        Field::Available(3.2),
        Field::Available(15 * 1_048_576),
        Field::Available(30 * 1_048_576),
    );
    let pinned_id = pinned.key.id();
    store.record_snapshot(std::slice::from_ref(&pinned), 1_000, &[pinned_id.as_str()]);
    store.record_snapshot(&[pinned], 2_000, &[pinned_id.as_str()]);
    store.record_snapshot(&[], 3_000, &[pinned_id.as_str()]);

    // Churn 250 more processes through live -> exited.
    for i in 0..250_u32 {
        let rec = make_record(
            20_000 + i,
            Some(5_000 + i as i64),
            4,
            "churn.exe",
            Field::Available(0.1),
            Field::Available(1_048_576),
            Field::Available(2_097_152),
        );
        let ts = 4_000 + i as i64 * 100;
        store.record_snapshot(&[rec], ts, &[pinned_id.as_str()]);
        store.record_snapshot(&[], ts + 50, &[pinned_id.as_str()]);
    }

    assert_eq!(store.exited_len(), MAX_EXITED_SERIES);
    assert!(store.exited_evicted_count() >= 123);

    let retained = store
        .get_exited(&pinned_id)
        .expect("protected exited series must survive FIFO eviction");
    assert_eq!(retained.sample_count(), 2);
    assert_eq!(retained.exited_at_ms, Some(3_000));
    assert_eq!(retained.peak_cpu(), Some(3.2));
}

#[test]
fn metric_series_separates_distinct_lifetimes_for_pid_reuse_and_unverified_keys() {
    let mut store = MetricSeriesStore::new();

    // Verified PID reuse: 500:1000 -> 500:2000
    let old_v = make_record(
        500,
        Some(1_000),
        4,
        "old.exe",
        Field::Available(4.0),
        Field::Available(10 * 1_048_576),
        Field::Available(20 * 1_048_576),
    );
    let new_v = make_record(
        500,
        Some(2_000),
        4,
        "new.exe",
        Field::Available(8.0),
        Field::Available(50 * 1_048_576),
        Field::Available(80 * 1_048_576),
    );
    store.record_snapshot(&[old_v], 1_000, &[]);
    store.record_snapshot(&[new_v], 2_000, &[]);

    let archived = store.get_exited("500:1000").expect("old lifetime archived");
    assert_eq!(archived.sample_count(), 1);
    assert_eq!(archived.name, "old.exe");
    assert_eq!(archived.exited_at_ms, Some(2_000));

    let fresh = store.get_live("500:2000").expect("new lifetime fresh");
    assert_eq!(fresh.sample_count(), 1);
    assert_eq!(fresh.name, "new.exe");
    assert_eq!(fresh.current_cpu(), Some(8.0));

    // Unverified key (777:unknown) changing name resets series instead of splicing.
    let unk_a = make_record(
        777,
        None,
        4,
        "mystery_a.exe",
        Field::Available(1.0),
        Field::Available(5 * 1_048_576),
        Field::Available(10 * 1_048_576),
    );
    let unk_b = make_record(
        777,
        None,
        4,
        "mystery_b.exe",
        Field::Available(9.0),
        Field::Available(25 * 1_048_576),
        Field::Available(40 * 1_048_576),
    );
    store.record_snapshot(&[unk_a], 3_000, &[]);
    store.record_snapshot(&[unk_b], 4_000, &[]);

    let live_unk = store
        .get_live("777:unknown")
        .expect("fresh unverified series");
    assert_eq!(live_unk.sample_count(), 1);
    assert_eq!(live_unk.name, "mystery_b.exe");
    assert!(
        store.get_exited("500:2000").is_some(),
        "new verified lifetime archived once absent from tick 3"
    );
    assert_eq!(
        store.exited_len(),
        3,
        "500:1000, 500:2000, and previous unverified lifetime archived"
    );
}

#[test]
fn metric_series_handles_missing_metrics_and_explicit_pws_vs_ws_basis() {
    let mut store = MetricSeriesStore::new();

    // Series A has PWS on tick 1, loses PWS on tick 2 (while WS is available), regains PWS on tick 3.
    // It MUST stay on PrivateWorkingSet basis and record a gap (`None`) on tick 2 — never mixing WS!
    store.record_snapshot(
        &[make_record(
            10,
            Some(1_000),
            4,
            "mixed.exe",
            Field::Available(f32::NAN),
            Field::Available(10 * 1_048_576),
            Field::Available(90 * 1_048_576),
        )],
        1_000,
        &[],
    );
    store.record_snapshot(
        &[make_record(
            10,
            Some(1_000),
            4,
            "mixed.exe",
            Field::Unavailable(UnavailableReason::AccessDenied),
            Field::Unavailable(UnavailableReason::AccessDenied),
            Field::Available(95 * 1_048_576),
        )],
        2_000,
        &[],
    );
    store.record_snapshot(
        &[make_record(
            10,
            Some(1_000),
            4,
            "mixed.exe",
            Field::Available(2.5),
            Field::Available(14 * 1_048_576),
            Field::Available(100 * 1_048_576),
        )],
        3_000,
        &[],
    );

    let s = store.get("10:1000").expect("mixed series");
    assert_eq!(s.memory_basis(), MemorySeriesBasis::PrivateWorkingSet);
    assert_eq!(
        s.valid_cpu_count(),
        1,
        "NaN and Unavailable must become gaps"
    );
    assert_eq!(
        s.valid_memory_count(MemorySeriesBasis::PrivateWorkingSet),
        2,
        "tick 2 must remain a gap instead of mixing Working Set"
    );
    assert_eq!(
        ProcessMetricSeries::memory_value_for(
            &s.samples()[1],
            MemorySeriesBasis::PrivateWorkingSet
        ),
        None
    );
    assert_eq!(
        s.peak_memory(MemorySeriesBasis::PrivateWorkingSet),
        Some(14 * 1_048_576)
    );

    // Series B has zero PWS across all ticks and valid WS -> selects WorkingSet explicitly.
    for (ts, ws_mb) in [(1_000, 30), (2_000, 42)] {
        store.record_snapshot(
            &[make_record(
                20,
                Some(2_000),
                4,
                "ws_only.exe",
                Field::Unavailable(UnavailableReason::AwaitingNextSample),
                Field::Unavailable(UnavailableReason::NotSupportedOnThisSystem),
                Field::Available(ws_mb * 1_048_576),
            )],
            ts,
            &[],
        );
    }
    let ws = store.get("20:2000").expect("ws-only series");
    assert_eq!(ws.memory_basis(), MemorySeriesBasis::WorkingSet);
    assert!(ws.cpu_awaiting_next_sample);
    assert_eq!(
        ws.peak_memory(MemorySeriesBasis::WorkingSet),
        Some(42 * 1_048_576)
    );
}

#[test]
fn metric_series_preserves_samples_and_actual_elapsed_time_across_interval_changes() {
    let mut store = MetricSeriesStore::new();
    let rec = make_record(
        300,
        Some(1_000),
        4,
        "interval.exe",
        Field::Available(1.2),
        Field::Available(20 * 1_048_576),
        Field::Available(40 * 1_048_576),
    );

    // 500ms cadence -> 5_000ms cadence -> 30s pause gap
    let timestamps = [0_i64, 500, 1_000, 6_000, 11_000, 41_000];
    for ts in timestamps {
        store.record_snapshot(std::slice::from_ref(&rec), ts, &[]);
    }

    let s = store.get("300:1000").expect("interval series");
    assert_eq!(s.sample_count(), timestamps.len());
    assert_eq!(s.elapsed_ms(), 41_000);
    assert_eq!(format_elapsed_duration(s.elapsed_ms()), "41 s");
}
