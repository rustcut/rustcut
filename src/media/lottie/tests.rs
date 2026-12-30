//! The files are written here. A folder of others can be drawn and compared with another player: `lottie_sheet`.
use super::*;
use crate::media::tests::{clear, dir};
use miniz_oxide::deflate::compress_to_vec;
use serde_json::json;
use std::time::Instant;

fn film(layers: Value) -> Value {
    json!({ "v": "5.7.0", "fr": 30, "ip": 0, "op": 60, "w": 100, "h": 100, "assets": [], "layers": layers })
}
fn still(v: Value) -> Value {
    json!({ "a": 0, "k": v })
}
fn keys(all: &[(f32, Value)]) -> Value {
    let k: Vec<_> = all.iter().map(|(t, v)| json!({ "t": t, "s": v, "i": { "x": [1], "y": [1] }, "o": { "x": [0], "y": [0] } })).collect();
    json!({ "a": 1, "k": k })
}
fn shapes(ks: Value, shapes: Value) -> Value {
    json!({ "ty": 4, "ind": 1, "ip": 0, "op": 60, "st": 0, "ks": ks, "shapes": shapes })
}
fn rect(place: [f32; 2], size: [f32; 2]) -> Value {
    json!({ "ty": "rc", "p": still(json!(place)), "s": still(json!(size)), "r": still(json!(0)) })
}
fn fill(c: [f32; 3]) -> Value {
    json!({ "ty": "fl", "c": still(json!([c[0], c[1], c[2], 1])), "o": still(json!(100)), "r": 1 })
}
const RED: [f32; 3] = [1.0, 0.0, 0.0];
const BLUE: [f32; 3] = [0.0, 0.0, 1.0];

struct Shot(Vec<u8>, usize);
impl Shot {
    /// at a place in the units of the file
    fn at(&self, x: f32, y: f32) -> [u8; 4] {
        let [x, y] = [x, y].map(|v| (v * self.1 as f32 / 100.0) as usize);
        self.0[(y * self.1 + x) * 4..][..4].try_into().unwrap()
    }
    fn alpha(&self, x: f32, y: f32) -> u8 {
        self.at(x, y)[3]
    }
    /// how much is covered, in units of the file
    fn area(&self) -> f32 {
        self.0.chunks_exact(4).map(|p| p[3] as f32 / 255.0).sum::<f32>() * (100.0 / self.1 as f32).powi(2)
    }
}

fn shot(j: &Value, frame: f32, size: usize) -> Shot {
    let film = read::read(j, &|_| None).unwrap();
    assert!(film.lacks.is_empty(), "{:?}", film.lacks);
    Shot(draw::draw(&film, frame, size, size), size)
}

#[test]
fn a_square_goes_where_its_keys_say() {
    let ks = json!({ "p": keys(&[(0.0, json!([20, 50])), (30.0, json!([80, 50])), (60.0, json!([80, 50]))]) });
    let j = film(json!([shapes(ks, json!([rect([0.0; 2], [20.0; 2]), fill(RED)]))]));
    for (frame, x) in [(0.0, 20.0), (15.0, 50.0), (7.5, 35.0), (30.0, 80.0), (45.0, 80.0)] {
        for size in [100, 400, 1000] {
            let s = shot(&j, frame, size);
            assert_eq!([s.at(x, 50.0), s.at(x - 9.5, 41.0), s.at(x + 9.5, 59.0)], [[255, 0, 0, 255]; 3], "{frame} {size}");
            assert_eq!([s.alpha(x - 11.0, 50.0), s.alpha(x + 11.0, 50.0), s.alpha(x, 39.0)], [0; 3], "{frame} {size}");
            assert!((s.area() - 400.0).abs() < 0.5, "sharp at {size}: {}", s.area());
        }
    }
}

