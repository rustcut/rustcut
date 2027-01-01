//! Datamosh: an old picture that the movement of the new ones drags along, as in a video that has lost its key frames.
//!
//! Every picture depends on all since the old one. What is added up is not the pictures but where each place came from, in `Trail`,
//! and that only takes the movement of blocks, which is found once in small copies of the footage and kept. So a jump into the middle
//! adds up at most a few seconds of numbers, and playing, pausing and exporting come to the same picture to the bit.
use super::*;
use crate::lock::{Mutex, caught};
use crate::media::{Greys, Moves, moves_between, moves_size};
use crate::render::chain::{DEEP, Given};
use crate::render::layout::{Mat, mul};
use std::hash::{DefaultHasher, Hash, Hasher};
use std::sync::atomic::AtomicU64;
use std::time::{Duration, Instant};

/// Set in the key of a clip for a second copy of it that stands still, the first picture of the new one.
pub(super) const STILL: u64 = 1 << (SLOT - 2);
/// So many movements are kept, 14 KB each.
const MOST: usize = 3000;
/// How many are looked for at once. Somebody who waits for other ones gets his turn after that.
const SOME: usize = 16;
/// Lines of cells in a `Trail`, at least.
const CELLS: f32 = 360.0;
/// Every so often a `Trail` keeps what it has.
const KEPT: usize = 24;
/// The player spends so long on adding up for one picture, a jump into a long smear is hundreds of steps.
const AT_ONCE: Duration = Duration::from_millis(15);

/// what pictures come from that are compared
#[derive(Clone)]
enum Reel {
    File(Box<Spec>),
    Line(Gpu, Arc<Project>, (u32, u32)),
}

/// The movement between two pictures, by reel and their numbers in it. None when one of them is not to be had.
type Known = HashMap<(u64, i64, i64), (Option<Arc<Moves>>, u64)>;

struct Job {
    id: u64,
    reel: Reel,
    pairs: Vec<(i64, i64)>,
}

static KNOWN: Mutex<Option<Known>> = Mutex::new(None);
/// what the player waits for, the newest counts. With whether the thread runs.
static WANTED: Mutex<(Option<Job>, bool)> = Mutex::new((None, false));
static COUNT: AtomicU64 = AtomicU64::new(1);

fn known<T>(f: impl FnOnce(&mut Known) -> T) -> T {
    f(KNOWN.lock().unwrap().get_or_insert_default())
}

/// Pictures of a reel, one after the other.
struct Reader {
    id: u64,
    pool: Pool,
    drawer: Option<Box<Renderer>>,
    last: HashMap<i64, Option<Arc<Greys>>>,
}

impl Reader {
    fn new(id: u64) -> Reader {
        Reader { id, pool: Pool::default(), drawer: None, last: HashMap::new() }
    }
    fn get(&mut self, reel: &Reel, k: i64) -> Option<Arc<Greys>> {
        if let Some(g) = self.last.get(&k) {
            return g.clone();
        }
        let f = match reel {
            Reel::File(spec) => self.pool.get(0, spec, k, true).0,
            Reel::Line(gpu, p, size) => {
                let r = self.drawer.get_or_insert_with(|| Renderer::new(gpu.clone()).into());
                Some(Arc::new(r.project_picture(p, k, *size)))
            }
        };
        let g = f.map(|f| Arc::new(Greys::new(&f)));
        self.last.retain(|n, _| (n - k).abs() <= 2);
        self.last.insert(k, g.clone());
        g
    }
    /// Finds these movements and keeps them.
    fn find(&mut self, reel: &Reel, pairs: &[(i64, i64)]) {
        let both: Vec<_> = pairs.iter().map(|(a, b)| (self.get(reel, *a), self.get(reel, *b))).collect();
        let threads = std::thread::available_parallelism().map_or(2, |n| n.get() / 2).clamp(1, 8);
        let of = |(a, b): &(Option<Arc<Greys>>, Option<Arc<Greys>>)| Some(Arc::new(moves_between(a.as_ref()?, b.as_ref()?)));
        let found: Vec<Option<Arc<Moves>>> = std::thread::scope(|s| {
            let all: Vec<_> =
                both.chunks(both.len().div_ceil(threads).max(1)).map(|b| s.spawn(move || b.iter().map(of).collect::<Vec<_>>())).collect();
            all.into_iter().flat_map(|t| t.join().unwrap_or_default()).collect()
        });
        let now = COUNT.fetch_add(1, Ordering::Relaxed);
        known(|k| {
            k.extend(pairs.iter().zip(found).map(|((a, b), m)| ((self.id, *a, *b), (m, now))));
            if k.len() > MOST {
                let mut ages: Vec<u64> = k.values().map(|v| v.1).collect();
                ages.sort_unstable();
                let old = ages[ages.len() - MOST / 2];
                k.retain(|_, v| v.1 >= old);
            }
        });
    }
}

