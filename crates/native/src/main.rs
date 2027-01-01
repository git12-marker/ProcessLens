#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]
//! ProcessLens native desktop application (`egui` + `eframe` + `wgpu` DX12/WARP).

pub mod a11y;
pub mod app;
pub mod backend;
pub mod demo_mock;
pub mod icons;
pub mod os;
pub mod persistence;
pub mod shortcuts;
pub mod theme;
pub mod views;

use std::sync::Arc;
use std::time::{Duration, Instant};

use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use eframe::wgpu;
use processlens_core::SystemInspector;

use crate::app::ProcessLensApp;
use crate::demo_mock::DemoMockInspector;

const APP_TITLE: &str = "ProcessLens";
const DEFAULT_WIDTH: f32 = 1360.0;
const DEFAULT_HEIGHT: f32 = 880.0;
const MIN_WIDTH: f32 = 1024.0;
const MIN_HEIGHT: f32 = 640.0;

/// Records each step taken by the explicit adapter fallback policy.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterAttempt {
    HardwareFailed,
    WarpFallback,
}

/// Explicit adapter request policy passed into wgpu initialization.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AdapterRequestConfig {
    pub backends: wgpu::Backends,
    pub force_fallback_adapter: bool,
}

/// Computes the explicit backend and software-fallback configuration.
///
/// Windows targets pin DX12 exclusively (no Vulkan/GL). Non-Windows targets use Vulkan.
pub fn adapter_request_config(use_warp: bool) -> AdapterRequestConfig {
    #[cfg(windows)]
    let backends = wgpu::Backends::DX12;
    #[cfg(not(windows))]
    let backends = wgpu::Backends::VULKAN;

    AdapterRequestConfig {
        backends,
        force_fallback_adapter: use_warp,
    }
}

/// Returns `true` only when `err` originates from `wgpu` adapter, device, or surface init.
pub fn is_wgpu_error(err: &eframe::Error) -> bool {
    matches!(err, eframe::Error::Wgpu(_))
}

/// Attempts hardware adapter initialization first, explicitly retrying with
/// `force_fallback_adapter = true` (WARP on Windows) only when `should_retry`
/// returns `true` for the hardware error.
pub fn run_with_adapter_fallback<T, E>(
    mut init: impl FnMut(AdapterRequestConfig) -> Result<T, E>,
    should_retry: impl FnOnce(&E) -> bool,
    on_fallback: impl FnOnce(&E),
) -> (Result<T, E>, Vec<AdapterAttempt>) {
    let mut attempts = Vec::new();
    let hw_cfg = adapter_request_config(false);
    match init(hw_cfg) {
        Ok(value) => (Ok(value), attempts),
        Err(err) if should_retry(&err) => {
            attempts.push(AdapterAttempt::HardwareFailed);
            attempts.push(AdapterAttempt::WarpFallback);
            on_fallback(&err);
            let warp_cfg = adapter_request_config(true);
            (init(warp_cfg), attempts)
        }
        Err(err) => (Err(err), attempts),
    }
}

fn load_embedded_icon() -> egui::IconData {
    let (rgba, width, height) = crate::theme::load_brand_icon_rgba();
    egui::IconData {
        rgba,
        width,
        height,
    }
}

fn select_adapter(
    adapters: &[wgpu::Adapter],
    surface: Option<&wgpu::Surface<'_>>,
    force_fallback_adapter: bool,
) -> Result<wgpu::Adapter, String> {
    let is_compatible = |adapter: &wgpu::Adapter| match surface {
        Some(surf) => adapter.is_surface_supported(surf),
        None => true,
    };

    if force_fallback_adapter {
        adapters
            .iter()
            .find(|a| a.get_info().device_type == wgpu::DeviceType::Cpu && is_compatible(a))
            .cloned()
            .ok_or_else(|| "No compatible software/WARP adapter found.".to_string())
    } else {
        adapters
            .iter()
            .find(|a| a.get_info().device_type != wgpu::DeviceType::Cpu && is_compatible(a))
            .cloned()
            .ok_or_else(|| "No compatible hardware adapter found.".to_string())
    }
}

/// Computes `(inner_size, min_inner_size)` clamped to the logical primary work area.
pub fn effective_window_sizes(work_area_logical: Option<(f32, f32)>) -> ([f32; 2], [f32; 2]) {
    let Some((w, h)) = work_area_logical else {
        return ([DEFAULT_WIDTH, DEFAULT_HEIGHT], [MIN_WIDTH, MIN_HEIGHT]);
    };
    if !w.is_finite() || !h.is_finite() || w <= 0.0 || h <= 0.0 {
        return ([DEFAULT_WIDTH, DEFAULT_HEIGHT], [MIN_WIDTH, MIN_HEIGHT]);
    }
    let min_w = MIN_WIDTH.min((w - 16.0).max(760.0));
    let min_h = MIN_HEIGHT.min((h - 32.0).max(480.0));
    let init_w = DEFAULT_WIDTH.min((w - 16.0).max(min_w));
    let init_h = DEFAULT_HEIGHT.min((h - 48.0).max(min_h));
    ([init_w, init_h], [min_w, min_h])
}