#[test]
fn eased_keys_and_ways_that_bend() {
    let eased = json!({ "a": 1, "k": [
        { "t": 0, "s": [0, 0], "i": { "x": 0.58, "y": 1 }, "o": { "x": 0.42, "y": 0 }, "to": [0, 0], "ti": [0, 0] },
        { "t": 60, "s": [100, 0] } ] });
    let j = film(json!([shapes(json!({ "p": eased }), json!([rect([0.0, 50.0], [4.0, 100.0]), fill(RED)]))]));
    // css: ease-in-out at a quarter is 0.1292
    assert!((shot(&j, 15.0, 1000).at(12.92, 50.0)[3], shot(&j, 15.0, 1000).at(17.0, 50.0)[3]) == (255, 0));
    let bent = json!({ "a": 1, "k": [
        { "t": 0, "s": [10, 50], "i": { "x": 1, "y": 1 }, "o": { "x": 0, "y": 0 }, "to": [0, -53.3], "ti": [0, -53.3] },
        { "t": 60, "s": [90, 50] } ] });
    let j = film(json!([shapes(json!({ "p": bent }), json!([rect([0.0; 2], [6.0; 2]), fill(RED)]))]));
    assert_eq!(shot(&j, 30.0, 200).alpha(50.0, 10.0), 255, "the top of the bow");
    // files of version 4 say where a way ends
    let old =
        json!({ "a": 1, "k": [{ "t": 0, "s": [20, 50], "e": [60, 50], "i": { "x": 1, "y": 1 }, "o": { "x": 0, "y": 0 } }, { "t": 30 }] });
    let j = film(json!([shapes(json!({ "p": old }), json!([rect([0.0; 2], [10.0; 2]), fill(RED)]))]));
    assert_eq!((shot(&j, 15.0, 100).alpha(40.0, 50.0), shot(&j, 50.0, 100).alpha(60.0, 50.0)), (255, 255));
}

#[test]
fn pens_trims_and_copies() {
    let pen = |more: Value| {
        let mut p = json!({ "ty": "st", "c": still(json!([1, 0, 0, 1])), "o": still(json!(100)), "w": still(json!(10)), "lc": 1, "lj": 1, "ml": 4 });
        p.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        p
    };
    let line =
        json!({ "ty": "sh", "ks": still(json!({ "c": false, "v": [[10, 50], [90, 50]], "i": [[0, 0], [0, 0]], "o": [[0, 0], [0, 0]] })) });
    let area = |items: Value| shot(&film(json!([shapes(json!({}), items)])), 0.0, 1000).area();
    let near = |a: f32, b: f32| assert!((a - b).abs() < b * 0.004 + 0.3, "{a} instead of {b}");
    let circle = std::f32::consts::PI * 25.0;
    near(area(json!([line, pen(json!({}))])), 800.0);
    near(area(json!([line, pen(json!({ "lc": 2 }))])), 800.0 + circle);
    near(area(json!([line, pen(json!({ "lc": 3 }))])), 900.0);
    let square = rect([50.0; 2], [50.0; 2]);
    near(area(json!([square, pen(json!({}))])), 60.0 * 60.0 - 40.0 * 40.0);
    near(area(json!([square, pen(json!({ "lj": 2 }))])), 2000.0 - 100.0 + circle);
    near(area(json!([square, pen(json!({ "lj": 3 }))])), 2000.0 - 50.0);
    let dash = json!([{ "n": "d", "v": still(json!(10)) }, { "n": "g", "v": still(json!(6)) }]);
    near(area(json!([line, pen(json!({ "d": dash }))])), 500.0);
    let trim =
        |s: f32, e: f32, o: f32, m: u8| json!({ "ty": "tm", "s": still(json!(s)), "e": still(json!(e)), "o": still(json!(o)), "m": m });
    near(area(json!([line, trim(25.0, 50.0, 0.0, 1), pen(json!({}))])), 200.0);
    near(area(json!([line, trim(75.0, 100.0, 45.0, 1), pen(json!({}))])), 200.0);
    let two =
        json!({ "ty": "sh", "ks": still(json!({ "c": false, "v": [[10, 20], [90, 20]], "i": [[0, 0], [0, 0]], "o": [[0, 0], [0, 0]] })) });
    let both = |m| shot(&film(json!([shapes(json!({}), json!([line, two, trim(0.0, 50.0, 0.0, m), pen(json!({}))]))])), 0.0, 100);
    assert_eq!([20.0, 80.0].map(|x| (both(1).alpha(x, 50.0), both(1).alpha(x, 20.0))), [(255, 255), (0, 0)]);
    assert_eq!([20.0, 80.0].map(|x| (both(2).alpha(x, 50.0), both(2).alpha(x, 20.0))), [(255, 0), (255, 0)]);
    // a quarter of a circle, a trim outside of the group counts too
    let round = json!({ "ty": "el", "p": still(json!([50, 50])), "s": still(json!([60, 60])) });
    let group = json!({ "ty": "gr", "it": [round, pen(json!({})), { "ty": "tr" }] });
    let s = shot(&film(json!([shapes(json!({}), json!([group, trim(0.0, 25.0, 0.0, 1)]))])), 0.0, 1000);
    near(s.area(), std::f32::consts::PI * (35.0 * 35.0 - 25.0 * 25.0) / 4.0);
    assert_eq!((s.alpha(71.2, 28.8), s.alpha(28.8, 28.8)), (255, 0));
    let copies = json!({ "ty": "rp", "c": still(json!(3)), "o": still(json!(0)), "m": 1,
        "tr": { "p": still(json!([30, 0])), "a": still(json!([0, 0])), "s": still(json!([100, 100])), "r": still(json!(0)), "so": still(json!(100)), "eo": still(json!(50)) } });
    let s = shot(&film(json!([shapes(json!({}), json!([rect([20.0, 50.0], [10.0; 2]), fill(RED), copies]))])), 0.0, 100);
    assert_eq!([20.0, 50.0, 80.0].map(|x| s.alpha(x, 50.0)), [255, 191, 128]);
}

