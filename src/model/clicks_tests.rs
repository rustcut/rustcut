use super::fuzz::{Dice, Seeds};
use super::*;
use crate::render::{fit, place};
use std::sync::Arc;

const SECS: f64 = 30.0;

fn click(at: f32, x: f32, y: f32) -> Tap {
    Tap { at, len: 0.1, spot: [x, y] }
}

/// A recording of 30 s on a canvas of 1920 x 1080, 60 frames a second. The mouse is where it clicks, half a second before.
fn film(size: [u32; 2], clicks: &[Tap]) -> (Project, Id) {
    let mut p = Project { fps: Fps { num: 60, den: 1 }, ..Project::default() };
    let mouse = clicks.iter().flat_map(|c| [c.at - 0.5, c.at + 0.2].map(|t| [t, c.spot[0], c.spot[1]])).collect();
    let keys = vec![Press { at: 2.0, len: 0.2, key: "Ctrl+S".into(), typed: false }];
    let hands = Some(Arc::new(Hands { mouse, clicks: clicks.to_vec(), keys }));
    p.media.push(Media { id: 1, dur: SECS, video: true, w: size[0], h: size[1], fps: 60.0, path: "a".into(), hands, ..Default::default() });
    p.next_id = 2;
    let (_, c) = p.clip_from(1, 0).unwrap();
    let id = c.id;
    p.tracks[0].clips.push(c);
    (p, id)
}

fn keys(p: &Project, id: Id, param: Param) -> Vec<(i64, f32)> {
    let round = |v: f32| (v * 1000.0).round() / 1000.0;
    p.clip(id).unwrap().params[&param].keys.iter().map(|k| (k.t, round(k.v))).collect()
}

/// left, top, right and bottom of what is seen of the picture, 0 to 1 over the canvas
fn edges(p: &Project, c: &Clip, t: f64) -> [f32; 4] {
    let m = p.media_of(c).unwrap();
    let (w, h) = (p.w as f32, p.h as f32);
    let all = place(c, t, &[], fit(m.w as f32, m.h as f32, (w, h)), (w, h)).corners();
    let of = |i: usize, size: f32| {
        let (a, b) = all.iter().map(|c| c[i] / size).fold((f32::MAX, f32::MIN), |r, v| (r.0.min(v), r.1.max(v)));
        (a, b)
    };
    let (x, y) = (of(0, w), of(1, h));
    [x.0, y.0, x.1, y.1]
}

#[test]
fn a_click_zooms_in_and_out() {
    let (mut p, id) = film([1920, 1080], &[click(5.0, 0.5, 0.5), click(20.0, 0.9, 0.1)]);
    let before = p.clone();
    p.aid(id, Aid::Zoom, true, 2.0);
    // 0.7 s before it, there when it clicks, 1.6 s after the button was let go, 0.9 s back
    let times = [258, 300, 402, 456, 1158, 1200, 1302, 1356];
    let of = |v: [f32; 2]| times.iter().enumerate().map(|(i, t)| (*t, v[(i % 4 == 1 || i % 4 == 2) as usize])).collect::<Vec<_>>();
    assert_eq!(keys(&p, id, Param::Scale), of([1.0, 2.0]));
    // the second one is in a corner, and the picture stops at its edge
    let x = |v: f32| times.iter().map(|t| (*t, if [1200, 1302].contains(t) { v } else { 0.0 })).collect::<Vec<_>>();
    assert_eq!((keys(&p, id, Param::X), keys(&p, id, Param::Y)), (x(-0.5), x(0.5)));
    assert!(p.has_aid(p.clip(id).unwrap(), Aid::Zoom));
    p.aid(id, Aid::Zoom, false, 2.0);
    let c = p.clip(id).unwrap();
    assert!(!p.has_aid(c, Aid::Zoom));
    assert!((0..1800).all(|t| edges(&p, c, t as f64) == edges(&before, before.clip(id).unwrap(), t as f64)));
}

