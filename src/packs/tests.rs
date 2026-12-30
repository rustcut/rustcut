use super::*;
use crate::freesound::tests::Server;
use crate::media::tests::{clear, dir};
use crate::update::tests::url;
use serde_json::json;

impl Shop {
    pub fn at(home: String) -> Shop {
        Shop { home }
    }
}

const BYTES: &[u8] = b"OggS a sound";

fn entry(change: impl Fn(&mut Value)) -> Value {
    let mut v = json!({ "kind": "sound", "name": "Pop", "by": "Anna", "licence": "CC-BY-4.0", "file": "pop.ogg", "size": BYTES.len(),
        "sha256": sha256(BYTES).unwrap() });
    change(&mut v);
    v
}
fn list(items: Vec<Value>) -> Vec<u8> {
    json!({ "rustcut_packs": 1, "packs": [{ "id": "a-pack", "name": "A pack", "items": items }] }).to_string().into_bytes()
}

#[test]
fn an_odd_entry_is_left_out_and_the_others_stay() {
    let good = entry(|_| ());
    for (what, bad) in [
        ("kind", json!("program")),
        ("licence", json!("CC-BY-NC-4.0")),
        ("licence", json!("GPL-3.0")),
        ("file", json!("../pop.ogg")),
        ("file", json!("a/pop.ogg")),
        ("file", json!("pop.exe")),
        ("file", json!("Pop.ogg")),
        ("file", json!("pop.ogg?x")),
        ("size", json!(21 << 20)),
        ("size", json!(0)),
        ("sha256", json!("00")),
        ("name", json!("\u{202e}")),
        ("by", json!(null)),
    ] {
        let all = read(&list(vec![entry(|v| v[what] = bad.clone()), good.clone()])).unwrap();
        assert_eq!(all.len(), 1, "{what}: {bad}");
    }
    // a LUT has no place for its author
    let lut = |licence: &str| entry(|v| (v["kind"], v["file"], v["licence"]) = (json!("lut"), json!("a.cube"), json!(licence)));
    assert_eq!(read(&list(vec![lut("CC-BY-4.0"), lut("CC0-1.0")])).unwrap().len(), 1);
    let odd = |id: &str| json!({ "rustcut_packs": 1, "packs": [{ "id": id, "name": "A", "items": [good.clone()] }] }).to_string();
    assert_eq!(["../..", "a b", "", "ok-1"].map(|id| read(odd(id).as_bytes()).unwrap().len()), [0, 0, 0, 1]);
    for bad in [&b"<html>"[..], b"{}", br#"{"rustcut_packs": 2, "packs": []}"#, br#"{"rustcut_packs": 1}"#] {
        assert!(read(bad).unwrap_err().contains("newer version"));
    }
}

#[test]
fn who_has_to_be_named_is_known() {
    let of = |licence: &str| read(&list(vec![entry(|v| v["licence"] = json!(licence))])).unwrap().remove(0);
    let c = of("CC-BY-3.0").credit().unwrap();
    assert_eq!(
        c.line(),
        "\"Pop\" by Anna, https://github.com/rustcut/packs/tree/main/packs/a-pack, CC BY 3.0, https://creativecommons.org/licenses/by/3.0/"
    );
    assert_eq!(of("CC0-1.0").credit().unwrap().licence, Licence::Zero);
    assert!(LICENCES.iter().all(|l| l.2.sells()));
}

#[test]
fn only_what_the_list_promises_is_used() {
    let server = Server::new(|path| match path {
        "/index.json" => (200, list(vec![entry(|_| ())])),
        "/a-pack/pop.ogg" => (200, BYTES.to_vec()),
        "/a-pack/other.ogg" => (200, b"OggS a shoot".to_vec()),
        "/a-pack/long.ogg" => (200, vec![7; 5000]),
        "/a-pack/away.ogg" => (302, vec![]),
        "/busy/index.json" => (429, vec![]),
        _ => (404, vec![]),
    });
    let shop = Shop::at(format!("{}/", server.home));
    let all = shop.list().unwrap();
    // of this test only, all share one cache
    let sum = |b: &[u8]| sha256(b).unwrap();
    let at = shop.fetch(&all[0]).unwrap();
    assert_eq!(std::fs::read(&at).unwrap(), BYTES);
    let of = |file: &str, promise: &[u8]| Item { file: file.into(), sha256: sum(promise), size: promise.len() as u64, ..all[0].clone() };
    for (file, says) in [("other", "has changed"), ("long", "has changed"), ("away", "has changed"), ("none", "doesn't have this")] {
        let e = shop.fetch(&of(&format!("{file}.ogg"), format!("{file} promised").as_bytes())).unwrap_err();
        assert!(e.contains(says), "{file}: {e}");
    }
    // one that was changed in the cache is fetched anew
    std::fs::write(&at, b"OggS a zound").unwrap();
    assert_eq!(std::fs::read(shop.fetch(&all[0]).unwrap()).unwrap(), BYTES);
    std::fs::remove_file(at).unwrap();
    let busy = Shop::at(format!("{}/busy/", server.home));
    assert!(busy.list().unwrap_err().contains("having trouble"));
    assert!(Shop::at("http://127.0.0.1:1/".into()).list().unwrap_err().contains("Are you online"));
}

#[test]
fn a_large_picture_gets_no_room() {
    let d = dir("pack-picture");
    let png = eframe::icon_data::IconDataExt::to_png_bytes(&IconData { rgba: vec![255; 40 * 20 * 4], width: 40, height: 20 }).unwrap();
    assert_eq!(small_png(&png, 40).map(|i| (i.width, i.height)), Some((40, 20)));
    assert!(small_png(&png, 39).is_none());
    let mut large = png.clone();
    large[16..20].copy_from_slice(&60_000u32.to_be_bytes());
    assert!(small_png(&large, SIDE).is_none() && small_png(b"\x89PNG", SIDE).is_none());
    std::fs::write(d.join("a.png"), &png).unwrap();
    assert!(image(&d.join("a.png")).is_some() && url(&d).starts_with("file:"));
    clear(&d);
}

#[test]
fn a_copy_takes_no_place_of_another() {
    let d = dir("pack-copy");
    let (a, b, to) = (d.join("a"), d.join("b"), d.join("to"));
    std::fs::write(&a, "one").unwrap();
    std::fs::write(&b, "two").unwrap();
    let put = |from: &Path| put_into(from, &to, "Pop", "ogg").unwrap().file_name().unwrap().to_string_lossy().into_owned();
    assert_eq!([put(&a), put(&a), put(&b), put(&b), put(&a)], ["Pop.ogg", "Pop.ogg", "Pop 2.ogg", "Pop 2.ogg", "Pop.ogg"]);
    clear(&d);
}