#[test]
fn layers_hold_and_cut_each_other() {
    let square = |at: [f32; 2], c| json!([rect(at, [40.0; 2]), fill(c)]);
    let line = |v: Value| still(json!({ "c": true, "v": v, "i": [[0, 0], [0, 0], [0, 0], [0, 0]], "o": [[0, 0], [0, 0], [0, 0], [0, 0]] }));
    let left = line(json!([[0, 0], [50, 0], [50, 100], [0, 100]]));
    let with = |mut l: Value, more: Value| {
        l.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        l
    };
    let mask = |mode: &str, inv: bool| json!({ "masksProperties": [{ "mode": mode, "inv": inv, "pt": left, "o": still(json!(100)) }] });
    let seen = |s: Shot| [40.0, 60.0].map(|x| s.alpha(x, 50.0));
    let one = |more| seen(shot(&film(json!([with(shapes(json!({}), square([50.0; 2], RED)), more)])), 0.0, 100));
    assert_eq!([one(mask("a", false)), one(mask("a", true)), one(mask("s", false))], [[255, 0], [0, 255], [0, 255]]);
    assert_eq!(one(json!({ "ks": { "o": still(json!(50)) } })), [128, 128]);

    // the layer above cuts it and is not seen itself
    for (tt, want) in [(1, [255, 0]), (2, [0, 255]), (3, [77, 0]), (4, [178, 255])] {
        let by = with(shapes(json!({}), json!([rect([25.0, 50.0], [50.0, 100.0]), fill(RED)])), json!({ "td": 1 }));
        let cut = with(shapes(json!({}), square([50.0; 2], BLUE)), json!({ "tt": tt }));
        let s = shot(&film(json!([by, cut])), 0.0, 100);
        assert!(seen(s).iter().zip(want).all(|(a, b)| a.abs_diff(b) <= 1), "matte {tt}");
    }

    // a parent that turns, a compound that begins later and has its own time and edges
    let parent = json!({ "ty": 3, "ind": 7, "ip": 0, "op": 60, "ks": { "p": still(json!([50, 50])), "r": still(json!(90)), "s": still(json!([50, 50])) } });
    let child = with(shapes(json!({}), square([40.0, 0.0], RED)), json!({ "parent": 7 }));
    let s = shot(&film(json!([parent, child])), 0.0, 100);
    assert_eq!([s.alpha(50.0, 70.0), s.alpha(70.0, 50.0), s.alpha(50.0, 58.0)], [255, 0, 0]);
    let moving = json!({ "p": keys(&[(0.0, json!([0, 0])), (20.0, json!([40, 0]))]) });
    let mut j = film(json!([{ "ty": 0, "refId": "a", "ip": 10, "op": 60, "st": 10, "sr": 2, "w": 50, "h": 100, "ks": {} }]));
    j["assets"] = json!([{ "id": "a", "layers": [shapes(moving, square([20.0, 50.0], RED))] }]);
    assert_eq!(shot(&j, 5.0, 100).area(), 0.0);
    // 20 frames later it has done 10 of its own, and is cut off at 50
    let s = shot(&j, 30.0, 100);
    assert_eq!([s.alpha(15.0, 50.0), s.alpha(45.0, 50.0), s.alpha(55.0, 50.0)], [0, 255, 0]);
    j["layers"][0]["tm"] = keys(&[(0.0, json!([0])), (60.0, json!([0]))]);
    assert_eq!(shot(&j, 30.0, 100).alpha(5.0, 50.0), 255, "its time stands still");

    // blue below, multiplied with red
    let top = with(shapes(json!({}), square([50.0; 2], RED)), json!({ "bm": 1 }));
    let s = shot(&film(json!([top, shapes(json!({}), square([50.0; 2], BLUE))])), 0.0, 100);
    assert_eq!(s.at(50.0, 50.0), [0, 0, 0, 255]);
}