/// Builds `eframe::NativeOptions` for the ProcessLens window (`1360x880`, min `1024x640`).
///
/// When `use_warp` is `false`, only compatible hardware adapters are accepted so
/// failures surface explicitly to [`run_with_adapter_fallback`]. When `use_warp`
/// is `true`, only a software/CPU adapter (WARP on DX12) is accepted.
pub fn build_native_options(use_warp: bool) -> eframe::NativeOptions {
    build_native_options_for_work_area(use_warp, None)
}

/// Builds `eframe::NativeOptions` with window sizes clamped to `work_area_logical` when known.
pub fn build_native_options_for_work_area(
    use_warp: bool,
    work_area_logical: Option<(f32, f32)>,
) -> eframe::NativeOptions {
    let (inner_size, min_inner_size) = effective_window_sizes(work_area_logical);
    let policy = adapter_request_config(use_warp);
    let mut create_new = WgpuSetupCreateNew::without_display_handle();
    create_new.instance_descriptor.backends = policy.backends;
    create_new.device_descriptor = Arc::new(|adapter| {
        let base_limits = if adapter.get_info().backend == wgpu::Backend::Gl {
            wgpu::Limits::downlevel_webgl2_defaults()
        } else {
            wgpu::Limits::default()
        };

        wgpu::DeviceDescriptor {
            label: Some("egui wgpu device"),
            required_limits: wgpu::Limits {
                max_texture_dimension_2d: 8192,
                ..base_limits
            },
            memory_hints: wgpu::MemoryHints::MemoryUsage,
            ..Default::default()
        }
    });
    create_new.native_adapter_selector = Some(Arc::new(move |adapters, surface| {
        select_adapter(adapters, surface, policy.force_fallback_adapter)
    }));

    let wgpu_options = WgpuConfiguration {
        wgpu_setup: WgpuSetup::CreateNew(create_new),
        ..Default::default()
    };

    eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title(APP_TITLE)
            .with_inner_size(inner_size)
            .with_min_inner_size(min_inner_size)
            .with_icon(Arc::new(load_embedded_icon())),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        ..Default::default()
    }
}

/// Parsed command-line flags for `processlens-native`.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct CliArgs {
    pub mock_mode: bool,
    pub diagnostics: bool,
    pub force_warp: bool,
    pub bench_exit_after: Option<Duration>,
}

/// Parses ProcessLens CLI flags (`--mock`, `--demo`, `--diagnostics`, `--warp`,
/// `--bench-exit-after <secs>` / `--bench-exit-after=<secs>`).
pub fn parse_cli_args(args: impl IntoIterator<Item = String>) -> CliArgs {
    let mut parsed = CliArgs::default();
    let mut iter = args.into_iter();
    while let Some(arg) = iter.next() {
        match arg.as_str() {
            "--mock" | "--demo" => parsed.mock_mode = true,
            "--diagnostics" => parsed.diagnostics = true,
            "--warp" => parsed.force_warp = true,
            "--bench-exit-after" => {
                if let Some(val) = iter.next() {
                    parsed.bench_exit_after = parse_bench_secs(&val);
                }
            }
            _ => {
                if let Some(val) = arg.strip_prefix("--bench-exit-after=") {
                    parsed.bench_exit_after = parse_bench_secs(val);
                }
            }
        }
    }
    parsed
}

fn parse_bench_secs(raw: &str) -> Option<Duration> {
    let secs = raw.parse::<f64>().ok()?;
    Duration::try_from_secs_f64(secs).ok()
}

fn create_inspector(mock_mode: bool) -> Arc<dyn SystemInspector> {
    if mock_mode {
        return Arc::new(DemoMockInspector::new());
    }
    #[cfg(windows)]
    {
        Arc::new(processlens_windows::WindowsInspector::new())
    }
    #[cfg(not(windows))]
    {
        Arc::new(DemoMockInspector::new())
    }
}

