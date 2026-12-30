use super::draw::draw_list;
use super::grid::draw_grid;
use crate::chrome::statusext;
use cadcraft_doc::Space;

use super::list::weights;
use super::{CadApp, Color32, Pos2, Rect, Rgb, Shape, Stroke, Tokens, Xf, panes, pos2, scalebar, vec2};

pub(super) fn tile_rects(app: &CadApp, full: Rect) -> Vec<(Rect, cadcraft_engine::ModelTile)> {
    let x = |f: f64| full.left() + full.width() * f.clamp(0.0, 1.0) as f32;
    let y = |f: f64| full.bottom() - full.height() * f.clamp(0.0, 1.0) as f32;
    app.session
        .model_tiles()
        .into_iter()
        .map(|t| (Rect::from_min_max(pos2(x(t.min.x), y(t.max.y)), pos2(x(t.max.x), y(t.min.y))).shrink(1.0), t))
        .collect()
}

/// The world ↔ screen transform of a model tile drawn in `r`, turned a further `rotation`
/// (LAMB's display-only pane rotation, canvas/panes.rs; 0 upstream).
pub(super) fn tile_xf(r: Rect, tile: &cadcraft_engine::ModelTile, rotation: f64) -> Xf {
    Xf { rect: r, center: tile.view.center, scale: f64::from(r.height()) / tile.view.height.max(1e-12), twist: tile.view.twist + rotation }
}

/// LAMB (fork, T759): the tile that shows the canvas's one scale bar: the lowest bottom edge and,
/// among those, the leftmost, current or not. None when untiled.
fn scale_bar_tile(tiles: &[(Rect, cadcraft_engine::ModelTile)]) -> Option<usize> {
    let shown = || tiles.iter().enumerate().filter(|(_, (r, _))| r.width() >= 1.0 && r.height() >= 1.0);
    let lowest = shown().map(|(_, (r, _))| r.bottom()).reduce(f32::max)?;
    // Tiles on one edge can differ by a rounding error.
    shown().filter(|(_, (r, _))| r.bottom() > lowest - 1.0).min_by(|(_, (a, _)), (_, (b, _))| a.left().total_cmp(&b.left())).map(|(i, _)| i)
}

/// Whether the current drawing area shows the scale bar: it is [`scale_bar_tile`], or untiled.
pub(super) fn scale_bar_on_current(tiles: &[(Rect, cadcraft_engine::ModelTile)]) -> bool {
    scale_bar_tile(tiles).and_then(|i| tiles.get(i)).is_none_or(|(_, tile)| tile.active)
}

/// The tiles other than the current one (each with its own view, clipped to it), then the
/// tile borders: thin, and heavy around the current tile.
pub(super) fn draw_tiles(app: &CadApp, ui: &egui::Ui, tiles: &[(Rect, cadcraft_engine::ModelTile)], rots: &[f64], scale_bar: bool) {
    let t = Tokens::get();
    let bg = Rgb(t.canvas.r(), t.canvas.g(), t.canvas.b());
    let spaces = app.session.tile_spaces();
    let bar_tile = if scale_bar { scale_bar_tile(tiles) } else { None };
    for (i, (r, tile)) in tiles.iter().enumerate().filter(|(_, (r, tile))| !tile.active && r.width() >= 1.0 && r.height() >= 1.0) {
        let p = ui.painter_at(*r);
        let xf = tile_xf(*r, tile, panes::rotation(rots, i));
        p.rect_filled(*r, 0.0, t.canvas);
        draw_grid(app, &p, &xf);
        if let Some(list) = panes::list_for(app, i).or(app.canvas.list.as_ref()) {
            draw_list(&p, &xf, list, bg, weights(&app.session, xf.scale));
        }
        panes::draw_overlays(app, &p, &xf, bg, i);
        viewport_label(app, &p, *r, spaces.get(i));
        if bar_tile == Some(i) {
            scalebar::draw(&p, *r, xf.scale, t.crosshair); // LAMB (fork): T363, T759
        }
    }
    let p = ui.painter();
    for (r, tile) in tiles {
        let (w, c) = if tile.active { (2.0, t.accent) } else { (1.0, t.border) };
        p.rect_stroke(*r, 0.0, Stroke::new(w, c), egui::StrokeKind::Outside);
    }
}

