//! The detail libraries (LAMB T612): details saved as drawing files, offered by DETAILTAG below the
//! drawing's own.
//!
//! A saved detail is one drawing, `<library>/<Plan|Section>/[<Type>/]<name>.dwg` (a `.dxf` is listed
//! too): `Plan` or `Section` is its cut direction, `<Type>` any folder the user made, and the file's
//! name is the detail's name. Listing opens no file. Two libraries, in this order:
//!
//! - **project** — the folder `details` beside the saved drawing ([`project_folder`]);
//! - **company** — one folder per user, `companyDetails` in `lamb.json` ([`crate::prefs`]).
//!
//! Commands, neither an undo step:
//!
//! - `detailsave {viewId?, to?: "project"|"company", type?, overwrite?}` (LAMB ▸ Details ▸ Save
//!   Detail): writes the detail (default: the edited one) and returns `{path, name, type}`. An existing
//!   file is refused without `overwrite`. Interactively `Save detail to [Project/Company] <Project>`,
//!   `Enter type (a folder name) or . for none <last>`, `Replace the saved <name>? [Yes/No] <No>` when
//!   the file exists, and `Enter company details folder` when Company is chosen with none set.
//! - `detaillibrary {company?: path|null}` (LAMB ▸ Details ▸ Detail Library): lists both libraries as
//!   `{project, company, details: [{name, direction, type, path, library}]}`; `company` sets the
//!   company folder, `null` clears it.
//!
//! [`copy_detail`] carries a detail from one drawing to another, for the save and for the tag that
//! uses a saved one: the view, its block's entities with fresh handles, and what they use by name —
//! layers, linetypes, styles and nested blocks, where a name the target has keeps the target's
//! version. Handles inside the entities (repeat members, hatch sources, dimension associations,
//! constraints) follow the copies. The copy is the target drawing's own detail: nothing links it to
//! the file.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use cadcraft_constraints::expr;
use cadcraft_doc::{AssocSnap, Block, Constraint, Drawing, Entity, EntityKind, HVal, Handle, Parameter, Space};
use cadcraft_engine::cmd::{clear_library_cache, read_library_file};
use cadcraft_engine::file_access::{check_read, check_write};
use cadcraft_engine::{Accept, Input, Interactive, Prompt, Result, Session, Step};
use lamb_core::geometry::tolerance::TOLERANCE;
use lamb_core::model::{AnyView, CutDirection, DetailView, Id};
use serde::Serialize;
use serde_json::{Value, json};

use crate::commands::{bad, edited_view, id_value, other};
use crate::schema::{read_document, read_entity_data, set_entity_data, view_block_name, write_document};
use crate::views::create_view;

type Res<T> = std::result::Result<T, String>;

const SAVE: &str = "detailsave";
const LIBRARY: &str = "detaillibrary";
const COMPANY_KEY: &str = "companyDetails";
const UNSAVED: &str = "Save the drawing first: project details go in a folder beside it.";
const NO_COMPANY: &str = "No company details folder is set: set one with DETAILLIBRARY.";
/// Most files one library lists, and most folder entries looked at in one folder.
const MAX_FILES: usize = 2000;
const MAX_SCANNED: usize = 20_000;

/// The type the last DETAILSAVE used, offered as the next one's default.
static LAST_TYPE: Mutex<String> = Mutex::new(String::new());

// ---------------- the libraries ----------------

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Tier {
    Project,
    Company,
}

impl Tier {
    pub(crate) fn word(self) -> &'static str {
        match self {
            Tier::Project => "project",
            Tier::Company => "company",
        }
    }
}

/// One saved detail.
#[derive(Clone, Debug, PartialEq)]
pub(crate) struct Saved {
    pub name: String,
    pub direction: CutDirection,
    /// The type folder; empty for none.
    pub kind: String,
    pub path: String,
    pub tier: Tier,
}

fn direction_folder(dir: CutDirection) -> &'static str {
    if dir == CutDirection::Vertical { "Section" } else { "Plan" }
}

/// `details` beside the drawing's file; none for an unsaved drawing.
pub(crate) fn project_folder(s: &Session) -> Option<PathBuf> {
    let path = s.state().ok()?.path.clone()?;
    Some(Path::new(&path).parent()?.join("details"))
}

/// The user's company details folder, when set.
pub(crate) fn company_folder() -> Option<PathBuf> {
    crate::prefs::get::<String>(COMPANY_KEY).filter(|p| !p.trim().is_empty()).map(PathBuf::from)
}

/// Sets the company folder to an existing folder, or clears it.
fn set_company(path: Option<&str>) -> Res<()> {
    if let Some(p) = path {
        check_read(p)?;
        if !Path::new(p).is_dir() {
            return Err(format!("No such folder: {p}"));
        }
    }
    crate::prefs::set(COMPANY_KEY, path.as_ref())
}

/// The folder's entries by name; none when it is missing or may not be read.
fn entries(dir: &Path) -> Vec<PathBuf> {
    if check_read(dir).is_err() {
        return Vec::new();
    }
    let Ok(read) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut out: Vec<PathBuf> = read.take(MAX_SCANNED).filter_map(|e| e.ok()).map(|e| e.path()).collect();
    out.sort_by_key(|p| p.to_string_lossy().to_lowercase());
    out
}

/// The drawings directly in `dir`, one per name (`x.dwg` before `x.dxf`).
fn drawings_in(dir: &Path, direction: CutDirection, kind: &str, tier: Tier, out: &mut Vec<Saved>) {
    let mut seen = HashSet::new();
    for p in entries(dir) {
        let drawing = p.extension().is_some_and(|e| e.eq_ignore_ascii_case("dwg") || e.eq_ignore_ascii_case("dxf"));
        let (Some(name), Some(path)) = (p.file_stem().and_then(|n| n.to_str()), p.to_str()) else { continue };
        if drawing && p.is_file() && out.len() < MAX_FILES && seen.insert(name.to_lowercase()) {
            out.push(Saved { name: name.to_owned(), direction, kind: kind.to_owned(), path: path.to_owned(), tier });
        }
    }
}

/// The details of one library drawn `direction`'s way: the ones with no type first, then by type.
fn list_folder(root: &Path, direction: CutDirection, tier: Tier) -> Vec<Saved> {
    let dir = root.join(direction_folder(direction));
    let mut out = Vec::new();
    drawings_in(&dir, direction, "", tier, &mut out);
    for sub in entries(&dir).into_iter().filter(|p| p.is_dir()) {
        if let Some(kind) = sub.file_name().and_then(|n| n.to_str()) {
            drawings_in(&sub, direction, kind, tier, &mut out);
        }
    }
    out
}

/// Every saved detail drawn `direction`'s way, project before company, nothing hidden.
fn list(s: &Session, direction: CutDirection) -> Vec<Saved> {
    let mut out = project_folder(s).map(|d| list_folder(&d, direction, Tier::Project)).unwrap_or_default();
    out.extend(company_folder().map(|d| list_folder(&d, direction, Tier::Company)).unwrap_or_default());
    out
}

/// What DETAILTAG offers from the libraries: a name in `own` (the drawing's details) or in the
/// project library hides the same name further down.
pub(crate) fn offered(s: &Session, direction: CutDirection, own: &[String]) -> Vec<Saved> {
    let own: HashSet<String> = own.iter().map(|n| n.to_lowercase()).collect();
    let all = list(s, direction);
    let project: HashSet<String> = all.iter().filter(|e| e.tier == Tier::Project).map(|e| e.name.to_lowercase()).collect();
    all.into_iter()
        .filter(|e| {
            let n = e.name.to_lowercase();
            !own.contains(&n) && (e.tier == Tier::Project || !project.contains(&n))
        })
        .collect()
}