#[test]
fn it_stays_while_clicks_are_near_and_goes_along() {
    let zooms = |clicks: &[Tap]| {
        let (mut p, id) = film([1920, 1080], clicks);
        p.aid(id, Aid::Zoom, true, 2.0);
        (keys(&p, id, Param::Scale), keys(&p, id, Param::X))
    };
    let (one, _) = zooms(&[click(5.0, 0.5, 0.5)]);
    // a double click is one zoom, which ends a little later
    let (double, way) = zooms(&[click(5.0, 0.5, 0.5), click(5.2, 0.5, 0.5)]);
    assert_eq!((double.len(), double[2].0 - one[2].0), (4, 12));
    assert!(way.iter().all(|k| k.1 == 0.0));
    // 3 s later somewhere else: it never goes back in between, and is there when it clicks
    let (near, way) = zooms(&[click(5.0, 0.3, 0.5), click(8.0, 0.7, 0.5)]);
    assert_eq!(near.iter().filter(|k| k.1 == 1.0).count(), 2);
    assert_eq!(way.iter().filter(|k| k.0 <= 300).last(), Some(&(300, 0.4)));
    // the mouse went there slowly, and what was clicked is well inside then
    let there = way.iter().filter(|k| k.0 <= 480).last().unwrap();
    assert!((there.1 + 0.4).abs() < 0.35, "{way:?}");
    let (far, _) = zooms(&[click(5.0, 0.3, 0.5), click(12.0, 0.7, 0.5)]);
    assert_eq!(far.iter().filter(|k| k.1 == 1.0).count(), 4);
    assert!(zooms(&[]).0.is_empty());
    // on another screen
    assert!(zooms(&[click(5.0, 1.3, 0.5)]).0.is_empty());
}

/// Somebody who works: goes somewhere, stops, clicks, sometimes drags, sometimes waits.
fn work(d: &mut Dice, secs: f32) -> Hands {
    let mut h = Hands::default();
    let (mut t, mut at) = (0.0, [0.5f32; 2]);
    while t < secs {
        h.mouse.push([t, at[0], at[1]]);
        at = [0, 1].map(|_| (d.below(1100) as f32 / 1000.0 - 0.05).clamp(0.0, 1.0));
        t += 0.25 + d.below(700) as f32 / 1000.0;
        h.mouse.push([t, at[0], at[1]]);
        t += 0.1;
        if d.below(3) > 0 {
            let len = 0.05 + d.below(100) as f32 / 1000.0;
            h.clicks.push(Tap { at: t, len, spot: at });
            t += len;
        }
        t += if d.below(5) == 0 { d.below(9000) as f32 / 1000.0 } else { 0.2 };
    }
    h
}

#[test]
fn a_zoom_never_shows_what_is_beside_the_picture() {
    let (mut seen, mut all) = (0, 0);
    for seed in Seeds::new(60) {
        let mut d = Dice::new(seed);
        let size = [[1920, 1080], [2560, 1080], [800, 1000], [1366, 768]][d.below(4)];
        let (mut p, id) = film(size, &[]);
        let hands = work(&mut d, SECS as f32);
        p.media[0].hands = Some(Arc::new(hands.clone()));
        let zoom = 1.2 + d.below(180) as f32 / 100.0;
        let plain = d.yes();
        let c = p.clip_mut(id).unwrap();
        if !plain {
            let mut some = |p: Param, from: f32, to: f32| c.anim(p).v = from + (to - from) * d.below(100) as f32 / 100.0;
            some(Param::Scale, 0.4, 1.5);
            some(Param::X, -0.3, 0.3);
            some(Param::Y, -0.3, 0.3);
            some(Param::CropL, 0.0, 0.3);
            some(Param::CropB, 0.0, 0.3);
            some(Param::AnchorX, -1.0, 1.0);
            some(Param::Width, 0.7, 1.3);
            (c.flip_h, c.flip_v) = (d.yes(), d.yes());
        }
        let before = p.clip(id).unwrap().clone();
        p.aid(id, Aid::Zoom, true, zoom);
        let c = p.clip(id).unwrap();
        for (_, a) in c.params.iter().filter(|a| !a.1.keys.is_empty()) {
            assert!(a.keys.windows(2).all(|k| k[0].t < k[1].t), "seed {seed}");
        }
        for t in 0..c.len {
            let (was, now) = (edges(&p, &before, t as f64), edges(&p, c, t as f64));
            let shows = (0..2).all(|i| now[i] <= was[i].max(0.0) + 1e-3 && now[i + 2] >= was[i + 2].min(1.0) - 1e-3);
            assert!(shows, "seed {seed}, frame {t}: {was:?} became {now:?}");
        }
        for k in hands.clicks.iter().filter(|k| plain && k.at as f64 + 0.1 < SECS) {
            let now = edges(&p, c, k.at as f64 * 60.0);
            let at = [0, 1].map(|i| now[i] + (now[i + 2] - now[i]) * k.spot[i]);
            all += 1;
            seen += at.iter().all(|v| (-0.001..=1.001).contains(v)) as i32;
        }
    }
    println!("{seen} of {all} clicks are seen");
    assert!(all > 200 && seen as f32 > all as f32 * 0.99, "{seen} of {all}");
}

