//! neon: a folder as a city at night, for pointer.
//!
//! Every file is a tower, as tall as the file is big and lit in the
//! colour of its kind. Every folder is a gate with a vortex in it. The
//! city winds out from a beacon in a spiral, in pointer's order: folders
//! first, then files by name. Right dives through a gate into the folder
//! behind it; Left climbs back out. A tower near the camera shows
//! what is in its file on its front: the picture itself, or the first
//! lines of the text.
//!
//!     neon [folder]
//!
//! Up and Down pick, Right opens, Left goes up, o shows the whole city,
//! a shows hidden files, t switches to trek (the folder as a star
//! system, in `trek.rs`), q goes back to pointer with the pick. When
//! nothing moves, nothing runs: the loop sleeps until a key goes down.

use funkey::noise::{fbm, hash, smooth};
use funkey::*;
use std::f32::consts::{PI, TAU};
use std::io::Read;
use std::os::unix::fs::{MetadataExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{channel, Receiver, Sender};

mod trek;
use trek::{Ship, Trek};

/// The picture in pixels, and how much the text is scaled up. The
/// `film` feature renders frames for a video at 1920x1080.
#[cfg(not(feature = "film"))]
const W: i32 = 960;
#[cfg(not(feature = "film"))]
const H: i32 = 600;
#[cfg(not(feature = "film"))]
const U: i32 = 1;
#[cfg(feature = "film")]
const W: i32 = 1920;
#[cfg(feature = "film")]
const H: i32 = 1080;
#[cfg(feature = "film")]
const U: i32 = 2;
/// The size the HUD is laid out in, before the text is scaled up.
const VW: i32 = W / U;
const VH: i32 = H / U;
const VERSION: &str = env!("CARGO_PKG_VERSION");
const FOCAL: f32 = W as f32 * 0.62;
const UP: V3 = V3 { x: 0.0, y: 1.0, z: 0.0 };
const I: M4 = M4([[1.0, 0.0, 0.0, 0.0], [0.0, 1.0, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]);
/// The haze far off, and the sky at the horizon.
const FOG: Rgb = 0x1a0c3c;
const ZENITH: Rgb = 0x02030c;
const HUD: Rgb = 0x3de8ff;
/// The most entries a city is built for.
const MOST: usize = 5000;
/// Seconds of a dive: into the gate, through the tunnel, the new city rising.
const INTO: f32 = 0.5;
const CLIMB: f32 = 0.4;
const TUNNEL: f32 = 0.6;
const RISE: f32 = 0.9;
/// Where a gate's vortex sits, above the ground.
const GATE_Y: f32 = 4.0;
/// How many towers show their file at once, and how far from the pick.
const SHOWS: usize = 16;
const REACH: f32 = 60.0;
/// A picture bigger than this is left dark.
const BIG: u64 = 60 << 20;

// ─────────────────────────────── entries ───────────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
enum Kind { Dir, Code, Doc, Image, Media, Archive, Data, Exec, Other }

impl Kind {
    const ALL: [Kind; 9] = [Kind::Dir, Kind::Code, Kind::Doc, Kind::Image, Kind::Media, Kind::Archive, Kind::Data, Kind::Exec, Kind::Other];

    fn color(self) -> Rgb {
        match self {
            Kind::Dir => 0x3de8ff,
            Kind::Code => 0x39ff88,
            Kind::Doc => 0xffd36e,
            Kind::Image => 0xff4fd8,
            Kind::Media => 0xff8a3d,
            Kind::Archive => 0xff4d5e,
            Kind::Data => 0x4da6ff,
            Kind::Exec => 0xc6ff3d,
            Kind::Other => 0xb68cff,
        }
    }

    fn word(self) -> &'static str {
        match self {
            Kind::Dir => "folder",
            Kind::Code => "code",
            Kind::Doc => "text",
            Kind::Image => "picture",
            Kind::Media => "sound or film",
            Kind::Archive => "archive",
            Kind::Data => "data",
            Kind::Exec => "program",
            Kind::Other => "file",
        }
    }

    /// A file's kind from its name, or a program when it may be run.
    fn of(name: &str, exec: bool) -> Kind {
        let ext = name.rsplit_once('.').map(|(_, e)| e.to_ascii_lowercase()).unwrap_or_default();
        match ext.as_str() {
            "rs" | "c" | "h" | "cc" | "cpp" | "hpp" | "py" | "rb" | "js" | "ts" | "go" | "java" | "kt" | "sh" | "bash" | "zsh"
            | "asm" | "s" | "lua" | "swift" | "zig" | "el" | "vim" | "html" | "css" | "php" | "pl" | "hs" | "ml" | "nim" | "cs"
            | "scala" | "sql" | "smplr" | "kts" | "gradle" => Kind::Code,
            "md" | "txt" | "hl" | "pdf" | "doc" | "docx" | "odt" | "tex" | "org" | "rst" | "epub" | "rtf" | "pptx" | "xlsx" | "ods" => Kind::Doc,
            "png" | "jpg" | "jpeg" | "gif" | "svg" | "webp" | "bmp" | "tif" | "tiff" | "ico" | "heic" | "xcf" | "ppm" | "fits" | "fit" => Kind::Image,
            "mp3" | "flac" | "ogg" | "wav" | "m4a" | "opus" | "mp4" | "mkv" | "webm" | "avi" | "mov" | "mid" | "midi" => Kind::Media,
            "zip" | "tar" | "gz" | "tgz" | "xz" | "bz2" | "zst" | "7z" | "rar" | "deb" | "rpm" | "apk" | "jar" | "iso" | "gem" | "crate" => Kind::Archive,
            "json" | "yaml" | "yml" | "toml" | "conf" | "ini" | "cfg" | "xml" | "csv" | "tsv" | "db" | "sqlite" | "lock" | "log" | "raw" | "d41" => Kind::Data,
            _ if exec => Kind::Exec,
            _ => Kind::Other,
        }
    }
}

#[derive(Clone, Debug)]
struct Entry { name: String, kind: Kind, size: u64, mtime: i64, mode: u32, link: Option<String> }

/// A folder's entries the way pointer lists them: folders first, then
/// names without regard to case.
fn scan(dir: &Path, hidden: bool) -> Result<Vec<Entry>, String> {
    let rd = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    let mut v = Vec::new();
    for e in rd.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        if !hidden && name.starts_with('.') { continue; }
        let path = e.path();
        let Ok(lm) = std::fs::symlink_metadata(&path) else { continue };
        let link = lm.file_type().is_symlink().then(|| std::fs::read_link(&path).map(|t| t.to_string_lossy().to_string()).unwrap_or_default());
        let m = if link.is_some() { std::fs::metadata(&path).unwrap_or(lm) } else { lm };
        let kind = if m.is_dir() { Kind::Dir } else { Kind::of(&name, m.permissions().mode() & 0o111 != 0) };
        v.push(Entry { name, kind, size: m.len(), mtime: m.mtime(), mode: m.mode(), link });
    }
    sort(&mut v);
    Ok(v)
}

fn sort(v: &mut [Entry]) {
    v.sort_by(|a, b| (b.kind == Kind::Dir).cmp(&(a.kind == Kind::Dir)).then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase())));
}

/// Where each of `n` entries stands: on a spiral out from the beacon, a
/// fixed step apart along it. Each comes with the way out from the
/// middle and the way along the spiral.
fn spiral(n: usize) -> Vec<(V3, V3, V3)> {
    let (r0, gap, step) = (16.0f32, 12.0f32, 7.0f32);
    let mut th = 0.0f32;
    (0..n)
        .map(|_| {
            let r = r0 + gap * th / TAU;
            let (s, c) = th.sin_cos();
            let at = (V3::new(r * c, 0.0, r * s), V3::new(c, 0.0, s), V3::new(-s, 0.0, c));
            th += step / r;
            at
        })
        .collect()
}

/// A tower's height: one floor for nothing, two and a half more each
/// time the size doubles past four kilobytes.
fn height(e: &Entry) -> f32 {
    if e.kind == Kind::Dir { GATE_Y + 3.2 } else { (1.2 + 2.5 * (1.0 + e.size as f32 / 4096.0).log2()).min(60.0) }
}

// ─────────────────────────────── shapes ────────────────────────────────

fn vx(p: V3, u: f32, v: f32, lit: f32) -> Vert { Vert::new(p, u, v, lit) }

/// A quad turned so its face looks along `want`.
fn face(m: &mut Model, a: Vert, b: Vert, c: Vert, d: Vert, mat: Mat, want: V3) {
    if b.p.sub(a.p).cross(c.p.sub(a.p)).dot(want) >= 0.0 { m.quad(a, b, c, d, mat) } else { m.quad(d, c, b, a, mat) }
}

fn tri_facing(m: &mut Model, a: Vert, b: Vert, c: Vert, mat: Mat, want: V3) {
    if b.p.sub(a.p).cross(c.p.sub(a.p)).dot(want) >= 0.0 { m.tri(a, b, c, mat) } else { m.tri(c, b, a, mat) }
}

/// A file: a glass tower three metres wide with lit windows, its roof in
/// the colour of its kind, its front to the street. Each side catches a
/// different share of the light, so the shape reads.
fn tower(at: V3, out: V3, tan: V3, h: f32, tex: usize, roof: usize, seed: f32) -> Model {
    let s = 1.5;
    let c = |a: f32, b: f32| at.add(out.mul(a * s)).add(tan.mul(b * s));
    let cs = [c(-1.0, -1.0), c(1.0, -1.0), c(1.0, 1.0), c(-1.0, 1.0)];
    let top = |p: V3| V3::new(p.x, h, p.z);
    // The side toward the camera, the front, the far side, the back.
    let shade = [0.78, 1.0, 0.6, 0.86];
    let (v0, v1) = (seed, seed - h / 8.0);
    let mut m = Model::new();
    for i in 0..4 {
        let (a, b) = (cs[i], cs[(i + 1) % 4]);
        let out = a.add(b).mul(0.5).sub(V3::new(at.x, 0.0, at.z));
        let k = shade[i];
        face(&mut m, vx(a, 0.0, v0, 1.2 * k), vx(b, 1.0, v0, 1.2 * k), vx(top(b), 1.0, v1, 0.95 * k), vx(top(a), 0.0, v1, 0.95 * k), Mat::Tex(tex), out);
    }
    face(&mut m, vx(top(cs[0]), 0.0, 0.0, 1.0), vx(top(cs[1]), 1.0, 0.0, 1.0), vx(top(cs[2]), 1.0, 1.0, 1.0), vx(top(cs[3]), 0.0, 1.0, 1.0), Mat::Tex(roof), UP);
    m.bound();
    m
}