/// the thread that looks for what the player wants
fn work() {
    let mut reader: Option<Reader> = None;
    loop {
        let Some(mut job) = ({
            let mut w = WANTED.lock().unwrap();
            w.1 = w.0.is_some();
            w.0.take()
        }) else {
            return;
        };
        // some of them were found while it was asked for
        known(|k| job.pairs.retain(|(a, b)| !k.contains_key(&(job.id, *a, *b))));
        while !job.pairs.is_empty() {
            let rest = job.pairs.split_off(job.pairs.len().min(SOME));
            if reader.as_ref().is_none_or(|r| r.id != job.id) {
                reader = Some(Reader::new(job.id));
            }
            let found = caught(|| reader.as_mut().unwrap().find(&job.reel, &job.pairs));
            if found.is_none() {
                // whoever asks again would only get here again
                known(|k| k.extend(job.pairs.iter().map(|(a, b)| ((job.id, *a, *b), (None, 0)))));
                reader = None;
            }
            job.pairs = rest;
            if WANTED.lock().unwrap().0.is_some() {
                break;
            }
        }
    }
}

/// A file was written over, and nobody can tell from a movement which one it was of.
pub(super) fn forget_moves() {
    known(|k| k.clear());
}

/// Is somebody finding out how things move?
pub fn finding_moves() -> bool {
    WANTED.lock().unwrap().1
}

/// What these movements are as far as they are known, and whether that is all. `wait` stays until it is.
fn moves(id: u64, reel: &Reel, pairs: &[(i64, i64)], wait: bool) -> (Vec<Option<Arc<Moves>>>, bool) {
    let now = COUNT.fetch_add(1, Ordering::Relaxed);
    let look = || {
        known(|k| {
            let mut missing = vec![];
            let of = |&(a, b): &(i64, i64)| match k.get_mut(&(id, a, b)) {
                _ if a == b => None,
                Some(m) => {
                    m.1 = now;
                    m.0.clone()
                }
                None => {
                    missing.push((a, b));
                    None
                }
            };
            (pairs.iter().map(of).collect::<Vec<_>>(), missing)
        })
    };
    let (found, mut missing) = look();
    if missing.is_empty() {
        return (found, true);
    }
    missing.dedup();
    if wait {
        let mut reader = Reader::new(id);
        missing.chunks(64).for_each(|some| reader.find(reel, some));
        return (look().0, true);
    }
    let mut w = WANTED.lock().unwrap();
    w.0 = Some(Job { id, reel: reel.clone(), pairs: missing });
    if !std::mem::replace(&mut w.1, true) {
        std::thread::spawn(work);
    }
    (found, false)
}

/// What one picture adds: how its blocks moved, how much that counts, and where the picture lay on the sheet before and lies now, from
/// its uv to heights of the sheet.
struct Step {
    moves: Option<Arc<Moves>>,
    push: f32,
    ways: [Mat; 2],
}

/// A sheet in square cells, `per` of them in a block. Lengths are in heights of the sheet.
#[derive(Clone, Copy, PartialEq)]
struct Grid {
    block: f32,
    per: usize,
    wide: usize,
    high: usize,
    size: [f32; 2],
}