#[test]
fn rings_and_the_spot_go_with_the_mouse() {
    let (mut p, id) = film([1920, 1080], &[click(5.0, 0.25, 0.75), click(5.2, 0.25, 0.75), click(9.0, 0.5, 0.5)]);
    p.aid(id, Aid::Mouse, true, 2.0);
    // once more does not make a second one
    p.aid(id, Aid::Mouse, true, 2.0);
    let c = p.clip(id).unwrap();
    assert_eq!(c.effects.len(), 1);
    let at = |t: f64| {
        let e = &c.effects_at(t)[0];
        let i = e.kind.values.iter().position(|v| v.key == "centre").unwrap();
        ([e.values[i][0], e.values[i][1]], e.get("click"))
    };
    assert_eq!((at(0.0).1, at(299.0).1, at(300.0)), (1.0, 1.0, ([-0.25, 0.25], 0.0)));
    // the first ring makes room for the second one
    assert!((at(311.0).1 - 11.0 / 30.0).abs() < 1e-4 && at(312.0).1 == 0.0 && (at(327.0).1 - 0.5).abs() < 1e-4);
    assert_eq!((at(342.0).1, at(539.0).1, at(540.0)), (1.0, 1.0, ([0.0, 0.0], 0.0)));
    p.aid(id, Aid::Mouse, false, 2.0);
    assert!(p.clip(id).unwrap().effects.is_empty());
}

#[test]
fn keys_become_labels() {
    let (mut p, id) = film([1920, 1080], &[]);
    let press = |at: f32, len: f32, key: &str| Press { at, len, key: key.into(), typed: key.chars().count() == 1 };
    let mut keys = vec![press(1.0, 0.1, "Ctrl+S"), press(3.0, 0.1, "Ctrl+Z"), press(3.5, 0.1, "Ctrl+Z"), press(4.0, 3.0, "Tab")];
    keys.extend("hi you".chars().enumerate().map(|(i, c)| press(10.0 + i as f32 * 0.2, 0.1, &c.to_string())));
    keys.push(press(29.5, 2.0, "Esc"));
    p.media[0].hands = Some(Arc::new(Hands { keys, ..Default::default() }));
    p.aid(id, Aid::Keys, true, 2.0);
    let all = |p: &Project| {
        let t = p.tracks.iter().find(|t| t.name == "Keys");
        t.map_or(vec![], |t| t.clips.iter().map(|c| (c.start, c.end(), c.words().unwrap().to_string())).collect::<Vec<_>>())
    };
    let said =
        [(60, 132, "Ctrl+S"), (180, 210, "Ctrl+Z"), (210, 240, "Ctrl+Z ×2"), (240, 486, "Tab"), (600, 732, "hi you"), (1770, 1800, "Esc")];
    assert_eq!(all(&p), said.map(|(a, b, t)| (a, b, t.to_string())));
    assert!(p.has_aid(p.clip(id).unwrap(), Aid::Keys));
    // they are chosen with the recording, and one of them alone
    let ids = |p: &Project| p.tracks.iter().find(|t| t.name == "Keys").unwrap().clips.iter().map(|c| c.id).collect::<Vec<_>>();
    assert_eq!(p.with_groups(&[id].into()).len(), 7);
    assert_eq!(p.with_groups(&[ids(&p)[0]].into()).len(), 1);
    let change = |p: &mut Project, f: &dyn Fn(&mut Project)| {
        let before = p.clone();
        f(p);
        p.pack_main();
        p.follow_main(&before);
    };
    let whole = p.clone();
    // what is thrown away takes its labels along, and the others go with the rest
    let right = p.split(id, 500).unwrap();
    change(&mut p, &|p| p.delete(&p.with_groups(&[id].into()), true));
    assert_eq!(all(&p), [(100, 232, "hi you".to_string()), (1270, 1300, "Esc".into())]);
    change(&mut p, &|p| p.set_speed(right, 2.0));
    assert_eq!(all(&p), [(50, 116, "hi you".to_string()), (635, 650, "Esc".into())]);
    // the key that was pressed in a part that is gone is gone too
    change(&mut p, &|p| p.trim_start(right, 100, true));
    assert_eq!(all(&p), [(535, 550, "Esc".to_string())]);
    p.aid(right, Aid::Keys, true, 2.0);
    assert_eq!(all(&p).len(), 1);
    p.aid(right, Aid::Keys, false, 2.0);
    assert!(all(&p).is_empty() && !p.has_aid(p.clip(right).unwrap(), Aid::Keys));
    // somewhere else without the magnet
    let mut p = whole;
    p.magnetic = false;
    let those = p.with_groups(&[id].into());
    p.move_clips(&those, 100, TrackKind::Video, 0);
    assert_eq!((p.clip(id).unwrap().start, all(&p)[0].0), (100, 160));
}