/// A folder: a ring standing on a six-sided plinth, facing out from the
/// middle of the city. The vortex inside is drawn each frame, turning.
fn gate(at: V3, out: V3, tan: V3) -> Model {
    let mut m = Model::new();
    let col = Kind::Dir.color();
    let (pr, ph) = (3.0f32, 0.6f32);
    let corner = |k: usize| {
        let a = k as f32 / 6.0 * TAU;
        V3::new(at.x + a.cos() * pr, 0.0, at.z + a.sin() * pr)
    };
    let lift = |p: V3| V3::new(p.x, ph, p.z);
    for k in 0..6 {
        let (a, b) = (corner(k), corner(k + 1));
        let side = a.add(b).mul(0.5).sub(V3::new(at.x, 0.0, at.z));
        face(&mut m, vx(a, 0.0, 0.0, 1.0), vx(b, 0.0, 0.0, 1.0), vx(lift(b), 0.0, 0.0, 1.0), vx(lift(a), 0.0, 0.0, 1.0), Mat::Flat(0x10182c), side);
        tri_facing(&mut m, vx(V3::new(at.x, ph, at.z), 0.0, 0.0, 1.0), vx(lift(a), 0.0, 0.0, 1.0), vx(lift(b), 0.0, 0.0, 1.0), Mat::Flat(0x173a58), UP);
    }
    let c = V3::new(at.x, GATE_Y, at.z);
    let (ro, ri, th) = (3.0f32, 2.45f32, 0.3f32);
    let n = 24;
    let dir = |a: f32| tan.mul(a.cos()).add(UP.mul(a.sin()));
    for k in 0..n {
        let (a0, a1) = (k as f32 / n as f32 * TAU, (k + 1) as f32 / n as f32 * TAU);
        let (d0, d1) = (dir(a0), dir(a1));
        let p = |d: V3, r: f32, s: f32| vx(c.add(d.mul(r)).add(out.mul(s)), 0.0, 0.0, 1.0);
        let glow = Mat::Flat(col);
        let mid = d0.add(d1);
        face(&mut m, p(d0, ri, th), p(d1, ri, th), p(d1, ro, th), p(d0, ro, th), glow, out);
        face(&mut m, p(d0, ri, -th), p(d1, ri, -th), p(d1, ro, -th), p(d0, ro, -th), glow, out.mul(-1.0));
        face(&mut m, p(d0, ro, th), p(d1, ro, th), p(d1, ro, -th), p(d0, ro, -th), Mat::Flat(mix(col, BLACK, 0.45)), mid);
        face(&mut m, p(d0, ri, th), p(d1, ri, th), p(d1, ri, -th), p(d0, ri, -th), Mat::Flat(mix(col, WHITE, 0.35)), mid.mul(-1.0));
    }
    m.bound();
    m
}

/// The vortex in a gate, turned `spin` radians, seen from both sides.
fn vortex(m: &mut Model, at: V3, out: V3, tan: V3, spin: f32, tex: usize) {
    let c = V3::new(at.x, GATE_Y, at.z);
    let (r, n) = (2.5f32, 20);
    let p = |a: f32| c.add(tan.mul(a.cos() * r)).add(UP.mul(a.sin() * r));
    let uv = |a: f32| (0.5 + 0.5 * (a + spin).cos(), 0.5 + 0.5 * (a + spin).sin());
    let mid = Vert::new(c, 0.5, 0.5, 1.25);
    for k in 0..n {
        let (a0, a1) = (k as f32 / n as f32 * TAU, (k + 1) as f32 / n as f32 * TAU);
        let ((u0, w0), (u1, w1)) = (uv(a0), uv(a1));
        let (e0, e1) = (Vert::new(p(a0), u0, w0, 1.25), Vert::new(p(a1), u1, w1, 1.25));
        tri_facing(m, mid, e0, e1, Mat::Tex(tex), out);
        tri_facing(m, mid, e0, e1, Mat::Tex(tex), out.mul(-1.0));
    }
}

/// A thin glowing strip on the ground from `a` to `b`.
fn strip(m: &mut Model, a: V3, b: V3, w: f32, mat: Mat, lit: f32) {
    let d = b.sub(a).norm();
    let s = V3::new(-d.z, 0.0, d.x).mul(w);
    face(m, vx(a.sub(s), 0.0, 0.0, lit), vx(a.add(s), 0.0, 0.0, lit), vx(b.add(s), 0.0, 0.0, lit), vx(b.sub(s), 0.0, 0.0, lit), mat, UP);
}

/// A ring flat on the ground round `at`.
fn ring(m: &mut Model, at: V3, r0: f32, r1: f32, mat: Mat, lit: f32) {
    let n = 32;
    let p = |a: f32, r: f32| V3::new(at.x + a.cos() * r, 0.06, at.z + a.sin() * r);
    for k in 0..n {
        let (a0, a1) = (k as f32 / n as f32 * TAU, (k + 1) as f32 / n as f32 * TAU);
        face(m, vx(p(a0, r0), 0.0, 0.0, lit), vx(p(a1, r0), 0.0, 0.0, lit), vx(p(a1, r1), 0.0, 0.0, lit), vx(p(a0, r1), 0.0, 0.0, lit), mat, UP);
    }
}

/// The tunnel between two folders: a tube seen from inside, along z.
fn tunnel_model(tex: usize) -> Model {
    let (r, sides, seg, len) = (7.0f32, 18, 30.0f32, 720.0f32);
    let mut m = Model::new();
    let at = |k: usize, z: f32| {
        let a = k as f32 / sides as f32 * TAU;
        V3::new(a.cos() * r, a.sin() * r, z)
    };
    let mut z = 0.0;
    while z < len {
        for k in 0..sides {
            let (u0, u1) = (k as f32 / sides as f32 * 3.0, (k + 1) as f32 / sides as f32 * 3.0);
            let (a, b, c, d) = (at(k, z), at(k + 1, z), at(k + 1, z + seg), at(k, z + seg));
            let inward = V3::new(-(a.x + b.x), -(a.y + b.y), 0.0);
            face(&mut m, vx(a, u0, z / 60.0, 1.3), vx(b, u1, z / 60.0, 1.3), vx(c, u1, (z + seg) / 60.0, 1.3), vx(d, u0, (z + seg) / 60.0, 1.3), Mat::Tex(tex), inward);
        }
        z += seg;
    }
    m
}

// ────────────────────────────── textures ───────────────────────────────

struct Tx { tower: [usize; 9], roof: [usize; 9], grid: usize, vortex: usize, streak: usize, chevron: usize }

/// Dark glass with rows of windows, most of them lit in `col`, and the
/// corners glowing. One repeat is eight floors.
fn tower_tex(col: Rgb, seed: u32) -> Texture {
    Texture::from_fn(128, 256, |x, y| {
        if x < 3 || x >= 125 { return mix(col, WHITE, 0.15); }
        let (floor, fy) = (y / 32, y % 32);
        if fy < 3 { return mix(0x05070e, col, 0.3); }
        let (cx, wx) = ((x - 4) / 20, (x - 4) % 20);
        if !(4..16).contains(&wx) || !(10..24).contains(&fy) { return mix(0x060912, col, 0.07); }
        // Now and then a whole floor is lit, as if someone works late.
        let busy = hash(0, floor as i32, seed + 2) > 0.8;
        if busy || hash(cx as i32, floor as i32, seed) > 0.55 {
            let k = 0.45 + 0.55 * hash(cx as i32 + 7, floor as i32, seed + 1);
            let warm = hash(cx as i32 + 3, floor as i32, seed + 3) > 0.72;
            mix(BLACK, if warm { 0xfff0cc } else { mix(col, WHITE, 0.2) }, k)
        } else {
            mix(0x0a0e1c, col, 0.1)
        }
    })
}

/// A roof: dark, with a glowing rim in the colour of its kind, so the
/// spiral reads from above.
fn roof_tex(col: Rgb) -> Texture {
    Texture::from_fn(64, 64, |x, y| {
        if x < 5 || y < 5 || x >= 59 || y >= 59 { mix(col, WHITE, 0.2) } else if (x / 8 + y / 8) % 2 == 0 { mix(0x070a14, col, 0.42) } else { mix(0x070a14, col, 0.3) }
    })
}

/// The ground: a dark floor ruled every six metres, brighter every
/// twenty-four.
fn grid_tex() -> Texture {
    Texture::from_fn(128, 128, |x, y| {
        if x < 3 || y < 3 { 0x2f86d8 } else if x % 32 < 2 || y % 32 < 2 { 0x173d6b } else { 0x05070f }
    })
}

/// A swirl with a white core, for the inside of a gate.
fn vortex_tex() -> Texture {
    Texture::from_fn(128, 128, |x, y| {
        let (dx, dy) = (x as f32 / 64.0 - 1.0, y as f32 / 64.0 - 1.0);
        let r = (dx * dx + dy * dy).sqrt();
        let a = dy.atan2(dx);
        let arms = ((a * 3.0 + r * 9.0).sin() * 0.5 + 0.5).powf(2.0);
        let core = (1.0 - r * 2.2).max(0.0).powf(1.5);
        mix(mix(0x0a1440, 0x2bd8ff, arms * (1.0 - r * 0.6).max(0.0)), WHITE, core)
    })
}

/// Streaks of light along the tunnel.
fn streak_tex() -> Texture {
    let palette = [0x3de8ff, 0xff4fd8, 0xffffff, 0x4da6ff, 0x39ff88];
    Texture::from_fn(64, 256, move |x, y| {
        let base = 0x060a1e;
        let xi = x as i32;
        if hash(xi, 0, 21) < 0.45 { return base; }
        let (start, len) = (hash(xi, 1, 22) * 256.0, 30.0 + hash(xi, 2, 23) * 140.0);
        let d = (y as f32 - start).rem_euclid(256.0);
        if d >= len { return base; }
        let k = 1.0 - d / len;
        mix(base, palette[(hash(xi, 3, 24) * 5.0) as usize % 5], k * k)
    })
}

/// A marker pointing down, with holes round it.
fn chevron_tex() -> Texture {
    Texture::from_fn(64, 64, |x, y| {
        let w = (56 - y as i32) as f32 * 0.62;
        if (8..=56).contains(&y) && (x as f32 - 31.5).abs() <= w { 0xeaffff } else { CUTOUT }
    })
}

// ──────────────────────────────── sky ──────────────────────────────────

/// Space over the city: a purple horizon, a nebula, stars, and a ringed
/// planet.
struct Sky { neb: Vec<Rgb>, pd: V3, px: V3, py: V3 }

