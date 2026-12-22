use std::collections::{HashMap, VecDeque};

use processlens_core::{
    ProcessKey, ProcessRecord, RoadmapInputs, RoadmapMode, RoadmapModel, RoadmapOptions,
    SystemInspector, TimestampMs, build_roadmap,
};

use crate::dto::ApiError;

pub const ROADMAP_LRU_CAP: usize = 10;

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
struct CacheKey {
    process: ProcessKey,
    ancestor_depth: usize,
    max_children: usize,
}

/// Builds and caches up to 10 semantic `RoadmapModel` instances on demand.
/// Never touches the tick path.
pub struct RoadmapService {
    capacity: usize,
    entries: HashMap<CacheKey, RoadmapModel>,
    order: VecDeque<CacheKey>,
}

impl Default for RoadmapService {
    fn default() -> Self {
        Self::new(ROADMAP_LRU_CAP)
    }
}

impl RoadmapService {
    pub fn new(capacity: usize) -> Self {
        Self {
            capacity: capacity.max(1),
            entries: HashMap::new(),
            order: VecDeque::new(),
        }
    }

    #[cfg(test)]
    fn len(&self) -> usize {
        self.entries.len()
    }

    fn touch(&mut self, key: &CacheKey) {
        if let Some(pos) = self.order.iter().position(|k| k == key) {
            self.order.remove(pos);
        }
        self.order.push_back(key.clone());
    }

    fn insert(&mut self, key: CacheKey, model: RoadmapModel) {
        self.touch(&key);
        self.entries.insert(key, model);
        while self.entries.len() > self.capacity {
            if let Some(oldest) = self.order.pop_front() {
                self.entries.remove(&oldest);
            } else {
                break;
            }
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn build_or_get<I: SystemInspector + ?Sized>(
        &mut self,
        inspector: &I,
        records: &[ProcessRecord],
        focus_key: &ProcessKey,
        options: RoadmapOptions,
        mode: RoadmapMode,
        observed_at_ms: TimestampMs,
        monitoring_started_at_ms: TimestampMs,
        refresh: bool,
    ) -> Result<RoadmapModel, ApiError> {
        let sanitized = options.sanitized();
        let cache_key = CacheKey {
            process: *focus_key,
            ancestor_depth: sanitized.ancestor_depth,
            max_children: sanitized.max_children,
        };

        let exists_in_snapshot = records.iter().any(|r| &r.key == focus_key);

        if !refresh && let Some(cached) = self.entries.get(&cache_key).cloned() {
            self.touch(&cache_key);
            if exists_in_snapshot {
                let mut updated = cached;
                updated.mode = mode;
                return Ok(updated);
            }
            // Focus exited: return frozen historical snapshot instead of failing.
            let mut historical = cached;
            historical.mode = RoadmapMode::Historical;
            return Ok(historical);
        }

        if !exists_in_snapshot {
            return Err(ApiError::new(
                "focus_not_found",
                format!(
                    "Process {} is not present in the current snapshot.",
                    focus_key.id()
                ),
            ));
        }

        let detail = inspector.quick_detail(focus_key);
        let modules = inspector.modules(focus_key, refresh);
        let endpoints = inspector.network_endpoints(focus_key, refresh);
        let services = inspector.services(focus_key, refresh);

        let model = build_roadmap(RoadmapInputs {
            records: records.to_vec(),
            focus_key: *focus_key,
            options: sanitized,
            mode,
            observed_at_ms,
            monitoring_started_at_ms,
            detail,
            modules,
            endpoints,
            services,
        })
        .map_err(|err| ApiError::new("focus_not_found", err.to_string()))?;

        self.insert(cache_key, model.clone());
        Ok(model)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use processlens_core::MockInspector;

    #[test]
    fn caches_and_evicts_at_lru_cap() {
        let (inspector, focus) = MockInspector::synthetic_fixture(12, 4, 8, 2, 10_000);
        let records = inspector.sample_processes().expect("fixture sample");
        let mut service = RoadmapService::new(2);

        let model = service
            .build_or_get(
                &inspector,
                &records,
                &focus,
                RoadmapOptions::default(),
                RoadmapMode::Live,
                10_000,
                5_000,
                false,
            )
            .expect("roadmap should build");
        assert_eq!(model.focus.key, Some(focus));
        assert_eq!(service.len(), 1);

        // Exited focus falls back to frozen historical snapshot when cached
        let historical = service
            .build_or_get(
                &inspector,
                &[],
                &focus,
                RoadmapOptions::default(),
                RoadmapMode::Live,
                11_000,
                5_000,
                false,
            )
            .expect("cached exited focus should return historical");
        assert_eq!(historical.mode, RoadmapMode::Historical);

        // Insert 2 more distinct keys -> evicts oldest (capacity 2)
        for record in records.iter().filter(|r| r.key != focus).take(2) {
            service
                .build_or_get(
                    &inspector,
                    &records,
                    &record.key,
                    RoadmapOptions::default(),
                    RoadmapMode::Live,
                    12_000,
                    5_000,
                    false,
                )
                .expect("roadmap should build");
        }
        assert_eq!(service.len(), 2);
    }

    #[test]
    fn uncached_missing_focus_returns_focus_not_found() {
        let (inspector, _focus) = MockInspector::synthetic_fixture(10, 2, 4, 1, 10_000);
        let mut service = RoadmapService::default();
        let err = service
            .build_or_get(
                &inspector,
                &[],
                &ProcessKey {
                    pid: 99_999,
                    creation_time_ms: Some(1_000),
                },
                RoadmapOptions::default(),
                RoadmapMode::Live,
                10_000,
                5_000,
                false,
            )
            .unwrap_err();
        assert_eq!(err.code, "focus_not_found");
    }
}