/// A saved detail read from its file: the drawing, the detail's view in it and its name, which is
/// the file's.
pub(crate) struct Loaded {
    pub drawing: Arc<Drawing>,
    pub view: Id,
    pub name: String,
}

/// Reads the detail saved at `path`, which must be drawn `direction`'s way.
pub(crate) fn load(path: &str, direction: CutDirection) -> Res<Loaded> {
    let drawing = read_library_file(path).map_err(|e| format!("Cannot read {path}: {e}"))?;
    let name = Path::new(path).file_stem().and_then(|n| n.to_str()).unwrap_or(path).to_owned();
    let doc = read_document(&drawing).map_err(|e| format!("Cannot read {path}: {e}"))?;
    let details: Vec<&DetailView> = doc
        .views
        .iter()
        .filter_map(|v| match v {
            AnyView::Detail(d) if d.cut_direction == direction => Some(d),
            _ => None,
        })
        .collect();
    let found = match details.as_slice() {
        [one] => Some(one.id),
        many => many.iter().find(|d| d.name.eq_ignore_ascii_case(&name)).map(|d| d.id),
    };
    let view = found.ok_or_else(|| format!("{path} holds no {} detail", direction_folder(direction).to_lowercase()))?;
    Ok(Loaded { drawing, view, name })
}

// ---------------- the copy ----------------

fn up(n: &str) -> String {
    n.to_ascii_uppercase()
}

/// Notes, in upper case, every string `x` holds outside its written text and its extension data:
/// a superset of the names of the layers, linetypes, styles and blocks it uses.
fn note_names(x: &impl Serialize, out: &mut HashSet<String>) {
    fn walk(v: &Value, out: &mut HashSet<String>) {
        match v {
            Value::String(t) => {
                out.insert(up(t.trim()));
            }
            Value::Array(a) => a.iter().for_each(|v| walk(v, out)),
            Value::Object(o) => {
                for (k, v) in o {
                    let written = v.is_string() && matches!(k.as_str(), "text" | "value" | "content" | "contents" | "description" | "prompt" | "tag");
                    if !written && !matches!(k.as_str(), "ext" | "xdata") {
                        walk(v, out);
                    }
                }
            }
            _ => {}
        }
    }
    if let Ok(v) = serde_json::to_value(x) {
        walk(&v, out);
    }
}

/// Takes from `theirs` the entries `used` names that are not yet in `taken`, noting what they use
/// in turn. True when it took any.
fn take_used<T: Clone + Serialize>(theirs: &[T], name: fn(&T) -> &str, used: &mut HashSet<String>, taken: &mut BTreeMap<String, T>) -> bool {
    let before = taken.len();
    for t in theirs {
        let n = up(name(t));
        if used.contains(&n) && !taken.contains_key(&n) {
            note_names(t, used);
            taken.insert(n, t.clone());
        }
    }
    taken.len() > before
}

/// Adds the entries of `src`'s tables that `ents` and the blocks they reference use and `to` lacks;
/// returns those blocks, by upper-case name.
fn copy_tables(src: &Drawing, to: &mut Drawing, ents: &[Entity]) -> BTreeMap<String, Arc<Block>> {
    let mut used = HashSet::new();
    ents.iter().for_each(|e| note_names(e, &mut used));
    let mut blocks: BTreeMap<String, Arc<Block>> = BTreeMap::new();
    let (mut layers, mut linetypes, mut texts) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    let (mut dims, mut mleaders, mut tables, mut mlines) = (BTreeMap::new(), BTreeMap::new(), BTreeMap::new(), BTreeMap::new());
    loop {
        let mut more = false;
        for b in src.blocks.values() {
            let n = up(&b.name);
            // A view's block is never part of a detail.
            if used.contains(&n) && !n.starts_with("LAMB_") && !blocks.contains_key(&n) {
                b.entities.iter().for_each(|e| note_names(&**e, &mut used));
                blocks.insert(n, b.clone());
                more = true;
            }
        }
        more |= take_used(&src.layers, |t| &t.name, &mut used, &mut layers);
        more |= take_used(&src.linetypes, |t| &t.name, &mut used, &mut linetypes);
        more |= take_used(&src.text_styles, |t| &t.name, &mut used, &mut texts);
        more |= take_used(&src.dim_styles, |t| &t.name, &mut used, &mut dims);
        more |= take_used(&src.mleader_styles, |t| &t.name, &mut used, &mut mleaders);
        more |= take_used(&src.table_styles, |t| &t.name, &mut used, &mut tables);
        more |= take_used(&src.mline_styles, |t| &t.name, &mut used, &mut mlines);
        if !more {
            break;
        }
    }
    let lacks = |have: bool| !have;
    for t in layers.into_values() {
        if lacks(to.layer(&t.name).is_some()) {
            to.layers.push(t);
        }
    }
    for t in linetypes.into_values() {
        if lacks(to.linetype(&t.name).is_some()) {
            to.linetypes.push(t);
        }
    }
    for t in texts.into_values() {
        if lacks(to.text_style(&t.name).is_some()) {
            to.text_styles.push(t);
        }
    }
    for t in dims.into_values() {
        if lacks(to.dim_style(&t.name).is_some()) {
            to.dim_styles.push(t);
        }
    }
    for t in tables.into_values() {
        if lacks(to.table_styles.by_name(&t.name).is_some()) {
            to.table_styles.push(t);
        }
    }
    for (n, t) in mleaders {
        if lacks(to.mleader_styles.iter().any(|x| up(&x.name) == n)) {
            to.mleader_styles.push(t);
        }
    }
    for (n, t) in mlines {
        if lacks(to.mline_styles.iter().any(|x| up(&x.name) == n)) {
            to.mline_styles.push(t);
        }
    }
    blocks
}

/// The copied blocks' names in the target, by upper-case source name.
type Renames = HashMap<String, String>;

/// Points `e`'s handles and block names at the copies. A dimension association or hatch boundary
/// that names an object left behind is dropped.
fn point_at_copies(e: &mut Entity, map: &HashMap<Handle, Handle>, blocks: &Renames) {
    let rename = |n: &mut String| {
        if let Some(to) = blocks.get(&up(n)) {
            n.clone_from(to);
        }
    };
    match &mut e.kind {
        EntityKind::Insert(i) => rename(&mut i.block),
        EntityKind::MLeader(m) => {
            if let Some(b) = &mut m.block {
                rename(&mut b.block);
            }
        }
        EntityKind::Dimension(dm) => {
            if let Some(b) = &mut dm.block {
                rename(b);
            }
            dm.assoc.retain_mut(|a| {
                let Some(h) = map.get(&a.handle) else { return false };
                a.handle = *h;
                if let AssocSnap::Intersection { other } = &mut a.snap {
                    let Some(o) = map.get(other) else { return false };
                    *other = *o;
                }
                true
            });
        }
        EntityKind::Hatch(h) => {
            if h.loops.iter().flat_map(|l| &l.sources).all(|x| map.contains_key(x)) {
                for x in h.loops.iter_mut().flat_map(|l| &mut l.sources) {
                    if let Some(to) = map.get(x) {
                        *x = *to;
                    }
                }
            } else {
                h.associative = false;
                h.loops.iter_mut().for_each(|l| l.sources.clear());
            }
        }
        _ => {}
    }
}