const NW: usize = 256;
const NH: usize = 128;

fn add(a: Rgb, b: Rgb) -> Rgb {
    let ((r, g, bl), (r2, g2, b2)) = (parts(a), parts(b));
    rgb(r.saturating_add(r2), g.saturating_add(g2), bl.saturating_add(b2))
}

impl Sky {
    fn new() -> Sky {
        let neb = (0..NW * NH)
            .map(|i| {
                let (x, y) = ((i % NW) as f32 / NW as f32 * 8.0, (i / NW) as f32 / NH as f32 * 4.0);
                let n = fbm(x, y, 5, 41, 8);
                let m = fbm(x + 3.1, y + 1.7, 4, 42, 8);
                let k = ((n - 0.45) * 2.4).clamp(0.0, 1.0);
                mix(BLACK, mix(0x6a1a80, 0x0f7a90, m), k * k * 0.85)
            })
            .collect();
        let pd = V3::new(0.62, 0.2, -0.76).norm();
        let px = pd.cross(UP).norm();
        let py = px.cross(pd).norm();
        Sky { neb, pd, px, py }
    }

    fn at(&self, d: V3) -> Rgb {
        let e = d.y;
        if e <= 0.0 { return FOG; }
        let mut c = mix(FOG, ZENITH, (e * 2.2).min(1.0).powf(0.6));
        c = mix(c, 0x6a2280, (1.0 - e * 9.0).clamp(0.0, 1.0) * 0.55);
        let lon = d.z.atan2(d.x) / TAU + 0.5;
        let lat = e.min(1.0).asin();
        let (ix, iy) = (((lon * NW as f32) as usize).min(NW - 1), (((0.5 - lat / PI) * NH as f32) as usize).min(NH - 1));
        c = add(c, mix(BLACK, self.neb[iy * NW + ix], (e * 4.0).min(1.0)));
        let q = 380.0;
        let h = hash((d.x * q).floor() as i32 + (d.z * q).floor() as i32 * 7919, (d.y * q).floor() as i32, 5);
        if h > 0.996 && e > 0.03 { c = mix(c, 0xdfe9ff, ((h - 0.996) / 0.004).min(1.0)); }
        self.planet(d, c)
    }

    fn planet(&self, d: V3, back: Rgb) -> Rgb {
        if d.dot(self.pd) < 0.93 { return back; }
        let (x, y) = (d.dot(self.px), d.dot(self.py));
        let r = 0.14f32;
        let q = (x * x + y * y) / (r * r);
        let (rs, rc) = 0.35f32.sin_cos();
        let (xr, yr) = (x * rc + y * rs, -x * rs + y * rc);
        let e = ((xr / r).powi(2) + (yr / (r * 0.26)).powi(2)).sqrt();
        let ring = (e > 1.35 && e < 2.25).then(|| (0.55 + 0.45 * (e * 23.0).sin().abs()) * (1.0 - ((e - 1.8) / 0.45).powi(2)).max(0.0));
        let ring_col = 0xd9c6ff;
        if q < 1.0 {
            let z = (1.0 - q).sqrt();
            let n = V3::new(x / r, y / r, z);
            let lit = n.dot(V3::new(-0.55, 0.35, 0.76).norm()).max(0.0);
            let stripe = 0.5 + 0.5 * (y / r * 9.0 + (x / r * 2.0).sin() * 0.6).sin();
            let mut col = mix(0x05030f, mix(0x2a1a6a, 0xff9ad5, stripe * 0.6 + 0.2), lit.powf(0.8));
            col = mix(col, 0x7fd8ff, (1.0 - z).powi(6) * 0.8);
            if let (Some(k), true) = (ring, yr < 0.0) { col = mix(col, ring_col, k * 0.75); }
            col
        } else {
            let halo = (1.0 - (q.sqrt() - 1.0) / 0.25).clamp(0.0, 1.0);
            let mut col = mix(back, 0x4fb0ff, halo * halo * 0.35);
            if let Some(k) = ring { col = mix(col, ring_col, k * 0.7); }
            col
        }
    }
}

// ─────────────────────────────── glow ──────────────────────────────────

/// Light bleeding round bright things, and corners a little darker:
/// the bright parts at a quarter size, blurred, laid back over.
struct Glow { a: Vec<[f32; 3]>, b: Vec<[f32; 3]>, vig: Vec<f32> }

const GW: usize = W as usize / 4;
const GH: usize = H as usize / 4;

impl Glow {
    fn new() -> Glow {
        let vig = (0..(W * H) as usize)
            .map(|i| {
                let (x, y) = ((i % W as usize) as f32 / W as f32 - 0.5, (i / W as usize) as f32 / H as f32 - 0.5);
                1.0 - 0.55 * (x * x + y * y)
            })
            .collect();
        Glow { a: vec![[0.0; 3]; GW * GH], b: vec![[0.0; 3]; GW * GH], vig }
    }

    fn apply(&mut self, f: &mut Frame) {
        let w = W as usize;
        for sy in 0..GH {
            for sx in 0..GW {
                let mut acc = [0.0f32; 3];
                for yy in 0..4 {
                    for xx in 0..4 {
                        let (r, g, b) = parts(f.px[(sy * 4 + yy) * w + sx * 4 + xx]);
                        let m = r.max(g).max(b) as f32;
                        if m > 150.0 {
                            let k = (m - 150.0) / 105.0 / 16.0;
                            acc[0] += r as f32 * k;
                            acc[1] += g as f32 * k;
                            acc[2] += b as f32 * k;
                        }
                    }
                }
                self.a[sy * GW + sx] = acc;
            }
        }
        for _ in 0..2 { blur(&mut self.a, &mut self.b, 4); }
        let (a, vig) = (&self.a, &self.vig);
        let cores = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4);
        let rows = (H as usize).div_ceil(cores);
        std::thread::scope(|s| {
            for (ci, chunk) in f.px.chunks_mut(rows * w).enumerate() {
                s.spawn(move || {
                    for (j, px) in chunk.iter_mut().enumerate() {
                        let i = ci * rows * w + j;
                        let (x, y) = (i % w, i / w);
                        let fx = ((x as f32 + 0.5) / 4.0 - 0.5).max(0.0);
                        let fy = ((y as f32 + 0.5) / 4.0 - 0.5).max(0.0);
                        let (x0, y0) = ((fx as usize).min(GW - 1), (fy as usize).min(GH - 1));
                        let (x1, y1) = ((x0 + 1).min(GW - 1), (y0 + 1).min(GH - 1));
                        let (tx, ty) = (fx - x0 as f32, fy - y0 as f32);
                        let (p, q, r, t) = (a[y0 * GW + x0], a[y0 * GW + x1], a[y1 * GW + x0], a[y1 * GW + x1]);
                        let g = |c: usize| {
                            let top = p[c] + (q[c] - p[c]) * tx;
                            let bot = r[c] + (t[c] - r[c]) * tx;
                            top + (bot - top) * ty
                        };
                        let (cr, cg, cb) = parts(*px);
                        let v = vig[i];
                        let k = 1.7;
                        let out = |base: u8, c: usize| ((base as f32 + g(c) * k) * v).clamp(0.0, 255.0) as u8;
                        *px = rgb(out(cr, 0), out(cg, 1), out(cb, 2));
                    }
                });
            }
        });
    }
}

/// A box blur of radius `r`, across and then down.
fn blur(a: &mut [[f32; 3]], b: &mut [[f32; 3]], r: usize) {
    let k = 1.0 / (2 * r + 1) as f32;
    for y in 0..GH {
        for x in 0..GW {
            let mut s = [0.0f32; 3];
            for dx in 0..=2 * r {
                let xx = (x + dx).saturating_sub(r).min(GW - 1);
                let p = a[y * GW + xx];
                s[0] += p[0];
                s[1] += p[1];
                s[2] += p[2];
            }
            b[y * GW + x] = [s[0] * k, s[1] * k, s[2] * k];
        }
    }
    for y in 0..GH {
        for x in 0..GW {
            let mut s = [0.0f32; 3];
            for dy in 0..=2 * r {
                let yy = (y + dy).saturating_sub(r).min(GH - 1);
                let p = b[yy * GW + x];
                s[0] += p[0];
                s[1] += p[1];
                s[2] += p[2];
            }
            a[y * GW + x] = [s[0] * k, s[1] * k, s[2] * k];
        }
    }
}

/// Every pixel a share `k` of the way to `col`: the flash of a jump.
fn wash(f: &mut Frame, col: Rgb, k: f32) {
    if k <= 0.0 { return; }
    let k = k.min(1.0);
    for p in &mut f.px { *p = mix(*p, col, k); }
}

// ─────────────────────────── what a file shows ─────────────────────────

/// A tower's screen: the texture, how tall it is for its width, and how
/// far down the texture it reaches.
struct Pic { tex: Texture, tall: f32, v1: f32 }

struct Ask { city: u32, idx: usize, path: PathBuf, kind: Kind, room: f32 }
struct Got { city: u32, idx: usize, pic: Option<Pic> }

/// A thread that reads files for their towers, one at a time. It starts
/// when the first tower asks and ends with neon.
struct Loader { ask: Sender<Ask>, got: Receiver<Got> }

impl Loader {
    fn start() -> Loader {
        let (ask, asks) = channel::<Ask>();
        let (tell, got) = channel::<Got>();
        std::thread::spawn(move || {
            for a in asks {
                let pic = preview(&a.path, a.kind, a.room);
                if tell.send(Got { city: a.city, idx: a.idx, pic }).is_err() { break; }
            }
        });
        Loader { ask, got }
    }
}

/// Whether a file may have something to show. A folder, an empty file,
/// a sound or an archive never has.
fn shows(e: &Entry) -> bool { e.size > 0 && !matches!(e.kind, Kind::Dir | Kind::Media | Kind::Archive) }

/// How tall a tower's screen may be for its width: up to its roof, and
/// at most twice as tall as wide.
fn room(h: f32) -> f32 { ((h - 0.65) / SCREEN).clamp(0.12, 2.0) }

/// A screen is this wide: the tower's front, less a rim.
const SCREEN: f32 = 2.8;

/// What a file shows: a picture shows itself, a text file its first
/// lines. Only plain files are opened, so a pipe never blocks the reader.
fn preview(path: &Path, kind: Kind, room: f32) -> Option<Pic> {
    let m = std::fs::metadata(path).ok()?;
    if !m.is_file() { return None; }
    if kind == Kind::Image { return if m.len() <= BIG { picture(path) } else { None }; }
    let mut head = Vec::new();
    std::fs::File::open(path).ok()?.take(4096).read_to_end(&mut head).ok()?;
    Some(Pic { tex: text_tex(text_of(&head)?, kind.color(), room / 2.0), tall: room, v1: room / 2.0 })
}

