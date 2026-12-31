// No console window next to the app on Windows.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use eframe::egui::{IconData, ViewportBuilder};
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
use eframe::wgpu::InstanceFlags;
use tbcombine::app::App;
use tbcombine::settings::Locations;
use tbcombine::update::{self, Updater};

/// Generated from `assets/icon.svg` by `tools/icons`. macOS shows the window
/// icon in the Dock, where icons keep a margin.
#[cfg(target_os = "macos")]
const ICON: &[u8] = include_bytes!("../assets/icon-macos.png");
#[cfg(not(target_os = "macos"))]
const ICON: &[u8] = include_bytes!("../assets/icon-256.png");

fn main() -> eframe::Result {
    // Tests keep English.
    tbcombine::language::use_system_language();
    let options = eframe::NativeOptions {
        viewport: ViewportBuilder::default()
            // The version comes from Cargo.toml.
            .with_title(concat!("TBCombine - v", env!("CARGO_PKG_VERSION")))
            // Matches the `.desktop` file, which is how Wayland finds the icon.
            .with_app_id("tbcombine")
            .with_icon(icon())
            .with_inner_size(tbcombine::app::WINDOW_SIZE)
            .with_min_inner_size([760.0, 480.0]),
        // On the primary monitor.
        centered: true,
        wgpu_options: wgpu_options(),
        ..Default::default()
    };
    eframe::run_native(
        "TBCombine",
        options,
        Box::new(|cc| {
            let mut app = App::new(&cc.egui_ctx);
            // At every start. (Tests make their App without these.)
            let program = update::running_program();
            // Before the first frame, so the window opens in the saved theme
            // and language.
            match Locations::of_program(program.as_deref().ok()) {
                Some(locations) => app.keep_settings(locations),
                None => eprintln!("No folder to keep the settings in"),
            }
            match program {
                Ok(program) => app.check_for_updates(Updater::new(program)),
                Err(error) => eprintln!("Could not check for updates: {error}"),
            }
            Ok(Box::new(app))
        }),
    )
}

/// The graphics setup. On Intel Macs, without wgpu's checks of indirect
/// drawing: they are compute shaders built at start, and the Metal compiler of
/// older Intel graphics (HD 4000, HD 5000...) aborts on any compute shader
/// (`air.max_work_group_size`), so the window never opened. TBCombine draws
/// nothing indirectly, so the checks had nothing to do.
/// `WGPU_VALIDATION_INDIRECT_CALL=1` turns them back on.
fn wgpu_options() -> WgpuConfiguration {
    let mut options = WgpuConfiguration::default();
    if cfg!(all(target_os = "macos", target_arch = "x86_64"))
        && let WgpuSetup::CreateNew(setup) = &mut options.wgpu_setup
    {
        let flags = &mut setup.instance_descriptor.flags;
        *flags = flags.difference(InstanceFlags::VALIDATION_INDIRECT_CALL).with_env();
    }
    options
}

fn icon() -> IconData {
    let image = image::load_from_memory(ICON).expect("the built-in icon is a valid PNG").into_rgba8();
    IconData { width: image.width(), height: image.height(), rgba: image.into_raw() }
}

#[cfg(test)]
mod tests {
    #[test]
    fn window_icon_loads() {
        let icon = super::icon();
        assert_eq!(icon.width, icon.height);
        assert!(icon.rgba.chunks(4).any(|pixel| pixel[3] == 255));
    }

    #[test]
    fn indirect_drawing_checks_are_left_out_only_on_intel_macs() {
        let eframe::egui_wgpu::WgpuSetup::CreateNew(setup) = super::wgpu_options().wgpu_setup else {
            panic!("eframe creates its own graphics setup");
        };
        let checks = setup.instance_descriptor.flags.contains(super::InstanceFlags::VALIDATION_INDIRECT_CALL);
        let intel_mac = cfg!(all(target_os = "macos", target_arch = "x86_64"));
        if std::env::var_os("WGPU_VALIDATION_INDIRECT_CALL").is_none() {
            assert_eq!(checks, !intel_mac);
        }
    }
}