/// The entity's LAMB data for the copy: repeat members follow the copies; what names another
/// view, or the sweep that drew it, stays behind.
fn rewrite_data(e: &mut Entity, map: &HashMap<Handle, Handle>) -> Res<()> {
    let mut data = read_entity_data(&e.common).map_err(|e| e.to_string())?;
    if let Some(r) = &mut data.repeat {
        r.members = r.members.iter().filter_map(|m| map.get(&Handle(m.0))).map(|h| Id(h.0)).collect();
    }
    data.ai_origin = None;
    data.view_id = None;
    data.assembly_of = None;
    data.hole = None;
    set_entity_data(&mut e.common, &data).map_err(|e| e.to_string())
}

/// Defines the blocks in `to` that it lacks. A generated block (`*D3`) whose name is taken gets a
/// fresh one; a named block `to` already has stays as it is.
fn copy_blocks(to: &mut Drawing, blocks: &BTreeMap<String, Arc<Block>>) -> Renames {
    let mut names = Renames::new();
    let mut fresh: Vec<(String, &Arc<Block>)> = Vec::new();
    for (key, b) in blocks {
        let name = match to.block(&b.name) {
            None => b.name.clone(),
            Some(_) if b.anonymous || b.name.starts_with('*') => {
                to.anonymous_block_name(&b.name.chars().take_while(|c| !c.is_ascii_digit()).collect::<String>())
            }
            Some(_) => continue,
        };
        // The name is taken now, so the next generated one differs.
        to.blocks.insert(name.clone(), Arc::new(Block::new(&name)));
        names.insert(key.clone(), name.clone());
        fresh.push((name, b));
    }
    for (name, b) in fresh {
        let map: HashMap<Handle, Handle> = b.entities.iter().map(|e| (e.handle, to.new_handle())).collect();
        let mut copy = (**b).clone();
        copy.name.clone_from(&name);
        copy.entities = Default::default();
        for e in b.entities.iter() {
            let mut e = (**e).clone();
            if let Some(h) = map.get(&e.handle) {
                e.handle = *h;
            }
            point_at_copies(&mut e, &map, &names);
            copy.entities.push(e);
        }
        to.blocks.insert(name, Arc::new(copy));
    }
    names
}

/// The variables of an expression.
fn variables(text: &str) -> Vec<String> {
    let mut out = Vec::new();
    if let Ok(e) = expr::parse(text) {
        expr::names(&e, &mut out);
    }
    out
}

/// Copies the constraints that lie wholly on copied entities, and the parameters they and the
/// repeats in `bound` read. A dimensional constraint whose name `to` uses takes a free one; a
/// parameter `to` holds with another value is refused.
fn copy_parametric(src: &Drawing, to: &mut Drawing, map: &HashMap<Handle, Handle>, bound: Vec<String>) -> Res<()> {
    let mut constraints: Vec<Constraint> =
        src.constraints.iter().filter(|c| !c.refs.is_empty() && c.refs.iter().all(|r| map.contains_key(&r.handle))).cloned().collect();
    let mut env = cadcraft_constraints::env(src);
    let own: HashSet<String> = constraints.iter().filter(|c| !c.name.is_empty()).map(|c| c.name.clone()).collect();
    let mut wanted: Vec<String> = bound.into_iter().chain(constraints.iter().flat_map(|c| variables(&c.expr))).collect();
    let mut parameters: Vec<Parameter> = Vec::new();
    // A driving dimension left behind leaves its value.
    let mut values: Vec<(String, String)> = Vec::new();
    let mut seen = HashSet::new();
    while let Some(n) = wanted.pop() {
        if own.contains(&n) || !seen.insert(n.clone()) {
            continue;
        }
        if let Some(p) = src.parametric.parameters.iter().find(|p| p.name == n) {
            wanted.extend(variables(&p.expr));
            parameters.push(p.clone());
        } else if let Ok(v) = env.value(&n) {
            values.push((n, format!("({})", cadcraft_constraints::format_value(v))));
        }
    }
    let mut there = cadcraft_constraints::env(to);
    let mut add: Vec<Parameter> = Vec::new();
    for p in parameters {
        if !cadcraft_constraints::name_in_use(to, &p.name) {
            add.push(p);
            continue;
        }
        let same = match (there.value(&p.name), env.value(&p.name)) {
            (Ok(a), Ok(b)) => (a - b).abs() <= TOLERANCE.coincidence_mm,
            _ => false,
        };
        if !same {
            let shown =
                |v: std::result::Result<f64, _>| v.map_or_else(|_: expr::ExprError| "not a number".to_owned(), cadcraft_constraints::format_value);
            return Err(format!(
                "The parameter {} is {} in this drawing and {} in the detail: make them the same first (PARAMETERS)",
                p.name,
                shown(there.value(&p.name)),
                shown(env.value(&p.name))
            ));
        }
    }
    let rename = |cs: &mut [Constraint], ps: &mut [Parameter], old: &str, new: &str| {
        for x in cs.iter_mut().map(|c| &mut c.expr).chain(ps.iter_mut().map(|p| &mut p.expr)) {
            *x = expr::rename(x, old, new);
        }
    };
    for (n, v) in &values {
        rename(&mut constraints, &mut add, n, v);
    }
    let mut taken: HashSet<String> =
        to.parametric.parameters.iter().map(|p| p.name.clone()).chain(to.constraints.iter().map(|c| c.name.clone())).collect();
    let copied: HashSet<String> = add.iter().map(|p| p.name.clone()).chain(own).collect();
    for i in 0..constraints.len() {
        let Some((old, prefix)) = constraints.get(i).map(|c| (c.name.clone(), c.kind.name_prefix())) else { continue };
        if old.is_empty() || !taken.contains(&old) {
            continue;
        }
        let Some(new) = (1u32..=100_000).map(|k| format!("{prefix}{k}")).find(|n| !taken.contains(n) && !copied.contains(n)) else { continue };
        rename(&mut constraints, &mut add, &old, &new);
        if let Some(c) = constraints.get_mut(i) {
            c.name.clone_from(&new);
        }
        taken.insert(new);
    }
    let first = cadcraft_constraints::next_id(to);
    for (id, mut c) in (first..).zip(constraints) {
        c.id = id;
        for r in &mut c.refs {
            if let Some(h) = map.get(&r.handle) {
                r.handle = *h;
            }
        }
        to.constraints.push(c);
    }
    to.parametric.parameters.extend(add);
    Ok(())
}