impl Grid {
    fn new(block: f32, aspect: f32) -> Grid {
        let block = block.clamp(0.004, 1.0);
        let per = (block * CELLS).ceil().max(2.0) as usize;
        let cells = |long: f32| ((long / block * per as f32).ceil() as usize).clamp(1, 2048);
        Grid { block, per, wide: cells(aspect), high: cells(1.0), size: [aspect, 1.0] }
    }
    fn cell(&self) -> f32 {
        self.block / self.per as f32
    }
    fn place(&self, i: usize) -> [f32; 2] {
        [(i % self.wide) as f32 + 0.5, (i / self.wide) as f32 + 0.5].map(|v| v * self.cell())
    }
}

type Map = Vec<[f32; 2]>;
/// for a cell that shows the new picture: something came up there that was nowhere before
const FRESH: [f32; 2] = [-9.0; 2];

/// Where each cell of a sheet comes from in the old picture, for as many steps as were asked for.
#[derive(Default)]
struct Trail {
    grid: Option<Grid>,
    /// what the steps so far were
    prints: Vec<u64>,
    /// after so many steps
    kept: Vec<(usize, Map)>,
}

impl Step {
    fn print(&self) -> u64 {
        let mut h = DefaultHasher::new();
        self.moves.as_ref().map(|m| m.id).hash(&mut h);
        self.push.to_bits().hash(&mut h);
        self.ways.iter().flatten().flatten().for_each(|v| v.to_bits().hash(&mut h));
        h.finish()
    }
    /// How far back each block was, for all of its cells, or `FRESH`.
    fn blocks(&self, g: &Grid) -> (usize, Map) {
        let (wide, high) = (g.wide.div_ceil(g.per), g.high.div_ceil(g.per));
        let [was, now] = &self.ways;
        let back = super::guide::back(*now);
        let at = |m: &Mat, [x, y]: [f32; 2]| {
            let d = m[2][0] * x + m[2][1] * y + m[2][2];
            [0, 1].map(|i| (m[i][0] * x + m[i][1] * y + m[i][2]) / d)
        };
        // in a large block the one in the middle of all
        let many = self.moves.as_ref().map_or(1, |m| (g.block * m.high as f32).round().clamp(1.0, 4.0) as usize);
        let one = |i: usize| {
            let corner = [(i % wide) as f32, (i / wide) as f32];
            let middle = corner.map(|v| (v + 0.5) * g.block);
            let [u, v] = at(&back, middle);
            let inside = (0.0..1.0).contains(&u) && (0.0..1.0).contains(&v);
            let (moved, fresh) = self.moves.as_ref().filter(|_| inside).map_or(([0.0; 2], false), |m| {
                let all: Vec<([f32; 2], bool)> = (0..many * many)
                    .filter_map(|n| {
                        let to = [n % many, n / many].map(|k| (k as f32 + 0.5) / many as f32);
                        let [u, v] = at(&back, [0, 1].map(|k| (corner[k] + to[k]) * g.block));
                        m.at(u, v)
                    })
                    .collect();
                let fresh = all.iter().filter(|m| m.1).count() * 2 > all.len();
                let mut all: Vec<[f32; 2]> = all.into_iter().map(|m| m.0).collect();
                let mid = |k: usize, all: &mut Vec<[f32; 2]>| {
                    all.sort_by(|a, b| a[k].total_cmp(&b[k]));
                    all.get(all.len() / 2).map_or(0.0, |v| v[k])
                };
                ([mid(0, &mut all), mid(1, &mut all)], fresh)
            });
            if !inside {
                return [0.0; 2];
            }
            if fresh && self.push > 0.0 {
                return FRESH;
            }
            let from = at(was, [u + moved[0], v + moved[1]]);
            [0, 1].map(|k| (from[k] - middle[k]) * self.push).map(|v| if v.is_finite() { v } else { 0.0 })
        };
        (wide, (0..wide * high).map(one).collect())
    }
}