#[test]
fn colours_run_into_each_other() {
    let gradient = |kind: u8, from: [f32; 2], to: [f32; 2]| {
        json!({ "ty": "gf", "o": still(json!(100)), "r": 1, "t": kind, "s": still(json!(from)), "e": still(json!(to)),
            "g": { "p": 2, "k": still(json!([0, 1, 0, 0, 1, 0, 0, 1, 0, 1, 1, 0])) } })
    };
    let s = shot(&film(json!([shapes(json!({}), json!([rect([50.0; 2], [100.0; 2]), gradient(1, [0.0; 2], [100.0, 0.0])]))])), 0.0, 100);
    for (x, want) in [(25.0, [191, 0, 64, 191]), (50.0, [127, 0, 128, 127]), (75.0, [64, 0, 191, 64])] {
        assert!(s.at(x, 50.0).iter().zip(want).all(|(a, b): (&u8, u8)| a.abs_diff(b) <= 4), "{x}: {:?}", s.at(x, 50.0));
    }
    let s = shot(&film(json!([shapes(json!({}), json!([rect([50.0; 2], [100.0; 2]), gradient(2, [50.0; 2], [100.0, 50.0])]))])), 0.0, 100);
    assert!([[25.0, 50.0], [50.0, 25.0], [75.0, 50.0]].iter().all(|p| s.alpha(p[0], p[1]).abs_diff(127) <= 6));
    assert!(s.alpha(50.0, 50.0) > 250 && s.alpha(2.0, 2.0) == 0);
}

fn zip(files: &[(&str, &[u8])]) -> Vec<u8> {
    let (mut out, mut list) = (vec![], vec![]);
    for (name, data) in files {
        let packed = compress_to_vec(data, 6);
        let sizes = [0, packed.len() as u32, data.len() as u32].map(u32::to_le_bytes).concat();
        let names = [name.len() as u16, 0].map(u16::to_le_bytes).concat();
        let head = [&[20, 0, 0, 0, 8, 0, 0, 0, 0, 0][..], &sizes, &names].concat();
        list.extend([b"PK\x01\x02\x14\0", &head[..], &[0; 10], &(out.len() as u32).to_le_bytes(), name.as_bytes()].concat());
        out.extend([b"PK\x03\x04", &head[..], name.as_bytes(), &packed].concat());
    }
    let (at, many) = (out.len() as u32, files.len() as u16);
    let end = [
        &b"PK\x05\x06\0\0\0\0"[..],
        &many.to_le_bytes(),
        &many.to_le_bytes(),
        &(list.len() as u32).to_le_bytes(),
        &at.to_le_bytes(),
        &[0, 0],
    ];
    [out, list, end.concat()].concat()
}

