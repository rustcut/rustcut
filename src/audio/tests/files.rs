//! The tools of a sound page on files as people have them: 44.1 and 48 kHz, one, two and six channels, and an hour long.
use super::effects::speech;
use super::*;
use crate::audio::scrub::{Piece, Scrub};

/// a recording that was cut off and has a quiet room in its pauses, as 24 bits with this rate and so many channels
fn file(s: &mut Studio, rate: u32, channels: usize) -> Id {
    let room = |i: usize| noise(i as f32) * 0.002;
    let v: Vec<Frame> = speech(6.0, 130.0, 0.2).iter().enumerate().map(|(i, v)| [v[0].clamp(-0.4, 0.4) + room(i); 2]).collect();
    let id = s.p.id();
    let (raw, path) = (s.dir.join(format!("{id}.wav")), s.dir.join(format!("{id}.mkv")));
    let mut wav = record::Wav::new(std::fs::File::create(&raw).unwrap(), rate, if channels == 1 { 1 } else { 2 }).unwrap();
    wav.push(&v).unwrap();
    wav.finish().unwrap();
    let path = if channels == 6 {
        let args = ["-i", raw.to_str().unwrap(), "-af", "pan=5.1|c0=0*c0|c1=0*c0|c2=c0|c3=0*c0|c4=0*c0|c5=0*c0", "-c:a", "pcm_s24le"];
        crate::media::tests::make(&args, &path);
        path
    } else {
        raw
    };
    s.p.media.push(Media { id, ..crate::media::probe(&path).unwrap() });
    id
}

#[test]
fn every_rate_and_every_number_of_channels() {
    for (rate, channels) in [(44100, 1), (44100, 2), (48000, 1), (48000, 2), (44100, 6), (48000, 6)] {
        for speakers in [Speakers::Stereo, Speakers::Five] {
            let mut s = Studio::new("files");
            s.p.speakers = speakers;
            let m = file(&mut s, rate, channels);
            assert_eq!(s.p.media[0].sounds[0].channels as usize, channels);
            s.clip(0, m, 0, 150, 0).sound_effects = vec![effect(Fx::Declip(Declip::default()))];
            let id = s.p.tracks[0].clips[0].id;
            let count = speakers.channels();
            let mix = |s: &Studio| {
                let _kept = s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
                let mut out = vec![0f32; 4 * SR as usize * count];
                assert!(Mixer::new(None).mix_to(&s.p, &s.bank, 0, 1, &mut out, count));
                out
            };
            let top = |v: &[f32]| v.iter().fold(0f32, |m, v| m.max(v.abs()));
            let bad = top(&mix(&s));
            let new = learn(&s.p, &s.bank, Whose::Clip(id), 0, None, &AtomicBool::new(false)).unwrap();
            let Fx::Declip(d) = new else { panic!() };
            s.p.clip_mut(id).unwrap().sound_effects[0].fx = new;
            let mixed = mix(&s);
            let good = top(&mixed);
            let h = s.p.hole(0, (60, 90)).unwrap();
            let (made, n) = room(&s.p, &s.bank, &h).unwrap();
            // only the middle one speaks in surround, and the noise of its room is as loud as there
            let made: Vec<Frame> = made.chunks_exact(n).map(|v| [v[if n == 6 { 2 } else { 0 }]; 2]).collect();
            assert_eq!(n, if channels == 6 { 6 } else { 2 });
            let made = &made[4800..made.len() - 4800];
            let mut scrub = Scrub::default();
            scrub.go(Piece::new(s.p.fps, 19, 1));
            let piece = scrub.due(0).unwrap();
            let (mut wide, mut raw) = (vec![], vec![Wide::default(); piece.needs()]);
            mix_at(&mut Mixer::new(None), &s.p, &s.bank, piece.at, 1, count, &mut wide, &mut raw);
            scrub.put(piece, &raw);
            let heard: Vec<Wide> = std::iter::from_fn(|| scrub.take()).collect();
            let loud = heard.iter().flatten().fold(0f32, |m, v| m.max(v.abs()));
            println!(
                "{rate} Hz, {channels} channels to {count} speakers: cut at {:.3}, highest {bad:.3} -> {good:.3}, room {:.1} dB, scrubbed {} samples up to {loud:.2}",
                d.cut.up,
                to_db(rms(made)[0]),
                heard.len()
            );
            assert!(d.cut.known() && good > bad * 1.3, "nothing was repaired");
            assert!((-70.0..-50.0).contains(&to_db(rms(made)[0])));
            let own = top(&mixed[piece.at as usize * count..][..1920 * count]);
            assert!(loud > 0.01 && loud <= own * 1.01 && loud > own * 0.5 && heard.len() == 1920, "{loud} of {own}");
        }
    }
}