/// The start of a file as text, or nothing when it has a zero byte or
/// is not UTF-8. A letter cut in two at the end is dropped.
fn text_of(b: &[u8]) -> Option<&str> {
    if b.contains(&0) { return None; }
    let s = match std::str::from_utf8(b) {
        Ok(s) => s,
        Err(e) if e.error_len().is_none() => std::str::from_utf8(&b[..e.valid_up_to()]).ok()?,
        Err(_) => return None,
    };
    (!s.trim().is_empty()).then_some(s)
}

/// Lines of text glowing in the colour of their kind on a dark screen,
/// with a rim round the share `fill` of the texture that is shown.
fn text_tex(s: &str, col: Rgb, fill: f32) -> Texture {
    const TW: usize = 256;
    const TH: usize = 512;
    const K: usize = 2;
    let (bg, fg, rim) = (mix(0x03050c, col, 0.14), mix(col, WHITE, 0.6), mix(col, WHITE, 0.3));
    let shown = ((TH as f32 * fill) as usize).clamp(24, TH);
    let (adv, line, m) = (6 * K, 9 * K, 5 * K);
    let mut px = vec![bg; TW * TH];
    for (row, text) in s.lines().take((shown - 2 * m) / line).enumerate() {
        for (c, ch) in text.replace('\t', "    ").chars().take((TW - 2 * m) / adv).enumerate() {
            let Some(g) = funkey::font::glyph7(ch) else { continue };
            for (gy, bits) in g.iter().enumerate() {
                for gx in 0..5 {
                    if bits & (16 >> gx) == 0 { continue; }
                    for k in 0..K * K {
                        px[(m + row * line + gy * K + k / K) * TW + m + c * adv + gx * K + k % K] = fg;
                    }
                }
            }
        }
    }
    Texture::from_fn(TW as u32, TH as u32, |x, y| {
        let (x, y) = (x as usize, y as usize);
        if y < shown && (x < 3 || x >= TW - 3 || y < 3 || y >= shown - 3) { rim } else { px[y * TW + x] }
    })
}

/// A picture, the right way up, squeezed into a texture; its own shape
/// comes back as how tall it is for its width. Clear parts are holes.
fn picture(path: &Path) -> Option<Pic> {
    use image::ImageDecoder;
    let mut dec = image::ImageReader::open(path).ok()?.with_guessed_format().ok()?.into_decoder().ok()?;
    let (w, h) = dec.dimensions();
    if w == 0 || h == 0 || w as u64 * h as u64 > 100_000_000 { return None; }
    let turn = dec.orientation().ok();
    let mut img = image::DynamicImage::from_decoder(dec).ok()?;
    if let Some(t) = turn { img.apply_orientation(t); }
    let tall = img.height() as f32 / img.width() as f32;
    let small = img.thumbnail_exact(256, 256).to_rgba8();
    let tex = Texture::from_fn(256, 256, |x, y| {
        let [r, g, b, a] = small.get_pixel(x, y).0;
        if a < 100 { CUTOUT } else { rgb(r, g, b) }
    });
    Some(Pic { tex, tall: tall.clamp(0.2, 4.0), v1: 1.0 })
}

/// The screen on a tower's front, as wide as the front allows and no
/// taller than the tower, lit enough to glow. On a tall tower it hangs
/// where the camera looks.
fn panel(it: &Item, tex: usize, pic: &Pic) -> Model {
    let (mut w, mut h) = (SCREEN, SCREEN * pic.tall);
    let most = SCREEN * room(it.h);
    if h > most { w *= most / h; h = most; }
    let top = (it.h * 0.4 + 1.0 + h / 2.0).min(it.h - 0.35).max(0.3 + h);
    let base = it.at.add(it.out.mul(1.56));
    let (l, r) = (base.sub(it.tan.mul(w / 2.0)), base.add(it.tan.mul(w / 2.0)));
    let at = |p: V3, y: f32| V3::new(p.x, y, p.z);
    let lit = 1.05;
    let mut m = Model::new();
    face(&mut m, vx(at(l, top - h), 0.0, pic.v1, lit), vx(at(r, top - h), 1.0, pic.v1, lit), vx(at(r, top), 1.0, 0.0, lit), vx(at(l, top), 0.0, 0.0, lit), Mat::Tex(tex), it.out);
    m.bound();
    m
}

// ─────────────────────────────── the city ──────────────────────────────

struct Item { e: Entry, at: V3, out: V3, tan: V3, h: f32, model: Model, look: Look, panel: Option<Model> }

/// Whether a tower shows its file: not yet asked, being read, nothing to
/// show, or shown.
#[derive(Clone, Copy, PartialEq, Debug)]
enum Look { New, Asked, Blank, On }

/// The cities built so far, so a picture read for one is never put on another.
static BUILT: std::sync::atomic::AtomicU32 = std::sync::atomic::AtomicU32::new(0);

struct City { id: u32, dir: PathBuf, items: Vec<Item>, ground: Model, beacon: Model, reach: f32, dirs: usize, bytes: u64, more: usize, error: Option<String> }

impl City {
    fn build(dir: &Path, hidden: bool, tx: &Tx, view: View) -> City {
        let id = BUILT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let (mut entries, error) = match scan(dir, hidden) {
            Ok(v) => (v, None),
            Err(e) => (Vec::new(), Some(e)),
        };
        let more = entries.len().saturating_sub(MOST);
        entries.truncate(MOST);
        let dirs = entries.iter().filter(|e| e.kind == Kind::Dir).count();
        let bytes = entries.iter().filter(|e| e.kind != Kind::Dir).map(|e| e.size).sum();
        let trek = view == View::Trek;
        // In trek a body is drawn from the models all bodies share, and h is its radius.
        let sizes: Vec<f32> = entries.iter().map(|e| if trek { trek::radius(e) } else { height(e) }).collect();
        let spots = if trek { trek::orbits(&sizes) } else { spiral(entries.len()) };
        let items: Vec<Item> = entries
            .into_iter()
            .zip(spots.into_iter().zip(sizes))
            .enumerate()
            .map(|(i, (e, ((at, out, tan), h)))| {
                let model = if trek { Model::new() } else if e.kind == Kind::Dir { gate(at, out, tan) } else { tower(at, out, tan, h, tx.tower[e.kind as usize], tx.roof[e.kind as usize], hash(i as i32, 3, 11)) };
                let look = if shows(&e) { Look::New } else { Look::Blank };
                Item { e, at, out, tan, h, model, look, panel: None }
            })
            .collect();
        let reach = items.last().map(|it| it.at.len()).unwrap_or(16.0) + 10.0;
        if trek { return City { id, dir: dir.to_path_buf(), items, ground: Model::new(), beacon: Model::new(), reach, dirs, bytes, more, error }; }
        let mut ground = Model::new();
        let g = reach + 700.0;
        let gv = |x: f32, z: f32| Vert::new(V3::new(x, 0.0, z), x / 24.0, z / 24.0, 1.0);
        face(&mut ground, gv(-g, -g), gv(g, -g), gv(g, g), gv(-g, g), Mat::Tex(tx.grid), UP);
        let mut prev = V3::new(0.0, 0.03, 0.0);
        for it in &items {
            let p = V3::new(it.at.x, 0.03, it.at.z);
            strip(&mut ground, prev, p, 0.22, Mat::Flat(0x2bc4e6), 1.0);
            prev = p;
        }
        let mut beacon = Model::cylinder(V3::new(0.0, 0.0, 0.0), 0.7, 160.0, 10, Mat::Flat(0x6fe3ff), 10.0);
        beacon.relight(|_, _| [0.95, 1.05, 1.15]);
        ring(&mut beacon, V3::new(0.0, 0.0, 0.0), 3.0, 3.6, Mat::Flat(0x9ff6ff), 1.2);
        ring(&mut beacon, V3::new(0.0, 0.0, 0.0), 6.0, 6.3, Mat::Flat(0x3de8ff), 1.0);
        beacon.bound();
        City { id, dir: dir.to_path_buf(), items, ground, beacon, reach, dirs, bytes, more, error }
    }
}

// ─────────────────────────────── the app ───────────────────────────────

#[derive(Clone, Copy, PartialEq, Debug)]
enum Way { In, Out, Boot }

/// The two ways to see a folder: a city of towers, or a star system.
#[derive(Clone, Copy, PartialEq, Debug)]
enum View { City, Trek }

/// A jump between folders: the lead (into a gate, or up off the city),
/// the tunnel, then the new city rising.
struct Trans { way: Way, t: f32, from: (V3, V3), next: Option<(PathBuf, Option<String>)>, gate: (V3, V3) }

enum Stage { Lead(f32), Tunnel(f32), Rise(f32) }

impl Trans {
    fn lead(&self) -> f32 { match self.way { Way::In => INTO, Way::Out => CLIMB, Way::Boot => 0.0 } }
    fn tunnel(&self) -> f32 { if self.way == Way::Boot { 0.0 } else { TUNNEL } }
    fn end(&self) -> f32 { self.lead() + self.tunnel() + RISE }
    fn stage(&self) -> Stage {
        let (l, t) = (self.lead(), self.tunnel());
        if self.t < l { Stage::Lead(self.t / l) } else if self.t < l + t { Stage::Tunnel((self.t - l) / t) } else { Stage::Rise(self.t - l - t) }
    }
}

struct Neon {
    scene: Scene,
    tx: Tx,
    sky: Sky,
    glow: Glow,
    tunnel: Model,
    city: City,
    sel: usize,
    hidden: bool,
    over: bool,
    cam: (V3, V3),
    shown: Cam3,
    trans: Option<Trans>,
    time: f32,
    /// Time toward the next step while Up or Down is held.
    step: f32,
    pick: Option<(PathBuf, String, bool)>,
    /// The textures of the towers' screens and the tower that has each.
    slots: [usize; SHOWS],
    owner: [Option<usize>; SHOWS],
    /// The file reader, and whether it is reading.
    loader: Option<Loader>,
    busy: bool,
    /// Whether pointer runs neon and opens the picked file itself.
    pointer: bool,
    view: View,
    /// What trek draws with, made the first time it is shown.
    trek: Option<Trek>,
    ship: Ship,
    /// What the pick shows on trek's screen, and which entry it is.
    screen: Option<(usize, Pic)>,
}