#[test]
fn packed_files_and_their_pictures() {
    let mut png = std::io::Cursor::new(vec![]);
    image::RgbaImage::from_fn(8, 8, |x, _| image::Rgba([0, 255, 0, if x < 4 { 255 } else { 0 }]))
        .write_to(&mut png, image::ImageFormat::Png)
        .unwrap();
    let png = png.into_inner();
    let mut j = film(json!([{ "ty": 2, "refId": "p", "ip": 0, "op": 60, "ks": {} }]));
    let ask = |j: &Value, bytes: Vec<u8>| {
        let film = parse(&bytes, &|_| None).unwrap_or_else(|| panic!("{j}"));
        let s = Shot(draw::draw(&film, 0.0, 200, 200), 200);
        (film.lacks.len(), s.at(20.0, 50.0), s.alpha(80.0, 50.0))
    };
    let good = (0, [0, 255, 0, 255], 0);
    j["assets"] = json!([{ "id": "p", "w": 100, "h": 100, "u": "images/", "p": "dot.png" }]);
    let text = j.to_string();
    for (list, film, dot) in [(r#"{"animations":[{"id":"b"}]}"#, "animations/b.json", "images/dot.png"), ("{}", "a/x.json", "i/dot.png")] {
        assert_eq!(ask(&j, zip(&[("manifest.json", list.as_bytes()), (dot, &png), (film, text.as_bytes())])), good);
    }
    assert_eq!(ask(&j, text.clone().into_bytes()), (1, [0; 4], 0), "it says that a picture is missing");
    let written = crate::model::to_base64(&[&png[..], &[0; 2][..(3 - png.len() % 3) % 3]].concat());
    let filled = written.len() - (3 - png.len() % 3) % 3;
    j["assets"][0]["p"] = json!(format!("data:image/png;base64,{}{}", &written[..filled], &"=="[..written.len() - filled]));
    let text = j.to_string().into_bytes();
    assert_eq!(ask(&j, text.clone()), good);
    let gz = [&[0x1f, 0x8b, 8, 8, 0, 0, 0, 0, 0, 3][..], b"sticker.json\0", &compress_to_vec(&text, 6), &[0; 8]].concat();
    assert_eq!(ask(&j, gz), good);

    let d = dir("lottie beside");
    std::fs::create_dir_all(d.join("in/images")).unwrap();
    std::fs::write(d.join("in/images/dot.png"), &png).unwrap();
    std::fs::write(d.join("dot.png"), &png).unwrap();
    let f = d.join("in/a.json");
    assert!(
        beside(&f, "images/dot.png").is_some()
            && beside(&f, "../dot.png").is_none()
            && beside(&f, d.join("dot.png").to_str().unwrap()).is_none()
    );
    clear(&d);
}

#[test]
fn what_is_not_drawn_is_named() {
    let mut j = film(json!([
        { "ty": 5, "ip": 0, "op": 60, "ks": {} },
        { "ty": 4, "ip": 0, "op": 60, "ks": { "p": { "a": 0, "k": [0, 0], "x": "var $bm_rt;" } }, "ef": [{ "ty": 29, "en": 1 }, { "ty": 5 }], "shapes": [] },
    ]));
    let lacks = |j: &Value| read::read(j, &|_| None).unwrap().lacks.into_iter().collect::<Vec<_>>();
    assert_eq!(lacks(&j), ["Effects", "Expressions", "Texts"]);
    j["layers"].as_array_mut().unwrap().iter_mut().for_each(|l| l["hd"] = json!(true));
    j["layers"][1]["ks"] = json!({});
    assert!(lacks(&j).is_empty(), "nobody misses what is hidden");
}

/// numbers from a seed
fn random(n: &mut u64) -> usize {
    *n = n.wrapping_mul(0x5851_f42d_4c95_7f2d).wrapping_add(0x1405_7b7e_f767_814f);
    (*n >> 33) as usize
}

#[test]
fn files_that_want_to_do_harm() {
    // each of twenty compounds has the next one fifty times
    let mut j = film(json!([{ "ty": 0, "refId": "0", "ip": 0, "op": 60, "w": 100, "h": 100, "ks": {} }]));
    let many = |i: usize| {
        vec![
            json!({ "ty": 0, "refId": format!("{}", (i + 1) % 20), "ip": 0, "op": 60, "w": 100, "h": 100, "ks": { "o": still(json!(99)) } });
            50
        ]
    };
    j["assets"] = (0..20).map(|i| json!({ "id": format!("{i}"), "layers": many(i) })).collect();
    // copies of copies of copies
    let copies = json!({ "ty": "rp", "c": still(json!(1e9)), "o": still(json!(0)), "tr": { "p": still(json!([1e-3, 0])) } });
    let copied =
        film(json!([shapes(json!({}), json!([rect([50.0; 2], [1e9; 2]), fill(RED), copies, copies, copies, copies, fill(BLUE)]))]));
    let dash = json!([{ "n": "d", "v": still(json!(1e-9)) }]);
    let pen =
        json!({ "ty": "st", "c": still(json!([1, 0, 0])), "o": still(json!(100)), "w": still(json!(1e9)), "lc": 2, "lj": 2, "d": dash });
    let dashed = film(json!([shapes(json!({ "s": still(json!([1e9, 1e-9])) }), json!([rect([1e9; 2], [1e9; 2]), pen]))]));
    // its own grandfather, and cut by itself
    let ring = film(json!([
        { "ty": 1, "ind": 1, "parent": 2, "ip": 0, "op": 60, "sw": 50, "sh": 50, "sc": "#ff0000", "tt": 1, "tp": 2, "ks": { "r": still(json!(1)) } },
        { "ty": 1, "ind": 2, "parent": 1, "ip": 0, "op": 60, "sw": 50, "sh": 50, "sc": "#ff0000", "tt": 1, "tp": 1, "ks": { "r": still(json!(1)) } },
    ]));
    for (name, j) in [("compounds", j), ("copies", copied), ("dashes", dashed), ("ring", ring)] {
        let start = Instant::now();
        draw::draw(&read::read(&j, &|_| None).unwrap(), 1.0, 64, 64);
        assert!(start.elapsed().as_secs() < 20, "{name} took {:?}", start.elapsed());
    }
    assert!(parse(&zip(&[("a/bomb.json", &vec![b' '; MOST + 1])]), &|_| None).is_none());
    let mut deep = "[".repeat(100_000);
    deep += &"]".repeat(100_000);
    assert!(parse(deep.as_bytes(), &|_| None).is_none());
}

/// SEED=7 repeats one, MANY=1000 tries more
#[test]
fn random_damage() {
    let line = json!({ "c": true, "v": [[10, 10], [90, 20], [50, 90]], "i": [[0, 0], [5, 5], [0, 9]], "o": [[0, 0], [9, 5], [1, 0]] });
    let moving = json!({ "p": keys(&[(0.0, json!([20, 50])), (30.0, json!([80, 50]))]), "r": keys(&[(0.0, json!([0])), (50.0, json!([360]))]), "sk": still(json!(20)) });
    let pen = json!({ "ty": "gs", "o": still(json!(100)), "w": still(json!(6)), "lc": 2, "lj": 1, "ml": 4, "t": 2, "s": still(json!([0, 0])), "e": still(json!([50, 0])),
        "h": still(json!(20)), "a": still(json!(30)), "d": [{ "n": "d", "v": still(json!(9)) }, { "n": "o", "v": still(json!(2)) }],
        "g": { "p": 2, "k": still(json!([0, 1, 0, 0, 1, 0, 0, 1, 0, 1, 1, 0])) } });
    let star = json!({ "ty": "sr", "sy": 1, "p": still(json!([50, 50])), "pt": still(json!(5)), "r": still(json!(0)), "or": still(json!(40)), "ir": still(json!(20)), "os": still(json!(10)), "is": still(json!(0)) });
    let items = json!([{ "ty": "gr", "it": [{ "ty": "sh", "ks": still(line.clone()) }, star, { "ty": "rd", "r": still(json!(5)) }, pen, { "ty": "tr", "o": still(json!(50)) }] },
        rect([50.0; 2], [30.0; 2]), { "ty": "tm", "s": still(json!(10)), "e": still(json!(80)), "o": still(json!(90)), "m": 2 }, fill(RED),
        { "ty": "rp", "c": still(json!(3)), "o": still(json!(0)), "tr": { "p": still(json!([5, 0])), "s": still(json!([90, 90])) } }]);
    let mut top = shapes(moving, items);
    top["masksProperties"] = json!([{ "mode": "a", "pt": still(line), "o": still(json!(80)) }]);
    let mut j = film(
        json!([top.clone(), { "ty": 0, "refId": "a", "ip": 0, "op": 60, "st": 5, "w": 80, "h": 100, "tt": 2, "ks": {}, "parent": 1 }]),
    );
    j["assets"] =
        json!([{ "id": "a", "layers": [top, { "ty": 1, "ip": 0, "op": 60, "sw": 50, "sh": 50, "sc": "#00ff00", "bm": 9, "ks": {} }] }]);
    assert!(shot(&j, 20.0, 64).area() > 100.0);
    let good = j.to_string().into_bytes();
    let env = |name: &str, or: u64| std::env::var(name).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (seed, mut drawn) = (env("SEED", 0), 0);
    for seed in if seed > 0 { seed..seed + 1 } else { 1..env("MANY", 300) + 1 } {
        let mut n = seed;
        let mut bytes = good.clone();
        for _ in 0..1 + random(&mut n) % 6 {
            let at = random(&mut n) % bytes.len();
            let digits: Vec<usize> = (0..bytes.len()).filter(|i| bytes[*i].is_ascii_digit()).collect();
            let digit = digits[random(&mut n) % digits.len()];
            match random(&mut n) % 6 {
                0 => bytes[at] = random(&mut n) as u8,
                1 => drop(bytes.splice(digit..digit + 1, *b"-1")),
                2 => drop(bytes.splice(digit..digit + 1, *b"99999999")),
                3 => drop(bytes.splice(digit..digit + 1, *b"1e-30")),
                4 => drop(bytes.splice(digit..digit + 1, *b"1e300")),
                _ => bytes[digit] = b'0',
            }
        }
        let frame = random(&mut n) as f32 % 70.0;
        let r = std::panic::catch_unwind(|| parse(&bytes, &|_| None).map(|f| draw::draw(&f, frame, 40, 30).len()));
        match r {
            Ok(r) => drawn += r.is_some() as u32,
            Err(_) => panic!("SEED={seed}: {}", String::from_utf8_lossy(&bytes)),
        }
    }
    assert!(seed > 0 || drawn > 50, "only {drawn} could still be read");
}

/// LOTTIE=folder AT=0,0.25,0.5 cargo test --release lottie_sheet -- --ignored --nocapture
/// writes every file at these parts of its length as rgba into shots/lottie, 512 pixels high, and says how long that takes.
#[test]
#[ignore]
fn lottie_sheet() {
    let at = std::env::var("AT").unwrap_or("0.1,0.4,0.7".into());
    let mut files: Vec<PathBuf> = std::fs::read_dir(std::env::var("LOTTIE").unwrap()).unwrap().map(|f| f.unwrap().path()).collect();
    files.sort();
    std::fs::create_dir_all("shots/lottie").unwrap();
    for f in files.iter().filter(|f| is_lottie(f)) {
        let name = f.file_stem().unwrap().to_string_lossy();
        let start = Instant::now();
        let Some(film) = load(f) else {
            println!("{name}: REFUSED");
            continue;
        };
        let read = start.elapsed();
        let (h, w) = (512, (512.0 * film.w / film.h).round() as usize);
        let start = Instant::now();
        let parts: Vec<f32> = at.split(',').map(|a| a.parse().unwrap()).collect();
        for part in &parts {
            let frame = (part * film.frames).floor();
            std::fs::write(format!("shots/lottie/{name}-{w}x{h}-{frame}.rgba"), draw::draw(&film, frame, w, h)).unwrap();
        }
        let each = start.elapsed() / parts.len() as u32;
        println!("{name}: {} frames, read in {read:.1?}, drawn in {each:.1?}, lacks {:?}", film.frames, film.lacks);
    }
}
