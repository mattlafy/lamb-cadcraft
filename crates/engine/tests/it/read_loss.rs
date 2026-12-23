//! LAMB (fork, T770): what a file lost is in the replies of OPEN, RECOVER, IMPORT and INSERT.

use cadcraft_engine::Session;
use cadcraft_engine::cmd::file::base64_encode;
use cadcraft_engine::cmd::file::read_loss::ReadLoss;
use serde_json::json;

use crate::temp_dir::TempDir;

/// A DXF with an object of an unknown type, a text in a font nobody has, another such font only an
/// unused style names, and a vertex that belongs to nothing.
const LOSSY: &str = "0 SECTION|2 TABLES|0 TABLE|2 STYLE|0 STYLE|2 USED|70 0|3 no-such-font-a.ttf|0 STYLE|2 UNUSED|70 0|3 no-such-font-b.ttf|\
0 ENDTAB|0 ENDSEC|0 SECTION|2 ENTITIES|0 TEXT|8 0|10 0|20 0|40 1|1 Note|7 USED|0 FOO|8 0|100 FooEntity|0 VERTEX|8 0|10 1|20 1|0 ENDSEC|0 EOF";

fn lossy() -> String {
    LOSSY.split('|').map(|g| g.split_once(' ').unwrap()).map(|(code, value)| format!("{code}\n{value}\n")).collect()
}

fn check(loss: &ReadLoss) {
    assert_eq!(loss.fonts.iter().map(|f| f.font.as_str()).collect::<Vec<_>>(), ["no-such-font-a.ttf"]);
    assert_eq!(loss.kept.iter().map(|(k, n)| (k.as_str(), *n)).collect::<Vec<_>>(), [("FOO", 1)]);
    assert_eq!(loss.skipped.iter().map(|(k, n)| (k.as_str(), *n)).collect::<Vec<_>>(), [("ENTITIES", 1)]);
    assert!(loss.notes.is_empty(), "{:?}", loss.notes);
}

#[test]
fn replies_list_what_a_file_lost_and_nothing_for_a_clean_one() {
    crate::refedit_xref::hooks();
    let dir = TempDir::new("read-loss");
    let mut clean = Session::new();
    clean.execute("line", &json!({"points": [[1, 2], [3, 4]]})).unwrap();
    let clean = cadcraft_io::write_dxf(clean.doc().unwrap());
    for (name, text, lost) in [("lossy.dxf", lossy(), true), ("clean.dxf", clean, false)] {
        let path = dir.file(name, &text);
        let data = base64_encode(text.as_bytes());
        for (cmd, p) in [
            ("open", json!({"path": path})),
            ("open", json!({"name": name, "data": data})),
            ("recover", json!({"path": path})),
            ("import", json!({"path": path})),
            ("insert", json!({"file": path, "at": [0, 0]})),
        ] {
            let mut s = Session::new();
            let r = s.execute(cmd, &p).unwrap();
            let loss = ReadLoss::from_reply(&r);
            assert_eq!(loss.is_some(), lost, "{cmd} {name}: {r}");
            if let Some(l) = loss {
                check(&l);
            }
            assert!(s.insert_losses.waiting.is_empty(), "{cmd}: a program's call is not for the app to show");
        }
    }
}

/// The reader's notes, dropped before, are said by INSERT and IMPORT.
#[test]
fn insert_and_import_say_the_readers_notes() {
    crate::refedit_xref::hooks();
    let dir = TempDir::new("read-loss-notes");
    let path = dir.file("cut.dxf", lossy().trim_end_matches("0\nEOF\n"));
    for (cmd, p) in [("import", json!({"path": path})), ("insert", json!({"file": path, "at": [0, 0]}))] {
        let mut s = Session::new();
        let r = s.execute(cmd, &p).unwrap();
        let note = r["warnings"][0].as_str().unwrap_or_default().to_string();
        assert!(note.contains("EOF"), "{cmd}: {r}");
        assert_eq!(s.log.iter().filter(|l| **l == note).count(), 1, "{cmd}: {:?}", s.log);
    }
}

#[test]
fn a_persons_insert_tells_the_app_once() {
    crate::refedit_xref::hooks();
    let dir = TempDir::new("read-loss-insert");
    let path = dir.file("part.dxf", lossy());
    let mut s = Session::new();
    for told in [1, 0] {
        s.start("insert").unwrap();
        s.cmdline(&format!("part={path}")).unwrap();
        s.cancel();
        let waiting = std::mem::take(&mut s.insert_losses.waiting);
        assert_eq!(waiting.len(), told, "{:?}", s.log);
        waiting.iter().for_each(|(_, l)| check(l));
    }
}