impl Trail {
    /// The map after all of these steps, and whether it is that already: with `most` it stops then, and goes on when it is asked again.
    fn after(&mut self, grid: Grid, steps: &[Step], most: Option<Duration>) -> (&Map, bool) {
        let begin = Instant::now();
        if self.grid != Some(grid) {
            *self = Trail { grid: Some(grid), ..Default::default() };
        }
        let prints: Vec<u64> = steps.iter().map(Step::print).collect();
        let same = prints.iter().zip(&self.prints).take_while(|(a, b)| a == b).count();
        self.kept.retain(|k| k.0 <= same);
        let (mut n, mut map) = match self.kept.last() {
            Some(k) => k.clone(),
            None => (0, (0..grid.wide * grid.high).map(|i| grid.place(i)).collect()),
        };
        // the last one only helps the next picture, those between stay
        self.kept.retain(|k| k.0 % KEPT == 0);
        let keep = |kept: &mut Vec<(usize, Map)>, n: usize, map: &Map| {
            if kept.last().is_none_or(|k| k.0 < n) {
                kept.push((n, map.clone()));
            }
        };
        let first = n;
        // one at least, or it would never end
        while n < steps.len() && (n == first || most.is_none_or(|m| begin.elapsed() < m)) {
            let (wide, blocks) = steps[n].blocks(&grid);
            map = one_more(&map, &grid, &blocks, wide);
            n += 1;
            if n % KEPT == 0 {
                keep(&mut self.kept, n, &map);
            }
        }
        keep(&mut self.kept, n, &map);
        self.prints = prints;
        (&self.kept.last().unwrap().1, n == steps.len())
    }
}

/// Where each cell comes from after one more step, in which every block came from as far away as `blocks` says, `wide` of them in a row.
fn one_more(map: &Map, g: &Grid, blocks: &Map, wide: usize) -> Map {
    let (cell, [right, low]) = (g.cell(), g.size);
    let per_cell = 1.0 / cell;
    let mut out = Vec::with_capacity(map.len());
    for y in 0..g.high {
        let here = (y as f32 + 0.5) * cell;
        for (bx, [dx, dy]) in blocks[y / g.per * wide..][..wide].iter().enumerate() {
            let cells = bx * g.per..((bx + 1) * g.per).min(g.wide);
            if *dx == FRESH[0] {
                out.extend(cells.map(|_| FRESH));
                continue;
            }
            // beside the sheet its edge goes on
            let from = (here + dy).clamp(0.0, low);
            let cy = ((from * per_cell) as usize).min(g.high - 1);
            let (row, rest) = (&map[cy * g.wide..][..g.wide], from - (cy as f32 + 0.5) * cell);
            out.extend(cells.map(|x| {
                let from = ((x as f32 + 0.5) * cell + dx).clamp(0.0, right);
                let cx = ((from * per_cell) as usize).min(g.wide - 1);
                let old = row[cx];
                if old == FRESH { FRESH } else { [old[0] + from - (cx as f32 + 0.5) * cell, old[1] + rest] }
            }));
        }
    }
    out
}

/// what is kept of a clip from picture to picture
#[derive(Default)]
pub(super) struct Mosh {
    trail: Trail,
    /// the old picture, with what it was asked for by
    old: Option<(u64, Arc<Frame>)>,
    /// somebody has drawn it since it was asked
    pub used: bool,
}

/// From the uv of a file to heights of the sheet on which `u` lies.
fn way(u: &Uniform, c: &Clip) -> Mat {
    let flip = |on: bool| if on { [-1.0, 1.0] } else { [1.0, 0.0] };
    let ([a, b], [d, e], h) = (flip(c.flip_h), flip(c.flip_v), u.origin[3]);
    mul([[1.0 / h, 0.0, 0.0], [0.0, 1.0 / h, 0.0], [0.0, 0.0, 1.0]], mul(u.mat(), [[a, 0.0, b], [0.0, d, e], [0.0, 0.0, 1.0]]))
}