#[test]
fn an_hour_with_one_shout() {
    let mut s = Studio::new("hour");
    let v = speech(5.0, 130.0, 0.05);
    let n = v.len();
    let m = s.media(3600.0, |i| {
        let i = i as usize;
        let x = v[i % n][0];
        if (i / SR as usize) == 2000 { (x * 6.0).clamp(-0.5, 0.5) } else { x }
    });
    s.clip(0, m, 0, 3600 * 30, 0).sound_effects = vec![effect(Fx::Declip(Declip::default()))];
    let id = s.p.tracks[0].clips[0].id;
    drop(s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap());
    let from = std::time::Instant::now();
    let Fx::Declip(d) = learn(&s.p, &s.bank, Whose::Clip(id), 0, None, &AtomicBool::new(false)).unwrap() else { panic!() };
    println!("an hour: cut at {:.3}, found in {:.1} s", d.cut.up, from.elapsed().as_secs_f32());
    near(d.cut.up, 0.5, 0.01);
    assert!(from.elapsed().as_secs() < 15 || env!("OPT_LEVEL") == "0");
}

#[test]
fn a_bug_while_decoding_is_an_error_and_no_endless_wait() {
    let mut s = Studio::new("bug");
    let m = s.media(1.0, |_| 0.1);
    let nowhere = Repair { area: Area::Box([f64::NAN, 100.0], [f64::NAN, 200.0]), cure: Cure::Remove };
    s.clip(0, m, 0, 30, 0).repairs = vec![nowhere];
    let (done, wait) = std::sync::mpsc::channel();
    let (p, bank) = (s.p.clone(), s.bank.clone());
    std::thread::spawn(move || done.send(bank.wait_all(&p, &AtomicBool::new(false)).map(|_| ())));
    let e = wait.recv_timeout(Duration::from_secs(30)).unwrap().unwrap_err();
    assert!(e.contains("hit a bug"), "{e}");
}

/// a WAV in 32 bit float, two channels
fn float(s: &mut Studio, data: &[Frame]) -> Id {
    let id = s.p.id();
    let path = s.dir.join(format!("{id}.wav"));
    let size = data.len() as u32 * 8;
    let mut f = [b"RIFF", &(size + 36).to_le_bytes()[..], b"WAVEfmt ", &16u32.to_le_bytes(), &[3, 0, 2, 0]].concat();
    f.extend([48000u32.to_le_bytes(), 384_000u32.to_le_bytes(), [8, 0, 32, 0], *b"data", size.to_le_bytes()].concat());
    f.extend_from_slice(bytemuck::cast_slice(data));
    std::fs::write(&path, f).unwrap();
    s.p.media.push(Media { id, ..crate::media::probe(&path).unwrap() });
    id
}
fn sine(level: f32, secs: usize) -> Vec<Frame> {
    (0..secs * SR as usize).map(|i| [level * (std::f64::consts::TAU * 997.0 * i as f64 / SR as f64).sin() as f32; 2]).collect()
}
/// how far what is wrong lies below the sound, in dB
fn clean(got: &[Frame], want: &[Frame]) -> f32 {
    let power = |v: &mut dyn Iterator<Item = f32>| v.map(|v| (v as f64).powi(2)).sum::<f64>();
    let wrong = power(&mut got.iter().zip(want).map(|(a, b)| a[0] - b[0]));
    (10.0 * (power(&mut want.iter().map(|v| v[0])) / wrong.max(1e-30)).log10()) as f32
}

#[test]
fn a_recording_above_0_db_comes_back_when_it_is_turned_down() {
    let mut s = Studio::new("loudfloat");
    let mut data = sine(4.0, 2);
    // a stranger's file can hold anything
    (data[90_000], data[90_001], data[90_002]) = ([f32::NAN; 2], [f32::INFINITY; 2], [-1e30; 2]);
    let m = float(&mut s, &data);
    s.clip(0, m, 0, 60, 0).gain = -20.0;
    let got = s.mix(0, 48000, 1024);
    let want = sine(0.4, 1);
    println!("12 dB too loud, turned down by 20: {:.1} dB", clean(&got[200..], &want[200..]));
    assert!(clean(&got[200..], &want[200..]) > 100.0);
    let pcm = s.bank.peek(&s.p.media[0], Heard::plain()).unwrap();
    near(pcm.loudest(10..20), 4.0, 0.01);
    assert!(s.mix(48000, 48000, 1024).iter().flatten().all(|v| v.is_finite()));
    // a compound clip keeps it too
    let id = s.p.tracks[0].clips[0].id;
    s.p.clip_mut(id).unwrap().gain = 0.0;
    let outer = s.p.make_compound(&[id].into()).unwrap().0;
    s.p.clip_mut(outer).unwrap().gain = -20.0;
    assert!(clean(&s.mix(0, 48000, 1024)[200..], &want[200..]) > 100.0);
}