fn cam_of(pos: V3, look: V3) -> Cam3 {
    let d = look.sub(pos);
    Cam3 { pos, yaw: d.x.atan2(d.z), pitch: d.y.atan2((d.x * d.x + d.z * d.z).sqrt()), focal: FOCAL }
}

impl Neon {
    fn new(dir: &Path, pick: Option<String>, view: View) -> Neon {
        let mut scene = Scene::new(W, H);
        scene.smooth = true;
        let tower = Kind::ALL.map(|k| scene.texture(tower_tex(k.color(), 30 + k as u32)));
        let roof = Kind::ALL.map(|k| scene.texture(roof_tex(k.color())));
        let tx = Tx { tower, roof, grid: scene.texture(grid_tex()), vortex: scene.texture(vortex_tex()), streak: scene.texture(streak_tex()), chevron: scene.texture(chevron_tex()) };
        let slots = [(); SHOWS].map(|_| scene.texture(Texture::solid(BLACK)));
        let hidden = pick.as_deref().is_some_and(|n| n.starts_with('.'));
        let trek = (view == View::Trek).then(|| Trek::new(&mut scene, tx.vortex));
        let city = City::build(dir, hidden, &tx, view);
        let sel = pick.and_then(|n| city.items.iter().position(|it| it.e.name == n)).unwrap_or(0);
        let tunnel = tunnel_model(tx.streak);
        let mut n = Neon {
            scene, tx, sky: Sky::new(), glow: Glow::new(), tunnel, city, sel, hidden, over: false,
            cam: (V3::new(0.0, 0.0, 0.0), V3::new(0.0, 0.0, 1.0)), shown: cam_of(V3::new(0.0, 0.0, 0.0), V3::new(0.0, 0.0, 1.0)),
            trans: None, time: 0.0, step: 0.0, pick: None, slots, owner: [None; SHOWS], loader: None, busy: false,
            pointer: std::env::var_os("POINTER_PICK").is_some(), view, trek, ship: Ship::new(), screen: None,
        };
        n.arrive();
        n.trans = Some(Trans { way: Way::Boot, t: 0.0, from: n.cam, next: None, gate: (V3::default(), V3::default()) });
        n
    }

    /// Where the camera wants to be: off to the side of the pick and a
    /// little behind it, looking along the spiral; or high over the whole
    /// city.
    fn view(&self) -> (V3, V3) {
        let Some(it) = self.city.items.get(self.sel) else { return (V3::new(0.0, 22.0, -48.0), V3::new(0.0, 8.0, 0.0)) };
        if self.over {
            let r = self.city.reach;
            return (it.out.mul(r * 0.95 + 40.0).add(UP.mul(r * 0.55 + 35.0)), it.at.mul(0.1));
        }
        let h = it.h;
        let d = 13.0 + h * 0.75;
        let pos = it.at.add(it.out.mul(d)).sub(it.tan.mul(d * 0.45)).add(UP.mul(3.5 + h * 0.5));
        (pos, it.at.add(it.tan.mul(2.5)).add(UP.mul(h * 0.4 + 1.0)))
    }

    /// The camera high above, to swoop down onto a city just built.
    fn arrive(&mut self) {
        if self.view == View::Trek { return self.arrive_trek(); }
        let (p, l) = self.view();
        let out = self.city.items.get(self.sel).map(|it| it.out).unwrap_or(V3::new(0.0, 0.0, -1.0));
        self.cam = (p.add(UP.mul(55.0)).add(out.mul(45.0)), l);
    }

    fn switch(&mut self, tr: &mut Trans) {
        let Some((dir, pick)) = tr.next.take() else { return };
        self.open(&dir);
        self.sel = pick.and_then(|n| self.city.items.iter().position(|it| it.e.name == n)).unwrap_or(0);
        self.over = false;
        self.arrive();
    }

    /// The city of a folder; the screens of the last one go dark.
    fn open(&mut self, dir: &Path) {
        self.city = City::build(dir, self.hidden, &self.tx, self.view);
        self.owner = [None; SHOWS];
        self.screen = None;
    }

    /// How far a tower stands from where the camera looks when it stops.
    fn off(&self, i: usize, focus: V3) -> f32 { self.city.items[i].at.sub(focus).len() }

    /// Ask the reader for the nearest tower in sight that has no screen
    /// yet, while it would get one: a free texture, or one held by a tower
    /// farther off.
    fn feed(&mut self) {
        if self.busy || self.over || matches!(self.trans.as_ref().map(|t| t.stage()), Some(Stage::Lead(_) | Stage::Tunnel(_))) { return; }
        let (pos, focus) = self.view();
        let ahead = focus.sub(pos);
        let limit = if self.owner.iter().all(Option::is_some) {
            self.owner.iter().flatten().map(|&i| self.off(i, focus)).fold(0.0, f32::max).min(REACH)
        } else {
            REACH
        };
        let best = (0..self.city.items.len())
            .filter(|&i| self.city.items[i].look == Look::New && self.city.items[i].at.sub(pos).dot(ahead) > 0.0)
            .map(|i| (i, self.off(i, focus)))
            .filter(|&(_, d)| d < limit)
            .min_by(|a, b| a.1.total_cmp(&b.1));
        let Some((i, _)) = best else { return };
        let ld = self.loader.get_or_insert_with(Loader::start);
        let it = &mut self.city.items[i];
        let ask = Ask { city: self.city.id, idx: i, path: self.city.dir.join(&it.e.name), kind: it.e.kind, room: room(it.h) };
        if ld.ask.send(ask).is_ok() {
            it.look = Look::Asked;
            self.busy = true;
        }
    }

    /// Put up the screens the reader has made, each in a free texture or
    /// in the one of the tower farthest off.
    fn take_shows(&mut self) {
        let Some(ld) = &self.loader else { return };
        let got: Vec<Got> = ld.got.try_iter().collect();
        if got.is_empty() { return; }
        let focus = self.view().1;
        for g in got {
            self.busy = false;
            if g.city != self.city.id { continue; }
            let Some(pic) = g.pic else { self.city.items[g.idx].look = Look::Blank; continue };
            let s = match self.owner.iter().position(Option::is_none) {
                Some(s) => s,
                None => {
                    let (s, far) = (0..SHOWS).map(|s| (s, self.off(self.owner[s].unwrap_or(0), focus))).max_by(|a, b| a.1.total_cmp(&b.1)).unwrap_or((0, 0.0));
                    if far <= self.off(g.idx, focus) { self.city.items[g.idx].look = Look::New; continue; }
                    if let Some(old) = self.owner[s] {
                        self.city.items[old].look = Look::New;
                        self.city.items[old].panel = None;
                    }
                    s
                }
            };
            let tex = self.slots[s];
            let model = panel(&self.city.items[g.idx], tex, &pic);
            self.scene.textures[tex] = pic.tex;
            self.owner[s] = Some(g.idx);
            let it = &mut self.city.items[g.idx];
            it.panel = Some(model);
            it.look = Look::On;
        }
    }

    /// A key during a jump ends it at once, so a quick hand is never held up.
    fn finish(&mut self) {
        if let Some(mut tr) = self.trans.take() { self.switch(&mut tr); }
        if self.view == View::Trek {
            let (spot, face) = self.berth_here();
            self.ship.place(spot, face);
            self.cam = self.trek_view();
        } else {
            self.cam = self.view();
        }
    }

    /// From the city to trek or back, at the same pick; trek's models are
    /// made the first time. The choice is kept for the next start.
    fn flip(&mut self) {
        let (_, name) = self.here();
        self.view = if self.view == View::City { View::Trek } else { View::City };
        if self.view == View::Trek && self.trek.is_none() { self.trek = Some(Trek::new(&mut self.scene, self.tx.vortex)); }
        let dir = self.city.dir.clone();
        self.open(&dir);
        self.sel = self.city.items.iter().position(|it| it.e.name == name).unwrap_or(0);
        self.over = false;
        self.arrive();
        self.trans = Some(Trans { way: Way::Boot, t: 0.0, from: self.cam, next: None, gate: (V3::default(), V3::default()) });
        remember(self.view);
    }

    fn here(&self) -> (PathBuf, String) {
        (self.city.dir.clone(), self.city.items.get(self.sel).map(|it| it.e.name.clone()).unwrap_or_default())
    }

    fn rise_of(&self, i: usize) -> f32 {
        let Some(tr) = &self.trans else { return 1.0 };
        match tr.stage() {
            Stage::Rise(t) => {
                let delay = i as f32 / self.city.items.len().max(1) as f32 * 0.45;
                smooth(((t - delay) / 0.4).clamp(0.0, 1.0))
            }
            _ => if tr.way == Way::Boot { 0.0 } else { 1.0 },
        }
    }

    /// How tall a tower stands, so none hides the pick: 1 at full height,
    /// less when it is between the camera and the pick and sinks out of
    /// the way.
    fn duck(&self, i: usize) -> f32 {
        let Some(p) = self.city.items.get(self.sel) else { return 1.0 };
        if i == self.sel || self.over || self.view == View::Trek { return 1.0; }
        let (c, it) = (self.cam.0, &self.city.items[i]);
        let d = V3::new(p.at.x - c.x, 0.0, p.at.z - c.z);
        let len2 = d.dot(d);
        if len2 < 1.0 { return 1.0; }
        // Where the tower is along the line from the camera to the pick
        // (0 to 1), and how far to its side.
        let q = V3::new(it.at.x - c.x, 0.0, it.at.z - c.z);
        let t = q.dot(d) / len2;
        if t <= 0.0 || t >= 0.92 { return 1.0; }
        let side = q.sub(d.mul(t)).len();
        if side > 4.5 { return 1.0; }
        let sight = c.y + (self.cam.1.y - c.y) * t;
        let low = ((sight - 1.5) / it.h).clamp(0.08, 1.0);
        low + (1.0 - low) * ((side - 2.5) / 2.0).clamp(0.0, 1.0)
    }