/// A small padlock, drawn in code: body plus shackle.
pub(super) fn draw_lock(p: &egui::Painter, c: Pos2, color: Color32) {
    p.rect_filled(Rect::from_center_size(c + vec2(0.0, 1.5), vec2(7.0, 5.0)), 1.0, color);
    p.add(Shape::line(
        vec![pos2(c.x - 2.0, c.y - 1.0), pos2(c.x - 2.0, c.y - 4.0), pos2(c.x + 2.0, c.y - 4.0), pos2(c.x + 2.0, c.y - 1.0)],
        Stroke::new(1.2, color),
    ));
}

/// The UCS icon: its X and Y arms along the current UCS's axes, with a square at the corner for
/// the World UCS.
pub(super) fn draw_ucs_icon(p: &egui::Painter, at: &crate::viewcube::IconPlace) {
    let t = Tokens::get();
    let (o, x, y) = (at.origin, at.x, at.y);
    let arm = crate::viewcube::ARM;
    let st = Stroke::new(1.0, t.canvas_ink);
    p.line_segment([o, o + x * arm], st);
    p.line_segment([o, o + y * arm], st);
    if at.world {
        let h = 4.5;
        let square = vec![o + (x + y) * h, o + (x - y) * h, o - (x + y) * h, o - (x - y) * h];
        p.add(Shape::closed_line(square, st));
    }
    let f = egui::FontId::proportional(13.0);
    p.text(o + x * (arm + 10.0), egui::Align2::CENTER_CENTER, crate::tl!("X"), f.clone(), t.canvas_ink);
    p.text(o + y * (arm + 10.0), egui::Align2::CENTER_CENTER, crate::tl!("Y"), f, t.canvas_ink);
}

/// The top-left label of a drawing area showing `space`: the space's registered name alone (LAMB
/// fork, T759: a view's name), else the view orientation and visual style.
pub(super) fn viewport_label(app: &CadApp, p: &egui::Painter, rect: Rect, space: Option<&Space>) {
    let name = space.and_then(|s| statusext::space_name(app, s));
    p.galley(rect.left_top() + LABEL_INSET, label_galley(p, rect, name.as_deref()), Tokens::get().canvas_ink);
}

const LABEL_INSET: egui::Vec2 = vec2(10.0, 8.0);

fn label_galley(p: &egui::Painter, rect: Rect, name: Option<&str>) -> std::sync::Arc<egui::Galley> {
    match name {
        Some(n) => statusext::name_galley(p, n, rect.width() - 2.0 * LABEL_INSET.x),
        None => p.layout_no_wrap(crate::tl!("+  |  Top  |  2D Wireframe").to_string(), crate::theme::small(), Tokens::get().canvas_ink),
    }
}

pub(super) fn draw_viewcube(app: &mut CadApp, ui: &mut egui::Ui, rect: Rect) {
    let l = crate::viewcube::Layout::new(rect);
    let p = ui.painter_at(rect);
    crate::viewcube::show(app, ui, &l);
    // UCS pill: the current UCS's name and a down chevron, drawn as lines rather than a "⌄"
    // glyph that a UI font may lack (it showed as a box, #1541).
    let pill = l.pill;
    p.rect_filled(pill, 8.0, Color32::from_rgb(0x48, 0x50, 0x5c));
    let ink = Tokens::DARK.canvas_ink;
    let label = p.layout_no_wrap(ucs_pill_text(app), crate::theme::small(), ink);
    let (gap, chevron) = (4.0, 6.0);
    let left = pill.center().x - (label.size().x + gap + chevron) / 2.0;
    let mid = pill.center().y;
    p.galley(pos2(left, mid - label.size().y / 2.0), label.clone(), ink);
    let x = left + label.size().x + gap;
    p.line(vec![pos2(x, mid - 1.5), pos2(x + chevron / 2.0, mid + 1.5), pos2(x + chevron, mid - 1.5)], Stroke::new(1.2, ink));
}

