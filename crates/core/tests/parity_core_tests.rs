use processlens_core::{
    AppSettings, DensitySetting, ElevationLevel, InferenceReason, MAX_ANCESTOR_DEPTH,
    MAX_REFRESH_INTERVAL_MS, MIN_ANCESTOR_DEPTH, MIN_REFRESH_INTERVAL_MS, RelationState,
    SensitiveKind, SettingsError, SignatureStatus, ThemeSetting, UnavailableReason,
    elevation_label, format_base_address, format_bytes, format_cpu, inference_label,
    mask_sensitive, signature_status_label, state_label, unavailable_text,
};

const SETTINGS_V012_FIXTURE: &str = include_str!("fixtures/settings_v012.json");

#[test]
fn settings_v012_fixture_round_trip() {
    let parsed: AppSettings =
        serde_json::from_str(SETTINGS_V012_FIXTURE).expect("fixture should deserialize");
    assert_eq!(parsed, AppSettings::default());
    assert_eq!(parsed.theme, ThemeSetting::Dark);
    assert_eq!(parsed.density, DensitySetting::Compact);
    assert!(!parsed.reduce_motion);
    assert_eq!(parsed.refresh_interval_ms, Some(1_000));
    assert!(!parsed.start_paused);
    assert_eq!(parsed.ancestor_depth, 5);
    assert!(parsed.show_exited_children);
    assert!(!parsed.hide_sensitive_values);
    assert_eq!(parsed.validate(), Ok(()));

    let expected_json: serde_json::Value =
        serde_json::from_str(SETTINGS_V012_FIXTURE).expect("fixture is valid json");
    let reserialized = serde_json::to_value(&parsed).expect("settings should serialize");
    assert_eq!(reserialized, expected_json);
}

#[test]
fn settings_custom_interval_and_unknown_keys() {
    let json = r#"{
        "theme": "system",
        "density": "comfortable",
        "reduceMotion": true,
        "refreshIntervalMs": 10000,
        "startPaused": true,
        "ancestorDepth": 8,
        "hideSensitiveValues": true,
        "futureFlag": true
    }"#;

    let parsed: AppSettings = serde_json::from_str(json).expect("should ignore unknown keys");
    assert_eq!(parsed.theme, ThemeSetting::System);
    assert_eq!(parsed.density, DensitySetting::Comfortable);
    assert!(parsed.reduce_motion);
    assert_eq!(parsed.refresh_interval_ms, Some(10_000));
    assert!(parsed.start_paused);
    assert_eq!(parsed.ancestor_depth, 8);
    assert!(parsed.show_exited_children);
    assert!(parsed.hide_sensitive_values);
    assert_eq!(parsed.validate(), Ok(()));
}

#[test]
fn settings_validation_rejects_out_of_bounds() {
    let too_fast = AppSettings {
        refresh_interval_ms: Some(100),
        ..AppSettings::default()
    };
    assert_eq!(
        too_fast.validate(),
        Err(SettingsError::InvalidInterval(100))
    );

    let too_slow = AppSettings {
        refresh_interval_ms: Some(999_999),
        ..AppSettings::default()
    };
    assert_eq!(
        too_slow.validate(),
        Err(SettingsError::InvalidInterval(999_999))
    );

    let depth_too_low = AppSettings {
        ancestor_depth: 1,
        ..AppSettings::default()
    };
    assert_eq!(
        depth_too_low.validate(),
        Err(SettingsError::InvalidAncestorDepth(1))
    );

    let depth_too_high = AppSettings {
        ancestor_depth: 50,
        ..AppSettings::default()
    };
    assert_eq!(
        depth_too_high.validate(),
        Err(SettingsError::InvalidAncestorDepth(50))
    );

    let paused = AppSettings {
        refresh_interval_ms: None,
        ..AppSettings::default()
    };
    assert_eq!(paused.validate(), Ok(()));

    for ms in [MIN_REFRESH_INTERVAL_MS, MAX_REFRESH_INTERVAL_MS] {
        let valid = AppSettings {
            refresh_interval_ms: Some(ms),
            ..AppSettings::default()
        };
        assert_eq!(valid.validate(), Ok(()));
    }

    for depth in MIN_ANCESTOR_DEPTH..=MAX_ANCESTOR_DEPTH {
        let valid = AppSettings {
            ancestor_depth: depth,
            ..AppSettings::default()
        };
        assert_eq!(valid.validate(), Ok(()));
    }
}

