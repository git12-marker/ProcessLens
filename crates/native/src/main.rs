//! ProcessLens native desktop application (`egui` + `eframe` + `wgpu` DX12/WARP).

pub mod demo_mock;
pub mod os;
pub mod persistence;

use std::sync::Arc;

use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup, WgpuSetupCreateNew};
use eframe::wgpu;
use processlens_core::{AppSettings, Capabilities, SystemInspector};

use crate::demo_mock::DemoMockInspector;

const APP_TITLE: &str = "ProcessLens";
const DEFAULT_WIDTH: f32 = 1360.0;
const DEFAULT_HEIGHT: f32 = 880.0;
const MIN_WIDTH: f32 = 1024.0;
const MIN_HEIGHT: f32 = 640.0;
const APP_ICON_PNG: &[u8] = include_bytes!("../../app/icons/128x128.png");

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

/// Attempts hardware adapter initialization first, explicitly retrying with
/// `force_fallback_adapter = true` (WARP on Windows) if hardware init fails.
pub fn run_with_adapter_fallback<T, E>(
    mut init: impl FnMut(AdapterRequestConfig) -> Result<T, E>,
) -> (Result<T, E>, Vec<AdapterAttempt>) {
    let mut attempts = Vec::new();
    let hw_cfg = adapter_request_config(false);
    match init(hw_cfg) {
        Ok(value) => (Ok(value), attempts),
        Err(_) => {
            attempts.push(AdapterAttempt::HardwareFailed);
            attempts.push(AdapterAttempt::WarpFallback);
            let warp_cfg = adapter_request_config(true);
            (init(warp_cfg), attempts)
        }
    }
}

fn load_embedded_icon() -> egui::IconData {
    let image = image::load_from_memory_with_format(APP_ICON_PNG, image::ImageFormat::Png)
        .expect("embedded 128x128 PNG icon should decode")
        .into_rgba8();
    let (width, height) = image.dimensions();
    egui::IconData {
        rgba: image.into_raw(),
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

/// Builds `eframe::NativeOptions` for the ProcessLens window (`1360x880`, min `1024x640`).
///
/// When `use_warp` is `false`, only compatible hardware adapters are accepted so
/// failures surface explicitly to [`run_with_adapter_fallback`]. When `use_warp`
/// is `true`, only a software/CPU adapter (WARP on DX12) is accepted.
pub fn build_native_options(use_warp: bool) -> eframe::NativeOptions {
    let policy = adapter_request_config(use_warp);
    let mut create_new = WgpuSetupCreateNew::without_display_handle();
    create_new.instance_descriptor.backends = policy.backends;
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
            .with_inner_size([DEFAULT_WIDTH, DEFAULT_HEIGHT])
            .with_min_inner_size([MIN_WIDTH, MIN_HEIGHT])
            .with_icon(Arc::new(load_embedded_icon())),
        renderer: eframe::Renderer::Wgpu,
        wgpu_options,
        ..Default::default()
    }
}

struct BootstrapApp {
    capabilities: Capabilities,
    process_count: usize,
    use_warp: bool,
    settings: AppSettings,
}

impl BootstrapApp {
    fn new(inspector: Box<dyn SystemInspector>, use_warp: bool, settings: AppSettings) -> Self {
        let capabilities = inspector.capabilities();
        let process_count = inspector
            .sample_processes()
            .map(|rows| rows.len())
            .unwrap_or(0);
        Self {
            capabilities,
            process_count,
            use_warp,
            settings,
        }
    }
}

impl eframe::App for BootstrapApp {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default().show(ui, |ui| {
            ui.heading(APP_TITLE);
            ui.label(format!(
                "Backend: {} | Adapter: {} | Processes sampled: {} | Theme: {:?}",
                self.capabilities.platform,
                if self.use_warp {
                    "WARP (software)"
                } else {
                    "Hardware DX12"
                },
                self.process_count,
                self.settings.theme
            ));
        });
    }
}

fn create_inspector(demo_mode: bool) -> Box<dyn SystemInspector> {
    if demo_mode {
        return Box::new(DemoMockInspector::new());
    }
    #[cfg(windows)]
    {
        Box::new(processlens_windows::WindowsInspector::new())
    }
    #[cfg(not(windows))]
    {
        Box::new(DemoMockInspector::new())
    }
}

fn main() -> eframe::Result {
    let demo_mode = std::env::args().any(|arg| arg == "--demo");
    let settings_path = os::resolve_settings_path();
    let settings = persistence::load_from_path(&settings_path);

    let (result, _attempts) = run_with_adapter_fallback(|policy| {
        let options = build_native_options(policy.force_fallback_adapter);
        let settings_clone = settings.clone();
        eframe::run_native(
            APP_TITLE,
            options,
            Box::new(move |_cc| {
                Ok(Box::new(BootstrapApp::new(
                    create_inspector(demo_mode),
                    policy.force_fallback_adapter,
                    settings_clone,
                )))
            }),
        )
    });
    result
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn wgpu_adapter_fallback_policy() {
        // Hardware succeeds -> no fallback attempted
        let mut seen = Vec::new();
        let (res, attempts) = run_with_adapter_fallback(|cfg| {
            seen.push(cfg);
            Ok::<_, String>("hw-ok")
        });
        assert_eq!(res.unwrap(), "hw-ok");
        assert!(attempts.is_empty());
        assert_eq!(seen.len(), 1);
        assert!(!seen[0].force_fallback_adapter);

        // Hardware fails -> explicit retry with force_fallback_adapter = true
        let mut seen_fallback = Vec::new();
        let (res, attempts) = run_with_adapter_fallback(|cfg| {
            seen_fallback.push(cfg);
            if !cfg.force_fallback_adapter {
                Err("dx12 hardware device lost".to_string())
            } else {
                Ok("warp-ok")
            }
        });
        assert_eq!(res.unwrap(), "warp-ok");
        assert_eq!(
            attempts,
            vec![AdapterAttempt::HardwareFailed, AdapterAttempt::WarpFallback]
        );
        assert_eq!(seen_fallback.len(), 2);
        assert!(!seen_fallback[0].force_fallback_adapter);
        assert!(seen_fallback[1].force_fallback_adapter);

        #[cfg(windows)]
        {
            assert_eq!(seen_fallback[0].backends, wgpu::Backends::DX12);
            assert_eq!(seen_fallback[1].backends, wgpu::Backends::DX12);
        }

        // Both fail -> returns WARP error and preserves attempt trace
        let (res, attempts) =
            run_with_adapter_fallback(|_cfg| Err::<(), _>("no adapter".to_string()));
        assert_eq!(res.unwrap_err(), "no adapter");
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
}