    fn draw_city(&mut self, f: &mut Frame) {
        let cam = cam_of(self.cam.0, self.cam.1);
        self.shown = cam;
        let rises: Vec<f32> = (0..self.city.items.len()).map(|i| self.rise_of(i) * self.duck(i)).collect();
        let Neon { scene, city, sky, tx, sel, time, .. } = self;
        // High over the city the haze thins, or the whole of it goes purple.
        let haze = 230.0 + cam.pos.y.max(0.0) * 1.5;
        scene.fog = Some((FOG, haze));
        scene.begin(&cam);
        scene.push(&city.ground, &I);
        scene.push(&city.beacon, &I);
        let mut discs = Model::new();
        for (i, it) in city.items.iter().enumerate() {
            let d = it.at.sub(cam.pos).len();
            let k = rises[i];
            if d > haze * 2.8 || k <= 0.01 { continue; }
            if k < 0.999 {
                scene.push(&it.model, &M4([[1.0, 0.0, 0.0, 0.0], [0.0, k, 0.0, 0.0], [0.0, 0.0, 1.0, 0.0], [0.0, 0.0, 0.0, 1.0]]));
            } else {
                scene.push(&it.model, &I);
                if let Some(p) = &it.panel { scene.push(p, &I); }
                if it.e.kind == Kind::Dir && d < 220.0 { vortex(&mut discs, it.at, it.out, it.tan, -*time * 1.7, tx.vortex); }
            }
        }
        if !discs.verts.is_empty() { scene.push(&discs, &I); }
        if let Some(it) = city.items.get(*sel) {
            if rises[*sel] > 0.99 {
                let mut mark = Model::new();
                let r = if it.e.kind == Kind::Dir { 3.5 } else { 2.7 };
                ring(&mut mark, it.at, r, r + 0.45, Mat::Flat(0xeaffff), 1.2);
                scene.push(&mark, &I);
                let d = it.at.sub(cam.pos).len();
                let s = (d * 0.035).max(1.6);
                scene.billboard(V3::new(it.at.x, it.h + 0.5, it.at.z), s, s * 0.8, Mat::Tex(tx.chevron), [1.4, 1.4, 1.4]);
            }
        }
        scene.render(f, &|d| sky.at(d));
    }

    fn draw_tunnel(&mut self, f: &mut Frame, t: f32, way: Way) {
        // In trek the ship flies on ahead of the camera, both ways.
        let ahead = way == Way::In || self.view == View::Trek;
        let z = if ahead { t * 330.0 } else { 230.0 - t * 330.0 };
        let cam = Cam3 { pos: V3::new(0.0, 0.0, z), yaw: 0.0, pitch: 0.0, focal: FOCAL * 0.8 };
        let spin = if way == Way::In { t * 2.4 } else { -t * 2.4 };
        self.scene.fog = Some((0xcff4ff, 110.0));
        self.scene.begin(&cam);
        self.scene.push(&self.tunnel, &M4::rotate_z(spin));
        if self.view == View::Trek { self.ship_in_tunnel(z, t); }
        self.scene.render(f, &|_| 0xeafcff);
    }

    /// Names over the towers nearest the camera.
    fn labels(&self, f: &mut Frame) {
        let view = self.shown.view();
        // A name floats over its roof, or at eye height on a tower
        // taller than the eye.
        let eye = self.shown.pos.y - 0.8;
        let trek = self.view == View::Trek;
        let mut near: Vec<(f32, usize, f32, f32)> = self
            .city
            .items
            .iter()
            .enumerate()
            .filter(|&(i, it)| i != self.sel && it.at.sub(self.shown.pos).len() < if trek { 160.0 } else { 95.0 } && self.duck(i) > 0.99)
            .filter_map(|(i, it)| {
                let top = if trek { it.at.add(UP.mul(it.h * self.rise_of(i) + 1.4)) } else { V3::new(it.at.x, (it.h + 1.2).min(eye.max(1.0)), it.at.z) };
                let p = view.apply(top);
                if p.z < 1.0 { return None; }
                let (sx, sy) = (W as f32 / 2.0 + p.x * FOCAL / p.z, H as f32 / 2.0 - p.y * FOCAL / p.z);
                (sx >= 0.0 && sx < W as f32 && sy >= 50.0 * U as f32 && sy < (H - 64 * U) as f32).then_some((p.z, i, sx, sy))
            })
            .collect();
        near.sort_by(|a, b| a.0.total_cmp(&b.0));
        // The nearest names first, the near ones twice as big, each on a
        // dark plate; a name that would cover one already placed is left out.
        let mut placed: Vec<(i32, i32, i32, i32)> = Vec::new();
        for &(z, i, sx, sy) in &near {
            if placed.len() == 14 { break; }
            let it = &self.city.items[i];
            let name = fit(&it.e.name, 24);
            let k = if z < 32.0 { 2 } else { 1 };
            let w = Frame::text_width(&name, true, k);
            let (x, y) = (sx as i32 / U - w / 2, sy as i32 / U - 7 * k);
            let r = (x - 3 * k, y - 2 * k, x + w + 2 * k, y + 9 * k);
            if placed.iter().any(|p| r.0 < p.2 && p.0 < r.2 && r.1 < p.3 && p.1 < r.3) { continue; }
            placed.push(r);
            plate(f, r, it.e.kind.color());
            say(f, x, y, &name, mix(it.e.kind.color(), WHITE, 0.7), k);
        }
    }

    fn hud(&self, f: &mut Frame) {
        let (w, h) = (W - 1, H - 1);
        let m = 6 * U;
        for (x, y, sx, sy) in [(m, m, 1, 1), (w - m, m, -1, 1), (m, h - m, 1, -1), (w - m, h - m, -1, -1)] {
            for t in 0..U {
                f.line(x, y + t * sy, x + 24 * U * sx, y + t * sy, HUD);
                f.line(x + t * sx, y, x + t * sx, y + 16 * U * sy, HUD);
            }
        }
        say(f, 18, 16, &fit(&show_path(&self.city.dir), 74), HUD, 2);
        let mut line = format!("{} folders   {} files   {}", self.city.dirs, self.city.items.len() - self.city.dirs, human(self.city.bytes));
        if self.city.more > 0 { line += &format!("   (the first {MOST}; {} more not shown)", self.city.more); }
        if let Some(e) = &self.city.error { line = format!("cannot read: {e}"); }
        say(f, 18, 36, &line, 0x8fa8d8, 1);
        let ver = format!("neon {VERSION}");
        say(f, VW - 18 - Frame::text_width(&ver, true, 1), 16, &ver, 0x5a6a90, 1);
        if let Some(it) = self.city.items.get(self.sel) {
            say(f, 18, VH - 58, &fit(&it.e.name, 70), it.e.kind.color(), 2);
            let mut info = if it.e.kind == Kind::Dir { "folder".to_string() } else { format!("{}   {}", it.e.kind.word(), human(it.e.size)) };
            info += &format!("   {}   changed {}", perms(it.e.mode), ago(it.e.mtime, now()));
            if let Some(l) = &it.e.link { info += &format!("   -> {l}"); }
            say(f, 18, VH - 36, &fit(&info, 140), 0xc8d4f0, 1);
            let n = format!("{} / {}", self.sel + 1, self.city.items.len());
            say(f, VW - 18 - Frame::text_width(&n, true, 2), VH - 58, &n, HUD, 2);
        } else if self.city.error.is_none() {
            say(f, 18, VH - 58, "an empty folder", 0x8fa8d8, 2);
        }
        let keys = if self.pointer { "Up Down pick    Right open    Left back    o whole city    t trek    a hidden    q to pointer" }
                   else { "Up Down pick    Right open    Left back    o whole city    t trek    a hidden    q quit" };
        say(f, VW / 2 - Frame::text_width(keys, true, 1) / 2, VH - 18, keys, 0x5a6a90, 1);
    }
}

impl Game for Neon {
    fn update(&mut self, input: &Input, dt: f32) -> Flow {
        if input.pressed(Key::Char('q')) || input.pressed(Key::Escape) {
            let (d, n) = self.here();
            self.pick = Some((d, n, false));
            return Flow::Quit;
        }
        if self.view == View::Trek { self.take_screen(); } else { self.take_shows(); }
        let keys = [Key::Up, Key::Down, Key::Left, Key::Right, Key::Enter, Key::Backspace, Key::Char('o'), Key::Char('a'), Key::Char('t')];
        if self.trans.is_some() && keys.iter().any(|&k| input.pressed(k)) { self.finish(); }
        self.time += dt;
        if let Some(mut tr) = self.trans.take() {
            tr.t += dt;
            if tr.t >= tr.lead() { self.switch(&mut tr); }
            match tr.stage() {
                Stage::Lead(_) if self.view == View::Trek => self.lead_trek(tr.way, dt),
                Stage::Lead(k) if tr.way == Way::In => {
                    let (c, out) = tr.gate;
                    let e = smooth(k);
                    self.cam = (tr.from.0.lerp(c.add(out.mul(0.4)), e), tr.from.1.lerp(c.sub(out.mul(30.0)), e));
                }
                Stage::Lead(k) => self.cam = (tr.from.0.add(UP.mul(smooth(k) * 60.0)), tr.from.1),
                _ => {}
            }
            if tr.t < tr.end() { self.trans = Some(tr); }
        }
        if self.trans.is_none() {
            let n = self.city.items.len();
            // A press takes one step; a held key steps on after a short wait.
            let tap = input.pressed(Key::Down) as i32 - input.pressed(Key::Up) as i32;
            let hold = input.repeating(Key::Down) as i32 - input.repeating(Key::Up) as i32;
            let mut go = tap;
            if tap != 0 { self.step = -0.25; }
            else if hold != 0 {
                self.step += dt;
                if self.step >= 0.06 { self.step = 0.0; go = hold; }
            } else { self.step = 0.0; }
            // Past either end the pick goes round to the other.
            if go != 0 && n > 0 { self.sel = (self.sel as i32 + go).rem_euclid(n as i32) as usize; }
            if input.pressed(Key::Right) || input.pressed(Key::Enter) {
                if let Some(it) = self.city.items.get(self.sel) {
                    if it.e.kind == Kind::Dir {
                        let gate = (V3::new(it.at.x, GATE_Y, it.at.z), it.out);
                        self.trans = Some(Trans { way: Way::In, t: 0.0, from: self.cam, next: Some((self.city.dir.join(&it.e.name), None)), gate });
                    } else {
                        let (d, n) = self.here();
                        let path = d.join(&n);
                        // pointer opens the file, or main lends the terminal to its program.
                        if self.pointer || in_terminal(&path) {
                            self.pick = Some((d, n, true));
                            return Flow::Quit;
                        }
                        launch(&path);
                    }
                }
            }
            if input.pressed(Key::Left) || input.pressed(Key::Backspace) {
                if let Some(parent) = self.city.dir.parent() {
                    let name = self.city.dir.file_name().map(|n| n.to_string_lossy().to_string());
                    self.trans = Some(Trans { way: Way::Out, t: 0.0, from: self.cam, next: Some((parent.to_path_buf(), name)), gate: (V3::default(), V3::default()) });
                }
            }
            if input.pressed(Key::Char('o')) { self.over = !self.over; }
            if input.pressed(Key::Char('a')) {
                let (_, name) = self.here();
                self.hidden = !self.hidden;
                let dir = self.city.dir.clone();
                self.open(&dir);
                self.sel = self.city.items.iter().position(|it| it.e.name == name).unwrap_or(0);
            }
            if input.pressed(Key::Char('t')) { self.flip(); }
        }
        if self.view == View::Trek { return self.fly(dt); }
        self.feed();
        let still = matches!(self.trans.as_ref().map(|t| t.stage()), None | Some(Stage::Rise(_)));
        if still {
            let (tp, tl) = self.view();
            let k = 1.0 - (-dt * if self.trans.is_some() { 3.2 } else { 6.0 }).exp();
            self.cam = (self.cam.0.lerp(tp, k), self.cam.1.lerp(tl, k));
            if self.trans.is_none() && self.cam.0.sub(tp).len() < 0.02 && self.cam.1.sub(tl).len() < 0.02 {
                self.cam = (tp, tl);
                // A screen still being read keeps the loop awake to show it.
                return if self.busy { Flow::Continue } else { Flow::Wait };
            }
        }
        Flow::Continue
    }

