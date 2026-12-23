//! LAMB (fork, T770): opening, importing or inserting a file that lost something shows one window
//! saying what; a clean file and a programmatic call show none. In its own binary: the engine's
//! I/O hooks are set once per process, and these tests need the real reader.

use cadcraft_engine::Session;
use cadcraft_engine::cmd::file::{IoHooks, set_io};
use cadcraft_ui_egui::{CadApp, Services, cmdline};
use egui::{Key, vec2};
use egui_kittest::Harness;
use egui_kittest::kittest::Queryable;
use serde_json::json;

#[path = "support/temp_dir.rs"]
mod temp_dir;

use temp_dir::TempDir;

const LOSSY: &str = "0 SECTION|2 TABLES|0 TABLE|2 STYLE|0 STYLE|2 USED|70 0|3 no-such-font-a.ttf|0 STYLE|2 UNUSED|70 0|3 no-such-font-b.ttf|\
0 ENDTAB|0 ENDSEC|0 SECTION|2 ENTITIES|0 TEXT|8 0|10 0|20 0|40 1|1 Note|7 USED|0 FOO|8 0|100 FooEntity|0 ENDSEC|0 EOF";
const TITLE: &str = "lossy.dxf: some things changed";

fn lossy() -> String {
    LOSSY.split('|').map(|g| g.split_once(' ').unwrap()).map(|(code, value)| format!("{code}\n{value}\n")).collect()
}

fn hooks() {
    set_io(IoHooks {
        read: |b, name| cadcraft_io::read(b, name).map_err(|e| e.to_string()),
        write: |d, name| cadcraft_io::write(d, name).map_err(|e| e.to_string()),
        plot: None,
    });
}

fn files(tag: &str) -> (TempDir, String, String) {
    hooks();
    let dir = TempDir::new(tag);
    let mut s = Session::new();
    s.execute("line", &json!({"points": [[1, 2], [3, 4]]})).unwrap();
    let clean = dir.file("clean.dxf", cadcraft_io::write_dxf(s.doc().unwrap()));
    let lossy = dir.file("lossy.dxf", lossy());
    (dir, lossy, clean)
}

fn harness(services: Services, phone: bool) -> Harness<'static, CadApp> {
    let mut app = CadApp::new(Session::new(), services);
    app.ui.start_tab = false;
    app.set_phone_default(phone);
    let size = if phone { vec2(360.0, 640.0) } else { vec2(1000.0, 760.0) };
    let mut h = Harness::builder().with_context_setup(cadcraft_ui_egui::framework::install_headless).with_size(size).build_ui_state(
        |ui, app: &mut CadApp| {
            app.logic(&ui.ctx().clone());
            app.ui(ui);
        },
        app,
    );
    h.run_steps(5);
    h
}

fn type_line(h: &mut Harness<'_, CadApp>, line: &str) {
    h.state_mut().cmd.buffer = line.to_string();
    cmdline::submit(h.state_mut());
    h.run_steps(2);
}

fn check_window(h: &mut Harness<'_, CadApp>) {
    h.run_steps(3);
    assert!(h.state().shows_modal());
    h.get_by_label(TITLE);
    h.get_by_label("Shown in another font");
    h.get_by_label_contains("no-such-font-a.ttf, shown in ");
    h.get_by_label("Kept, but cannot be edited here");
    h.get_by_label("FOO × 1");
    assert!(h.query_by_label("Left out").is_none());
    assert!(h.query_by_label_contains("no-such-font-b").is_none());
    assert!(h.state().session.log.iter().any(|l| l.contains("FOO × 1")), "{:?}", h.state().session.log);
}

/// Close the window with `key`, which reaches nothing else.
fn close(h: &mut Harness<'_, CadApp>, key: Key) {
    let started = h.state().session.commands_started;
    h.key_press(key);
    h.run_steps(3);
    assert!(h.query_by_label(TITLE).is_none(), "{key:?} closes it");
    assert!(!h.state().shows_modal());
    assert_eq!(h.state().session.commands_started, started, "{key:?} started a command");
}

#[test]
fn opening_a_lossy_file_shows_the_window_and_a_clean_one_does_not() {
    let (_dir, lossy, clean) = files("loss-open");
    for phone in [false, true] {
        for key in [Key::Enter, Key::Escape] {
            let mut h = harness(Services::default(), phone);
            h.state_mut().open_bytes("clean.dxf", &std::fs::read(&clean).unwrap());
            h.run_steps(3);
            assert!(!h.state().shows_modal() && h.state().read_loss.is_empty());

            h.state_mut().open_bytes("lossy.dxf", &std::fs::read(&lossy).unwrap());
            assert!(h.state().status.is_none(), "the status bar no longer says the first warning");
            check_window(&mut h);
            if phone {
                let ok = h.get_by_label("OK").rect();
                assert!(h.ctx.content_rect().contains_rect(ok), "{ok:?}");
            }
            close(&mut h, key);
        }
    }
}

#[test]
fn programmatic_calls_show_none() {
    let (_dir, lossy, _) = files("loss-program");
    let mut h = harness(Services::default(), false);
    for (cmd, p) in [("open", json!({"path": lossy})), ("import", json!({"path": lossy})), ("insert", json!({"file": lossy, "at": [0, 0]}))] {
        assert!(h.state_mut().session.execute(cmd, &p).unwrap().get("losses").is_some());
        assert!(h.state_mut().run(cmd, p).unwrap().get("losses").is_some());
        h.run_steps(2);
        assert!(h.state().read_loss.is_empty() && !h.state().shows_modal(), "{cmd}");
    }
}

#[test]
fn import_from_the_menu_shows_it() {
    let (_dir, lossy, _) = files("loss-import");
    let mut h = harness(Services { pick_open: Some(Box::new(move || Some(lossy.clone()))), ..Services::default() }, false);
    h.state_mut().start("import");
    check_window(&mut h);
    close(&mut h, Key::Enter);
}

#[test]
fn a_typed_insert_shows_it_once_after_the_command_ends() {
    let (_dir, lossy, _) = files("loss-insert");
    let mut h = harness(Services::default(), false);
    for shown in [true, false] {
        h.state_mut().session.start("-insert").unwrap();
        type_line(&mut h, &format!("part={lossy}"));
        assert!(h.state().session.running.is_some(), "{:?}", h.state().session.log);
        assert!(!h.state().shows_modal(), "not over INSERT's own prompts");
        h.state_mut().session.cancel();
        if shown {
            check_window(&mut h);
            close(&mut h, Key::Enter);
        } else {
            h.run_steps(3);
            assert!(!h.state().shows_modal(), "the same file says it once");
        }
    }
}

/// The question whether to open a dynamic block's drawing in the Block Editor comes first.
#[test]
fn it_waits_behind_the_block_editor_question() {
    let (_dir, lossy, _) = files("loss-authoring");
    let mut h = harness(Services::default(), false);
    h.state_mut().open_bytes("lossy.dxf", &std::fs::read(&lossy).unwrap());
    h.state_mut().ui.dialog = Some("authoring".into());
    h.run_steps(3);
    assert!(h.query_by_label(TITLE).is_none());
    h.state_mut().ui.dialog = None;
    check_window(&mut h);
}
