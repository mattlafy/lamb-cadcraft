//! The Android side: the entry point, the engine's file formats, and the eframe app.

use std::sync::Arc;

use cadcraft_engine::Session;
use cadcraft_engine::cmd::{exchange, file};
use cadcraft_ui_egui::touch::TouchMouse;
use cadcraft_ui_egui::{CadApp, Services, framework};
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
use winit::platform::android::activity::AndroidApp;

/// Where Android starts the app: GameActivity's glue looks this name up in the library the manifest
/// names, and calls it on the app's own thread.
#[allow(unsafe_code)]
// SAFETY: the glue calls this exact name and signature, and no other code in the library exports it.
#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    let log_config = android_logger::Config::default().with_max_level(log::LevelFilter::Info).with_tag("CADCraft");
    android_logger::init_once(log_config);
    // Panics go to stderr, which android-activity forwards to the log.
    install_io();
    if let Err(error) = run(app) {
        log::error!("CADCraft stopped: {error}");
    }
    // winit makes one event loop per process, and Android may keep this one for the next launch.
    std::process::exit(0);
}

fn run(android: AndroidApp) -> eframe::Result {
    let config = android.config();
    let languages = crate::system_languages(config.language(), config.country());
    let options = eframe::NativeOptions { android_app: Some(android), wgpu_options: wgpu_options(), ..Default::default() };
    eframe::run_native(
        "CADCraft",
        options,
        Box::new(move |cc| {
            // One window, as in the browser: panels never open windows of their own.
            framework::install_headless(&cc.egui_ctx);
            let mut app = CadApp::new(Session::new(), Services::default());
            app.set_phone_default(true);
            app.touch = TouchMouse::native();
            app.system_languages = languages;
            if let Some(rs) = &cc.wgpu_render_state {
                app.set_wgpu(rs, None);
            }
            Ok(Box::new(Shell(app)))
        }),
    )
}

/// egui-wgpu asks for 2D textures of 8192 pixels, and wgpu refuses the device when that is beyond the
/// adapter's own limit (4096 on some phones), so no limit asked for is better than the adapter's, as in
/// the desktop and web apps.
fn wgpu_options() -> WgpuConfiguration {
    let mut options = WgpuConfiguration::default();
    if let WgpuSetup::CreateNew(create) = &mut options.wgpu_setup {
        let base = Arc::clone(&create.device_descriptor);
        create.device_descriptor = Arc::new(move |adapter| {
            let mut d = base(adapter);
            d.required_limits = d.required_limits.or_worse_values_from(&adapter.limits());
            d
        });
    }
    options
}

struct Shell(CadApp);

impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.0.guarded_logic(ctx);
        if std::mem::take(&mut self.0.quit_requested) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.0.close_path(ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // The key toolbar's taps go in before touches.
        self.0.phone_hook(ctx, raw);
        self.0.touch_hook(ctx, raw);
        self.0.raw_input_hook(ctx, raw);
        self.0.before_input(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.0.guarded_ui(ui);
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

/// File format hooks for the engine, which does no reading or writing itself (as the web app's).
fn install_io() {
    file::set_io(file::IoHooks {
        read: |b, name| cadcraft_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| cadcraft_io::write(d, name).map_err(|e| e.to_string()),
        plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
    });
    // The same reader for a drawing opened in the background, which can be cancelled (#3830).
    file::set_controlled_read(|b, name, control| cadcraft_io::read_controlled(b, name, control).map_err(|e| e.to_string()));
    // The same writers, with what an image draws short of the drawing, so EXPORT, SAVEAS and PLOT
    // can say so.
    file::set_noted_io(file::NotedIo {
        write: |d, name| cadcraft_io::write_framed_noted(d, name, None).map_err(|e| e.to_string()),
        plot: |d, space, opts| cadcraft_io::plotter::plot_noted(d, space, opts).map_err(|e| e.to_string()),
    });
    file::set_image_decoder(|b| cadcraft_io::raster::decode(b).map_err(|e| e.to_string()));
    file::set_write_as(|d, name, o| {
        let options = cadcraft_io::SaveOptions { version: o.version, binary: o.binary };
        cadcraft_io::write_with(d, name, &options).map_err(|e| e.to_string())
    });
    exchange::set_pdf_import(|bytes, options| cadcraft_io::pdf_read::read_json(bytes, options).map_err(|e| e.to_string()));
    // AutoLISP's view of entities and of the other objects as DXF records.
    file::set_entity_codec(file::EntityCodec { groups: cadcraft_io::entity_groups, entity: cadcraft_io::entity_from_groups });
    file::set_entity_sub_record(cadcraft_io::entity_sub_record);
    file::set_object_records(cadcraft_io::object_records);
    file::set_proxies_lost(cadcraft_io::proxies_lost);
    file::set_dwg_compat_lost(cadcraft_io::dwg_compat_lost);
    file::set_dwg_notes(cadcraft_io::dwg_notes);
}