    fn draw(&mut self, f: &mut Frame) {
        let stage = self.trans.as_ref().map(|t| (t.stage(), t.way));
        match stage {
            Some((Stage::Tunnel(t), way)) => self.draw_tunnel(f, t, way),
            _ if self.view == View::Trek => self.draw_trek(f),
            _ => self.draw_city(f),
        }
        self.glow.apply(f);
        let flash = match stage {
            Some((Stage::Lead(k), Way::In)) => smooth(((k - 0.6) / 0.4).clamp(0.0, 1.0)) * 0.85,
            Some((Stage::Lead(k), Way::Out)) => smooth(((k - 0.6) / 0.4).clamp(0.0, 1.0)) * 0.85,
            Some((Stage::Tunnel(t), _)) => (1.0 - t / 0.25).max(0.0) * 0.85 + ((t - 0.8) / 0.2).max(0.0),
            Some((Stage::Rise(t), way)) if way != Way::Boot => (1.0 - t / 0.35).max(0.0),
            _ => 0.0,
        };
        if !matches!(stage, Some((Stage::Tunnel(_), _))) {
            self.labels(f);
            if self.view == View::Trek { self.hud_trek(f); } else { self.hud(f); }
        }
        wash(f, 0xeafcff, flash);
    }
}

// ─────────────────────────────── words ─────────────────────────────────

/// Text with a shadow, so it reads over bright towers; placed in the HUD's layout size.
fn say(f: &mut Frame, x: i32, y: i32, s: &str, c: Rgb, scale: i32) {
    let (x, y, scale) = (x * U, y * U, scale * U);
    f.text_scaled(x + scale, y + scale, s, BLACK, true, scale);
    f.text_scaled(x, y, s, c, true, scale);
}

/// A dark plate under a name, in the HUD's layout size, with a line in
/// the colour of its kind along the bottom.
fn plate(f: &mut Frame, r: (i32, i32, i32, i32), col: Rgb) {
    let (x0, y0, x1, y1) = ((r.0 * U).max(0), (r.1 * U).max(0), (r.2 * U).min(W), (r.3 * U).min(H));
    for y in y0..y1 {
        for x in x0..x1 {
            let p = &mut f.px[(y * W + x) as usize];
            *p = mix(*p, 0x02030a, 0.72);
        }
    }
    f.rect(x0, y1 - U, x1 - x0, U, col);
}

/// At most `n` letters, cut in the middle; a letter the font lacks shows
/// as a question mark.
fn fit(s: &str, n: usize) -> String {
    let s: String = s.chars().map(|c| if funkey::font::glyph7(c).is_some() { c } else { '?' }).collect();
    let len = s.chars().count();
    if len <= n { return s; }
    let half = (n - 2) / 2;
    let head: String = s.chars().take(half).collect();
    let tail: String = s.chars().skip(len - (n - 2 - half)).collect();
    format!("{head}..{tail}")
}

fn show_path(p: &Path) -> String {
    let s = p.to_string_lossy().to_string();
    match std::env::var("HOME") {
        Ok(home) if !home.is_empty() && s.starts_with(&home) => format!("~{}", &s[home.len()..]),
        _ => s,
    }
}

fn human(n: u64) -> String {
    let units = ["B", "KB", "MB", "GB", "TB"];
    let (mut v, mut u) = (n as f64, 0);
    while v >= 1024.0 && u < units.len() - 1 {
        v /= 1024.0;
        u += 1;
    }
    if u == 0 { format!("{n} B") } else { format!("{v:.1} {}", units[u]) }
}

fn perms(mode: u32) -> String {
    let bits = [(0o400, 'r'), (0o200, 'w'), (0o100, 'x'), (0o40, 'r'), (0o20, 'w'), (0o10, 'x'), (0o4, 'r'), (0o2, 'w'), (0o1, 'x')];
    bits.iter().map(|&(b, c)| if mode & b != 0 { c } else { '-' }).collect()
}

fn now() -> i64 { std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_secs() as i64).unwrap_or(0) }