#[test]
fn mask_sensitive_matches_v012() {
    assert_eq!(
        mask_sensitive("CORP\\alice", SensitiveKind::User, true),
        "[hidden user]"
    );
    assert_eq!(
        mask_sensitive("C:\\Users\\Alice\\app.exe", SensitiveKind::Path, true),
        "…\\app.exe"
    );
    assert_eq!(mask_sensitive("/a/b/c", SensitiveKind::Path, true), "…\\c");
    assert_eq!(
        mask_sensitive("app.exe --token=secret", SensitiveKind::Command, true),
        "[hidden — Hide sensitive values is on]"
    );
    assert_eq!(mask_sensitive("", SensitiveKind::User, true), "");
    assert_eq!(mask_sensitive("", SensitiveKind::Path, true), "");
    assert_eq!(mask_sensitive("", SensitiveKind::Command, true), "");
    assert_eq!(
        mask_sensitive("C:\\Users\\Alice\\app.exe", SensitiveKind::Path, false),
        "C:\\Users\\Alice\\app.exe"
    );
    assert_eq!(
        mask_sensitive("app.exe --token=secret", SensitiveKind::Command, false),
        "app.exe --token=secret"
    );
    assert_eq!(
        mask_sensitive("CORP\\alice", SensitiveKind::User, false),
        "CORP\\alice"
    );
}

#[test]
fn format_helpers_match_ui_types_ts() {
    assert_eq!(format_bytes(None), "—");
    assert_eq!(format_bytes(Some(512)), "512 B");
    assert_eq!(format_bytes(Some(2_048)), "2 KB");
    assert_eq!(format_bytes(Some(50 * 1024 * 1024)), "50.0 MB");
    assert_eq!(format_bytes(Some(200 * 1024 * 1024)), "200 MB");
    assert_eq!(format_bytes(Some(2 * 1024 * 1024 * 1024)), "2.00 GB");

    assert_eq!(format_cpu(None), "—");
    assert_eq!(format_cpu(Some(0.04)), "0.0%");
    assert_eq!(format_cpu(Some(12.34)), "12.3%");
    assert_eq!(format_cpu(Some(140.0)), "100%");
    assert_eq!(format_cpu(Some(-1.0)), "—");
    assert_eq!(format_cpu(Some(f32::NAN)), "—");
    assert_eq!(format_cpu(Some(f32::INFINITY)), "—");

    assert_eq!(format_base_address(0x1400), "0x000000001400");

    assert_eq!(
        unavailable_text(&UnavailableReason::AccessDenied),
        "Not visible — access denied"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::ProtectedProcess),
        "Not visible — protected process"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::ProcessExited),
        "Process exited"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::RequiresAdmin),
        "Requires administrator"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::AwaitingNextSample),
        "Awaiting next sample"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::NotCollectedInThisVersion),
        "Not collected in this version"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::NotSupportedOnThisSystem),
        "Not supported on this system"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::MonitoringDisabled),
        "Monitoring paused"
    );
    assert_eq!(unavailable_text(&UnavailableReason::Timeout), "Timed out");
    assert_eq!(
        unavailable_text(&UnavailableReason::ChainNotCached),
        "Certificate chain not cached offline"
    );
    assert_eq!(
        unavailable_text(&UnavailableReason::OsError(5)),
        "Not visible — OS error (5)"
    );

    assert_eq!(
        inference_label(InferenceReason::ParentExited),
        "parent exited"
    );
    assert_eq!(
        inference_label(InferenceReason::PidReused),
        "PID was reused"
    );
    assert_eq!(
        inference_label(InferenceReason::TimestampsTooClose),
        "timestamps too close"
    );
    assert_eq!(
        inference_label(InferenceReason::TimestampsUnavailable),
        "start times unavailable"
    );
    assert_eq!(
        inference_label(InferenceReason::CycleDetected),
        "cycle detected"
    );
    assert_eq!(
        inference_label(InferenceReason::StaleObservation),
        "stale observation"
    );

    assert_eq!(
        state_label(RelationState::ReportedByWindows, None),
        "Reported by Windows"
    );
    assert_eq!(
        state_label(
            RelationState::Inferred,
            Some(InferenceReason::TimestampsUnavailable)
        ),
        "Inferred — start times unavailable"
    );
    assert_eq!(state_label(RelationState::Inferred, None), "Inferred");
    assert_eq!(state_label(RelationState::Unavailable, None), "Not visible");

    assert_eq!(elevation_label(ElevationLevel::Limited), "Limited");
    assert_eq!(elevation_label(ElevationLevel::Standard), "Standard");
    assert_eq!(
        elevation_label(ElevationLevel::Elevated),
        "Elevated (admin)"
    );
    assert_eq!(elevation_label(ElevationLevel::System), "System");
    assert_eq!(elevation_label(ElevationLevel::Unknown), "Unknown");

    assert_eq!(
        signature_status_label(SignatureStatus::EmbeddedVerified),
        "Signed (embedded)"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::NoEmbeddedSignature),
        "No embedded signature"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::UntrustedChain),
        "Untrusted certificate chain"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::Invalid),
        "Signature invalid"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::ChainNotCached),
        "Could not verify offline"
    );
    assert_eq!(
        signature_status_label(SignatureStatus::Unavailable),
        "Not visible — file unreadable"
    );
}