/// Copies `src`'s detail view `view` into `to` under `name`, with everything it uses; returns the new
/// view's id. `to` may be half-changed when it refuses: pass a scratch copy.
pub(crate) fn copy_detail(src: &Drawing, view: Id, to: &mut Drawing, name: &str) -> Res<Id> {
    let doc = read_document(src).map_err(|e| e.to_string())?;
    let Some(AnyView::Detail(detail)) = doc.views.iter().find(|v| v.id() == view) else { return Err("No such detail view".into()) };
    let from_block = view_block_name(view);
    let mut ents: Vec<Entity> = Vec::new();
    for e in src.block(&from_block).into_iter().flat_map(|b| b.entities.iter()) {
        if read_entity_data(&e.common).map_err(|e| e.to_string())?.detail_tag.is_none() {
            ents.push((**e).clone());
        }
    }
    let new = create_view(
        to,
        AnyView::Detail(DetailView {
            id: Id(0),
            name: name.to_owned(),
            entities: Vec::new(),
            placement: None,
            condition_type: detail.condition_type.clone(),
            host_element_ids: Vec::new(),
            cut_direction: detail.cut_direction,
        }),
    )
    .map_err(|e| e.to_string())?;
    let to_block = view_block_name(new);
    // An entity on its view's own layer goes on the copy's.
    for e in ents.iter_mut().filter(|e| e.common.layer.eq_ignore_ascii_case(&from_block)) {
        e.common.layer.clone_from(&to_block);
    }
    let blocks = copy_tables(src, to, &ents);
    let names = copy_blocks(to, &blocks);
    let map: HashMap<Handle, Handle> = ents.iter().map(|e| (e.handle, to.new_handle())).collect();
    let mut bound = Vec::new();
    for mut e in ents {
        if let Some(h) = map.get(&e.handle) {
            e.handle = *h;
        }
        point_at_copies(&mut e, &map, &names);
        rewrite_data(&mut e, &map)?;
        bound.extend(read_entity_data(&e.common).ok().and_then(|d| d.repeat).and_then(|r| r.parameter));
        to.ensure_layer(&e.common.layer);
        if let Some(space) = to.space_mut(&Space::Block(to_block.clone())) {
            space.push(e);
        }
    }
    copy_parametric(src, to, &map, bound)?;
    let mut target = read_document(to).map_err(|e| e.to_string())?;
    if doc.layer_hatch_views.contains(&view) {
        target.layer_hatch_views.push(new);
    }
    if doc.detail_note_views.contains(&view) {
        target.detail_note_views.push(new);
    }
    write_document(to, &target).map_err(|e| e.to_string())?;
    Ok(new)
}

// ---------------- DETAILSAVE ----------------

/// Why `name` cannot name a file or folder on every system LAMB runs on, if it cannot.
fn bad_file_name(name: &str) -> Option<String> {
    let c = name.chars().find(|c| c.is_control() || matches!(c, '<' | '>' | ':' | '"' | '/' | '\\' | '|' | '?' | '*'));
    if let Some(c) = c {
        return Some(if c.is_control() { "it has a control character".into() } else { format!("it has a {c}") });
    }
    if name.trim().is_empty() {
        return Some("it is empty".into());
    }
    if name.contains("..") || name.ends_with('.') || name.starts_with(' ') || name.ends_with(' ') {
        return Some("it has .. in it, or starts or ends with a space or a dot".into());
    }
    let stem = up(name.split('.').next().unwrap_or(name).trim());
    let numbered = |p: &str| stem.strip_prefix(p).is_some_and(|r| r.len() == 1 && r.bytes().all(|b| b.is_ascii_digit()));
    (matches!(stem.as_str(), "CON" | "PRN" | "AUX" | "NUL") || numbered("COM") || numbered("LPT"))
        .then(|| "Windows keeps that name for itself".into())
}

fn check_name(what: &str, name: &str) -> Res<()> {
    bad_file_name(name).map_or(Ok(()), |why| Err(format!("The {what} {name:?} cannot be a file name: {why}")))
}

/// The detail to save and its library folder's file.
struct Target {
    view: Id,
    name: String,
    path: PathBuf,
}

/// The detail `view`: its name and cut direction.
fn detail_of(s: &Session, view: Id) -> Res<(String, CutDirection)> {
    let doc = read_document(s.doc().map_err(|e| e.to_string())?).map_err(|e| e.to_string())?;
    match doc.views.into_iter().find(|v| v.id() == view) {
        Some(AnyView::Detail(d)) => Ok((d.name, d.cut_direction)),
        Some(_) => Err("Only a detail can be saved to a library".into()),
        None => Err("No such detail view".into()),
    }
}

fn target(s: &Session, view: Id, tier: Tier, kind: &str) -> Res<Target> {
    let (name, direction) = detail_of(s, view)?;
    check_name("detail name", &name)?;
    if !kind.is_empty() {
        check_name("type", kind)?;
    }
    let root = match tier {
        Tier::Project => project_folder(s).ok_or(UNSAVED)?,
        Tier::Company => company_folder().ok_or(NO_COMPANY)?,
    };
    let mut path = root.join(direction_folder(direction));
    if !kind.is_empty() {
        path.push(kind);
    }
    path.push(format!("{name}.dwg"));
    check_write(&path)?;
    Ok(Target { view, name, path })
}

/// A new drawing holding only the detail, in the source's units.
fn detail_drawing(src: &Drawing, view: Id, name: &str) -> Res<Drawing> {
    let mut d = if src.header.i64("MEASUREMENT", 1) == 0 { Drawing::new_imperial() } else { Drawing::new_metric() };
    d.header.set("INSUNITS", HVal::Int(src.header.i64("INSUNITS", 4)));
    copy_detail(src, view, &mut d, name)?;
    Ok(d)
}

#[cfg(not(target_arch = "wasm32"))]
fn write_drawing(d: &Drawing, path: &Path) -> Res<()> {
    let shown = path.display();
    let hooks = cadcraft_engine::cmd::file::io().ok_or("File formats are not available in this build")?;
    let bytes = (hooks.write)(d, &path.to_string_lossy()).map_err(|e| format!("Cannot save {shown}: {e}"))?;
    cadcraft_engine::atomic_write::write_atomic_making_folders(path, &bytes).map_err(|e| format!("Cannot save {shown}: {e}"))?;
    // A rewrite within the clock's tick and of the same size would look unchanged.
    clear_library_cache();
    Ok(())
}

#[cfg(target_arch = "wasm32")]
fn write_drawing(_d: &Drawing, _path: &Path) -> Res<()> {
    clear_library_cache();
    Err("Detail libraries are folders, which are not available on the web".into())
}

/// DETAILSAVE's JSON form.
pub(crate) fn detailsave(s: &mut Session, p: &Value) -> Result<Value> {
    let given = |k: &str| p.get(k).filter(|v| !v.is_null());
    let view = match given("viewId") {
        Some(v) => id_value(v).ok_or_else(|| bad(SAVE, "`viewId` must be a view id"))?,
        None => edited_view(s).ok_or_else(|| other("Edit a detail first (EDITVIEW), or give `viewId`"))?,
    };
    let tier = match given("to").map(Value::as_str) {
        None | Some(Some("project")) => Tier::Project,
        Some(Some("company")) => Tier::Company,
        Some(_) => return Err(bad(SAVE, "`to` must be \"project\" or \"company\"")),
    };
    let kind = match given("type") {
        None => "",
        Some(v) => v.as_str().ok_or_else(|| bad(SAVE, "`type` must be a folder name"))?.trim(),
    };
    let overwrite = match given("overwrite") {
        None => false,
        Some(v) => v.as_bool().ok_or_else(|| bad(SAVE, "`overwrite` must be true or false"))?,
    };
    let t = target(s, view, tier, kind).map_err(other)?;
    let path = t.path.to_string_lossy().into_owned();
    if !overwrite && t.path.exists() {
        return Err(other(format!("{path} is already there: give `overwrite` to replace it")));
    }
    let d = detail_drawing(s.doc()?, t.view, &t.name).map_err(other)?;
    write_drawing(&d, &t.path).map_err(other)?;
    s.echo(format!("Saved \"{}\" to the {} details: {path}", t.name, tier.word()));
    Ok(json!({ "path": path, "name": t.name, "type": kind }))
}