impl Renderer {
    /// The movements of a clip between each two of its frames that follow each other, from `frames.0` to `frames.1`.
    fn moves_in(&mut self, p: &Project, c: &Clip, (from, to): (i64, i64), wait: bool) -> (Vec<Option<Arc<Moves>>>, bool) {
        let none = (vec![None; (to - from).max(0) as usize], true);
        let Some(m) = p.media_of(c).filter(|m| m.video && !m.still && !c.freeze && !c.is_globe() && to > from) else { return none };
        let (w, h) = moves_size(m.w, m.h);
        let mut hash = DefaultHasher::new();
        let (id, reel, all): (u64, Reel, Vec<i64>) = if m.is_line() {
            let Some(q) = self.insides.of(p, c, m) else { return none };
            let all = (from..=to).map(|k| p.frame_inside(c, m, k).unwrap_or(0)).collect();
            let old = self.lines.iter().find(|l| Arc::ptr_eq(&l.1, &q)).map(|l| l.0);
            let id = old.unwrap_or_else(|| {
                let id = COUNT.fetch_add(1, Ordering::Relaxed);
                self.lines.truncate(7);
                self.lines.insert(0, (id, q.clone()));
                id
            });
            (id, Reel::Line(self.gpu.clone(), q, (w, h)), all)
        } else {
            let at = |k| pick(p, c, m, (w, h), k, self.limit());
            let spec = Spec { w, h, ..at(from).spec };
            format!("{spec:?}").hash(&mut hash);
            (hash.finish() | 1 << 63, Reel::File(spec.into()), (from..=to).map(|k| at(k).k).collect())
        };
        let pairs: Vec<_> = all.windows(2).map(|w| (w[0], w[1])).collect();
        moves(id, &reel, &pairs, wait)
    }