#[test]
fn it_fits_a_clip_that_was_changed() {
    let (mut p, id) = film([1920, 1080], &[click(5.0, 0.5, 0.5), click(20.0, 0.9, 0.1)]);
    p.trim_start(id, 240, true);
    p.set_speed(id, 2.0);
    p.aid(id, Aid::Mouse, true, 2.0);
    p.aid(id, Aid::Zoom, true, 2.0);
    let click_at = |p: &Project| {
        let keys = &p.clip(id).unwrap().effects[0].values["click"][0].keys;
        keys.iter().filter(|k| k.v == 0.0).map(|k| k.t).collect::<Vec<_>>()
    };
    // (5 - 4) / 2 s and (20 - 4) / 2 s, and the zoom is as quick as ever
    assert_eq!(click_at(&p), [30, 480]);
    assert_eq!(keys(&p, id, Param::Scale).iter().map(|k| k.0).collect::<Vec<_>>()[..4], [-12, 30, 129, 183]);
    p.clip_mut(id).unwrap().turn_around();
    p.aid(id, Aid::Mouse, true, 2.0);
    let len = p.clip(id).unwrap().len;
    // backwards a button goes down where it was let go
    assert_eq!(click_at(&p), [len - 483, len - 33]);
    p.remap(id);
    p.aid(id, Aid::Mouse, true, 2.0);
    assert!(click_at(&p).iter().zip([len - 480, len - 30]).all(|(a, b)| (a - b).abs() <= 1), "{:?} of {len}", click_at(&p));
}

#[test]
fn a_project_keeps_its_notes_and_older_ones_are_as_before() {
    let (mut p, id) = film([1920, 1080], &[click(5.0, 0.5, 0.5)]);
    Aid::ALL.iter().for_each(|a| p.aid(id, *a, true, 1.8));
    let text = p.text().unwrap();
    assert!(text.contains(&format!("\"version\":{HANDS}")));
    let back = Project::read(&text, "a").unwrap();
    assert_eq!((&back.tracks, &back.media), (&p.tracks, &p.media));
    p.media[0].hands = None;
    p.aid(id, Aid::Keys, false, 1.0);
    assert!(!p.text().unwrap().contains(&format!("\"version\":{HANDS}")));
    let (mut p, _) = film([1920, 1080], &[click(f32::NAN, 0.5, 0.5), click(7.0, 0.5, 0.5), click(5.0, 0.5, 0.5)]);
    Arc::make_mut(p.media[0].hands.as_mut().unwrap()).mouse.push([1.0, f32::INFINITY, 0.0]);
    p.check().unwrap();
    let h = p.media[0].hands.clone().unwrap();
    assert!(h.clicks.iter().map(|c| c.at).eq([5.0, 7.0]) && h.mouse.iter().flatten().all(|v| v.is_finite()));
    assert!(p.as_template(&Default::default()).0.media.iter().all(|m| m.hands.is_none()));
}

#[test]
fn a_thousand_clicks_are_quick_and_the_way_gets_thin() {
    let mut d = Dice::new(5);
    let mut h = work(&mut d, 3600.0);
    // as it comes in, 60 times a second
    let (few, mut n) = (h.mouse.clone(), 0);
    h.mouse = (0..3600 * 60)
        .map(|i| {
            let t = i as f32 / 60.0;
            while n + 1 < few.len() && few[n + 1][0] <= t {
                n += 1;
            }
            let (a, b) = (few[n], few[(n + 1).min(few.len() - 1)]);
            let x = if b[0] > a[0] { ((t - a[0]) / (b[0] - a[0])).clamp(0.0, 1.0) } else { 0.0 };
            [t, a[1] + (b[1] - a[1]) * x, a[2] + (b[2] - a[2]) * x]
        })
        .collect();
    h.thin();
    println!("{} clicks, {} places of {} corners", h.clicks.len(), h.mouse.len(), few.len());
    assert!(h.clicks.len() > 1000 && h.mouse.len() < few.len() * 3);
    let (mut p, id) = film([1920, 1080], &[]);
    (p.media[0].dur, p.media[0].hands) = (3600.0, Some(Arc::new(h)));
    p.clip_mut(id).unwrap().len = 3600 * 60;
    let begin = std::time::Instant::now();
    Aid::ALL.iter().for_each(|a| p.aid(id, *a, true, 1.8));
    println!("all three in {:.0?}", begin.elapsed());
    assert!(begin.elapsed().as_secs() < 5);
}