#[derive(Clone, Copy, PartialEq)]
enum SaveStep {
    To,
    Folder,
    Type,
    Replace,
}

/// DETAILSAVE's interactive form, on the edited detail.
struct DetailSaveM {
    view: Id,
    name: String,
    tier: Tier,
    kind: String,
    step: SaveStep,
}

fn last_type() -> String {
    LAST_TYPE.lock().map(|t| t.clone()).unwrap_or_default()
}

/// The answer to a prompt with keywords or free text: `None` for a bare Enter.
fn answer(i: Input) -> Option<Option<String>> {
    match i {
        Input::Enter => Some(None),
        Input::Text(t) | Input::Keyword(t) => Some(Some(t.trim().trim_matches('"').trim().to_owned()).filter(|t| !t.is_empty())),
        _ => None,
    }
}

impl DetailSaveM {
    fn save(&self, s: &mut Session, overwrite: bool) -> Step {
        let p = json!({ "viewId": self.view.0, "to": self.tier.word(), "type": self.kind, "overwrite": overwrite });
        match detailsave(s, &p) {
            Ok(_) => {
                if let Ok(mut t) = LAST_TYPE.lock() {
                    t.clone_from(&self.kind);
                }
            }
            Err(e) => s.echo(e.to_string()),
        }
        Step::Done
    }
}

impl Interactive for DetailSaveM {
    fn name(&self) -> &'static str {
        SAVE
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        match self.step {
            SaveStep::To => Prompt::new("Save detail to", Accept::TEXT).kw(&["Project", "Company"]).options_only().default("Project"),
            SaveStep::Folder => Prompt::new("Enter company details folder", Accept::TEXT),
            SaveStep::Type => {
                let last = last_type();
                Prompt::new("Enter type (a folder name) or . for none", Accept::TEXT).default(if last.is_empty() { ".".to_owned() } else { last })
            }
            SaveStep::Replace => Prompt::new(format!("Replace the saved {}?", self.name), Accept::TEXT).kw(&["Yes", "No"]).default("No"),
        }
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        let found = edited_view(s)
            .ok_or_else(|| "DETAILSAVE needs a detail: open one from the Views palette or with EDITVIEW.".to_owned())
            .and_then(|v| detail_of(s, v).and_then(|(name, _)| check_name("detail name", &name).map(|()| (v, name))));
        match found {
            Ok((view, name)) => {
                (self.view, self.name) = (view, name);
                Ok(Step::Continue)
            }
            Err(e) => {
                s.echo(e);
                Ok(Step::Done)
            }
        }
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(text) = answer(i) else { return Ok(Step::Continue) };
        match self.step {
            SaveStep::To => {
                self.tier = match text.unwrap_or_default().to_ascii_lowercase().as_str() {
                    "" | "p" | "project" => Tier::Project,
                    "c" | "company" => Tier::Company,
                    _ => {
                        s.echo("Project or Company");
                        return Ok(Step::Continue);
                    }
                };
                self.step = SaveStep::Type;
                if self.tier == Tier::Project && project_folder(s).is_none() {
                    s.echo(UNSAVED);
                    return Ok(Step::Done);
                }
                if self.tier == Tier::Company && company_folder().is_none() {
                    self.step = SaveStep::Folder;
                }
            }
            SaveStep::Folder => {
                let Some(path) = text else { return Ok(Step::Cancel) };
                match set_company(Some(&path)) {
                    Ok(()) => self.step = SaveStep::Type,
                    Err(e) => s.echo(e),
                }
            }
            SaveStep::Type => {
                let kind = text.unwrap_or_else(last_type);
                self.kind = if kind == "." { String::new() } else { kind };
                match target(s, self.view, self.tier, &self.kind) {
                    Ok(t) if t.path.exists() => self.step = SaveStep::Replace,
                    Ok(_) => return Ok(self.save(s, false)),
                    Err(e) => s.echo(e),
                }
            }
            SaveStep::Replace => match text.unwrap_or_default().to_ascii_lowercase().as_str() {
                "y" | "yes" => return Ok(self.save(s, true)),
                "" | "n" | "no" => return Ok(Step::Done),
                _ => s.echo("Yes or No"),
            },
        }
        Ok(Step::Continue)
    }
}

pub(crate) fn detailsave_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(DetailSaveM { view: Id(0), name: String::new(), tier: Tier::Project, kind: String::new(), step: SaveStep::To }))
}

// ---------------- DETAILLIBRARY ----------------

/// DETAILLIBRARY's JSON form.
pub(crate) fn detaillibrary(s: &mut Session, p: &Value) -> Result<Value> {
    match p.get("company") {
        None => {}
        Some(Value::Null) => set_company(None).map_err(other)?,
        Some(v) => {
            let path = v.as_str().map(str::trim).filter(|t| !t.is_empty()).ok_or_else(|| bad(LIBRARY, "`company` must be a folder path or null"))?;
            set_company(Some(path)).map_err(other)?;
        }
    }
    let shown = |d: Option<PathBuf>| d.map(|d| d.to_string_lossy().into_owned());
    let mut all = list(s, CutDirection::Plan);
    all.extend(list(s, CutDirection::Vertical));
    // Project before company, as DETAILTAG offers them.
    all.sort_by_key(|e| e.tier == Tier::Company);
    Ok(json!({
        "project": shown(project_folder(s)),
        "company": shown(company_folder()),
        "details": all.iter().map(|e| json!({
            "name": e.name,
            "direction": if e.direction == CutDirection::Vertical { "vertical" } else { "plan" },
            "type": e.kind,
            "path": e.path,
            "library": e.tier.word(),
        })).collect::<Vec<_>>(),
    }))
}

/// DETAILLIBRARY's interactive form: lists both libraries, then asks for the company folder.
struct DetailLibraryM;

impl Interactive for DetailLibraryM {
    fn name(&self) -> &'static str {
        LIBRARY
    }
    fn prompt(&self, _s: &Session) -> Prompt {
        let p = Prompt::new("Enter company details folder or . for none", Accept::TEXT);
        p.default(company_folder().map_or_else(|| ".".to_owned(), |d| d.to_string_lossy().into_owned()))
    }
    fn begin(&mut self, s: &mut Session) -> Result<Step> {
        let r = detaillibrary(s, &json!({}))?;
        s.echo(format!("Project details: {}", r["project"].as_str().unwrap_or("none, the drawing is not saved")));
        s.echo(format!("Company details: {}", r["company"].as_str().unwrap_or("none")));
        for e in r["details"].as_array().into_iter().flatten() {
            let t = |k: &str| e[k].as_str().unwrap_or_default();
            let kind = if t("type").is_empty() { "no type" } else { t("type") };
            let way = if t("direction") == "vertical" { "section" } else { "plan" };
            s.echo(format!("{}  {way}, {kind}, {}", t("name"), t("library")));
        }
        Ok(Step::Continue)
    }
    fn input(&mut self, s: &mut Session, i: Input) -> Result<Step> {
        if i == Input::Cancel {
            return Ok(Step::Cancel);
        }
        let Some(text) = answer(i) else { return Ok(Step::Continue) };
        let Some(path) = text else { return Ok(Step::Done) };
        match set_company(Some(path.as_str()).filter(|p| *p != ".")) {
            Ok(()) => Ok(Step::Done),
            Err(e) => {
                s.echo(e);
                Ok(Step::Continue)
            }
        }
    }
}