    /// Puts the effects that drag old pictures along first and has ready what they need, `sheet` is what they work on. Those
    /// without an old picture are left out. False when something is still to come.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn mosh(
        &mut self,
        p: &Project,
        c: &Clip,
        key: u64,
        (sheet, effects, scene): (&Sheet, &mut Vec<EffectNow>, &Scene),
        leads: &Leads,
        (frame, size): (i64, (u32, u32)),
        wait: bool,
    ) -> bool {
        let mut ready = true;
        let (mut mine, rest): (Vec<_>, Vec<_>) = std::mem::take(effects).into_iter().partition(|e| e.kind.key == MOSH);
        let t = frame - c.start;
        mine.retain_mut(|e| {
            let (Some(m), Some(now)) = (p.media_of(c), e.moshes(t + c.done, p.fps)) else { return false };
            let (from, bloom) = (t - now.gone, e.get("kind") < 0.5);
            // all that the event will need, so it is there when somebody plays on
            let last = from + now.all.max(1);
            let (all, known) = self.moves_in(p, c, (from, last), false);
            let (all, known) = if wait && !known { self.moves_in(p, c, (from, last), true) } else { (all, known) };
            self.looking |= !known;
            let [l, top, r, b] = scene.all;
            let (w, h) = ((r - l) * sheet.size.0 as f32, (b - top) * sheet.size.1 as f32);
            let flat = Uniform { ax: [w, 0.0, 0.0, h], ..Uniform::sheet((w, h)) };
            let lies = way(&flat, c);
            let moves_itself = c
                .effect(e.id)
                .and_then(|x| x.slot("push", 0))
                .filter(|s| c.drive(*s).is_some() || c.anim_at(*s).is_some_and(|a| !a.keys.is_empty()));
            let push = |k: i64| moves_itself.map_or(e.get("push"), |s| leads.live(p, c, k as f64).get(s, k as f64));
            let step = |n: i64, push: f32| Step { moves: all.get(n as usize - 1).cloned().flatten(), push, ways: [lies; 2] };
            // the first movement comes again with every picture, on top of its own
            let steps = (1..=now.gone).flat_map(|n| {
                let push = push(from + n);
                if bloom { [Some(step(n, 1.0)), Some(step(1, push))] } else { [Some(step(n, push)), None] }
            });
            let steps: Vec<Step> = steps.flatten().collect();
            let grid = Grid::new(e.get("size") * scene.unit / h.max(1.0), w / h.max(1.0));
            let Some(old) = self.old_picture(p, c, m, (key, e.id), (from, size), wait, &mut ready) else { return false };
            let mut u = sheet.parts[0];
            (u.more[1], u.texel[0], u.texel[1]) = (old.2, old.1.0 as f32, old.1.1 as f32);
            let first = self.laid(&old.0, &u, sheet.size);
            let (by, all) = self.trail((key, e.id), grid, &steps, wait);
            ready &= all;
            e.turn = [1.0 / grid.cell(), now.heals, grid.block, 2.0];
            self.chain.given.insert((key, e.id), Given { first: Some(first), by });
            true
        });
        mine.extend(rest);
        *effects = mine;
        ready
    }

    /// The same for the transition into a clip, `ways` is where the clip lies on the canvas in its frames from `from` on. False when something is still to come.
    pub(super) fn mosh_turn(&mut self, p: &Project, c: &Clip, key: u64, from: i64, ways: &[Uniform], wait: bool) -> bool {
        let Some(look) = c.trans_now().filter(|_| !ways.is_empty()) else { return true };
        let film = p.media_of(c).is_some_and(|m| m.video && !m.still && !c.freeze);
        if !film && !c.animated() && c.follow.is_none() {
            return true; // a photo at rest drags nothing, the shader makes something up
        }
        let (n, all) = (ways.len() as i64 - 1, p.find(c.id).map_or((0, 0), |(t, i)| p.tracks[t].around(i)));
        let whole = (all.0 + all.1 - 1).max(n);
        let (moves, known) = self.moves_in(p, c, (from, from + whole), wait);
        self.looking |= !known;
        let steps = (1..=n as usize).map(|n| Step {
            moves: moves.get(n - 1).cloned().flatten(),
            push: look.get("push"),
            ways: [way(&ways[n - 1], c), way(&ways[n], c)],
        });
        let steps: Vec<Step> = steps.collect();
        let grid = Grid::new(look.get("size"), ways[0].origin[2] / ways[0].origin[3]);
        let (by, all) = self.trail((key, TRANS), grid, &steps, wait);
        self.cells.insert(key, 1.0 / grid.cell());
        self.chain.given.insert((key, TRANS), Given { first: None, by });
        all
    }

    /// Where every cell comes from, as a texture: how far from itself.
    /// False when that is not all yet, `wait` stays until it is.
    fn trail(&mut self, id: (u64, Id), grid: Grid, steps: &[Step], wait: bool) -> (wgpu::Texture, bool) {
        let mosh = self.moshes.entry(id).or_default();
        mosh.used = true;
        let (map, all) = mosh.trail.after(grid, steps, (!wait).then_some(AT_ONCE));
        let far = |(i, v): (usize, &[f32; 2])| {
            let here = grid.place(i);
            let fresh = *v == FRESH;
            let [x, y] = if fresh { [0.0; 2] } else { [v[0] - here[0], v[1] - here[1]] };
            [half(x), half(y), half(fresh as u8 as f32), half(1.0)]
        };
        let data: Vec<[u16; 4]> = map.iter().enumerate().map(far).collect();
        let t = self.chain.shelf.take(&self.gpu.device, grid.wide as u32, grid.high as u32, DEEP);
        let layout = wgpu::TexelCopyBufferLayout { offset: 0, bytes_per_row: Some(grid.wide as u32 * 8), rows_per_image: None };
        self.gpu.queue.write_texture(t.as_image_copy(), bytemuck::cast_slice(&data), layout, t.size());
        (t, all)
    }

    /// Frame `k` of a clip, which stays while newer ones are shown: what to draw, its size and which kind it is.
    #[allow(clippy::type_complexity, clippy::too_many_arguments)]
    fn old_picture(
        &mut self,
        p: &Project,
        c: &Clip,
        m: &Media,
        (key, effect): (u64, Id),
        (k, size): (i64, (u32, u32)),
        wait: bool,
        ready: &mut bool,
    ) -> Option<(wgpu::BindGroup, (u32, u32), f32)> {
        let id = GUIDE | (effect % 4095 + 1) << SLOT | key;
        self.seen.insert(id);
        if m.is_line() {
            // what lies in there has been drawn for this frame before, as long as nothing changed in it
            let q = self.insides.of(p, c, m)?;
            let mut h = DefaultHasher::new();
            (k, size, Arc::as_ptr(&q) as usize).hash(&mut h);
            let print = h.finish();
            let there = self.moshes.get(&(key, effect)).and_then(|m| m.old.as_ref()).is_some_and(|o| o.0 == print);
            if !there || !self.pictures.contains_key(&id) {
                let right = self.nested(p, c, (key | STILL, id), k, (size.0 as f32, size.1 as f32), wait)?;
                *ready &= right;
                let none = Arc::new(Frame { w: 0, h: 0, rgba: true, data: vec![] });
                self.moshes.entry((key, effect)).or_default().old = right.then_some((print, none));
            }
            let pic = &self.pictures[&id];
            return Some((pic.bind.clone(), (pic.frame.w, pic.frame.h), 3.0 - pic.frame.rgba as u8 as f32));
        }
        let f = if let Some(f) = self.on_film(c, k, p.fps) {
            f
        } else {
            let l = pick(p, c, m, self.films, k, self.limit());
            let mut h = DefaultHasher::new();
            (format!("{:?}", l.spec), l.k).hash(&mut h);
            let print = h.finish();
            let there = self.moshes.get(&(key, effect)).and_then(|m| m.old.clone()).filter(|o| o.0 == print);
            match there {
                Some((_, f)) => f,
                None => {
                    let (f, right) = self.pool.get(id, &l.spec, l.k, wait);
                    *ready &= right;
                    let f = f?;
                    self.moshes.entry((key, effect)).or_default().old = right.then(|| (print, f.clone()));
                    f
                }
            }
        };
        if let Some(g) = c.globe_at(k as f64) {
            self.older_globe(id, &g, f, size);
            let pic = self.pictures.get(&id)?;
            return Some((pic.bind.clone(), (pic.frame.w, pic.frame.h), 3.0 - pic.frame.rgba as u8 as f32));
        }
        let (size, kind) = ((f.w, f.h), f.rgba as u8 as f32);
        self.upload(id, f);
        Some((self.pictures[&id].bind.clone(), size, kind))
    }

    /// The effect on picture `at` of a piece of film, for a card: what it goes by.
    pub(super) fn mosh_card(&mut self, film: &[Arc<Frame>], at: usize, clip: Id, e: &mut EffectNow, (sheet, unit): (&Sheet, f32)) -> bool {
        let Some(now) = e.moshes(at as i64, CARD_RATE) else { return false };
        let from = at - now.gone as usize;
        let greys: Vec<Greys> = film[from..=at].iter().map(|f| Greys::new(f)).collect();
        let bloom = e.get("kind") < 0.5;
        let (w, h) = (sheet.size.0 as f32, sheet.size.1 as f32);
        let lies = [[w / h, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];
        let found: Vec<_> = greys.windows(2).map(|g| Arc::new(moves_between(&g[0], &g[1]))).collect();
        let one = |n: usize, push: f32| Step { moves: Some(found[n].clone()), push, ways: [lies; 2] };
        let all = (0..found.len()).flat_map(|n| if bloom { vec![one(n, 1.0), one(0, e.get("push"))] } else { vec![one(n, e.get("push"))] });
        let steps: Vec<Step> = all.collect();
        let grid = Grid::new(e.get("size") * unit / h, w / h);
        let id = GUIDE | clip;
        self.upload(id, film[from].clone());
        let (bind, u) = (self.pictures[&id].bind.clone(), sheet.parts[0]);
        let first = self.laid(&bind, &u, sheet.size);
        let (by, _) = self.trail((clip, e.id), grid, &steps, true);
        e.turn = [1.0 / grid.cell(), now.heals, grid.block, 2.0];
        if let Some(old) = self.chain.given.insert((clip, e.id), Given { first: Some(first), by }) {
            [Some(old.by), old.first].into_iter().flatten().for_each(|t| self.chain.shelf.give(t));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIES: Mat = [[16.0 / 9.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, 1.0]];

    fn moved(by: [f32; 2]) -> Step {
        Step { moves: None, push: 1.0, ways: [mul([[1.0, 0.0, -by[0]], [0.0, 1.0, -by[1]], [0.0, 0.0, 1.0]], LIES), LIES] }
    }

    #[test]
    fn steps_add_up_however_one_gets_there() {
        let grid = Grid::new(1.0 / 45.0, 16.0 / 9.0);
        // forty pictures, each a little further than the one before
        let steps: Vec<Step> = (0..40).map(|n| moved([0.001 * n as f32, 0.002])).collect();
        let (mut played, mut all) = (Trail::default(), vec![]);
        for n in 0..=40 {
            all.push(played.after(grid, &steps[..n], None).0.clone());
        }
        for n in [40, 3, 25, 24, 0, 39] {
            assert!(Trail::default().after(grid, &steps[..n], None).0 == &all[n], "jumped to {n}");
            assert!(played.after(grid, &steps[..n], None).0 == &all[n], "went back to {n}");
        }
        let middle = (grid.high / 2) * grid.wide + grid.wide / 2;
        let here = grid.place(middle);
        let far = [all[40][middle][0] - here[0], all[40][middle][1] - here[1]];
        assert!((far[0] + 0.78).abs() < 1e-3 && (far[1] + 0.08).abs() < 1e-3, "{far:?}");
        // a little at a time comes to the same
        let mut slow = Trail::default();
        let mut rounds = 1;
        while !slow.after(grid, &steps, Some(Duration::from_nanos(1))).1 {
            rounds += 1;
        }
        assert!(rounds > 1 && slow.after(grid, &steps, None).0 == &all[40], "{rounds} rounds");
        // a change in the middle counts from there on
        let mut other: Vec<Step> = (0..40).map(|n| moved([0.001 * n as f32, 0.002])).collect();
        other[30].push = 0.0;
        let now = played.after(grid, &other, None).0[middle];
        assert!((now[0] - here[0] + 0.75).abs() < 1e-3, "{now:?}");
        assert!(played.kept.len() < 4);
    }

    /// Not a test, numbers: `CARGO_PROFILE_DEV_OPT_LEVEL=3 cargo test how_long_a_datamosh -- --ignored --nocapture`
    #[test]
    #[ignore]
    fn how_long_a_datamosh_takes() {
        let (w, h) = moves_size(1920, 1080);
        let grey = |by: u32| {
            let at = |i: u32| ((((i % w + by) / 9).wrapping_mul(7919) ^ (i / w / 9).wrapping_mul(104_729)) % 251) as u8;
            Greys::new(&Frame { w, h, rgba: false, data: (0..w * h * 3 / 2).map(at).collect() })
        };
        let (a, b) = (grey(0), grey(5));
        let begin = Instant::now();
        let found: Vec<_> = (0..20).map(|_| Arc::new(moves_between(&a, &b))).collect();
        println!("movement between two pictures: {:.2} ms", begin.elapsed().as_secs_f64() * 1e3 / 20.0);
        let grid = Grid::new(0.03, 16.0 / 9.0);
        // the longest there is in the window: eight seconds at 60 pictures, two steps each
        let steps: Vec<Step> = (0..960).map(|n| Step { moves: Some(found[n % 20].clone()), push: 1.0, ways: [LIES; 2] }).collect();
        let mut trail = Trail::default();
        let begin = Instant::now();
        trail.after(grid, &steps, None);
        println!("a jump to the end of 960 steps: {:.1} ms", begin.elapsed().as_secs_f64() * 1e3);
        let begin = Instant::now();
        (0..20).for_each(|n| _ = trail.after(grid, &steps[..940 + n], None));
        println!("the next picture: {:.2} ms", begin.elapsed().as_secs_f64() * 1e3 / 20.0);
        let begin = Instant::now();
        trail.after(grid, &steps[..500], None);
        println!("back into the middle: {:.1} ms", begin.elapsed().as_secs_f64() * 1e3);
        let bytes: usize = trail.kept.iter().map(|k| k.1.len() * 8).sum();
        println!("{} x {} cells, {} maps kept, {:.0} MB", grid.wide, grid.high, trail.kept.len(), bytes as f64 / 1e6);
    }
}