/// The ViewCube pill's label: WCS, or the current UCS's name (cut short); the menu arrow is drawn
/// beside it as lines (#1541).
fn ucs_pill_text(app: &CadApp) -> String {
    let (u, name) = app.session.ucs_named();
    if u.is_world() && name.is_empty() {
        return crate::tl!("WCS").to_string();
    }
    let n = if name.is_empty() { crate::tl!("Unnamed").to_string() } else { name };
    if n.chars().count() > 8 { n.chars().take(7).chain(std::iter::once('…')).collect() } else { n }
}

#[cfg(test)]
mod tests {
    use super::*;
    use cadcraft_engine::{ModelTile, View};
    use cadcraft_geom::Vec2;

    /// Tiles at `rects` (left, top, right, bottom) with tile `active` current.
    fn tiles(rects: &[[f32; 4]], active: usize) -> Vec<(Rect, ModelTile)> {
        let view = || View { center: Vec2::ZERO, height: 10.0, twist: 0.0 };
        rects
            .iter()
            .enumerate()
            .map(|(i, [l, t, r, b])| {
                (Rect::from_min_max(pos2(*l, *t), pos2(*r, *b)), ModelTile { min: Vec2::ZERO, max: Vec2::ZERO, view: view(), active: i == active })
            })
            .collect()
    }

    /// The bar is in tile `want` whichever tile is current, and on the current area only then.
    fn check(rects: &[[f32; 4]], want: usize) {
        for active in 0..rects.len() {
            let t = tiles(rects, active);
            assert_eq!(scale_bar_tile(&t), Some(want), "tile {active} current");
            assert_eq!(scale_bar_on_current(&t), active == want, "tile {active} current");
        }
    }

    #[test]
    fn one_scale_bar_in_the_bottom_left_tile() {
        let (top, bottom) = ([0.0, 0.0, 800.0, 300.0], [0.0, 300.0, 800.0, 600.0]);
        check(&[top, bottom], 1);
        check(&[bottom, top], 0);
        let (left, right) = ([0.0, 0.0, 400.0, 600.0], [400.0, 0.0, 800.0, 600.0]);
        check(&[left, right], 0);
        check(&[right, left], 1);
        // A rounding error in the bottom edges does not move the bar to the right.
        check(&[[400.0, 0.0, 800.0, 600.0001], left], 1);
        check(&[left], 0);
        check(&[[400.0, 0.0, 800.0, 300.0], [0.0, 0.0, 400.0, 300.0], [400.0, 300.0, 800.0, 600.0], [0.0, 300.0, 400.0, 600.0]], 3);
        // Three tiles, the left one ending above the bottom: the lowest edge wins.
        check(&[[0.0, 0.0, 400.0, 500.0], [400.0, 0.0, 800.0, 300.0], [400.0, 300.0, 800.0, 600.0]], 2);
    }

    #[test]
    fn an_untiled_canvas_shows_the_bar() {
        assert_eq!(scale_bar_tile(&[]), None);
        assert!(scale_bar_on_current(&[]));
    }

    #[test]
    fn a_named_tile_shows_its_name_alone_cut_to_the_tile() {
        let mut h = egui_kittest::Harness::builder().with_size(vec2(400.0, 100.0)).build_ui(|ui| {
            let p = ui.painter();
            let wide = Rect::from_min_size(pos2(0.0, 0.0), vec2(400.0, 100.0));
            let narrow = Rect::from_min_size(pos2(0.0, 0.0), vec2(80.0, 100.0));
            assert_eq!(label_galley(p, wide, None).job.text, "+  |  Top  |  2D Wireframe");
            let short = label_galley(p, wide, Some("Section A-A"));
            assert_eq!(short.job.text, "Section A-A");
            assert!(!short.elided);
            let long = label_galley(p, narrow, Some("Ground Floor Reflected Ceiling Plan"));
            assert!(long.elided, "cut");
            assert!(long.size().x <= 60.0, "{} px in a 60 px space", long.size().x);
        });
        h.run();
    }
}