fn main() -> eframe::Result {
    let process_started_at = Instant::now();
    let cli = parse_cli_args(std::env::args().skip(1));
    let settings_path = os::resolve_settings_path();
    let settings = persistence::load_from_path(&settings_path);

    let work_area = os::primary_work_area_logical();
    if cli.force_warp {
        let options = build_native_options_for_work_area(true, work_area);
        let settings_clone = settings.clone();
        let settings_path_clone = settings_path.clone();
        let cli_clone = cli.clone();
        return eframe::run_native(
            APP_TITLE,
            options,
            Box::new(move |cc| {
                let adapter_label = cc.wgpu_render_state.as_ref().map(|rs| {
                    let info = rs.adapter.get_info();
                    format!("{} ({:?}/{:?})", info.name, info.backend, info.device_type)
                });
                Ok(Box::new(ProcessLensApp::new(
                    create_inspector(cli_clone.mock_mode),
                    true,
                    adapter_label,
                    process_started_at,
                    settings_clone,
                    settings_path_clone,
                    cli_clone,
                    cc.egui_ctx.clone(),
                )))
            }),
        );
    }

    let (result, _attempts) = run_with_adapter_fallback(
        |policy| {
            let options =
                build_native_options_for_work_area(policy.force_fallback_adapter, work_area);
            let settings_clone = settings.clone();
            let settings_path_clone = settings_path.clone();
            let cli_clone = cli.clone();
            eframe::run_native(
                APP_TITLE,
                options,
                Box::new(move |cc| {
                    let adapter_label = cc.wgpu_render_state.as_ref().map(|rs| {
                        let info = rs.adapter.get_info();
                        format!("{} ({:?}/{:?})", info.name, info.backend, info.device_type)
                    });
                    Ok(Box::new(ProcessLensApp::new(
                        create_inspector(cli_clone.mock_mode),
                        policy.force_fallback_adapter,
                        adapter_label,
                        process_started_at,
                        settings_clone,
                        settings_path_clone,
                        cli_clone,
                        cc.egui_ctx.clone(),
                    )))
                }),
            )
        },
        is_wgpu_error,
        |err| {
            eprintln!(
                "ProcessLens: hardware {} initialization failed ({err}); retrying with software WARP fallback.",
                if cfg!(windows) { "DX12" } else { "wgpu" }
            );
        },
    );
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wgpu_adapter_fallback_policy() {
        use eframe::egui_wgpu::WgpuError;

        let make_wgpu_err = |msg: &str| {
            eframe::Error::Wgpu(WgpuError::CustomNativeAdapterSelectionError(
                msg.to_string(),
            ))
        };

        // Hardware succeeds -> no fallback attempted
        let mut seen = Vec::new();
        let mut fallback_logged = None;
        let (res, attempts) = run_with_adapter_fallback(
            |cfg| {
                seen.push(cfg);
                Ok::<_, eframe::Error>("hw-ok")
            },
            is_wgpu_error,
            |err| fallback_logged = Some(err.to_string()),
        );
        assert_eq!(res.unwrap(), "hw-ok");
        assert!(attempts.is_empty());
        assert!(fallback_logged.is_none());
        assert_eq!(seen.len(), 1);
        assert!(!seen[0].force_fallback_adapter);

        // WGPU error -> explicit retry with force_fallback_adapter = true and diagnostic emitted
        let mut seen_fallback = Vec::new();
        let mut fallback_logged = None;
        let (res, attempts) = run_with_adapter_fallback(
            |cfg| {
                seen_fallback.push(cfg);
                if !cfg.force_fallback_adapter {
                    Err(make_wgpu_err("dx12 hardware device lost"))
                } else {
                    Ok("warp-ok")
                }
            },
            is_wgpu_error,
            |err| fallback_logged = Some(err.to_string()),
        );
        assert_eq!(res.unwrap(), "warp-ok");
        assert_eq!(
            attempts,
            vec![AdapterAttempt::HardwareFailed, AdapterAttempt::WarpFallback]
        );
        assert!(
            fallback_logged
                .as_deref()
                .is_some_and(|msg| msg.contains("dx12 hardware device lost")),
            "expected fallback diagnostic with hardware error, got {fallback_logged:?}"
        );
        assert_eq!(seen_fallback.len(), 2);
        assert!(!seen_fallback[0].force_fallback_adapter);
        assert!(seen_fallback[1].force_fallback_adapter);

        #[cfg(windows)]
        {
            assert_eq!(seen_fallback[0].backends, wgpu::Backends::DX12);
            assert_eq!(seen_fallback[1].backends, wgpu::Backends::DX12);
        }

        // Non-WGPU error -> must NOT retry with WARP and must preserve original error
        let mut seen_non_wgpu = Vec::new();
        let mut non_wgpu_fallback_logged = false;
        let (res, attempts) = run_with_adapter_fallback(
            |cfg| {
                seen_non_wgpu.push(cfg);
                Err::<(), _>(eframe::Error::AppCreation("bad app init".into()))
            },
            is_wgpu_error,
            |_err| non_wgpu_fallback_logged = true,
        );
        assert_eq!(seen_non_wgpu.len(), 1);
        assert!(!seen_non_wgpu[0].force_fallback_adapter);
        assert!(attempts.is_empty());
        assert!(!non_wgpu_fallback_logged);
        assert!(
            matches!(res, Err(eframe::Error::AppCreation(_))),
            "expected original AppCreation error without retry"
        );

        // Both fail on WGPU error -> returns WARP error and preserves attempt trace
        let (res, attempts) = run_with_adapter_fallback(
            |cfg| {
                if !cfg.force_fallback_adapter {
                    Err::<(), _>(make_wgpu_err("hw adapter failed"))
                } else {
                    Err(make_wgpu_err("no warp adapter"))
                }
            },
            is_wgpu_error,
            |_err| {},
        );
        assert!(
            res.unwrap_err().to_string().contains("no warp adapter"),
            "expected WARP error to be returned when both attempts fail"
        );
        assert_eq!(
            attempts,
            vec![AdapterAttempt::HardwareFailed, AdapterAttempt::WarpFallback]
        );
    }

    #[test]
    fn build_native_options_sets_viewport_and_icon() {
        let hw = build_native_options(false);
        assert_eq!(hw.viewport.title.as_deref(), Some("ProcessLens"));
        assert_eq!(hw.viewport.inner_size, Some(egui::vec2(1360.0, 880.0)));
        assert_eq!(hw.viewport.min_inner_size, Some(egui::vec2(1024.0, 640.0)));
        let icon = hw.viewport.icon.as_ref().expect("embedded icon");
        assert_eq!(icon.width, 128);
        assert_eq!(icon.height, 128);
        assert_eq!(icon.rgba.len(), 128 * 128 * 4);

        #[cfg(windows)]
        if let WgpuSetup::CreateNew(create_new) = &hw.wgpu_options.wgpu_setup {
            assert_eq!(
                create_new.instance_descriptor.backends,
                wgpu::Backends::DX12
            );
            assert!(create_new.native_adapter_selector.is_some());
        } else {
            panic!("expected WgpuSetup::CreateNew");
        }
    }

    #[test]
    fn parse_cli_args_handles_mock_diagnostics_and_bench_exit() {
        let parsed = parse_cli_args([
            "--mock".to_string(),
            "--diagnostics".to_string(),
            "--bench-exit-after".to_string(),
            "2.5".to_string(),
        ]);
        assert!(parsed.mock_mode);
        assert!(parsed.diagnostics);
        assert_eq!(parsed.bench_exit_after, Some(Duration::from_secs_f64(2.5)));

        let eq_form = parse_cli_args(["--demo".to_string(), "--bench-exit-after=1.25".to_string()]);
        assert!(eq_form.mock_mode);
        assert!(!eq_form.diagnostics);
        assert_eq!(
            eq_form.bench_exit_after,
            Some(Duration::from_secs_f64(1.25))
        );

        let invalid = parse_cli_args(["--bench-exit-after".to_string(), "-1".to_string()]);
        assert_eq!(invalid.bench_exit_after, None);

        let non_finite = parse_cli_args(["--bench-exit-after=NaN".to_string()]);
        assert_eq!(non_finite.bench_exit_after, None);

        let overflow = parse_cli_args(["--bench-exit-after=1e308".to_string()]);
        assert_eq!(overflow.bench_exit_after, None);

        let missing = parse_cli_args(["--bench-exit-after".to_string()]);
        assert_eq!(missing.bench_exit_after, None);

        let warp = parse_cli_args(["--warp".to_string(), "--diagnostics".to_string()]);
        assert!(warp.force_warp);
        assert!(warp.diagnostics);
    }

    #[test]
    fn effective_window_sizes_clamp_for_high_dpi_work_areas() {
        // 1920x1080 @ 100% (~1920x1040 work area) -> defaults unchanged.
        assert_eq!(
            effective_window_sizes(Some((1920.0, 1040.0))),
            ([1360.0, 880.0], [1024.0, 640.0])
        );
        // 1920x1080 @ 150% (~1280x693 logical work area) -> fits inside work area.
        let (init_150, min_150) = effective_window_sizes(Some((1280.0, 693.0)));
        assert!(init_150[0] <= 1280.0 && init_150[1] <= 693.0);
        assert!(min_150[0] <= 1280.0 && min_150[1] <= 693.0);
        assert_eq!(min_150, [1024.0, 640.0]);
        // 1920x1080 @ 200% (~960x520 logical work area) -> both min and initial fit cleanly.
        let (init_200, min_200) = effective_window_sizes(Some((960.0, 520.0)));
        assert!(min_200[0] <= 960.0 && min_200[1] <= 520.0);
        assert!(init_200[0] <= 960.0 && init_200[1] <= 520.0);
        assert_eq!(min_200, [944.0, 488.0]);
        assert_eq!(init_200, [944.0, 488.0]);
    }
}