/// How long ago, in the largest whole unit.
fn ago(t: i64, now: i64) -> String {
    let s = (now - t).max(0);
    let (n, unit) = match s {
        0..=59 => return "just now".into(),
        60..=3599 => (s / 60, "minute"),
        3600..=86_399 => (s / 3600, "hour"),
        86_400..=2_629_799 => (s / 86_400, "day"),
        2_629_800..=31_557_599 => (s / 2_629_800, "month"),
        _ => (s / 31_557_600, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

/// The program that opens a file the way the desktop does.
const OPENER: &str = if cfg!(target_os = "macos") { "open" } else { "xdg-open" };

/// Opens a file in a window of its own, for neon without pointer. The
/// opener gets a process group of its own, so a Ctrl+C in the terminal
/// misses it, and a thread waits for it, so it leaves no zombie behind.
#[cfg(not(test))]
fn launch(path: &Path) {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};
    let child = Command::new(OPENER).arg(path).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).process_group(0).spawn();
    if let Ok(mut child) = child {
        std::thread::spawn(move || { let _ = child.wait(); });
    }
}

/// Whether the desktop opens this file with a program that runs in a
/// terminal, as scribe opens text and folio opens PDFs. xdg-open runs
/// such a program in the terminal it was started from.
#[cfg(not(test))]
fn in_terminal(path: &Path) -> bool {
    use std::process::{Command, Stdio};
    if cfg!(target_os = "macos") { return false; }
    let ask = |what: &str, of: &std::ffi::OsStr| -> Option<String> {
        let out = Command::new("xdg-mime").arg("query").arg(what).arg(of).stderr(Stdio::null()).output().ok()?;
        let s = String::from_utf8(out.stdout).ok()?.trim().to_string();
        (!s.is_empty()).then_some(s)
    };
    let Some(mime) = ask("filetype", path.as_os_str()) else { return false };
    let Some(app) = ask("default", mime.as_ref()) else { return false };
    let home = std::env::var("HOME").unwrap_or_default();
    let mine = std::env::var("XDG_DATA_HOME").ok().filter(|s| !s.is_empty()).unwrap_or(format!("{home}/.local/share"));
    let rest = std::env::var("XDG_DATA_DIRS").ok().filter(|s| !s.is_empty()).unwrap_or("/usr/local/share:/usr/share".into());
    std::iter::once(mine.as_str()).chain(rest.split(':'))
        .find_map(|d| std::fs::read_to_string(Path::new(d).join("applications").join(&app)).ok())
        .is_some_and(|text| terminal_entry(&text))
}

/// Whether a desktop file asks for a terminal.
fn terminal_entry(text: &str) -> bool {
    text.lines().any(|l| l.trim() == "Terminal=true")
}

#[cfg(test)]
thread_local! {
    static LAUNCHED: std::cell::RefCell<Vec<PathBuf>> = const { std::cell::RefCell::new(Vec::new()) };
    static TERMINAL: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// In tests, a file to open is only noted, so no program starts.
#[cfg(test)]
fn launch(path: &Path) { LAUNCHED.with(|l| l.borrow_mut().push(path.to_path_buf())); }

/// In tests, the test says whether the opener runs in a terminal.
#[cfg(test)]
fn in_terminal(_: &Path) -> bool { TERMINAL.with(|t| t.get()) }

/// The file that keeps whether neon last showed the city or trek.
fn view_file() -> Option<PathBuf> { std::env::var_os("HOME").filter(|h| !h.is_empty()).map(|h| Path::new(&h).join(".neon/view")) }

fn remembered() -> View {
    let text = view_file().and_then(|p| std::fs::read_to_string(p).ok()).unwrap_or_default();
    if text.trim() == "trek" { View::Trek } else { View::City }
}

#[cfg(not(test))]
fn remember(view: View) {
    let Some(p) = view_file() else { return };
    if let Some(d) = p.parent() { let _ = std::fs::create_dir_all(d); }
    let _ = std::fs::write(p, if view == View::Trek { "trek\n" } else { "city\n" });
}

/// In tests the choice is not kept, so no test writes in the home folder.
#[cfg(test)]
fn remember(_: View) {}

/// What pointer reads back: the folder, the name picked in it, and
/// `open` when the file should open.
fn pick_text(dir: &Path, name: &str, open: bool) -> String {
    format!("{}\n{}\n{}", dir.display(), name, if open { "open\n" } else { "" })
}

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if args.iter().any(|a| a == "-h" || a == "--help") {
        println!("neon {VERSION}: a folder as a neon city at night, or as a star system\n\nneon [--trek | --city] [folder]\n\nUp Down pick, Right open, Left back, o the whole city, t city or trek, a hidden files, q quit.");
        return;
    }
    if args.iter().any(|a| a == "-v" || a == "--version") {
        println!("neon {VERSION}");
        return;
    }
    let mut view = remembered();
    if args.iter().any(|a| a == "--trek") { view = View::Trek; }
    if args.iter().any(|a| a == "--city") { view = View::City; }
    let start = args
        .iter()
        .find(|a| !a.starts_with("--"))
        .map(PathBuf::from)
        .or_else(|| std::env::var("POINTER_DIR").ok().filter(|s| !s.is_empty()).map(PathBuf::from))
        .or_else(|| std::env::current_dir().ok())
        .unwrap_or_else(|| PathBuf::from("/"));
    let start = std::fs::canonicalize(&start).unwrap_or(start);
    let selected = std::env::var("POINTER_SELECTED").ok().and_then(|s| Path::new(&s).file_name().map(|n| n.to_string_lossy().to_string()));
    let (dir, pick) = if start.is_dir() {
        (start, selected)
    } else {
        (start.parent().map(Path::to_path_buf).unwrap_or_else(|| PathBuf::from("/")), start.file_name().map(|n| n.to_string_lossy().to_string()))
    };
    let mut neon = Neon::new(&dir, pick, view);
    if let Ok(n) = std::env::var("NEON_BENCH") {
        let f = bench(&mut neon, &Input::new(), Config { width: W, height: H, fps: 30 }, n.parse().unwrap_or(60));
        if let Ok(p) = std::env::var("FUNKEY_SHOT") { let _ = std::fs::write(p, f.to_ppm()); }
        return;
    }
    loop {
        run(&mut neon, Config { width: W, height: H, fps: 30 });
        match neon.pick.take() {
            // A program that runs in the terminal gets it, and the city comes back after.
            Some((dir, name, true)) if !neon.pointer => { let _ = std::process::Command::new(OPENER).arg(dir.join(name)).status(); }
            Some((dir, name, open)) => {
                match std::env::var_os("POINTER_PICK") {
                    Some(p) => { let _ = std::fs::write(p, pick_text(&dir, &name, open)); }
                    None => println!("{}", dir.join(name).display()),
                }
                break;
            }
            None => break,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: Kind) -> Entry { Entry { name: name.into(), kind, size: 0, mtime: 0, mode: 0, link: None } }

    #[test]
    fn a_kind_comes_from_the_name_or_the_run_bit() {
        assert_eq!(Kind::of("main.rs", false), Kind::Code);
        assert_eq!(Kind::of("Photo.JPG", false), Kind::Image);
        assert_eq!(Kind::of("notes.hl", false), Kind::Doc);
        assert_eq!(Kind::of("build", true), Kind::Exec);
        assert_eq!(Kind::of("README", false), Kind::Other);
    }

    #[test]
    fn folders_come_first_then_names_without_case() {
        let mut v = vec![entry("b.txt", Kind::Doc), entry("Zed", Kind::Dir), entry("A.txt", Kind::Doc), entry("apps", Kind::Dir)];
        sort(&mut v);
        let names: Vec<&str> = v.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["apps", "Zed", "A.txt", "b.txt"]);
    }

    #[test]
    fn neighbours_on_the_spiral_stand_the_same_step_apart() {
        let s = spiral(400);
        for w in s.windows(2) {
            let d = w[1].0.sub(w[0].0).len();
            assert!((6.0..7.5).contains(&d), "step {d}");
        }
        // Arms do not touch: a tower and the one a turn further out.
        assert!(s[399].0.len() > 100.0);
    }

    #[test]
    fn a_bigger_file_stands_taller() {
        let mut small = entry("a", Kind::Other);
        small.size = 1000;
        let mut big = entry("b", Kind::Other);
        big.size = 50_000_000;
        assert!(height(&big) > height(&small) * 3.0);
        big.size = u64::MAX;
        assert_eq!(height(&big), 60.0);
    }

    #[test]
    fn the_pick_names_folder_file_and_whether_to_open() {
        assert_eq!(pick_text(Path::new("/tmp/x"), "a.rs", true), "/tmp/x\na.rs\nopen\n");
        assert_eq!(pick_text(Path::new("/tmp/x"), "a.rs", false), "/tmp/x\na.rs\n");
    }

    #[test]
    fn words_for_sizes_ages_and_rights() {
        assert_eq!(human(512), "512 B");
        assert_eq!(human(1536), "1.5 KB");
        assert_eq!(ago(0, 7200), "2 hours ago");
        assert_eq!(ago(0, 30), "just now");
        assert_eq!(perms(0o755), "rwxr-xr-x");
        assert_eq!(fit("abcdefghij", 6), "ab..ij");
    }

    #[test]
    fn on_its_own_neon_opens_a_file_and_stays() {
        let dir = std::env::temp_dir().join(format!("neon-open-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("a.txt"), "x").unwrap();
        let mut n = Neon::new(&dir, None, View::City);
        n.pointer = false;
        n.finish();
        let mut input = Input::new();
        input.inject(Key::Right);
        assert!(!matches!(n.update(&input, 1.0 / 30.0), Flow::Quit));
        assert!(n.pick.is_none());
        assert_eq!(LAUNCHED.with(|l| l.borrow().clone()), vec![dir.join("a.txt")]);
        // An opener that runs in a terminal: neon steps aside, and main lends it the terminal.
        TERMINAL.with(|t| t.set(true));
        assert!(matches!(n.update(&input, 1.0 / 30.0), Flow::Quit));
        assert_eq!(n.pick.take(), Some((dir.clone(), "a.txt".into(), true)));
        assert_eq!(LAUNCHED.with(|l| l.borrow().len()), 1);
        TERMINAL.with(|t| t.set(false));
        n.pointer = true;
        assert!(matches!(n.update(&input, 1.0 / 30.0), Flow::Quit));
        assert_eq!(n.pick, Some((dir.clone(), "a.txt".into(), true)));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_desktop_file_says_whether_it_wants_a_terminal() {
        assert!(terminal_entry("[Desktop Entry]\nName=scribe\nExec=scribe %f\nTerminal=true\n"));
        assert!(!terminal_entry("[Desktop Entry]\nName=feh\nExec=feh %f\nTerminal=false\n"));
        assert!(!terminal_entry("[Desktop Entry]\nName=mpv\n"));
    }

    #[test]
    fn up_and_down_go_round_at_the_ends() {
        let dir = std::env::temp_dir().join(format!("neon-wrap-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        for n in ["a", "b", "c"] { std::fs::write(dir.join(n), "x").unwrap(); }
        let mut n = Neon::new(&dir, None, View::City);
        n.finish();
        let key = |n: &mut Neon, k: Key| {
            let mut input = Input::new();
            input.inject(k);
            n.update(&input, 1.0 / 30.0);
        };
        key(&mut n, Key::Up);
        assert_eq!(n.sel, 2);
        key(&mut n, Key::Down);
        assert_eq!(n.sel, 0);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn text_is_told_from_the_rest_by_its_bytes() {
        assert_eq!(text_of(b"fn main() {}\n"), Some("fn main() {}\n"));
        assert_eq!(text_of(b"PNG\x00\x01"), None);
        assert_eq!(text_of(b"%PDF-1.7\n%\xe2\xe3\xcf\xd3"), None);
        // A letter cut in two by the end of the read is dropped.
        assert_eq!(text_of("blå".as_bytes().split_last().unwrap().1), Some("bl"));
        assert_eq!(text_of(b"  \n "), None);
    }

    #[test]
    fn a_screen_stays_on_its_tower() {
        let tex = Texture::solid(BLACK);
        for size in [1u64, 100, 2000, 5000, 40_000, 3_000_000, u64::MAX] {
            for tall in [0.2, 0.62, 1.0, 2.0, 4.0] {
                let mut e = entry("f", Kind::Image);
                e.size = size;
                let h = height(&e);
                let it = Item { e, at: V3::new(20.0, 0.0, 0.0), out: V3::new(1.0, 0.0, 0.0), tan: V3::new(0.0, 0.0, 1.0), h, model: Model::new(), look: Look::New, panel: None };
                let pic = Pic { tex: tex.clone(), tall, v1: 1.0 };
                let m = panel(&it, 0, &pic);
                for v in &m.verts {
                    assert!(v.p.y >= 0.25 && v.p.y <= h, "size {size} tall {tall}: y {} on a tower {h} high", v.p.y);
                    assert!((v.p.z).abs() <= 1.5, "wider than the front");
                }
            }
        }
    }

    #[test]
    fn a_tower_gets_the_picture_or_the_text_of_its_file() {
        let dir = std::env::temp_dir().join(format!("neon-show-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let png = dir.join("wide.png");
        image::RgbImage::from_pixel(40, 20, image::Rgb([255, 0, 0])).save(&png).unwrap();
        let pic = preview(&png, Kind::Image, 2.0).expect("a picture");
        assert_eq!(pic.tall, 0.5);
        assert_eq!(pic.tex.texel(0, 0.5, 0.5), 0xff0000);
        let txt = dir.join("notes.txt");
        std::fs::write(&txt, "hello").unwrap();
        assert!(preview(&txt, Kind::Doc, 1.0).is_some());
        std::fs::write(&txt, [0u8, 1, 2]).unwrap();
        assert!(preview(&txt, Kind::Doc, 1.0).is_none());
        assert!(preview(&dir, Kind::Doc, 1.0).is_none(), "a folder is never opened");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn t_turns_the_city_into_a_star_system_at_the_same_pick() {
        let dir = std::env::temp_dir().join(format!("neon-flip-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        for n in ["a.rs", "b.txt"] { std::fs::write(dir.join(n), "x").unwrap(); }
        let mut n = Neon::new(&dir, Some("b.txt".into()), View::City);
        n.finish();
        let mut input = Input::new();
        input.inject(Key::Char('t'));
        n.update(&input, 1.0 / 30.0);
        assert_eq!(n.view, View::Trek);
        assert!(n.trek.is_some());
        assert_eq!(n.here().1, "b.txt");
        n.finish();
        n.update(&input, 1.0 / 30.0);
        assert_eq!((n.view, n.here().1.as_str()), (View::City, "b.txt"));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_still_star_system_sleeps() {
        let dir = std::env::temp_dir().join(format!("neon-trek-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        let mut n = Neon::new(&dir, Some("a.txt".into()), View::Trek);
        let input = Input::new();
        let mut flow = Flow::Continue;
        for _ in 0..900 {
            flow = n.update(&input, 1.0 / 30.0);
            if flow == Flow::Wait { break; }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(flow, Flow::Wait, "the ship never came to rest");
        assert!(n.screen.as_ref().is_some_and(|(i, _)| *i == n.sel), "the text shows on the screen");
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn a_still_city_sleeps() {
        let dir = std::env::temp_dir().join(format!("neon-test-{}", std::process::id()));
        std::fs::create_dir_all(dir.join("sub")).unwrap();
        std::fs::write(dir.join("a.txt"), "hello").unwrap();
        let mut n = Neon::new(&dir, None, View::City);
        let input = Input::new();
        let mut flow = Flow::Continue;
        for _ in 0..600 {
            flow = n.update(&input, 1.0 / 30.0);
            if flow == Flow::Wait { break; }
            std::thread::sleep(std::time::Duration::from_millis(2));
        }
        assert_eq!(flow, Flow::Wait, "the camera never came to rest");
        let a = n.city.items.iter().find(|it| it.e.name == "a.txt").unwrap();
        assert_eq!(a.look, Look::On, "the text file shows on its tower");
        std::fs::remove_dir_all(&dir).unwrap();
    }
}
