//! LAMB (fork-only, T769): the drop-down at the top left corner of the one selected layout viewport.
//! It shows the first Properties row that has choices ([`props_ext::rows_for`]) and runs the chosen
//! one as that row does. It is a widget over the canvas: output never carries it, and the canvas gets
//! none of its clicks.

use std::sync::Arc;

use cadcraft_doc::{EntityKind, Handle, Space};
use egui::{Pos2, Rect, Stroke, Vec2, pos2, vec2};

use super::Xf;
use crate::CadApp;
use crate::chrome::statusext;
use crate::palettes::props_ext::{self, PropRow};
use crate::theme::Tokens;

const HEIGHT: f32 = 20.0;
/// The narrowest it gets, however small the viewport is on screen.
const MIN_WIDTH: f32 = 40.0;
/// How far inside the corner it sits, which leaves the corner's own grip free.
const INSET: f32 = 8.0;
const PAD: f32 = 7.0;
const CHEVRON: f32 = 7.0;
/// Everything in the control but the name.
const TRIM: f32 = 3.0 * PAD + CHEVRON;
const LIST_HEIGHT: f32 = 320.0;

/// The drawing, its revision and the viewport a row was read for.
type Key = (u64, u64, Handle);

/// Where a control `natural` points wide goes: inside the top left corner of the part of `vp` that
/// `canvas` shows, wholly on the canvas. `None` when no part of `vp` is on it.
fn place(vp: Rect, canvas: Rect, natural: f32) -> Option<Rect> {
    let seen = vp.intersect(canvas);
    if !seen.is_positive() {
        return None;
    }
    let size = vec2(natural.min(seen.width() - 2.0 * INSET).max(MIN_WIDTH), HEIGHT);
    let at = (seen.min + Vec2::splat(INSET)).min(canvas.max - size).max(canvas.min);
    Some(Rect::from_min_size(at, size))
}

/// The one selected viewport of the sheet on screen and its box on it, while nothing else is going
/// on: no command, prompt, press or selection window, and no viewport entered.
fn target(app: &CadApp, xf: &Xf) -> Option<(Key, Rect)> {
    let s = &app.session;
    if s.running.is_some() || s.prompting() || s.pending_window.is_some() || app.canvas.press.is_some() {
        return None;
    }
    let st = s.state().ok()?;
    let [h] = st.selection.as_slice() else { return None };
    if st.mspace.is_some() || !matches!(st.space, Space::Paper(_)) || st.doc.space_of(*h).as_ref() != Some(&st.space) {
        return None;
    }
    let EntityKind::Viewport(vp) = &st.doc.entity(*h)?.kind else { return None };
    let corner = |sx: f64, sy: f64| xf.to_screen(cadcraft_geom::Vec2::new(vp.center.x + sx * vp.width / 2.0, vp.center.y + sy * vp.height / 2.0));
    Some(((st.uid, st.revision, *h), Rect::from_two_pos(corner(-1.0, -1.0), corner(1.0, 1.0))))
}

/// The Properties row with choices, read once per drawing revision and viewport.
fn row(app: &CadApp, ctx: &egui::Context, key: Key) -> Option<Arc<PropRow>> {
    type Kept = (Key, Option<Arc<PropRow>>);
    let id = egui::Id::unique("lamb-vpchoice-row");
    if let Some((k, row)) = ctx.data(|d| d.get_temp::<Kept>(id))
        && k == key
    {
        return row;
    }
    let row = props_ext::rows_for(app, 0).and_then(|(g, _)| g.rows.into_iter().find(|r| !r.choices.is_empty())).map(Arc::new);
    ctx.data_mut(|d| d.insert_temp::<Kept>(id, (key, row.clone())));
    row
}

/// The control's id for viewport `h`.
fn control_id(h: Handle) -> egui::Id {
    egui::Id::unique(("lamb-vpchoice", h))
}

