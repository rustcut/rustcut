//! Takes a song apart into voice, drums, bass and the rest. The network runs in rustcut-speech (tools/speech/split.cpp), here is what
//! goes into it and what is made of its answer. Voice, drums and bass stay in the cache as one sound of six channels. The rest is
//! what these three leave of the song, so all parts together always are the song again.
use crate::audio::pcm::{cached, room_for};
use crate::audio::{Bank, Frame, Heard, Pcm};
use crate::media::{ffmpeg, no_start, probe};
use crate::model::*;
use crate::speech::Progress;
use crate::speech::engine::{self, CANCELLED, Pipes};
use std::ffi::OsStr;
use std::io::{BufRead, BufReader, BufWriter, Read, Write};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{RecvTimeoutError, sync_channel};
use std::time::{Duration, Instant};

/// what the network knows
const RATE: i64 = 44100;
/// voice, drums and bass, left and right each
const CHANNELS: usize = 6;
/// More sound around the part, in samples of 48000 a second: the filters reach into it. That is a whole number at 44100 too.
const AROUND: i64 = 1600;

/// Another number of samples a second, by a sinc in a Blackman window.
struct Rate {
    up: i64,
    down: i64,
    /// so many old samples on each side of a new one
    half: i64,
    /// `2 * half` weights for each of the `up` places a new sample can have between two old ones
    weights: Vec<f32>,
}

impl Rate {
    fn new(from: i64, to: i64) -> Rate {
        let (mut a, mut b) = (from, to);
        while b > 0 {
            (a, b) = (b, a % b);
        }
        let (up, down) = (to / a, from / a);
        let edge = 0.95 * (to as f64 / from as f64).min(1.0);
        let half = (64.0 / edge).ceil() as i64;
        let pi = std::f64::consts::PI;
        let weights = (0..up).flat_map(|p| {
            let one = (1 - half..=half).map(|k| {
                let x = k as f64 - p as f64 / up as f64;
                let (s, w) = (pi * edge * x, pi * x / half as f64);
                (if x == 0.0 { 1.0 } else { s.sin() / s }) * (0.42 + 0.5 * w.cos() + 0.08 * (2.0 * w).cos())
            });
            let one: Vec<f64> = one.collect();
            let sum: f64 = one.iter().sum();
            one.into_iter().map(move |w| (w / sum) as f32)
        });
        Rate { up, down, half, weights: weights.collect() }
    }
    /// the first old sample that new sample `n` needs, and the last one
    fn needs(&self, n: i64) -> (i64, i64) {
        let at = (n * self.down).div_euclid(self.up);
        (at + 1 - self.half, at + self.half)
    }
    fn at<const N: usize>(&self, n: i64, old: impl Fn(i64) -> [f32; N]) -> [f32; N] {
        let wide = 2 * self.half as usize;
        let place = (n * self.down).rem_euclid(self.up) as usize;
        let from = self.needs(n).0;
        let mut sum = [0.0; N];
        for (k, w) in self.weights[place * wide..][..wide].iter().enumerate() {
            let x = old(from + k as i64);
            sum.iter_mut().zip(x).for_each(|(s, x)| *s += x * w);
        }
        sum
    }
}

static NO_CARD: AtomicBool = AtomicBool::new(false);

/// Which part of a sound is taken apart, in samples.
pub type Span = (i64, i64);

/// What the cache knows such a part by. The name of the song there stands for its file, its changes and its repairs. Another number
/// when another network or other sums are used.
// stays English
fn kept(song: &Pcm, span: Span) -> PathBuf {
    format!("parts 1 {} {} {}", span.0, span.1, song.path().file_name().unwrap_or_default().to_string_lossy()).into()
}

