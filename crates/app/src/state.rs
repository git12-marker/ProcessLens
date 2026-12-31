use std::path::PathBuf;
use std::sync::{Arc, Condvar, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use processlens_core::{
    Capabilities, ProcessRecord, SnapshotDiff, SystemInspector, TimestampMs, diff_rows,
};
use processlens_windows::WindowsInspector;
use tauri::ipc::Channel;

use crate::dto::{MonitoringDto, SCHEMA_VERSION, SettingsDto, SnapshotDto, TickDiffDto};
use crate::roadmap_service::RoadmapService;
use crate::settings;

fn now_unix_ms() -> TimestampMs {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

pub struct SharedState {
    pub seq: u64,
    pub rows: Arc<Vec<ProcessRecord>>,
    pub sampled_at_ms: TimestampMs,
    pub monitoring_started_at_ms: TimestampMs,
    pub last_error: Option<String>,
}

#[derive(Debug)]
pub struct ChannelSlot<T> {
    generation: u64,
    channel: Option<T>,
}

impl<T> Default for ChannelSlot<T> {
    fn default() -> Self {
        Self {
            generation: 0,
            channel: None,
        }
    }
}

impl<T: Clone> ChannelSlot<T> {
    pub fn replace(&mut self, channel: T) -> u64 {
        self.generation = self.generation.wrapping_add(1);
        self.channel = Some(channel);
        self.generation
    }

    pub fn clear(&mut self) {
        self.generation = self.generation.wrapping_add(1);
        self.channel = None;
    }

    pub fn current(&self) -> Option<(u64, T)> {
        self.channel
            .as_ref()
            .map(|ch| (self.generation, ch.clone()))
    }

    pub fn clear_if_generation(&mut self, expected_generation: u64) -> bool {
        if self.generation == expected_generation && self.channel.is_some() {
            self.channel = None;
            true
        } else {
            false
        }
    }
}

pub struct ControlState {
    pub interval_ms: Option<u32>,
    pub paused: bool,
    pub stop: bool,
    pub channel: ChannelSlot<Channel<TickDiffDto>>,
}

pub struct AppState {
    pub inspector: Arc<WindowsInspector>,
    pub shared: Arc<Mutex<SharedState>>,
    pub control: Arc<(Mutex<ControlState>, Condvar)>,
    pub roadmap_service: Arc<Mutex<RoadmapService>>,
    pub settings_path: PathBuf,
    pub settings: Mutex<SettingsDto>,
    pub capabilities: Capabilities,
    sampler_handle: Mutex<Option<JoinHandle<()>>>,
}

impl AppState {
    pub fn new(settings_path: PathBuf) -> Self {
        let loaded_settings = settings::load_from_path(&settings_path);
        let inspector = Arc::new(WindowsInspector::new());
        let capabilities = inspector.capabilities();
        let started_at_ms = now_unix_ms();

        // Take one immediate baseline sample so initial get_snapshot is populated right away.
        let (initial_rows, initial_error) = match inspector.sample_processes() {
            Ok(rows) => (rows, None),
            Err(err) => (Vec::new(), Some(err)),
        };

        let shared = Arc::new(Mutex::new(SharedState {
            seq: 1,
            rows: Arc::new(initial_rows),
            sampled_at_ms: started_at_ms,
            monitoring_started_at_ms: started_at_ms,
            last_error: initial_error,
        }));

        let initial_paused =
            loaded_settings.start_paused || loaded_settings.refresh_interval_ms.is_none();
        let control = Arc::new((
            Mutex::new(ControlState {
                interval_ms: loaded_settings.refresh_interval_ms,
                paused: initial_paused,
                stop: false,
                channel: ChannelSlot::default(),
            }),
            Condvar::new(),
        ));

        Self {
            inspector,
            shared,
            control,
            roadmap_service: Arc::new(Mutex::new(RoadmapService::default())),
            settings_path,
            settings: Mutex::new(loaded_settings),
            capabilities,
            sampler_handle: Mutex::new(None),
        }
    }

    pub fn monitoring_dto(&self) -> MonitoringDto {
        let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let (lock, _) = &*self.control;
        let ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
        MonitoringDto {
            interval_ms: ctrl.interval_ms,
            paused: ctrl.paused,
            last_sampled_at_ms: Some(shared.sampled_at_ms),
        }
    }

    pub fn snapshot_dto(&self) -> SnapshotDto {
        let shared = self.shared.lock().unwrap_or_else(|e| e.into_inner());
        let monitoring = {
            let (lock, _) = &*self.control;
            let ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
            MonitoringDto {
                interval_ms: ctrl.interval_ms,
                paused: ctrl.paused,
                last_sampled_at_ms: Some(shared.sampled_at_ms),
            }
        };
        SnapshotDto {
            schema_version: SCHEMA_VERSION,
            seq: shared.seq,
            sampled_at_ms: shared.sampled_at_ms,
            monitoring_started_at_ms: shared.monitoring_started_at_ms,
            rows: (*shared.rows).clone(),
            capabilities: self.capabilities.clone(),
            monitoring,
            last_error: shared.last_error.clone(),
        }
    }

    #[cfg(test)]
    pub fn sample_now(&self) -> Result<SnapshotDto, crate::dto::ApiError> {
        let sampled_at_ms = now_unix_ms();
        match self.inspector.sample_processes() {
            Ok(next_rows) => {
                let mut st = self.shared.lock().unwrap_or_else(|e| e.into_inner());
                st.rows = Arc::new(next_rows);
                st.seq += 1;
                st.sampled_at_ms = sampled_at_ms;
                st.last_error = None;
                drop(st);
                Ok(self.snapshot_dto())
            }
            Err(err_msg) => {
                let mut st = self.shared.lock().unwrap_or_else(|e| e.into_inner());
                st.last_error = Some(err_msg.clone());
                Err(crate::dto::ApiError::new("sample_failed", err_msg))
            }
        }
    }

    pub fn start_sampler(&self) {
        let mut slot = self
            .sampler_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner());
        if slot.is_some() {
            return;
        }
        let inspector = Arc::clone(&self.inspector);
        let shared = Arc::clone(&self.shared);
        let control = Arc::clone(&self.control);

        let handle = thread::Builder::new()
            .name("processlens-sampler".to_string())
            .spawn(move || sampler_loop(inspector, shared, control))
            .expect("failed to spawn sampler thread");
        *slot = Some(handle);
    }

    pub fn stop_sampler(&self) {
        {
            let (lock, cvar) = &*self.control;
            let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
            ctrl.stop = true;
            ctrl.channel.clear();
            cvar.notify_all();
        }
        if let Some(handle) = self
            .sampler_handle
            .lock()
            .unwrap_or_else(|e| e.into_inner())
            .take()
        {
            let _ = handle.join();
        }
    }
}

fn estimate_diff_bytes(diff: &SnapshotDiff) -> usize {
    // Lightweight O(changed) estimate avoids double JSON serialization on every tick.
    let added = diff.added.len() * 240;
    let removed = diff.removed.len() * 72;
    let topo = diff.topology_changed.len() * 240;
    let metrics = diff.metrics_updated.len() * 112;
    128 + added + removed + topo + metrics
}

fn sampler_loop(
    inspector: Arc<WindowsInspector>,
    shared: Arc<Mutex<SharedState>>,
    control: Arc<(Mutex<ControlState>, Condvar)>,
) {
    let (lock, cvar) = &*control;

    loop {
        {
            let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
            loop {
                if ctrl.stop {
                    return;
                }
                if ctrl.paused || ctrl.interval_ms.is_none() {
                    // Zero OS polling while paused.
                    ctrl = cvar.wait(ctrl).unwrap_or_else(|e| e.into_inner());
                    continue;
                }
                let wait = Duration::from_millis(ctrl.interval_ms.unwrap_or(1_000) as u64);
                let (next_ctrl, timeout) = cvar
                    .wait_timeout(ctrl, wait)
                    .unwrap_or_else(|e| e.into_inner());
                ctrl = next_ctrl;
                if ctrl.stop {
                    return;
                }
                if timeout.timed_out() && !ctrl.paused && ctrl.interval_ms.is_some() {
                    break;
                }
            }
        }

        let sample_start = Instant::now();
        let sampled_at_ms = now_unix_ms();

        match inspector.sample_processes() {
            Ok(next_rows) => {
                let sample_duration_ms = sample_start.elapsed().as_millis() as u64;
                let (seq, diff) = {
                    let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
                    let diff = diff_rows(&st.rows, &next_rows);
                    st.rows = Arc::new(next_rows);
                    st.seq += 1;
                    st.sampled_at_ms = sampled_at_ms;
                    st.last_error = None;
                    (st.seq, diff)
                };

                let channel_opt = {
                    let ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
                    if ctrl.stop {
                        return;
                    }
                    ctrl.channel.current()
                };

                if let Some((channel_gen, channel)) = channel_opt {
                    let payload_bytes = estimate_diff_bytes(&diff);
                    let dto = TickDiffDto {
                        schema_version: SCHEMA_VERSION,
                        seq,
                        sampled_at_ms,
                        payload_bytes,
                        sample_duration_ms,
                        diff,
                    };
                    if channel.send(dto).is_err() {
                        let mut ctrl = lock.lock().unwrap_or_else(|e| e.into_inner());
                        ctrl.channel.clear_if_generation(channel_gen);
                    }
                }
            }
            Err(err_msg) => {
                let mut st = shared.lock().unwrap_or_else(|e| e.into_inner());
                st.last_error = Some(err_msg);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_channel_generation_does_not_clear_newer_subscription() {
        let mut slot: ChannelSlot<u32> = ChannelSlot::default();
        let gen1 = slot.replace(10);
        let gen2 = slot.replace(20);
        assert_ne!(gen1, gen2);

        // Stale send error from gen1 must NOT clear gen2.
        assert!(!slot.clear_if_generation(gen1));
        assert_eq!(slot.current(), Some((gen2, 20)));

        // Current generation error clears it.
        assert!(slot.clear_if_generation(gen2));
        assert_eq!(slot.current(), None);
    }
}