/// 24 bit in, 24 bit out: a tone 80 dB down has 12 dB over its error with 16 bit.
#[test]
fn quiet_24_bit_gets_through_to_the_file() {
    let mut s = Studio::new("deep");
    let want = sine(1e-4, 3);
    let raw = s.dir.join("quiet.wav");
    let mut wav = record::Wav::new(std::fs::File::create(&raw).unwrap(), SR as u32, 2).unwrap();
    wav.push(&want).unwrap();
    wav.finish().unwrap();
    let m = s.p.id();
    s.p.media.push(Media { id: m, ..crate::media::probe(&raw).unwrap() });
    let id = s.clip(0, m, 0, 90, 0).id;
    for painted in [false, true] {
        if painted {
            // somewhere else in the same sound, and far above the tone
            let area = Area::Box([1.0, 8000.0], [1.5, 9000.0]);
            s.p.clip_mut(id).unwrap().repairs = vec![Repair { area, cure: Cure::Remove }];
        }
        use crate::export::Format::*;
        for (format, name) in [(Flac, "o.flac"), (Wav, "o.wav"), (ProRes, "o.mov")] {
            let out = crate::export::tests::go(&s.p, &s.dir.join(name), |e| (e.format, e.encoder) = (format, String::new())).unwrap();
            let raw = crate::export::tests::decode(&out, &["-f", "f32le", "-ac", "2"]);
            let got: Vec<Frame> = bytemuck::pod_collect_to_vec(&raw);
            println!("{name}, painted {painted}: {:.1} dB", clean(&got[24000..120_000], &want[24000..120_000]));
            assert!(clean(&got[24000..120_000], &want[24000..120_000]) > 55.0);
        }
    }
}

#[test]
fn a_cache_file_that_is_not_whole_is_made_again() {
    let mut s = Studio::new("notwhole");
    let m = s.media(2.0, |i| 0.3 * (i * 0.05).sin());
    let path = s.p.media(m).unwrap().path.clone();
    let good = decode(&path, Heard::plain(), 2, &[]).unwrap();
    let (file, want) = (good.path().to_path_buf(), good.samples().to_vec());
    drop(good);
    let whole = std::fs::read(&file).unwrap();
    let mut zeros = whole.clone();
    zeros[whole.len() / 4..whole.len() / 2].fill(0);
    for bad in [&whole[..whole.len() / 2], &whole[..whole.len() - 4], &zeros, &[], &whole[whole.len() - 16..]] {
        // as if it was made before a disk failed
        std::fs::write(&file, bad).unwrap();
        assert!(Pcm::load(&file, 2).is_err(), "{} bytes", bad.len());
        assert!(decode(&path, Heard::plain(), 2, &[]).unwrap().samples() == want);
    }
    assert!(std::fs::read(&file).unwrap() == whole);
}

/// Playing long sounds that do not fit into the memory, with jumps. In a small computer made of a large one:
/// `systemd-run --user --scope -p MemoryMax=600M cargo test long_sounds_with -- --ignored --nocapture`, SOUNDS=8 MINUTES=20
#[test]
#[ignore = "only measures"]
#[cfg(target_os = "linux")]
fn long_sounds_with_little_memory() {
    let number = |k: &str, or: i64| std::env::var(k).ok().and_then(|v| v.parse().ok()).unwrap_or(or);
    let (count, minutes) = (number("SOUNDS", 8), number("MINUTES", 20));
    let mut s = Studio::new("littlememory");
    for i in 0..count {
        let path = s.dir.join(format!("{i}.flac"));
        let tone = format!("sine={}:d={}:r=48000", 200 + i * 70, minutes * 60);
        crate::media::tests::make(&["-f", "lavfi", "-i", &tone, "-c:a", "flac", "-ac", "2"], &path);
        let id = s.p.id();
        s.p.media.push(Media { id, ..crate::media::probe(&path).unwrap() });
        s.clip(i as usize, id, 0, (minutes * 60 - 60) * 30, i * 7);
    }
    let ms = |t: std::time::Instant| t.elapsed().as_secs_f64() * 1000.0;
    let t = std::time::Instant::now();
    let kept = s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    println!("made {count} sounds of {minutes} minutes in {:.0} ms", ms(t));
    drop(kept);
    s.bank.keep_only(&Default::default());
    let t = std::time::Instant::now();
    let _kept = s.bank.wait_all(&s.p, &AtomicBool::new(false)).unwrap();
    println!("opened again in {:.0} ms", ms(t));
    let faults = || {
        std::fs::read_to_string("/proc/self/stat").unwrap().rsplit(") ").next().unwrap().split(' ').nth(9).unwrap().parse::<i64>().unwrap()
    };
    let (mut mixer, mut out, had) = (Mixer::new(None), vec![[0f32; 2]; 1024], faults());
    let (mut first, mut rest) = (vec![], vec![]);
    for jump in 0..100 {
        let from = (tools::random(jump as f64).abs() as f64 * ((minutes - 2) * 60 * SR) as f64) as i64;
        for k in 0..100 {
            let t = std::time::Instant::now();
            assert!(mixer.mix(&s.p, &s.bank, from + k * 1024, 1, &mut out));
            if k == 0 { &mut first } else { &mut rest }.push(ms(t));
        }
    }
    let secs = 100.0 * 100.0 * 1024.0 / SR as f64;
    for (what, mut v) in [("after a jump", first), ("while playing", rest)] {
        v.sort_by(f64::total_cmp);
        println!(
            "{what}: a block of 21 ms takes {:.2} ms, 99 of 100 under {:.2}, longest {:.2}",
            v[v.len() / 2],
            v[v.len() * 99 / 100],
            v[v.len() - 1]
        );
    }
    println!("the disk was asked {:.1} times for each second", (faults() - had) as f64 / secs);
}