/// Voice, drums and bass of a part of a song. From the cache when that part was taken apart before, else it takes minutes.
/// `models`: the encoder and the separator.
pub fn apart(program: &Path, models: [&Path; 2], song: &Pcm, span: Span, prog: &Progress) -> Result<Pcm, String> {
    cached((&kept(song, span), &[]), Heard::plain(), CHANNELS as u8, |part, _| {
        prog.all.store((span.1 - span.0) * 1000 / SR, Ordering::Relaxed);
        room_for(part, (span.1 - span.0) as f64 / SR as f64, CHANNELS)?;
        loop {
            let card = !NO_CARD.load(Ordering::Relaxed);
            match once(program, models, song.samples(), span, prog, card, part) {
                Err(e) if e == CANCELLED => return Err(e),
                // it may not have enough memory, or its driver is broken. The processor can do it too
                Err(_) if card => NO_CARD.store(true, Ordering::Relaxed),
                r => return r.map(|_| None).map_err(|e| tf!("The song could not be split: {e}")),
            }
        }
    })
}

fn once(
    program: &Path,
    models: [&Path; 2],
    song: &[Frame],
    (from, to): Span,
    prog: &Progress,
    card: bool,
    part: &Path,
) -> Result<(), String> {
    // a card that is silent for so long hangs. A slow processor may need minutes for the first piece
    const HANGS: Duration = Duration::from_secs(180);
    let many = (to - from + 2 * AROUND) * RATE / SR + 1;
    let [threads, length] = [engine::threads() as i64, many].map(|n| n.to_string());
    let args: [&OsStr; 6] =
        ["split".as_ref(), models[0].as_ref(), models[1].as_ref(), threads.as_ref(), length.as_ref(), "no-gpu".as_ref()];
    let Pipes { id, mut input, output, errors } = engine::start(program, &args[..if card { 5 } else { 6 }])?;
    prog.done.store(0, Ordering::Relaxed);
    *prog.first.lock().unwrap() = None;
    let mut file = BufWriter::new(std::fs::File::create(part).map_err(|e| plain(&e))?);

    std::thread::scope(|s| {
        s.spawn(move || {
            let (rate, old) =
                (Rate::new(SR, RATE), |i: i64| usize::try_from(i).ok().and_then(|i| song.get(i)).copied().unwrap_or_default());
            for begin in (0..many).step_by(RATE as usize) {
                let block: Vec<Frame> = (begin..(begin + RATE).min(many)).map(|n| rate.at(n, |i| old(from - AROUND + i))).collect();
                if input.write_all(bytemuck::cast_slice(&block)).is_err() {
                    return;
                }
            }
        });
        let (tx, blocks) = sync_channel::<Vec<u8>>(4);
        let heart = tx.clone();
        let words = s.spawn(move || {
            let mut last = String::new();
            for line in BufReader::new(errors).lines().map_while(Result::ok) {
                match line.strip_prefix("done ").map(|share| share.parse::<f64>().unwrap_or(0.0)) {
                    Some(share) => {
                        let done = (share.clamp(0.0, 1.0) * prog.all.load(Ordering::Relaxed) as f64) as i64;
                        prog.done.store(done, Ordering::Relaxed);
                        // the time left is reckoned from here, before that it has read the model
                        prog.first.lock().unwrap().get_or_insert((Instant::now(), done));
                        // an empty block only says that it lives
                        let _ = heart.try_send(vec![]);
                    }
                    None if line.trim().is_empty() || line.starts_with("on ") => {}
                    None => last = line.trim().to_string(),
                }
            }
            last
        });
        s.spawn(move || {
            let mut output = BufReader::with_capacity(1 << 20, output);
            loop {
                let mut block = vec![];
                match output.by_ref().take(32 * RATE as u64).read_to_end(&mut block) {
                    Ok(n) if n > 0 && tx.send(block).is_ok() => {}
                    _ => return,
                }
            }
        });

        let back = Rate::new(RATE, SR);
        // what came so far and is still needed, the first of them is number `base`
        let (mut got, mut base, mut at) = (Vec::<[f32; 8]>::new(), 0, 0);
        let mut last = Instant::now();
        let r = loop {
            if prog.stop.load(Ordering::Relaxed) {
                break Err(CANCELLED.to_string());
            }
            match blocks.recv_timeout(Duration::from_millis(100)) {
                Ok(block) => {
                    last = Instant::now();
                    got.extend(block.as_chunks::<32>().0.iter().map(|b| bytemuck::pod_read_unaligned::<[f32; 8]>(b)));
                    let mut out: Vec<[f32; CHANNELS]> = vec![];
                    while at < to - from && back.needs(at + AROUND).1 < base + got.len() as i64 {
                        out.push(back.at(at + AROUND, |i| *got[(i - base) as usize].first_chunk().unwrap()));
                        at += 1;
                    }
                    if let Err(e) = file.write_all(bytemuck::cast_slice(&out)) {
                        break Err(plain(&e));
                    }
                    let gone = (back.needs(at + AROUND).0 - base).clamp(0, got.len() as i64);
                    got.drain(..gone as usize);
                    base += gone;
                    if at == to - from {
                        break file.flush().map_err(|e| plain(&e));
                    }
                }
                Err(RecvTimeoutError::Disconnected) => break Err(String::new()),
                Err(RecvTimeoutError::Timeout) if card && last.elapsed() > HANGS => {
                    break Err(t!("the graphics card is not responding").into());
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
        };
        engine::kill(id);
        drop(blocks);
        let said = words.join().unwrap_or_default();
        r.map_err(|e| if e.is_empty() { said } else { e })
    })
}

/// The sound of a clip as a file has it, with its repairs, to take it apart.
pub fn song_of(bank: &Bank, p: &Project, c: &Clip, stop: &AtomicBool) -> Result<Arc<Pcm>, String> {
    let m = p.media_of(c).ok_or(t!("The song is not in the project any more"))?;
    bank.wait(p, m, Heard::by(c), &c.repairs, stop)
}

/// Which samples of a sound belong to these seconds of it, None when that is next to nothing.
pub fn span_of(song: &Pcm, (from, to): (f64, f64)) -> Option<Span> {
    let all = song.samples().len() as i64;
    let at = |secs: f64| (secs * SR as f64) as i64;
    // whole seconds, so a clip that is made a little shorter or longer finds the same part again
    let span = (at(from.max(0.0).floor()).min(all), at(to.max(0.0).ceil()).min(all));
    (span.1 - span.0 >= SR / 10).then_some(span)
}

/// One part as a sound of two channels, `three` is what `apart` gave for this span of the song.
fn sound<'a>(song: &'a Pcm, three: &'a Pcm, span: Span, part: SongPart) -> impl Iterator<Item = Frame> + 'a {
    let all = three.all().as_chunks::<CHANNELS>().0.iter();
    let old = song.samples().get(span.0 as usize..).unwrap_or_default().iter().copied().chain(std::iter::repeat([0.0; 2]));
    all.zip(old).map(move |(t, s)| {
        let side = |ch: usize| match part {
            SongPart::Voice => t[ch],
            SongPart::Drums => t[2 + ch],
            SongPart::Bass => t[4 + ch],
            SongPart::Rest => s[ch] - t[ch] - t[2 + ch] - t[4 + ch],
            SongPart::Music => s[ch] - t[ch],
        };
        [side(0), side(1)]
    })
}

/// Write these parts into files of their own without a loss: FLAC with 24 bits, or WAV with floating point when something in it is
/// louder than a FLAC can hold. `name` is the song. `hidden`: words under a beep, in milliseconds of the song. They are silent in the
/// files, or splitting a song would bring them back.
pub fn write_parts(
    song: &Pcm,
    three: &Pcm,
    span: Span,
    parts: &[SongPart],
    hidden: &[(i64, i64)],
    (folder, name): (&Path, &str),
    stop: &AtomicBool,
) -> Result<Vec<(SongPart, Media)>, String> {
    std::fs::create_dir_all(folder).map_err(|e| tf!("Could not write to {}: {}", folder.display(), plain(&e)))?;
    let mut out: Vec<(SongPart, Media)> = vec![];
    for &part in parts {
        let quiet = |i: i64| hidden.iter().any(|h| (h.0..h.1).contains(&((span.0 + i) * 1000 / SR)));
        let all = || (0..).zip(sound(song, three, span, part)).map(|(i, s)| if quiet(i) { [0.0; 2] } else { s });
        let high = all().flatten().fold(0f32, |a, v| a.max(v.abs()));
        let (ext, how) = match high < 1.0 {
            true => ("flac", &["-c:a", "flac", "-sample_fmt", "s32", "-bits_per_raw_sample", "24"][..]),
            false => ("wav", &["-c:a", "pcm_f32le", "-rf64", "auto"][..]),
        };
        // the part comes first, a card in the library only has room for some letters
        let called = format!("{} - {name}", crate::lang::text_in("name", part.name()));
        let free = |n: u32| folder.join(if n < 2 { format!("{called}.{ext}") } else { format!("{called} ({n}).{ext}") });
        let to = (1..).map(free).find(|p| !p.exists()).unwrap();
        let written = encode(all(), how, &to, stop).and_then(|()| probe(&to));
        match written {
            Ok(m) => out.push((part, m)),
            Err(e) => {
                let _ = std::fs::remove_file(&to);
                out.iter().for_each(|(_, m)| _ = std::fs::remove_file(&m.path));
                return Err(e);
            }
        }
    }
    Ok(out)
}

fn encode(all: impl Iterator<Item = Frame>, how: &[&str], to: &Path, stop: &AtomicBool) -> Result<(), String> {
    let mut c = ffmpeg();
    c.args(["-f", "f32le", "-ar", &SR.to_string(), "-ac", "2", "-i", "pipe:0"]).args(how).arg(crate::media::input(to));
    let mut child = c.stdin(Stdio::piped()).stderr(Stdio::piped()).spawn().map_err(|e| no_start("ffmpeg", e))?;
    let (mut pipe, mut errors) = (child.stdin.take().unwrap(), child.stderr.take().unwrap());
    let mut all = all.peekable();
    while all.peek().is_some() && !stop.load(Ordering::Relaxed) {
        let block: Vec<Frame> = all.by_ref().take(SR as usize).collect();
        if pipe.write_all(bytemuck::cast_slice(&block)).is_err() {
            break; // ffmpeg quit, its own message says why
        }
    }
    drop(pipe);
    let mut said = String::new();
    let _ = errors.read_to_string(&mut said);
    let good = child.wait().is_ok_and(|s| s.success());
    match good {
        _ if stop.load(Ordering::Relaxed) => Err(CANCELLED.into()),
        true => Ok(()),
        false => Err(tf!("Could not write to {}: {}", to.display(), said.trim().lines().last().unwrap_or_default())),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::audio::tests::Studio;
    use crate::media::tests::{clear, dir};
    use std::f32::consts::TAU;

    fn off(a: impl Iterator<Item = f32>, b: impl Iterator<Item = f32>) -> f32 {
        let (loud, off) = a.zip(b).fold((0f64, 0f64), |(l, o), (a, b)| (l + (a as f64).powi(2), o + (a as f64 - b as f64).powi(2)));
        (10.0 * (loud / off.max(1e-30)).log10()) as f32
    }

    #[test]
    fn to_the_rate_of_the_network_and_back() {
        let tone = |hz: f64, rate: i64| move |i: i64| [((std::f64::consts::TAU * hz * i as f64 / rate as f64).sin() * 0.5) as f32];
        let (to, back) = (Rate::new(SR, RATE), Rate::new(RATE, SR));
        assert_eq!((to.up, to.down, back.up, back.down), (147, 160, 160, 147));
        for hz in [40.0, 1000.0, 15000.0, 19000.0] {
            let low: Vec<f32> = (0..9000).map(|n| to.at(n, tone(hz, SR))[0]).collect();
            let db = off((0..9000).map(|i| tone(hz, RATE)(i)[0]), low.iter().copied());
            assert!(db > 75.0, "{hz} Hz comes {db} dB close");
            let old = |i: i64| [low[i as usize]];
            let db = off((1000..8000).map(|i| tone(hz, SR)(i)[0]), (1000..8000).map(|n| back.at(n, old)[0]));
            assert!(db > 70.0, "{hz} Hz comes back {db} dB close");
        }
        // what the network can not hear must not come back as another sound
        let high: f32 = (2000..4000).map(|n| to.at(n, tone(23000.0, SR))[0].abs()).fold(0.0, f32::max);
        assert!(high < 1e-3, "{high}");
    }

    /// A program that stands in for the network: a half of the sound is the voice, a quarter the drums, an eighth the bass. On a
    /// graphics card it breaks in the middle.
    #[cfg(unix)]
    fn stand_in(d: &Path, more: &str) -> PathBuf {
        use std::os::unix::fs::PermissionsExt;
        let p = d.join("split.sh");
        let parts = "pan=7.1|c0=0.5*c0|c1=0.5*c1|c2=0.25*c0|c3=0.25*c1|c4=0.125*c0|c5=0.125*c1|c6=0*c0|c7=0*c0";
        let run = format!("ffmpeg -v quiet -f f32le -ar 44100 -ac 2 -i pipe:0 -af '{parts}{more}' -f f32le pipe:1");
        let script = format!(
            "#!/bin/sh\necho x >> {0}/runs\necho 'some driver says hello' >&2\necho 'on It' >&2\necho 'done 0.25' >&2\n[ \"$6\" ] || {{ head -c 999999 | {run} | head -c 640000; echo broken >&2; exit 1; }}\n{run}\n",
            d.display()
        );
        std::fs::write(&p, script).unwrap();
        std::fs::set_permissions(&p, std::fs::Permissions::from_mode(0o755)).unwrap();
        p
    }

    #[cfg(unix)]
    #[test]
    fn parts_are_in_their_place_and_add_up_to_the_song() {
        let d = dir("apart");
        let program = stand_in(&d, "");
        let mut s = Studio::new("apart song");
        let m = s.media(6.0, |i| (TAU * (200.0 + i as f32 / 500.0) * i as f32 / SR as f32).sin() * 0.9);
        let pcm = s.bank.wait(&s.p, s.p.media(m).unwrap(), Heard::plain(), &[], &AtomicBool::new(false)).unwrap();
        let (span, prog) = ((SR * 3 / 2, SR * 5 + 7), Progress::default());
        let three = apart(&program, [Path::new("a"), Path::new("b")], &pcm, span, &prog).unwrap();
        let runs = || std::fs::read_to_string(d.join("runs")).unwrap().lines().count();
        assert_eq!((three.all().len() as i64, runs()), ((span.1 - span.0) * 6, 2), "the processor did it after the card");
        assert_eq!(prog.part(), 0.25, "as far as it has said");
        let song = || pcm.samples()[span.0 as usize..span.1 as usize].iter().flatten().copied();
        for (part, share) in [(SongPart::Voice, 0.5), (SongPart::Drums, 0.25), (SongPart::Bass, 0.125), (SongPart::Rest, 0.125)] {
            let db = off(song().map(|v| v * share), sound(&pcm, &three, span, part).flatten());
            assert!(db > 55.0, "{part:?} is {db} dB close");
        }
        // the same part once more is there already, and the files add up
        apart(&program, [Path::new("a"), Path::new("b")], &pcm, span, &prog).unwrap();
        assert_eq!(runs(), 2);
        let four = [SongPart::Voice, SongPart::Drums, SongPart::Bass, SongPart::Rest];
        let go = AtomicBool::new(false);
        let files = write_parts(&pcm, &three, span, &four, &[], (&d.join("Songs"), "A song"), &go).unwrap();
        let read = |m: &Media| crate::audio::decode(&m.path, Heard::plain(), 2, &[]).unwrap();
        let all: Vec<Pcm> = files.iter().map(|(_, m)| read(m)).collect();
        let sum = (0..(span.1 - span.0) as usize * 2).map(|i| all.iter().map(|p| p.all()[i]).sum::<f32>());
        let db = off(song(), sum);
        assert!(db > 120.0, "the sum is {db} dB close to the song");
        // names are never taken twice, and nothing is left of what was stopped
        let again = write_parts(&pcm, &three, span, &four[..1], &[(2000, 2500)], (&d.join("Songs"), "A song"), &go).unwrap();
        assert!(again[0].1.path.ends_with("Voice - A song (2).flac"), "{:?}", again[0].1.path);
        let (said, before) = (read(&again[0].1), &all[0]);
        let quiet = SR as usize / 2..SR as usize;
        assert!(said.samples()[quiet.clone()].iter().all(|s| *s == [0.0; 2]), "a hidden word stays hidden");
        assert!(
            said.samples()[..quiet.start] == before.samples()[..quiet.start]
                && said.samples()[quiet.end..] == before.samples()[quiet.end..]
        );
        go.store(true, Ordering::Relaxed);
        assert!(write_parts(&pcm, &three, span, &four, &[], (&d.join("Songs"), "B"), &go).is_err());
        assert_eq!(std::fs::read_dir(d.join("Songs")).unwrap().count(), 5);
        clear(&d);
    }

    /// From the file to what comes out of the mixer, before and after.
    #[cfg(unix)]
    #[test]
    fn the_mix_stays_the_same() {
        let d = dir("apart mix");
        let program = stand_in(&d, ",highpass=f=900:c=FL+FR");
        let sweep = "aevalsrc=0.5*sin(300*t*(1+t))+0.2*sin(4000*t)";
        let more = "|0.3*sin(2000*t)|0.2*sin(900*t)|0.1*sin(300*t)|0.1*sin(5000*t)|0.1*sin(700*t)";
        let kinds = [
            ("mono.wav", format!("{sweep}:s=44100:d=7"), "pcm_s16le", 1.0, false),
            ("stereo.flac", format!("{sweep}|0.4*sin(1500*t):s=44100:d=7"), "flac", 1.0, false),
            ("around.flac", format!("{sweep}{more}:s=48000:c=5.1:d=7"), "flac", 1.0, false),
            ("tape.flac", format!("{sweep}|0.4*sin(1500*t):s=44100:d=7"), "flac", 1.25, true),
            ("quick.flac", format!("{sweep}|0.4*sin(1500*t):s=44100:d=7"), "flac", 1.25, false),
        ];
        for (name, what, codec, speed, tape) in kinds {
            let mut s = Studio::new("apart mix");
            let file = d.join(name);
            crate::media::tests::make(&["-f", "lavfi", "-i", &what, "-c:a", codec], &file);
            let media = s.p.id();
            s.p.media.push(Media { id: media, ..probe(&file).unwrap() });
            let fps = s.p.fps;
            let c = s.clip(0, media, 20, 90, 0);
            (c.src_in, c.speed, c.tape, c.gain) = (1.37, speed, tape, -2.0);
            let of = c.clone();
            s.p.tracks[0].volume = 0.7;
            let from = fps.sample(20) - 100;
            let before = s.mix(from, 3 * SR as usize, 1000);
            let stop = AtomicBool::new(false);
            let song = song_of(&s.bank, &s.p, &of, &stop).unwrap();
            let span = span_of(&song, of.part(fps)).unwrap();
            let three = apart(&program, [Path::new("a"), Path::new("b")], &song, span, &Progress::default()).unwrap();
            let four = [SongPart::Voice, SongPart::Drums, SongPart::Bass, SongPart::Rest];
            let files = write_parts(&song, &three, span, &four, &[], (&d.join("Songs"), name), &stop).unwrap();
            let at = |n: i64| n as f64 / SR as f64;
            assert_eq!(s.p.lay_apart(&of, Apart { from: at(span.0), to: at(span.1), files }).len(), 4);
            let after = s.mix(from, 3 * SR as usize, 1000);
            let db = off(before.into_iter().flatten(), after.into_iter().flatten());
            println!("{name}: the mix is {db:.0} dB close to what it was");
            assert!(db > if speed == 1.0 || tape { 110.0 } else { 70.0 }, "{name}: {db}");
        }
        clear(&d);
    }

    #[cfg(unix)]
    #[test]
    fn what_was_stopped_or_broke_is_not_in_the_cache() {
        let d = dir("apart stop");
        let mut s = Studio::new("apart stop song");
        let m = s.media(1.0, |i| (i as f32 / 30.0).sin() * 0.3);
        let pcm = s.bank.wait(&s.p, s.p.media(m).unwrap(), Heard::plain(), &[], &AtomicBool::new(false)).unwrap();
        let prog = Progress::default();
        prog.stop.store(true, Ordering::Relaxed);
        let program = stand_in(&d, "");
        let models = [Path::new("a"), Path::new("b")];
        assert_eq!(apart(&program, models, &pcm, (0, SR), &prog).err().unwrap(), CANCELLED);
        let broken = d.join("broken.sh");
        std::fs::write(&broken, "#!/bin/sh\necho 'on CPU' >&2\necho 'there is not enough memory' >&2\nexit 1\n").unwrap();
        std::fs::set_permissions(&broken, std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        prog.stop.store(false, Ordering::Relaxed);
        let why = apart(&broken, models, &pcm, (0, SR), &prog).err().unwrap();
        assert!(why.contains("there is not enough memory"), "{why}");
        assert!(apart(&program, models, &pcm, (0, SR), &prog).is_ok());
        clear(&d);
    }

    /// The folder has two files of a network and what its authors make of a sound with them, see tools/split.py
    #[test]
    #[ignore]
    fn same_parts_as_its_authors() {
        let d = PathBuf::from(std::env::var_os("SPLIT").unwrap());
        let read = |n: &str| bytemuck::pod_collect_to_vec::<u8, f32>(&std::fs::read(d.join(n)).unwrap());
        let (song, want) = (std::fs::read(d.join("song.f32")).unwrap(), read("parts.f32"));
        let (a, b) = (d.join("encoder.pt"), d.join("separator.pt"));
        let args: [&OsStr; 6] = ["split".as_ref(), a.as_ref(), b.as_ref(), "4".as_ref(), "441000".as_ref(), "no-gpu".as_ref()];
        let Pipes { id, mut input, mut output, mut errors } = engine::start(&engine::program().unwrap(), &args).unwrap();
        std::thread::spawn(move || std::io::copy(&mut errors, &mut std::io::sink()));
        let begin = Instant::now();
        std::thread::spawn(move || input.write_all(&song));
        let mut got = vec![];
        output.read_to_end(&mut got).unwrap();
        engine::kill(id);
        let got: Vec<f32> = bytemuck::pod_collect_to_vec(&got);
        assert_eq!(got.len(), want.len());
        for (part, name) in ["voice", "drums", "bass", "rest"].iter().enumerate() {
            let of = |all: &[f32]| all.chunks_exact(8).flat_map(|f| [f[2 * part], f[2 * part + 1]]).collect::<Vec<_>>();
            let db = off(of(&want).into_iter(), of(&got).into_iter());
            println!("{name}: {db:.1} dB close, after {:.0} s", begin.elapsed().as_secs_f32());
            assert!(db > 25.0, "{name}");
        }
    }
}