pub(crate) fn detaillibrary_machine(_s: &Session) -> Result<Box<dyn Interactive>> {
    Ok(Box::new(DetailLibraryM))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::assembly::tests::{corner_detail, line, room};
    use crate::repeats::detail_repeats;
    use crate::schema::{assembly_block_name, read_layer_data};
    use crate::testdir::TempDir;
    use cadcraft_engine::cmd::file::{IoHooks, set_io};
    use cadcraft_geom::Vec2;

    type R = std::result::Result<(), Box<dyn std::error::Error>>;
    type T<X> = std::result::Result<X, Box<dyn std::error::Error>>;

    fn hooks() {
        cadcraft_io::dwg_worker::allow_in_process();
        set_io(IoHooks {
            read: |b, n| cadcraft_io::read(b, n).map_err(|e| e.to_string()),
            write: |d, n| cadcraft_io::write(d, n).map_err(|e| e.to_string()),
            plot: Some(|d, space, opts| cadcraft_io::plotter::plot(d, space, opts).map_err(|e| e.to_string())),
        });
    }

    /// A temp folder holding the settings and the drawings of one test.
    fn folder() -> T<TempDir> {
        hooks();
        let dir = TempDir::new("detaillib")?;
        crate::prefs::testing::use_dir(Some(&dir));
        Ok(dir)
    }

    /// `s` as if saved as `<dir>/<name>`, which need not exist.
    fn saved_at(s: &mut Session, dir: &Path, name: &str) -> T<()> {
        s.state_mut()?.path = Some(dir.join(name).to_string_lossy().into_owned());
        Ok(())
    }

    fn handles(s: &Session, view: Id) -> T<HashSet<Handle>> {
        Ok(s.doc()?.block(&view_block_name(view)).ok_or("no block")?.entities.iter().map(|e| e.handle).collect())
    }

    /// Runs `cmd` while editing `view`; the one entity it adds there.
    fn draw(s: &mut Session, view: Id, cmd: &str, p: &Value) -> T<Handle> {
        let before = handles(s, view)?;
        s.execute(cmd, p)?;
        Ok(handles(s, view)?.into_iter().find(|h| !before.contains(h)).ok_or("nothing drawn")?)
    }

    fn detail_named(d: &Drawing, name: &str) -> T<Option<Id>> {
        Ok(read_document(d)?.views.iter().find(|v| matches!(v, AnyView::Detail(_)) && v.name() == name).map(AnyView::id))
    }

    /// Adds to the edge detail D1 a stud repeated at `stud_oc`, on a hatched layer of its own, with a
    /// horizontal constraint and a dimensional one on it; then edits `plan` again.
    fn furnish(s: &mut Session, plan: Id, d1: Id) -> T<()> {
        s.execute("editview", &json!({ "viewId": d1.0 }))?;
        s.execute("layer.new", &json!({ "name": "STUD", "current": true }))?;
        s.execute("layerhatch", &json!({ "layer": "STUD", "pattern": "ANSI31" }))?;
        s.execute("layerhatches", &json!({ "viewId": d1.0, "on": true }))?;
        let stud = draw(s, d1, "pline", &json!({ "vertices": [[0, 60], [38, 60], [38, 150], [0, 150]], "closed": true }))?;
        let edge = line(s, [0.0, 170.0], [38.0, 170.0])?;
        let pitch = draw(s, d1, "dimaligned", &json!({ "p1": [0, 0], "p2": [406.4, 0], "at": [200, -300] }))?;
        s.execute("repeat", &json!({ "dimension": pitch.hex(), "handles": [stud.hex(), edge.hex()], "parameter": "stud_oc" }))?;
        s.execute("gchorizontal", &json!({ "h1": edge.hex() }))?;
        s.execute("dcaligned", &json!({ "h1": edge.hex(), "expr": "38" }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        Ok(())
    }

    /// The assembly of `plan`: each entity's layer and geometry, in order.
    fn assembled(s: &Session, plan: Id) -> T<Vec<(String, String)>> {
        let b = s.doc()?.block(&assembly_block_name(plan)).ok_or("no assembly")?;
        let mut out = Vec::new();
        for e in b.entities.iter() {
            out.push((e.common.layer.clone(), serde_json::to_string(&e.kind)?));
        }
        Ok(out)
    }

    fn undo_len(s: &Session) -> T<usize> {
        Ok(s.state()?.undo.len())
    }

    const FACE: [(f64, f64); 2] = [(2500.0, 0.0), (1500.0, -1000.0)];
    const CORNER: [(f64, f64); 2] = [(5000.0, 0.0), (4000.0, -1000.0)];

    fn tag_params(key: &str, what: Value, [tip, bubble]: [(f64, f64); 2]) -> Value {
        let mut p = json!({ "tip": {"x": tip.0, "y": tip.1}, "bubble": {"x": bubble.0, "y": bubble.1} });
        p[key] = what;
        p
    }

    /// The room tagged with nothing, its own D1 gone, and its plan.
    fn bare_room() -> T<(Session, Id)> {
        let (mut s, plan) = room("exterior_face", false)?;
        let d1 = detail_named(s.doc()?, "D1")?.ok_or("no D1")?;
        s.execute("editview", &json!({ "viewId": d1.0 }))?;
        s.execute("viewprops", &json!({ "viewId": d1.0, "mode": "rename", "name": "Unused" }))?;
        s.execute("editview", &json!({ "viewId": plan.0 }))?;
        s.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        Ok((s, plan))
    }

    #[test]
    fn a_saved_detail_tagged_in_another_drawing_assembles_as_the_original_and_undoes_in_one_step() -> R {
        let dir = folder()?;
        let (mut a, plan) = room("exterior_face", false)?;
        saved_at(&mut a, &dir, "a.dwg")?;
        a.execute("layer.new", &json!({ "name": "TAGS", "current": true }))?;
        let cd = corner_detail(&mut a, plan, "exterior_face", false, CORNER[0])?;
        let d1 = detail_named(a.doc()?, "D1")?.ok_or("no D1")?;
        furnish(&mut a, plan, d1)?;
        a.execute("layer.current", &json!({ "name": "TAGS" }))?;
        a.execute("detailtag", &tag_params("detailViewId", json!(d1.0), FACE))?;
        a.execute("assemblyplan", &json!({ "viewId": plan.0 }))?;
        let undo = undo_len(&a)?;
        let mut paths = HashMap::new();
        for (v, kind) in [(cd, "Corners"), (d1, "")] {
            let r = a.execute("detailsave", &json!({ "viewId": v.0, "type": kind }))?;
            paths.insert(v, r["path"].as_str().ok_or("no path")?.to_owned());
        }
        assert_eq!(undo_len(&a)?, undo, "saving is no undo step");
        assert!(dir.join("details/Plan/Corners/CD.dwg").is_file() && dir.join("details/Plan/D1.dwg").is_file());
        let file = read_library_file(&paths[&d1])?;
        assert!(file.layer("CRN-A").is_none() && file.layer("WALL-EXT").is_none(), "only what the detail uses");

        let (mut b, plan_b) = bare_room()?;
        crate::maintain::install(&mut b);
        saved_at(&mut b, &dir, "b.dwg")?;
        let undo = undo_len(&b)?;
        b.execute("detailtag", &tag_params("library", json!(paths[&cd]), CORNER))?;
        b.execute("detailtag", &tag_params("library", json!(paths[&d1]), FACE))?;
        assert_eq!(undo_len(&b)?, undo + 2);
        let (want, got) = (assembled(&a, plan)?, assembled(&b, plan_b)?);
        assert!(want.iter().any(|(l, _)| l == "STUD") && want.iter().any(|(l, _)| l == "CRN-A"), "{want:?}");
        assert_eq!(got, want);

        let d = b.doc()?;
        let copy = detail_named(d, "D1")?.ok_or("no copy")?;
        let inside = handles(&b, copy)?;
        let reps = detail_repeats(d, copy)?;
        assert_eq!(reps.len(), 1);
        assert_eq!((reps[0].members.len(), reps[0].parameter.as_deref()), (2, Some("stud_oc")));
        assert!(reps[0].members.iter().all(|h| inside.contains(h)));
        assert_eq!(cadcraft_constraints::env(d).value("stud_oc")?, 406.4);
        assert_eq!(d.constraints.len(), 2, "{:?}", d.constraints);
        assert!(d.constraints.iter().flat_map(|c| &c.refs).all(|r| inside.contains(&r.handle)));
        let stud = d.layer("STUD").ok_or("no STUD")?;
        assert_eq!(crate::layerhatch::layer_hatch(stud).map(|h| h.pattern).as_deref(), Some("ANSI31"));
        assert_eq!(read_layer_data(stud)?, read_layer_data(a.doc()?.layer("STUD").ok_or("no STUD")?)?);
        assert!(read_document(d)?.layer_hatch_views.contains(&copy));

        b.execute("undo", &json!({}))?;
        let d = b.doc()?;
        assert_eq!(detail_named(d, "D1")?, None, "the detail went with its tag");
        assert!(d.parametric.parameters.is_empty() && d.constraints.is_empty() && d.layer("STUD").is_none());
        assert!(detail_named(d, "CD")?.is_some());
        Ok(())
    }

    /// The stored shape of a detail survives the file format: every entity's LAMB data, layer data
    /// and constraint, ids aside.
    #[test]
    fn a_dwg_keeps_the_details_data() -> R {
        let dir = folder()?;
        let (mut a, plan) = room("exterior_face", false)?;
        saved_at(&mut a, &dir, "a.dwg")?;
        let d1 = detail_named(a.doc()?, "D1")?.ok_or("no D1")?;
        furnish(&mut a, plan, d1)?;
        let r = a.execute("detailsave", &json!({ "viewId": d1.0 }))?;
        let straight = detail_drawing(a.doc()?, d1, "D1")?;
        let read = read_library_file(r["path"].as_str().ok_or("no path")?)?;
        let facts = |d: &Drawing| -> T<Vec<String>> {
            let v = detail_named(d, "D1")?.ok_or("no D1")?;
            let block = d.block(&view_block_name(v)).ok_or("no block")?;
            let at: HashMap<Handle, usize> = block.entities.iter().enumerate().map(|(i, e)| (e.handle, i)).collect();
            let mut out = Vec::new();
            for e in block.entities.iter() {
                let mut x = read_entity_data(&e.common)?;
                let members = x.repeat.take().map(|r| (r.members.iter().map(|m| at.get(&Handle(m.0)).copied()).collect::<Vec<_>>(), r.parameter));
                out.push(format!("{} {x:?} {members:?}", e.common.layer));
            }
            out.extend(d.constraints.iter().map(|c| {
                let refs: Vec<_> = c.refs.iter().map(|r| (at.get(&r.handle).copied(), r.sub)).collect();
                format!("{:?} {refs:?} {} {}", c.kind, c.name, c.expr)
            }));
            out.extend(d.parametric.parameters.iter().map(|p| format!("{p:?}")));
            let layer = d.layer("STUD").ok_or("no STUD")?;
            out.push(format!("{:?} {:?}", read_layer_data(layer)?, crate::layerhatch::layer_hatch(layer)));
            Ok(out)
        };
        assert_eq!(facts(&read)?, facts(&straight)?);
        Ok(())
    }

    /// Writes D1 of a fresh room as `name` at `<root>/<sub>/<name>.dwg`.
    fn put(root: &Path, sub: &str, name: &str) -> T<()> {
        let (s, _) = room("exterior_face", false)?;
        let d1 = detail_named(s.doc()?, "D1")?.ok_or("no D1")?;
        write_drawing(&detail_drawing(s.doc()?, d1, name)?, &root.join(sub).join(format!("{name}.dwg")))?;
        Ok(())
    }

    fn prompt(s: &Session) -> Option<String> {
        s.current_prompt().map(|p| p.display())
    }

    #[test]
    fn dtag_offers_the_drawing_then_the_project_then_the_company_by_type() -> R {
        let dir = folder()?;
        let company = dir.join("company");
        for (root, sub, name) in [
            (dir.join("details"), "Plan/Walls", "D1"),
            (dir.join("details"), "Plan/Walls", "W2"),
            (dir.join("details"), "Plan", "Loose"),
            (company.clone(), "Plan/Walls", "D1"),
            (company.clone(), "Plan/walls", "W2"),
            (company.clone(), "Plan/Eaves", "E1"),
            (company.clone(), "Section/Walls", "S1"),
        ] {
            put(&root, sub, name)?;
        }
        let (mut s, plan) = room("exterior_face", false)?;
        saved_at(&mut s, &dir, "a.dwg")?;
        let r = s.execute("detaillibrary", &json!({ "company": company.to_string_lossy() }))?;
        assert_eq!(r["details"].as_array().map(Vec::len), Some(7));

        s.start("dtag")?;
        assert_eq!(prompt(&s).as_deref(), Some("Select detail [D1/?/Corner/Library] <D1>:"));
        s.input(Input::Keyword("Library".into()))?;
        assert_eq!(prompt(&s).as_deref(), Some("Select type [Eaves/Walls/All] <All>:"));
        s.input(Input::Keyword("Walls".into()))?;
        assert_eq!(prompt(&s).as_deref(), Some("Select detail [W2/?]:"), "D1 is the drawing's, W2 the project's");
        s.input(Input::Cancel)?;

        s.start("dtag")?;
        s.input(Input::Text("l".into()))?;
        s.input(Input::Enter)?;
        assert_eq!(prompt(&s).as_deref(), Some("Select detail [Loose/W2/E1/?]:"));
        let n = s.log.len();
        s.input(Input::Text("?".into()))?;
        assert_eq!(&s.log[n..], ["1  Loose  no type, project", "2  W2  Walls, project", "3  E1  Eaves, company"]);
        let undo = undo_len(&s)?;
        s.input(Input::Text("3".into()))?;
        assert_eq!(prompt(&s).as_deref(), Some("Specify tag point on a wall face or [Flip]:"), "its reference makes it linear");
        assert_eq!(detail_named(s.doc()?, "E1")?, None, "nothing is copied before the tag is placed");
        s.input(Input::Point(Vec2::new(2500.0, 0.0)))?;
        s.input(Input::Point(Vec2::new(1500.0, -1000.0)))?;
        assert!(s.running.is_none());
        assert_eq!(undo_len(&s)?, undo + 1);
        let e1 = detail_named(s.doc()?, "E1")?.ok_or("no E1")?;
        assert_eq!(crate::detailtags::view_detail_tags(s.doc()?, plan)?.edges[0].detail, e1.0.to_string());

        // Now E1 is the drawing's own; Eaves has nothing left, so the one type is not asked.
        s.start("dtag")?;
        s.input(Input::Keyword("Library".into()))?;
        assert_eq!(prompt(&s).as_deref(), Some("Select detail [Loose/W2/?]:"));
        s.input(Input::Cancel)?;

        // A section has no detail of its own: it starts in the library, with section details only.
        let r = s.execute(
            "newsectionline",
            &json!({ "name": "A-A", "hostViewId": plan.0, "cutFrom": {"x": 0, "y": -500}, "cutTo": {"x": 5000, "y": -500} }),
        )?;
        s.execute("editview", &json!({ "viewId": r["viewId"].as_u64().ok_or("no id")? }))?;
        s.start("dtag")?;
        assert_eq!(prompt(&s).as_deref(), Some("Select detail [S1/?]:"));
        // The file holds a plan detail under Section: refused when picked.
        s.input(Input::Text("S1".into()))?;
        assert!(s.log.last().is_some_and(|l| l.ends_with("S1.dwg holds no section detail")), "{:?}", s.log.last());
        assert_eq!(prompt(&s).as_deref(), Some("Select detail [S1/?]:"), "asked again");
        s.input(Input::Cancel)?;
        assert_eq!(s.execute("detaillibrary", &json!({ "company": null }))?["company"], Value::Null);
        Ok(())
    }

    #[test]
    fn every_refusal_says_why_and_records_nothing() -> R {
        let dir = folder()?;
        let (mut s, plan) = room("exterior_face", false)?;
        let d1 = detail_named(s.doc()?, "D1")?.ok_or("no D1")?;
        furnish(&mut s, plan, d1)?;
        let undo = undo_len(&s)?;
        let refused = |s: &mut Session, cmd: &str, p: Value| -> T<String> { Ok(s.execute(cmd, &p).err().ok_or("accepted")?.to_string()) };
        assert_eq!(refused(&mut s, "detailsave", json!({ "viewId": d1.0 }))?, UNSAVED);
        assert_eq!(refused(&mut s, "detailsave", json!({ "viewId": d1.0, "to": "company" }))?, NO_COMPANY);
        assert_eq!(refused(&mut s, "detailsave", json!({ "viewId": plan.0 }))?, "Only a detail can be saved to a library");
        saved_at(&mut s, &dir, "a.dwg")?;
        for t in ["a/b", "..", "a\\b", "c:", "NUL", "x."] {
            let e = refused(&mut s, "detailsave", json!({ "viewId": d1.0, "type": t }))?;
            assert!(e.contains("cannot be a file name"), "{t}: {e}");
        }
        assert!(!dir.join("details").exists());
        let path = s.execute("detailsave", &json!({ "viewId": d1.0 }))?["path"].as_str().ok_or("no path")?.to_owned();
        assert!(refused(&mut s, "detailsave", json!({ "viewId": d1.0 }))?.contains("already there"));
        s.execute("detailsave", &json!({ "viewId": d1.0, "overwrite": true }))?;
        assert!(refused(&mut s, "detailtag", tag_params("library", json!(path), FACE))?.contains("already has a detail named D1"));
        assert_eq!(undo_len(&s)?, undo);

        let (mut b, _) = bare_room()?;
        b.execute("parameters", &json!({ "name": "stud_oc", "expr": "600" }))?;
        let undo = undo_len(&b)?;
        let e = refused(&mut b, "detailtag", tag_params("library", json!(path), FACE))?;
        assert!(e.starts_with("The parameter stud_oc is 600 in this drawing and 406.4 in the detail"), "{e}");
        let broken = dir.join("details/Plan/Bad.dwg");
        std::fs::write(&broken, "not a drawing")?;
        let e = refused(&mut b, "detailtag", tag_params("library", json!(broken.to_string_lossy()), FACE))?;
        assert!(e.starts_with("Cannot read "), "{e}");
        assert_eq!(undo_len(&b)?, undo);
        assert_eq!(detail_named(b.doc()?, "D1")?, None);
        Ok(())
    }

    /// A dimensional constraint's name taken in the target gives way; expressions follow.
    #[test]
    fn constraint_names_give_way_to_the_targets() -> R {
        let _dir = folder()?;
        let (mut a, plan) = room("exterior_face", false)?;
        let d1 = detail_named(a.doc()?, "D1")?.ok_or("no D1")?;
        furnish(&mut a, plan, d1)?;
        let mut to = a.doc()?.clone();
        copy_detail(a.doc()?, d1, &mut to, "Copy")?;
        let names: Vec<&str> = to.constraints.iter().filter(|c| c.kind.is_dimensional()).map(|c| c.name.as_str()).collect();
        assert_eq!(names, ["d1", "d2"]);
        assert_eq!(to.parametric.parameters.len(), 1, "stud_oc is shared at the same value");
        Ok(())
    }

    #[test]
    fn detailsave_prompts_for_the_library_the_type_and_a_replacement() -> R {
        let dir = folder()?;
        let company = dir.join("office");
        std::fs::create_dir_all(&company)?;
        let (mut s, _plan) = room("exterior_face", false)?;
        let d1 = detail_named(s.doc()?, "D1")?.ok_or("no D1")?;
        s.execute("editview", &json!({ "viewId": d1.0 }))?;
        s.start("detailsave")?;
        assert_eq!(prompt(&s).as_deref(), Some("Save detail to [Project/Company] <Project>:"));
        s.input(Input::Enter)?;
        assert!(s.running.is_none());
        assert_eq!(s.log.last().map(String::as_str), Some(UNSAVED));

        s.start("detailsave")?;
        s.input(Input::Keyword("Company".into()))?;
        assert_eq!(prompt(&s).as_deref(), Some("Enter company details folder:"));
        s.input(Input::Text(dir.join("nowhere").to_string_lossy().into_owned()))?;
        assert_eq!(prompt(&s).as_deref(), Some("Enter company details folder:"), "a missing folder is asked again");
        s.input(Input::Text(company.to_string_lossy().into_owned()))?;
        assert_eq!(s.current_prompt().map(|p| p.message).as_deref(), Some("Enter type (a folder name) or . for none"));
        s.input(Input::Text("Walls".into()))?;
        assert!(s.running.is_none());
        let file = company.join("Plan/Walls/D1.dwg");
        assert!(file.is_file());
        assert_eq!(company_folder().as_deref(), Some(company.as_path()), "the answer is kept");

        s.start("detailsave")?;
        s.input(Input::Text("c".into()))?;
        assert_eq!(s.current_prompt().and_then(|p| p.default).as_deref(), Some("Walls"));
        s.input(Input::Enter)?;
        assert_eq!(prompt(&s).as_deref(), Some("Replace the saved D1? [Yes/No] <No>:"));
        std::fs::write(&file, "old")?;
        s.input(Input::Enter)?;
        assert_eq!(std::fs::read_to_string(&file)?, "old", "No is the default");
        s.start("detailsave")?;
        s.input(Input::Text("c".into()))?;
        s.input(Input::Enter)?;
        s.input(Input::Text("y".into()))?;
        assert_ne!(std::fs::read(&file)?, b"old");
        Ok(())
    }
}
