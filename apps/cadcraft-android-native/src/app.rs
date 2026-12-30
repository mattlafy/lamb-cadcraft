//! The Android side: the entry point, the engine's file formats, and the eframe app.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use cadcraft_engine::Session;
use cadcraft_engine::cmd::{exchange, file};
use cadcraft_ui_egui::touch::TouchMouse;
use cadcraft_ui_egui::{CadApp, Pick, Services, framework};
use eframe::egui_wgpu::{WgpuConfiguration, WgpuSetup};
use winit::platform::android::activity::AndroidApp;

use crate::bridge::{self, Incoming};
use crate::clipboard::{self, Clipboard};
use crate::documents::{self, Documents, Out};
use crate::jni_glue;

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
    // A global reference to the activity, valid while `android_main` runs.
    let activity = android.activity_as_ptr();
    // `files`: picked documents are copied into `docs/` there, the settings are `app.ron` (T741), and
    // autosave and LISP support have folders of their own.
    let data = android.internal_data_path();
    let options = eframe::NativeOptions {
        android_app: Some(android),
        wgpu_options: wgpu_options(),
        persistence_path: data.as_ref().map(|d| d.join("app.ron")),
        ..Default::default()
    };
    eframe::run_native(
        "CADCraft",
        options,
        Box::new(move |cc| {
            // One window, as in the browser: panels never open windows of their own.
            framework::install_headless(&cc.egui_ctx);
            jni_glue::set_context(&cc.egui_ctx);
            let docs = data.as_ref().map(|d| Rc::new(RefCell::new(Documents::load(d))));
            let mut app = CadApp::new(Session::new(), services(docs.clone(), activity));
            // T741: the settings the desktop keeps, from eframe's storage.
            let stored = |key: &str| cc.storage.and_then(|s| s.get_string(key));
            if let Some(profile) = stored(cadcraft_ui_egui::options::PROFILE_KEY) {
                app.load_profile(&profile);
            }
            if let Some(prefs) = stored(cadcraft_ui_egui::PREFS_KEY) {
                app.load_prefs(&prefs);
            }
            if let Some(prefs) = stored(cadcraft_ui_egui::autosave::PREFS_KEY) {
                cadcraft_ui_egui::autosave::load_prefs(&prefs);
            }
            if let Some(dir) = &data {
                // Drawing Recovery offers what a stopped app left here.
                app.enable_autosave(&dir.join("autosave"));
                let support = dir.join("support");
                if let Err(e) = std::fs::create_dir_all(&support) {
                    log::warn!("no LISP support folder {}: {e}", support.display());
                }
                app.session.set_lisp_support_dir(Some(support));
            }
            // Android's clipboard answers through Kotlin, frames after the request.
            app.set_clipboard_late_answers(true);
            app.set_phone_default(true);
            app.touch = TouchMouse::native();
            app.system_languages = languages;
            // The activity's field types into egui's text boxes too: there is no other text input.
            app.phone.serves_widgets = true;
            if let Some(rs) = &cc.wgpu_render_state {
                app.set_wgpu(rs, None);
            }
            let mut shell = Shell {
                app,
                activity,
                insets: [0.0; 4],
                sent: None,
                docs,
                clipboard: Clipboard::default(),
                pastes: Vec::new(),
                started: std::time::Instant::now(),
            };
            // Publishes a stop cut short, and clean-up of copies nothing needs: Recent Files keep theirs.
            let keep = shell.app.ui.recent_files.clone();
            let out = shell.docs.as_ref().map(|d| d.borrow_mut().start(&keep)).unwrap_or_default();
            shell.act(out);
            Ok(Box::new(shell))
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

struct Shell {
    app: CadApp,
    /// `AndroidApp::activity_as_ptr()`, for `hostCommand`.
    activity: *mut std::ffi::c_void,
    /// The system bars, cutout and keyboard, in physical pixels, as Kotlin last reported them.
    insets: [f32; 4],
    /// The last `field` message sent to Kotlin.
    sent: Option<String>,
    /// T740: picked documents; `None` when Android gave no data folder (then there are no dialogs).
    docs: Option<Rc<RefCell<Documents>>>,
    /// T741: the paste request out to Android's clipboard.
    clipboard: Clipboard,
    /// T741: the clipboard's answers, for the next frame's input.
    pastes: Vec<egui::Event>,
    /// The clock [`Clipboard`] counts in.
    started: std::time::Instant,
}

/// How long going to the background waits for the autosave writes (T741).
const PAUSE_WAIT: std::time::Duration = std::time::Duration::from_secs(2);

/// The host services: Android's document dialogs (T740), shown with `start_pick`. The synchronous
/// pickers only say which dialogs there are.
fn services(docs: Option<Rc<RefCell<Documents>>>, activity: *mut std::ffi::c_void) -> Services {
    let Some(docs) = docs else { return Services::default() };
    let activity = activity as usize;
    Services {
        pick_open: Some(Box::new(|| None)),
        pick_save: Some(Box::new(|_: &str| None)),
        pick_image: Some(Box::new(|| None)),
        pick_lisp: Some(Box::new(|_: &str| None)),
        pick_pgp: Some(Box::new(|_: Option<&str>| None)),
        start_pick: Some(Box::new(move |pick: Pick, done| {
            let message = docs.borrow_mut().request(&pick, done);
            send(activity as *mut std::ffi::c_void, &message);
        })),
        ..Services::default()
    }
}

/// Send `message` to `MainActivity.hostCommand`.
fn send(activity: *mut std::ffi::c_void, message: &bridge::ToKotlin) {
    match serde_json::to_string(message) {
        Ok(json) => jni_glue::host_command(activity, &json),
        Err(e) => log::error!("Documents: {e}"),
    }
}

impl Shell {
    /// Take in what Kotlin sent since the last call. Runs at each frame, and in [`eframe::App::save`],
    /// which eframe calls when the surface goes away (`onStop`) with no frame in between.
    fn take_messages(&mut self) {
        for json in bridge::drain() {
            match bridge::parse(&json) {
                Some(Incoming::Host(event)) => self.app.phone_event(event),
                Some(Incoming::Insets(px)) => self.insets = px,
                Some(Incoming::Document(answer)) => {
                    let out = self.docs.as_ref().map(|d| d.borrow_mut().answer(answer)).unwrap_or_default();
                    self.act(out);
                }
                Some(Incoming::Paused) => {
                    // Android may stop the app from here on without a word: recovery copies now.
                    let written = self.app.autosave_now(PAUSE_WAIT);
                    log::info!("Paused: {written} drawing(s) autosaved");
                }
                Some(Incoming::Clipboard { id, text }) => {
                    let now = self.started.elapsed().as_secs_f64();
                    self.pastes.extend(self.clipboard.answer(id, text, now));
                }
                None => {}
            }
        }
    }

    /// Send what the app copied this pass to Android's clipboard, and ask for it when the app asked to paste.
    fn sync_clipboard(&mut self, ctx: &egui::Context) {
        let copied: Vec<String> = ctx.output(|o| {
            o.commands
                .iter()
                .filter_map(|c| match c {
                    egui::OutputCommand::CopyText(t) => Some(t.clone()),
                    _ => None,
                })
                .collect()
        });
        for text in copied {
            match clipboard::copy(&text) {
                Ok(m) => send(self.activity, &m),
                Err(why) => self.app.set_status(why),
            }
        }
        if ctx.viewport(|v| v.commands.iter().any(|c| matches!(c, egui::ViewportCommand::RequestPaste))) {
            let m = self.clipboard.request(self.started.elapsed().as_secs_f64());
            send(self.activity, &m);
        }
    }

    /// Do what [`Documents`] asks.
    fn act(&mut self, out: Vec<Out>) {
        for o in out {
            match o {
                Out::Send(m) => send(self.activity, &m),
                Out::Status(s) => self.app.set_status(s),
            }
        }
    }
}

impl eframe::App for Shell {
    fn logic(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.app.guarded_logic(ctx);
        if std::mem::take(&mut self.app.quit_requested) {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
        self.app.close_path(ctx);
    }

    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // egui-winit's clipboard is the app's own on Android: only Kotlin's answers are the system's.
        clipboard::drop_in_app_pastes(&mut raw.events);
        // What the field and keyboard did since the last frame, in order.
        self.take_messages();
        raw.events.append(&mut self.pastes);
        // winit drops Android's inset changes, so they come from Kotlin.
        raw.safe_area_insets = Some(bridge::points(self.insets, ctx.pixels_per_point()));
        // The key toolbar's taps go in before touches.
        self.app.phone_hook(ctx, raw);
        self.app.touch_hook(ctx, raw);
        self.app.raw_input_hook(ctx, raw);
        self.app.before_input(ctx);
    }

    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        // egui's root `Ui` covers the whole window; the app keeps clear of the system bars and the
        // keyboard, and the strips behind them take the chrome colour.
        let content = ctx.content_rect();
        ui.painter().rect_filled(ctx.viewport_rect(), 0.0, cadcraft_ui_egui::theme::Tokens::get().chrome);
        let mut inside = ui.new_child(egui::UiBuilder::new().max_rect(content));
        self.app.guarded_ui(&mut inside);
        self.sync_clipboard(&ctx);
        // The activity's field opens the keyboard; winit's own text input would open a second one.
        ctx.output_mut(|o| o.ime = None);
        // Saves run on this thread, so a mapped file changed by now is finished: put it back (T740).
        let out = self.docs.as_ref().map(|d| d.borrow_mut().poll(documents::stamp_of)).unwrap_or_default();
        self.act(out);
        let state = self.app.take_field_state(&ctx);
        if let Some(json) = bridge::to_send(&mut self.sent, &state) {
            jni_glue::host_command(self.activity, &json);
        }
    }

    /// T741: the settings the desktop keeps. eframe calls this every 30 s, when the surface goes away
    /// (the app leaves the screen) and at exit.
    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        self.take_messages();
        storage.set_string(cadcraft_ui_egui::options::PROFILE_KEY, self.app.profile_json());
        storage.set_string(cadcraft_ui_egui::PREFS_KEY, self.app.prefs_json());
        storage.set_string(cadcraft_ui_egui::autosave::PREFS_KEY, cadcraft_ui_egui::autosave::prefs_json());
    }

    /// An exit the user asked for (through the close prompt): no recovery copies are needed.
    fn on_exit(&mut self) {
        self.app.shutdown_autosave();
    }

    fn persist_egui_memory(&self) -> bool {
        false
    }
}

/// File format hooks for the engine, which does no reading or writing itself (as the web app's).
fn install_io() {
    // DWG converts in this process, as in the web app: Android can't start a copy of the app as
    // the DWG worker. A hostile DWG can end the app; a separate `:dwg` process would contain that.
    cadcraft_io::dwg_worker::allow_in_process();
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