/// Draw the control and run what is chosen from it; `xf` is the sheet's transform and `rect` the
/// canvas. Returns where it was drawn.
pub(super) fn show(app: &mut CadApp, ui: &egui::Ui, xf: &Xf, rect: Rect) -> Option<Rect> {
    let (key, vp) = target(app, xf)?;
    let row = row(app, ui.ctx(), key)?;
    let t = Tokens::get();
    let p = ui.painter_at(rect);
    let natural = p.layout_no_wrap(row.value.clone(), crate::theme::small(), t.text).size().x.ceil() + TRIM;
    let at = place(vp, rect, natural)?;
    // Drags too, or the canvas below would take the press as the start of one.
    let resp = super::of_this_drawing(app, ui.interact(at, control_id(key.2), egui::Sense::click_and_drag()));
    resp.widget_info(|| egui::WidgetInfo::labeled(egui::Role::ComboBox, true, &row.value));
    p.rect_filled(at, 3.0, if resp.hovered() { t.cmd_keyword_hover } else { t.cmd_bg });
    p.rect_stroke(at, 3.0, Stroke::new(1.0, t.cmd_border), egui::StrokeKind::Inside);
    let name = statusext::name_galley(&p, &row.value, at.width() - TRIM);
    p.galley_with_override_text_color(pos2(at.left() + PAD, at.center().y - name.size().y / 2.0), name, t.text);
    let tip: Pos2 = pos2(at.right() - PAD - CHEVRON / 2.0, at.center().y + 2.0);
    p.line(vec![tip - vec2(CHEVRON / 2.0, 4.0), tip, tip + vec2(CHEVRON / 2.0, -4.0)], Stroke::new(1.2, t.text));

    let mut chosen = None;
    egui::Popup::menu(&resp).show(|ui| {
        egui::ScrollArea::vertical().max_height(LIST_HEIGHT).show(ui, |ui| {
            for (label, id, params) in &row.choices {
                if ui.button(label.as_str()).clicked() {
                    chosen = Some((id, params));
                    ui.close();
                }
            }
        });
    });
    if let Some((id, params)) = chosen {
        let _ = app.run(id, params.clone());
    }
    Some(at)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::palettes::props_ext::tests::register;
    use cadcraft_engine::Session;
    use serde_json::json;

    const CANVAS: Rect = Rect { min: Pos2::ZERO, max: pos2(1200.0, 800.0) };

    fn r(x0: f32, y0: f32, x1: f32, y1: f32) -> Rect {
        Rect::from_min_max(pos2(x0, y0), pos2(x1, y1))
    }

    #[test]
    fn it_sits_inside_the_corner_and_a_long_name_is_cut_to_the_viewport() {
        assert_eq!(place(r(100.0, 200.0, 500.0, 600.0), CANVAS, 90.0), Some(r(108.0, 208.0, 198.0, 228.0)));
        assert_eq!(place(r(100.0, 200.0, 500.0, 600.0), CANVAS, 900.0), Some(r(108.0, 208.0, 492.0, 228.0)));
        let tiny = place(r(100.0, 200.0, 104.0, 203.0), CANVAS, 90.0).unwrap();
        assert_eq!(tiny.size(), vec2(MIN_WIDTH, HEIGHT));
    }

    #[test]
    fn with_the_corner_off_screen_it_stays_on_the_canvas_over_the_viewport() {
        assert_eq!(place(r(-300.0, -50.0, 500.0, 600.0), CANVAS, 90.0), Some(r(8.0, 8.0, 98.0, 28.0)));
        assert_eq!(place(r(-300.0, 200.0, 500.0, 600.0), CANVAS, 90.0), Some(r(8.0, 208.0, 98.0, 228.0)));
        // Only a sliver shows at the bottom right: the control is still whole.
        let at = place(r(1195.0, 795.0, 1500.0, 900.0), CANVAS, 90.0).unwrap();
        assert!(CANVAS.contains_rect(at), "{at:?}");
    }

    #[test]
    fn a_viewport_off_screen_has_no_control() {
        assert_eq!(place(r(-300.0, 0.0, -10.0, 100.0), CANVAS, 90.0), None);
        assert_eq!(place(r(0.0, 900.0, 100.0, 1000.0), CANVAS, 90.0), None);
    }

    /// One frame of the canvas with `events`.
    fn frame(app: &mut CadApp, ctx: &egui::Context, time: &mut f64, events: Vec<egui::Event>) {
        *time += 0.05;
        let raw = egui::RawInput { screen_rect: Some(CANVAS), time: Some(*time), events, ..Default::default() };
        ctx.run_ui(raw, |ui| super::super::show(app, ui)).textures_delta.clear();
    }

    fn click(app: &mut CadApp, ctx: &egui::Context, time: &mut f64, at: Pos2) {
        let button =
            |pressed| egui::Event::PointerButton { pos: at, button: egui::PointerButton::Primary, pressed, modifiers: egui::Modifiers::NONE };
        // Well after the last click, so two never make a double-click.
        *time += 1.0;
        frame(app, ctx, time, vec![egui::Event::PointerMoved(at)]);
        frame(app, ctx, time, vec![button(true)]);
        frame(app, ctx, time, vec![button(false)]);
        frame(app, ctx, time, vec![]);
    }

    /// Where viewport `h`'s control was drawn in the last frame.
    fn drawn(ctx: &egui::Context, h: Handle) -> Option<Rect> {
        ctx.viewport(|v| v.prev_pass.widgets.get(control_id(h)).map(|w| w.rect))
    }

    /// A sheet with two viewports, the first selected, after a frame.
    fn sheet() -> (CadApp, egui::Context, f64, [Handle; 2]) {
        register();
        let mut s = Session::new();
        s.execute("layout.new", &json!({ "name": "S", "viewport": false })).unwrap();
        s.execute("layout.set", &json!({ "name": "S" })).unwrap();
        let made = s.execute("mview", &json!({ "count": 2, "p1": [20, 20], "p2": [220, 120] })).unwrap();
        let hs = [0, 1].map(|i| Handle::parse_hex(made["viewports"][i].as_str().unwrap()).unwrap());
        s.set_selection(vec![hs[0]]);
        s.settings.pickadd = true;
        let mut app = CadApp::new(s, crate::Services::default());
        app.canvas.zoom_pending = false;
        let view = cadcraft_engine::View { center: cadcraft_geom::Vec2::new(120.0, 70.0), height: 200.0, twist: 0.0 };
        app.session.state_mut().unwrap().set_view_quiet(view);
        let (ctx, mut time) = (egui::Context::default(), 0.0);
        for _ in 0..3 {
            frame(&mut app, &ctx, &mut time, vec![]);
        }
        (app, ctx, time, hs)
    }

    #[test]
    fn choosing_from_it_runs_the_rows_command_and_keeps_the_selection() {
        let (mut app, ctx, mut time, [h, _]) = sheet();
        let at = drawn(&ctx, h).expect("the selected viewport's control");
        click(&mut app, &ctx, &mut time, at.center());
        assert_eq!(app.session.selection(), vec![h], "the press reached only the control");
        assert!(app.session.pending_window.is_none() && app.session.running.is_none());
        assert!(egui::Popup::is_any_open(&ctx), "its list is open");
        // The list's one choice turns PICKADD off.
        click(&mut app, &ctx, &mut time, pos2(at.left() + 16.0, at.bottom() + 16.0));
        assert!(!app.session.settings.pickadd);
        assert_eq!(app.session.selection(), vec![h]);
        assert!(app.session.pending_window.is_none() && !egui::Popup::is_any_open(&ctx));
    }

    #[test]
    fn it_shows_the_rows_value() {
        let (app, ctx, _, [h, _]) = sheet();
        let (key, _) = target(&app, app.canvas.xf.as_ref().unwrap()).unwrap();
        assert_eq!(key.2, h);
        assert_eq!(row(&app, &ctx, key).unwrap().value, "On");
    }

    #[test]
    fn two_viewports_a_command_or_an_entered_viewport_show_none() {
        let (mut app, ctx, mut time, [a, b]) = sheet();
        let mut shown = |app: &mut CadApp| {
            frame(app, &ctx, &mut time, vec![]);
            [a, b].map(|h| drawn(&ctx, h).is_some())
        };
        assert_eq!(shown(&mut app), [true, false]);
        app.session.set_selection(vec![a, b]);
        assert_eq!(shown(&mut app), [false, false], "two selected");
        app.session.set_selection(vec![b]);
        assert_eq!(shown(&mut app), [false, true]);
        app.session.start("line").unwrap();
        app.session.set_selection(vec![b]);
        assert_eq!(shown(&mut app), [false, false], "a command runs");
        app.session.cancel();
        app.session.set_selection(vec![b]);
        assert_eq!(shown(&mut app), [false, true]);
        app.session.state_mut().unwrap().mspace = Some(a);
        assert_eq!(shown(&mut app), [false, false], "a viewport is entered");
        app.session.state_mut().unwrap().mspace = None;
        app.session.set_selection(vec![]);
        assert_eq!(shown(&mut app), [false, false], "nothing selected");
    }
}
