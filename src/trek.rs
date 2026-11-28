//! trek: the same folder as a star system, seen from a starship.
//!
//! The folder is the star in the middle. Every file is a planet, as big
//! as the file, or an asteroid when it is small. Every folder in it is a
//! jump portal. The ship flies to the pick and stops by it, its nose to
//! it, and Right through a portal jumps to warp. The frame round the
//! view is in the colours of the desktop's Star Trek theme.

use super::*;

/// The colours of the frame, the same as the desktop's LCARS view.
const OR: Rgb = 0xff9900;
const PEACH: Rgb = 0xffcc99;
const LILAC: Rgb = 0xcc99cc;
const BLUE: Rgb = 0x9999ff;
const SKY: Rgb = 0x99ccff;
const RED: Rgb = 0xcc6666;

/// How big the ship is drawn, against bodies a few metres to tens of metres across.
const HULL: f32 = 0.6;

/// The star in the middle, and the haze far off in space.
const STAR: f32 = 9.0;
const VOID: Rgb = 0x010206;

// ─────────────────────────── sizes and places ──────────────────────────

/// A body's radius: a portal for a folder, an asteroid for a file under
/// two kilobytes, and a planet a little bigger each time the size doubles.
pub fn radius(e: &Entry) -> f32 {
    if e.kind == Kind::Dir { return 4.2; }
    if rock(e) { return 0.7 + 0.25 * (1.0 + e.size as f32 / 256.0).log2(); }
    (1.2 + 0.9 * (1.0 + e.size as f32 / 4096.0).log2()).min(18.0)
}

pub fn rock(e: &Entry) -> bool { e.kind != Kind::Dir && e.size < 2048 }

/// A number from the name, so a file keeps its look from one visit to the next.
fn seed(name: &str) -> u32 { name.bytes().fold(2_166_136_261u32, |h, b| (h ^ b as u32).wrapping_mul(16_777_619)) }

/// Where each body stands: on a spiral out from the star, each clear of
/// the one before, rising and falling a little so the system has depth.
/// Each comes with the way out from the star and the way along the spiral.
pub fn orbits(radii: &[f32]) -> Vec<(V3, V3, V3)> {
    let big = radii.iter().copied().fold(4.2, f32::max);
    let (r0, gap) = (STAR + 24.0 + big, 2.0 * big + 22.0);
    let (mut th, mut prev) = (0.0f32, 0.0f32);
    radii
        .iter()
        .enumerate()
        .map(|(i, &r)| {
            if i > 0 { th += (prev + r + 9.0) / (r0 + gap * th / TAU); }
            prev = r;
            let d = r0 + gap * th / TAU;
            let (s, c) = th.sin_cos();
            let y = (th * 1.7).sin() * 7.0 + (hash(i as i32, 5, 61) - 0.5) * 8.0;
            (V3::new(d * c, y, d * s), V3::new(c, 0.0, s), V3::new(-s, 0.0, c))
        })
        .collect()
}

/// Where the ship stops by a body, and the way it faces there: off the
/// side toward the star and a little above, so the lit half shows.
pub fn berth(it: &Item) -> (V3, V3) {
    let side = it.out.mul(-0.6).sub(it.tan.mul(0.45)).add(UP.mul(0.4)).norm();
    (it.at.add(side.mul(it.h * 1.5 + 7.0)), side.mul(-1.0))
}

/// The matrix that puts the x, y and z of a model along `x`, `y` and
/// `z`, `k` times bigger, at `p`.
pub fn basis(p: V3, x: V3, y: V3, z: V3, k: f32) -> M4 {
    M4([[x.x * k, y.x * k, z.x * k, p.x], [x.y * k, y.y * k, z.y * k, p.y], [x.z * k, y.z * k, z.z * k, p.z], [0.0, 0.0, 0.0, 1.0]])
}

/// The way to the right of a heading, level with the ground.
fn right_of(f: V3) -> V3 {
    let r = UP.cross(f);
    if r.len() < 0.05 { V3::new(1.0, 0.0, 0.0) } else { r.norm() }
}

// ──────────────────────────────── the ship ─────────────────────────────

#[derive(Clone, Copy, Debug)]
pub struct Ship { pub p: V3, pub v: V3, pub head: V3, pub roll: f32 }

impl Ship {
    pub fn new() -> Ship { Ship { p: V3::default(), v: V3::default(), head: V3::new(0.0, 0.0, 1.0), roll: 0.0 } }

    /// One step toward the berth: pulled to it and slowed so it stops
    /// without passing it, its nose along the flight and then to the
    /// body, banking into each turn.
    pub fn steer(&mut self, spot: V3, face: V3, dt: f32) {
        let w = 4.5;
        let a = spot.sub(self.p).mul(w * w).sub(self.v.mul(2.0 * w));
        self.v = self.v.add(a.mul(dt));
        self.p = self.p.add(self.v.mul(dt));
        self.turn(self.v.add(face.mul(3.0)).norm(), dt, 5.0);
    }

    fn turn(&mut self, want: V3, dt: f32, rate: f32) {
        let old = self.head;
        self.head = self.head.lerp(want, 1.0 - (-dt * rate).exp()).norm();
        let yaw = old.cross(self.head).y / dt.max(1e-3);
        let bank = (-yaw * 0.45).clamp(-0.9, 0.9);
        self.roll += (bank - self.roll) * (1.0 - (-dt * 6.0).exp());
    }

    pub fn settled(&self, spot: V3, face: V3) -> bool {
        self.p.sub(spot).len() < 0.02 && self.v.len() < 0.05 && self.head.sub(face).len() < 0.003 && self.roll.abs() < 0.003
    }

    pub fn place(&mut self, spot: V3, face: V3) { *self = Ship { p: spot, v: V3::default(), head: face, roll: 0.0 }; }

    /// Where the ship is drawn: its nose along its heading, banked.
    pub fn matrix(&self) -> M4 {
        let f = self.head;
        let r0 = right_of(f);
        let u0 = f.cross(r0);
        let (s, c) = self.roll.sin_cos();
        basis(self.p, r0.mul(c).add(u0.mul(s)), u0.mul(c).sub(r0.mul(s)), f, HULL)
    }

    /// Where the camera follows from: behind the ship, off to its right
    /// and a little above, looking `ahead` along its way, so the ship
    /// shows from three quarters and the body beyond it.
    pub fn chase(&self, ahead: f32) -> (V3, V3) {
        let f = self.head;
        (self.p.sub(f.mul(7.0)).add(UP.mul(3.6)).add(right_of(f).mul(4.5)), self.p.add(f.mul(ahead * 0.8)))
    }
}

// ─────────────────────────────── shapes ────────────────────────────────

/// A surface turned round the z axis through the points (z, radius),
/// from back to front, with `n` sides. u goes once round, v along the
/// points.
fn lathe(m: &mut Model, ring: &[(f32, f32)], n: usize, mat: Mat) {
    let at = |k: usize, (z, r): (f32, f32), v: f32| {
        let a = k as f32 / n as f32 * TAU;
        Vert::new(V3::new(a.cos() * r, a.sin() * r, z), k as f32 / n as f32, v, 1.0)
    };
    let last = (ring.len() - 1) as f32;
    for j in 0..ring.len() - 1 {
        let (v0, v1) = (j as f32 / last, (j + 1) as f32 / last);
        for k in 0..n {
            m.quad(at(k, ring[j], v0), at(k + 1, ring[j], v0), at(k + 1, ring[j + 1], v1), at(k, ring[j + 1], v1), mat);
        }
    }
}

/// A ball of radius one, its poles up and down.
fn ball(n: usize, rings: usize, mat: Mat) -> Model {
    let pts: Vec<(f32, f32)> = (0..=rings).map(|j| { let a = j as f32 / rings as f32 * PI; (-a.cos(), a.sin()) }).collect();
    let mut m = Model::new();
    lathe(&mut m, &pts, n, mat);
    let mut up = Model::new();
    up.extend(&m, &M4::rotate_x(-PI / 2.0));
    up
}

/// A planet: lit from its +x side, where the star will be, with a night
/// side that leans blue.
fn planet(n: usize, rings: usize, tex: usize) -> Model {
    let mut m = ball(n, rings, Mat::Tex(tex));
    m.relight(|p, _| {
        let k = p.norm().x.max(0.0).powf(0.85) * 0.95;
        [0.035 + k, 0.04 + k, 0.08 + k * 0.98]
    });
    m.bound();
    m
}

/// An asteroid: a lumpy ball, a little long, with flat faces.
fn asteroid(shape: u32, col: Rgb) -> Model {
    let mut m = ball(8, 5, Mat::Flat(col));
    let s = shape as f32 * 2.7 + 0.4;
    for v in &mut m.verts {
        let p = v.p;
        let k = 1.0 + 0.3 * (p.x * 2.1 + s).sin() * (p.y * 1.7 + s * 1.3).cos() + 0.16 * (p.z * 3.3 + s * 0.7).sin();
        v.p = V3::new(p.x * k * 1.2, p.y * k * 0.85, p.z * k);
    }
    m.relight(|_, n| {
        let d = n.x.max(0.0);
        [0.08 + d, 0.08 + d * 0.97, 0.11 + d * 0.92]
    });
    m.bound();
    m
}

/// The ship's light: a sun above, to the right and ahead, with the
/// shadow side leaning blue so the hull still reads in the dark.
fn sunlit(n: V3) -> [f32; 3] {
    let k = 0.26 + 0.72 * n.dot(V3::new(0.35, 0.8, 0.45).norm()).max(0.0);
    [k * 0.96, k, k * 1.06]
}

/// How a part of the ship is lit: by the sun, or glowing from `a` at the
/// first point of its outline to `b` at the last.
#[derive(Clone, Copy)]
enum Light { Sun, Glow(f32, f32) }

/// The hull plates: light grey panels in slightly different shades,
/// with faint seams between them.
fn plate_tex() -> Texture {
    Texture::from_fn(128, 128, |x, y| {
        let seam = x % 64 < 2 || y % 64 < 2;
        let k = if seam { 0.86 } else { 0.95 + 0.07 * hash((x / 64) as i32, (y / 64) as i32, 17) };
        let c = |b: f32| (b * k) as u32;
        c(172.0) << 16 | c(178.0) << 8 | c(192.0)
    })
}

/// A surface turned round the z axis through the points (z, radius),
/// back to front, put in place by `at`. Each corner is lit from its own
/// normal, so a curve shades smoothly, and a bend sharper than about 40
/// degrees keeps its edge. The panels repeat `ru` times round and once
/// every `rv` metres along.
fn turn(m: &mut Model, ring: &[(f32, f32)], n: usize, mat: Mat, at: &M4, light: Light, ru: f32, rv: f32) {
    // Each piece of the outline's normal, as (out from the axis, along it).
    let seg: Vec<(f32, f32)> = ring.windows(2).map(|w| {
        let (dz, dr) = (w[1].0 - w[0].0, w[1].1 - w[0].1);
        let l = (dz * dz + dr * dr).sqrt().max(1e-6);
        (dz / l, -dr / l)
    }).collect();
    let normal = |j: usize, s: usize| {
        let other = if s == j { j.checked_sub(1) } else { Some(j) }.filter(|&o| o < seg.len());
        match other {
            Some(o) if seg[o].0 * seg[s].0 + seg[o].1 * seg[s].1 > 0.77 => {
                let (a, b) = (seg[o].0 + seg[s].0, seg[o].1 + seg[s].1);
                let l = (a * a + b * b).sqrt();
                (a / l, b / l)
            }
            _ => seg[s],
        }
    };
    let mut len = vec![0.0f32; ring.len()];
    for j in 1..ring.len() {
        let (dz, dr) = (ring[j].0 - ring[j - 1].0, ring[j].1 - ring[j - 1].1);
        len[j] = len[j - 1] + (dz * dz + dr * dr).sqrt();
    }
    let total = len[ring.len() - 1].max(1e-6);
    let corner = |k: usize, j: usize, s: usize| {
        let a = k as f32 / n as f32 * TAU;
        let (c, sn) = (a.cos(), a.sin());
        let (z, r) = ring[j];
        let (no, na) = normal(j, s);
        let lit = match light {
            Light::Sun => sunlit(at.apply_dir(V3::new(c * no, sn * no, na)).norm()),
            Light::Glow(g0, g1) => [g0 + (g1 - g0) * len[j] / total; 3],
        };
        Vert { p: at.apply(V3::new(c * r, sn * r, z)), u: k as f32 / n as f32 * ru, v: len[j] / rv, lit }
    };
    for s in 0..seg.len() {
        if ring[s] == ring[s + 1] { continue; }
        for k in 0..n {
            m.quad(corner(k, s, s), corner(k + 1, s, s), corner(k + 1, s + 1, s), corner(k, s + 1, s), mat);
        }
    }
}

/// The point on an outline at `x`: the whole part picks the piece, the
/// rest how far along it, raised `lift` off the surface.
fn on(ring: &[(f32, f32)], x: f32, lift: f32) -> (f32, f32) {
    let (i, t) = ((x as usize).min(ring.len() - 2), x.fract());
    let ((z0, r0), (z1, r1)) = (ring[i], ring[i + 1]);
    let (dz, dr) = (z1 - z0, r1 - r0);
    let l = (dz * dz + dr * dr).sqrt().max(1e-6);
    (z0 + dz * t - dr / l * lift, r0 + dr * t + dz / l * lift)
}

/// A glowing piece on a turned surface, from angle `a0` to `a1` round and
/// from outline point `p` to `q` along it.
fn inlay(m: &mut Model, at: &M4, p: (f32, f32), q: (f32, f32), a0: f32, a1: f32, col: Rgb, glow: f32) {
    let steps = ((a1 - a0).abs() / 0.12).ceil().max(1.0) as usize;
    let pt = |a: f32, (z, r): (f32, f32)| Vert { p: at.apply(V3::new(a.cos() * r, a.sin() * r, z)), u: 0.0, v: 0.0, lit: [glow; 3] };
    for i in 0..steps {
        let (b0, b1) = (a0 + (a1 - a0) * i as f32 / steps as f32, a0 + (a1 - a0) * (i + 1) as f32 / steps as f32);
        m.quad(pt(b0, p), pt(b1, p), pt(b1, q), pt(b0, q), Mat::Flat(col));
    }
}

/// A row of `count` windows all round a turned surface, on the outline
/// from `x0` to `x1` (see [`on`]), each `w` metres wide, a few dark.
fn windows(m: &mut Model, at: &M4, ring: &[(f32, f32)], x0: f32, x1: f32, count: usize, w: f32, seed: u32) {
    let (p, q) = (on(ring, x0, 0.008), on(ring, x1, 0.008));
    let da = w / 2.0 / p.1.max(q.1);
    for i in 0..count {
        if hash(i as i32, 3, seed) < 0.22 { continue; }
        let a = (i as f32 + 0.5) / count as f32 * TAU;
        inlay(m, at, p, q, a - da, a + da, 0xffe2b0, 1.6);
    }
}

/// One flat face of a solid, turned to face away from the solid's
/// middle, lit by the way it points or glowing at `glow`.
fn side(m: &mut Model, pts: &[V3], mid: V3, mat: Mat, glow: f32) {
    let n = pts[1].sub(pts[0]).cross(pts[2].sub(pts[0])).norm();
    let c = pts.iter().fold(V3::default(), |s, &p| s.add(p)).mul(1.0 / pts.len() as f32);
    let flip = n.dot(c.sub(mid)) < 0.0;
    let n = if flip { n.mul(-1.0) } else { n };
    let lit = if glow > 0.0 { [glow; 3] } else { sunlit(n) };
    let uv = |p: V3| {
        let (u, v) = if n.x.abs() > n.y.abs().max(n.z.abs()) { (p.z, p.y) } else if n.y.abs() > n.z.abs() { (p.x, p.z) } else { (p.x, p.y) };
        (u / 0.6, v / 0.6)
    };
    let mut v: Vec<Vert> = pts.iter().map(|&p| { let (u, w) = uv(p); Vert { p, u, v: w, lit } }).collect();
    if flip { v.reverse(); }
    if v.len() == 4 { m.quad(v[0], v[1], v[2], v[3], mat) } else { m.tri(v[0], v[1], v[2], mat) }
}

/// A solid from outline `a` to outline `b`, with the same number of
/// corners, closed at both ends.
fn loft(m: &mut Model, a: &[V3], b: &[V3], mat: Mat) {
    let n = a.len();
    let mid = a.iter().chain(b).fold(V3::default(), |s, &p| s.add(p)).mul(0.5 / n as f32);
    for i in 0..n {
        let j = (i + 1) % n;
        side(m, &[a[i], a[j], b[j], b[i]], mid, mat, 0.0);
    }
    for i in 1..n - 1 {
        side(m, &[a[0], a[i], a[i + 1]], mid, mat, 0.0);
        side(m, &[b[0], b[i], b[i + 1]], mid, mat, 0.0);
    }
}

/// A blade's outline: a lens from `front` to `back` along z round the
/// point (x, y), `t` thick across the way `across`.
fn lens(x: f32, y: f32, front: f32, back: f32, across: V3, t: f32) -> [V3; 6] {
    let (c, l) = (V3::new(x, y, 0.0), front - back);
    let at = |z: f32, k: f32| V3::new(c.x + across.x * k, c.y + across.y * k, z);
    [at(front, 0.0), at(front - l * 0.3, t), at(back + l * 0.25, t), at(back, 0.0), at(back + l * 0.25, -t), at(front - l * 0.3, -t)]
}

/// A small glowing light at `p`.
fn lamp(m: &mut Model, p: V3, r: f32, col: Rgb) {
    let ring = [(-r, 0.0), (-r * 0.7, r * 0.7), (0.0, r), (r * 0.7, r * 0.7), (r, 0.0)];
    turn(m, &ring, 6, Mat::Flat(col), &M4::translate(p), Light::Glow(2.6, 2.6), 1.0, 1.0);
}

/// The saucer's outline, from the rim of the dome below to the top of
/// the bridge, as (height, radius). The rim is pieces 6 to 8, a step on top piece 12.
const SAUCER: [(f32, f32); 24] = [
    (-0.27, 0.22), (-0.24, 0.42), (-0.2, 0.75), (-0.15, 1.2), (-0.1, 1.7), (-0.06, 2.05), (-0.03, 2.25),
    (0.0, 2.3), (0.04, 2.31), (0.075, 2.24), (0.11, 2.0), (0.16, 1.6), (0.2, 1.22), (0.245, 1.19),
    (0.265, 0.8), (0.275, 0.6), (0.31, 0.57), (0.33, 0.5), (0.38, 0.47), (0.42, 0.42), (0.47, 0.34),
    (0.51, 0.22), (0.53, 0.1), (0.535, 0.0),
];

/// The ship, about eight metres long, its nose along +z: a saucer with a
/// bridge, rows of windows and impulse engines; a hull below it with a
/// glowing dish at the front; and two engines on swept pylons, with blue
/// grilles down their sides and glowing caps. No name or number on it.
fn starship(plate: usize) -> Model {
    let (hull, dark) = (Mat::Tex(plate), Mat::Flat(0x4a5266));
    let mut m = Model::new();
    // The saucer: its outline is turned round the up axis.
    let at = M4::rotate_x(-PI / 2.0).then(&M4::translate(V3::new(0.0, 1.0, 1.5)));
    turn(&mut m, &SAUCER, 48, hull, &at, Light::Sun, 24.0, 0.35);
    turn(&mut m, &[(-0.33, 0.0), (-0.32, 0.1), (-0.3, 0.17), (-0.27, 0.22)], 24, Mat::Flat(0xb87040), &at, Light::Glow(2.2, 1.3), 1.0, 1.0);
    windows(&mut m, &at, &SAUCER, 7.2, 7.8, 72, 0.06, 1);
    windows(&mut m, &at, &SAUCER, 8.35, 8.65, 64, 0.06, 2);
    windows(&mut m, &at, &SAUCER, 12.25, 12.75, 40, 0.05, 3);
    let (p, q) = (on(&SAUCER, 18.3, 0.008), on(&SAUCER, 18.7, 0.008));
    inlay(&mut m, &at, p, q, 0.0, TAU, 0xa8c8ff, 1.5);
    // Impulse engines at the back of the saucer, their backs glowing red.
    let block = |z: f32, w: f32, y: f32| [V3::new(-w, 1.18, z), V3::new(w, 1.18, z), V3::new(w * 0.85, y, z), V3::new(-w * 0.85, y, z)];
    let (back, front) = (block(0.35, 0.34, 1.35), block(0.95, 0.22, 1.3));
    loft(&mut m, &back, &front, hull);
    let glow: Vec<V3> = block(0.345, 0.3, 1.32).iter().map(|p| V3::new(p.x, p.y.max(1.22), p.z)).collect();
    side(&mut m, &glow, V3::new(0.0, 1.26, 0.65), Mat::Flat(0xd03a18), 1.9);
    // The hull below, with a hangar at the back and the dish at the front.
    let at = M4::translate(V3::new(0.0, -0.6, 0.0));
    const HULL_RING: [(f32, f32); 12] = [(-2.9, 0.3), (-2.84, 0.4), (-2.6, 0.52), (-2.2, 0.59), (-1.2, 0.62), (-0.3, 0.6),
        (0.2, 0.55), (0.45, 0.5), (0.58, 0.47), (0.62, 0.5), (0.68, 0.5), (0.7, 0.44)];
    turn(&mut m, &HULL_RING, 24, hull, &at, Light::Sun, 8.0, 0.45);
    turn(&mut m, &[(-2.9, 0.0), (-2.9, 0.3)], 24, dark, &at, Light::Sun, 1.0, 1.0);
    turn(&mut m, &[(0.7, 0.44), (0.66, 0.3), (0.6, 0.12), (0.58, 0.0)], 24, Mat::Flat(0xd08838), &at, Light::Glow(1.3, 2.3), 1.0, 1.0);
    for i in 0..17 {
        let z = -2.25 + i as f32 * 0.14;
        for (k, a) in [0.12f32, 0.34, PI - 0.12, PI - 0.34].into_iter().enumerate() {
            if hash(i, k as i32, 9) < 0.25 { continue; }
            inlay(&mut m, &at, (z, 0.632), (z + 0.05, 0.632), a - 0.035, a + 0.035, 0xffe2b0, 1.6);
        }
    }
    lamp(&mut m, V3::new(0.0, -0.6 + 0.36, -2.93), 0.03, 0xffffff);
    // The neck, from the hull up and forward into the saucer.
    let neck = |y: f32, front: f32, back: f32, w: f32| lens(0.0, y, front, back, V3::new(1.0, 0.0, 0.0), w);
    loft(&mut m, &neck(-0.1, -0.25, -1.55, 0.18), &neck(0.97, 0.75, -0.45, 0.14), hull);
    // Two engines on swept pylons.
    for sx in [-1.0f32, 1.0] {
        let cx = 1.35 * sx;
        let across = V3::new(0.87 * sx, -0.49, 0.0);
        loft(&mut m, &lens(0.3 * sx, -0.42, -1.75, -2.55, across, 0.07), &lens(1.3 * sx, 1.35, -2.3, -3.0, across, 0.05), hull);
        let at = M4::translate(V3::new(cx, 1.5, 0.0));
        let body = [(-4.0, 0.2), (-3.92, 0.26), (-3.7, 0.3), (-0.6, 0.31), (-0.3, 0.3), (-0.25, 0.31), (-0.22, 0.325), (-0.12, 0.325), (-0.11, 0.3)];
        turn(&mut m, &body, 20, hull, &at, Light::Sun, 6.0, 0.5);
        turn(&mut m, &[(-4.0, 0.0), (-4.0, 0.2)], 20, dark, &at, Light::Sun, 1.0, 1.0);
        turn(&mut m, &[(-0.11, 0.3), (0.0, 0.28), (0.1, 0.22), (0.17, 0.12), (0.19, 0.0)], 20, Mat::Flat(0xc8401c), &at, Light::Glow(1.3, 2.4), 1.0, 1.0);
        for a in [0.0f32, PI] {
            inlay(&mut m, &at, (-3.36, 0.322), (-0.7, 0.322), a - 0.3, a + 0.3, 0x0e1c40, 1.0);
        }
        for i in 0..12 {
            let z = -3.35 + i as f32 * 0.22;
            for a in [0.0f32, PI] {
                inlay(&mut m, &at, (z + 0.015, 0.332), (z + 0.205, 0.332), a - 0.26, a + 0.26, 0x2f78ff, 1.6);
            }
        }
        let ridge = |z: f32, w: f32, h: f32| [V3::new(cx - w, 1.77, z), V3::new(cx + w, 1.77, z), V3::new(cx + w * 0.6, 1.77 + h, z), V3::new(cx - w * 0.6, 1.77 + h, z)];
        loft(&mut m, &ridge(-3.7, 0.07, 0.1), &ridge(-0.7, 0.05, 0.06), Mat::Flat(0x8a90a0));
        lamp(&mut m, V3::new(cx, 1.5, -4.03), 0.035, 0xffffff);
    }
    // Running lights: red on the left of the saucer, green on the right, white on top.
    lamp(&mut m, V3::new(-2.34, 1.02, 1.5), 0.04, 0xff3020);
    lamp(&mut m, V3::new(2.34, 1.02, 1.5), 0.04, 0x30ff60);
    lamp(&mut m, V3::new(0.0, 1.56, 1.5), 0.03, 0xffffff);
    // Down a little, so the ship's middle is where it is steered from.
    let mut ship = Model::new();
    ship.extend(&m, &M4::translate(V3::new(0.0, -0.35, 0.0)));
    ship.bound();
    ship
}

/// A jump portal of radius one, facing +z: a ring with lights round it.
fn ring_model() -> Model {
    let mut m = Model::new();
    let col = Kind::Dir.color();
    let (ro, ri, th, n) = (1.0f32, 0.84f32, 0.08f32, 32);
    let z = V3::new(0.0, 0.0, 1.0);
    let dir = |a: f32| V3::new(a.cos(), a.sin(), 0.0);
    for k in 0..n {
        let (d0, d1) = (dir(k as f32 / n as f32 * TAU), dir((k + 1) as f32 / n as f32 * TAU));
        let p = |d: V3, r: f32, s: f32| vx(d.mul(r).add(z.mul(s)), 0.0, 0.0, 1.0);
        let mid = d0.add(d1);
        face(&mut m, p(d0, ri, th), p(d1, ri, th), p(d1, ro, th), p(d0, ro, th), Mat::Flat(col), z);
        face(&mut m, p(d0, ri, -th), p(d1, ri, -th), p(d1, ro, -th), p(d0, ro, -th), Mat::Flat(col), z.mul(-1.0));
        face(&mut m, p(d0, ro, th), p(d1, ro, th), p(d1, ro, -th), p(d0, ro, -th), Mat::Flat(mix(col, BLACK, 0.45)), mid);
        face(&mut m, p(d0, ri, th), p(d1, ri, th), p(d1, ri, -th), p(d0, ri, -th), Mat::Flat(mix(col, WHITE, 0.35)), mid.mul(-1.0));
    }
    for k in 0..8 {
        let a = k as f32 / 8.0 * TAU;
        let (d, t) = (dir(a), dir(a + PI / 2.0));
        let c = d.mul(0.92);
        for side in [1.0f32, -1.0] {
            let off = z.mul(th * side * 1.1);
            let q = |sd: f32, st: f32| Vert::new(c.add(d.mul(sd * 0.045)).add(t.mul(st * 0.045)).add(off), 0.0, 0.0, 1.8);
            face(&mut m, q(-1.0, -1.0), q(1.0, -1.0), q(1.0, 1.0), q(-1.0, 1.0), Mat::Flat(0xeaffff), z.mul(side));
        }
    }
    m.bound();
    m
}

/// The swirl inside a portal, radius as the ring's inside, seen from both sides.
fn swirl_model(tex: usize) -> Model {
    let mut m = Model::new();
    let (r, n) = (0.84f32, 24);
    let z = V3::new(0.0, 0.0, 1.0);
    let mid = Vert::new(V3::default(), 0.5, 0.5, 1.25);
    let e = |a: f32| Vert::new(V3::new(a.cos() * r, a.sin() * r, 0.0), 0.5 + 0.5 * a.cos(), 0.5 + 0.5 * a.sin(), 1.25);
    for k in 0..n {
        let (a0, a1) = (k as f32 / n as f32 * TAU, (k + 1) as f32 / n as f32 * TAU);
        tri_facing(&mut m, mid, e(a0), e(a1), Mat::Tex(tex), z);
        tri_facing(&mut m, mid, e(a0), e(a1), Mat::Tex(tex), z.mul(-1.0));
    }
    m.bound();
    m
}

// ────────────────────────────── textures ───────────────────────────────

const PW: u32 = 256;
const PH: u32 = 128;

/// Noise over a planet's map, repeating round it so there is no seam.
fn field(period: i32, seed: u32, octaves: u32) -> Vec<f32> {
    (0..PW * PH)
        .map(|i| {
            let (x, y) = ((i % PW) as f32 / PW as f32 * period as f32, (i / PW) as f32 / PH as f32 * period as f32 * 0.5);
            fbm(x, y, octaves, seed, period)
        })
        .collect()
}

/// A planet's map in the colour of its kind: bands of cloud on a gas
/// giant, or land, sea and ice caps.
fn planet_tex(col: Rgb, gas: bool, n: &[f32]) -> Texture {
    Texture::from_fn(PW, PH, |x, y| {
        let k = n[(y * PW + x) as usize];
        let lat = (y as f32 / (PH - 1) as f32 - 0.5) * 2.0;
        if gas {
            let t = (lat * 7.0 + k * 3.2).sin() * 0.5 + 0.5;
            return mix(mix(0x0a0614, col, 0.45), mix(col, WHITE, 0.4), t * 0.85 + k * 0.15);
        }
        if lat.abs() > 0.84 - k * 0.2 { return mix(0xdfe8f0, col, 0.15); }
        if k > 0.53 { mix(mix(col, 0x2a1a08, 0.4), mix(col, WHITE, 0.25), ((k - 0.53) * 4.0).min(1.0)) } else { mix(0x020818, mix(col, 0x0a2a5a, 0.6), k * 1.4) }
    })
}

// ──────────────────────────────── space ────────────────────────────────

/// Space all round: a nebula, a faint band of the galaxy, and stars.
pub struct Space { neb: Vec<Rgb>, band: V3 }

impl Space {
    fn new() -> Space {
        let neb = (0..NW * NH)
            .map(|i| {
                let (x, y) = ((i % NW) as f32 / NW as f32 * 8.0, (i / NW) as f32 / NH as f32 * 4.0);
                let n = fbm(x, y, 5, 51, 8);
                let m = fbm(x + 2.3, y + 0.9, 4, 52, 8);
                let k = ((n - 0.5) * 2.6).clamp(0.0, 1.0);
                mix(BLACK, mix(0x3a1066, 0x0d5a7a, m), k * k * 0.7)
            })
            .collect();
        Space { neb, band: V3::new(0.3, 0.9, 0.3).norm() }
    }

    pub fn at(&self, d: V3) -> Rgb {
        let lon = d.z.atan2(d.x) / TAU + 0.5;
        let lat = d.y.clamp(-1.0, 1.0).asin();
        let (ix, iy) = (((lon * NW as f32) as usize).min(NW - 1), (((0.5 - lat / PI) * NH as f32) as usize).min(NH - 1));
        let neb = self.neb[iy * NW + ix];
        let mut c = add(VOID, neb);
        let b = (1.0 - d.dot(self.band).abs() * 5.0).max(0.0);
        if b > 0.0 { c = add(c, mix(BLACK, 0x26283a, b * b)); }
        let q = 420.0;
        let h = hash((d.x * q).floor() as i32 + (d.z * q).floor() as i32 * 7919, (d.y * q).floor() as i32, 9);
        let most = if b > 0.2 { 0.985 } else { 0.993 };
        if h > most {
            let tint = [0xcfe0ff, 0xffffff, 0xffe6c0][(h * 7919.0) as usize % 3];
            c = mix(c, tint, ((h - most) / (1.0 - most)).min(1.0));
        }
        c
    }
}

// ─────────────────────────────── the set ───────────────────────────────

/// What trek draws with, made the first time trek is shown.
pub struct Trek { planet: Vec<[Model; 3]>, rock: Vec<Model>, ring: Model, swirl: Model, star: Model, ship: Model, space: Space }

impl Trek {
    pub fn new(scene: &mut Scene, vortex: usize) -> Trek {
        let (land, gas) = (field(6, 77, 5), field(4, 78, 4));
        let planet = (0..18)
            .map(|i| {
                let (col, is_gas) = (Kind::ALL[i / 2].color(), i % 2 == 1);
                let tex = scene.texture(planet_tex(col, is_gas, if is_gas { &gas } else { &land }));
                [planet(32, 20, tex), planet(14, 8, tex), planet(7, 4, tex)]
            })
            .collect();
        let rock = (0..18).map(|i| asteroid(i as u32 % 2, mix(0x6e665e, Kind::ALL[i / 2].color(), 0.4))).collect();
        let plate = scene.texture(plate_tex());
        let mut star = ball(24, 14, Mat::Flat(0xfff0c8));
        for v in &mut star.verts { v.lit = [1.6, 1.5, 1.3]; }
        star.bound();
        Trek { planet, rock, ring: ring_model(), swirl: swirl_model(vortex), star, ship: starship(plate), space: Space::new() }
    }
}

/// How a planet turns about the line to its star, so planets of a kind differ.
fn spin(e: &Entry, gas: bool) -> f32 {
    let h = (seed(&e.name) >> 8) as f32 / (1u32 << 24) as f32;
    if gas { (h - 0.5) * 0.9 } else { h * TAU }
}

// ─────────────────────────────── the frame ─────────────────────────────

/// A block of colour with round corners, in the HUD's layout size; the
/// radii go top left, top right, bottom right, bottom left.
fn blob(f: &mut Frame, x0: i32, y0: i32, x1: i32, y1: i32, round: [i32; 4], col: Rgb) {
    let (x0, y0, x1, y1) = (x0 * U, y0 * U, x1 * U, y1 * U);
    let [tl, tr, br, bl] = round.map(|r| r * U);
    let inset = |r: i32, e: f32| if r == 0 { 0 } else { r - ((r * r) as f32 - e * e).max(0.0).sqrt() as i32 };
    for y in y0.max(0)..y1.min(H) {
        let mid = y as f32 + 0.5;
        let (mut a, mut b) = (x0, x1);
        if y < y0 + tl { a += inset(tl, (y0 + tl) as f32 - mid); }
        if y >= y1 - bl { a += inset(bl, mid - (y1 - bl) as f32); }
        if y < y0 + tr { b -= inset(tr, (y0 + tr) as f32 - mid); }
        if y >= y1 - br { b -= inset(br, mid - (y1 - br) as f32); }
        if a < b { f.rect(a, y, b - a, 1, col); }
    }
}

/// The inside curve of an elbow: an `r` square at (x, y), filled where
/// it lies outside the circle that rounds the corner. `sx` and `sy` say
/// which way the square goes from the corner.
fn fillet(f: &mut Frame, x: i32, y: i32, r: i32, sx: i32, sy: i32, col: Rgb) {
    let (x, y, r) = (x * U, y * U, r * U);
    for j in 0..r {
        for i in 0..r {
            let (dx, dy) = (r as f32 - i as f32 - 0.5, r as f32 - j as f32 - 0.5);
            if dx * dx + dy * dy > (r * r) as f32 {
                let (px, py) = (if sx > 0 { x + i } else { x - 1 - i }, if sy > 0 { y + j } else { y - 1 - j });
                if px >= 0 && py >= 0 && px < W && py < H { f.px[(py * W + px) as usize] = col; }
            }
        }
    }
}

/// Black words on a bar, in the HUD's layout size.
fn ink(f: &mut Frame, x: i32, y: i32, s: &str, scale: i32) { f.text_scaled(x * U, y * U, s, BLACK, true, scale * U); }

// ─────────────────────────────── the app ───────────────────────────────

impl Neon {
    /// The berth by the pick, or a place out in space in an empty folder.
    pub fn berth_here(&self) -> (V3, V3) {
        match self.city.items.get(self.sel) {
            Some(it) => berth(it),
            None => (V3::new(0.0, 10.0, -60.0), V3::new(0.0, -10.0, 60.0).norm()),
        }
    }

    /// Where the camera wants to be: behind the ship, or high over the
    /// whole system.
    pub fn trek_view(&self) -> (V3, V3) {
        if self.over {
            let r = self.city.reach;
            let out = self.city.items.get(self.sel).map(|it| it.out).unwrap_or(V3::new(0.0, 0.0, -1.0));
            return (out.mul(r * 0.8 + 60.0).add(UP.mul(r * 0.75 + 50.0)), V3::default());
        }
        self.ship.chase(self.city.items.get(self.sel).map_or(15.0, |it| it.h * 1.5 + 7.0))
    }

    /// The ship drops out of warp far behind its berth, already fast.
    pub fn arrive_trek(&mut self) {
        let (spot, face) = self.berth_here();
        self.ship = Ship { p: spot.sub(face.mul(120.0)).add(UP.mul(18.0)), v: face.mul(110.0), head: face, roll: 0.0 };
        self.cam = self.trek_view();
    }

    /// The start of a jump: into a portal the ship speeds up and the
    /// camera falls behind; out of a folder it climbs away while the
    /// camera watches it go.
    pub fn lead_trek(&mut self, way: Way, dt: f32) {
        if way == Way::In {
            self.ship.v = self.ship.v.add(self.ship.head.mul(170.0 * dt));
        } else {
            self.ship.turn(self.ship.head.add(UP.mul(0.9)).norm(), dt, 6.0);
            self.ship.v = self.ship.v.add(self.ship.head.mul(220.0 * dt));
        }
        self.ship.p = self.ship.p.add(self.ship.v.mul(dt));
        let k = 1.0 - (-dt * 2.5).exp();
        if way == Way::In {
            let (tp, tl) = self.ship.chase(15.0);
            self.cam = (self.cam.0.lerp(tp, k), self.cam.1.lerp(tl, k));
        } else {
            self.cam.1 = self.cam.1.lerp(self.ship.p, k);
        }
    }

    /// A step of flight once the jump is over: the ship to its berth and
    /// the camera after it. When both are still, the loop sleeps.
    pub fn fly(&mut self, dt: f32) -> Flow {
        self.feed_screen();
        if matches!(self.trans.as_ref().map(|t| t.stage()), Some(Stage::Lead(_) | Stage::Tunnel(_))) { return Flow::Continue; }
        let (spot, face) = self.berth_here();
        self.ship.steer(spot, face, dt);
        let (tp, tl) = self.trek_view();
        let k = 1.0 - (-dt * 5.0).exp();
        self.cam = (self.cam.0.lerp(tp, k), self.cam.1.lerp(tl, k));
        if self.trans.is_none() && self.ship.settled(spot, face) && self.cam.0.sub(tp).len() < 0.02 && self.cam.1.sub(tl).len() < 0.02 {
            self.ship.place(spot, face);
            self.cam = self.trek_view();
            return if self.busy { Flow::Continue } else { Flow::Wait };
        }
        Flow::Continue
    }

    /// Ask the reader for what the pick shows, for the screen at the right.
    fn feed_screen(&mut self) {
        if self.busy || self.screen.as_ref().is_some_and(|(i, _)| *i == self.sel) { return; }
        let Some(it) = self.city.items.get_mut(self.sel) else { return };
        if matches!(it.look, Look::Blank | Look::Asked) { return; }
        let ld = self.loader.get_or_insert_with(Loader::start);
        let ask = Ask { city: self.city.id, idx: self.sel, path: self.city.dir.join(&it.e.name), kind: it.e.kind, room: 1.2 };
        if ld.ask.send(ask).is_ok() {
            it.look = Look::Asked;
            self.busy = true;
        }
    }

    /// Put what the reader read on the screen.
    pub fn take_screen(&mut self) {
        let Some(ld) = &self.loader else { return };
        let got: Vec<Got> = ld.got.try_iter().collect();
        for g in got {
            self.busy = false;
            if g.city != self.city.id { continue; }
            match g.pic {
                Some(pic) => {
                    self.city.items[g.idx].look = Look::On;
                    self.screen = Some((g.idx, pic));
                }
                None => self.city.items[g.idx].look = Look::Blank,
            }
        }
    }

    pub fn draw_trek(&mut self, f: &mut Frame) {
        let cam = cam_of(self.cam.0, self.cam.1);
        self.shown = cam;
        let rises: Vec<f32> = (0..self.city.items.len()).map(|i| self.rise_of(i)).collect();
        let Neon { scene, city, trek, ship, time, .. } = self;
        let Some(tk) = trek.as_ref() else { return };
        scene.fog = Some((VOID, 900.0 + cam.pos.len()));
        scene.begin(&cam);
        scene.push(&tk.star, &M4::scale(STAR));
        for (i, it) in city.items.iter().enumerate() {
            let k = rises[i];
            if k <= 0.01 { continue; }
            let r = it.h * k;
            let px = r * FOCAL / it.at.sub(cam.pos).len().max(0.1);
            if px < 0.4 { continue; }
            if it.e.kind == Kind::Dir {
                let z = berth(it).0.sub(it.at).norm();
                let x = right_of(z);
                let m = basis(it.at, x, z.cross(x), z, r);
                scene.push(&tk.ring, &m);
                if px > 6.0 { scene.push(&tk.swirl, &M4::rotate_z(-*time * 1.7).then(&m)); }
                continue;
            }
            let to = it.at.mul(-1.0).norm();
            let up = UP.sub(to.mul(UP.dot(to))).norm();
            let gas = seed(&it.e.name) & 1 == 1;
            let m = M4::rotate_x(spin(&it.e, gas)).then(&basis(it.at, to, up, to.cross(up), r));
            let n = it.e.kind as usize * 2 + gas as usize;
            if rock(&it.e) { scene.push(&tk.rock[n], &m); } else { scene.push(&tk.planet[n][if px > 50.0 { 0 } else if px > 10.0 { 1 } else { 2 }], &m); }
        }
        scene.push(&tk.ship, &ship.matrix());
        scene.render(f, &|d| tk.space.at(d));
    }

    /// The ship in the warp tunnel, ahead of the camera.
    pub fn ship_in_tunnel(&mut self, z: f32, t: f32) {
        let Some(tk) = &self.trek else { return };
        let roll = (t * 9.0).sin() * 0.08;
        let (s, c) = roll.sin_cos();
        let m = basis(V3::new(0.0, -1.2, z + 8.0), V3::new(c, s, 0.0), V3::new(-s, c, 0.0), V3::new(0.0, 0.0, 1.0), HULL);
        self.scene.push(&tk.ship, &m);
    }

    /// The frame round the view, as on a starship's screens: the path in
    /// the bar at the top, the keys in the bar at the bottom, brackets
    /// round the pick and what it shows on a screen at the right.
    pub fn hud_trek(&self, f: &mut Frame) {
        let (w, h) = (VW, VH);
        let bar = w * 6 / 10;
        // The elbow at the top left and the bar along the top.
        blob(f, 8, 8, bar, 26, [20, 0, 0, 0], OR);
        blob(f, 8, 8, 52, 72, [20, 0, 0, 0], OR);
        fillet(f, 52, 26, 10, 1, 1, OR);
        ink(f, 60, 10, &fit(&show_path(&self.city.dir).to_uppercase(), ((bar - 68) / 12) as usize), 2);
        blob(f, bar + 4, 8, w - 120, 26, [0; 4], PEACH);
        blob(f, w - 116, 8, w - 8, 26, [0, 9, 9, 0], LILAC);
        let ver = format!("NEON {VERSION}");
        ink(f, w - 14 - Frame::text_width(&ver, true, 1), 14, &ver, 1);
        // The column down the left, between the two elbows.
        let (top, low) = (76, h - 92);
        let step = (low - top) / 3;
        for (k, col) in [RED, BLUE, PEACH].into_iter().enumerate() {
            let y = top + k as i32 * step;
            blob(f, 8, y, 52, if k == 2 { low } else { y + step - 4 }, [0; 4], col);
        }
        // The elbow at the bottom left, and the keys along the bottom.
        blob(f, 8, h - 88, 52, h - 8, [0, 0, 0, 20], LILAC);
        blob(f, 8, h - 26, 120, h - 8, [0, 0, 0, 20], LILAC);
        fillet(f, 52, h - 26, 10, 1, -1, LILAC);
        let quit = if self.pointer { "Q POINTER" } else { "Q QUIT" };
        let keys = ["UP DOWN PICK", "RIGHT OPEN", "LEFT BACK", "O SYSTEM", "T CITY", "A HIDDEN", quit];
        let mut x = 124;
        for (k, s) in keys.iter().enumerate() {
            let wd = Frame::text_width(s, true, 1) + 16;
            blob(f, x, h - 26, x + wd, h - 8, [0; 4], [OR, PEACH, BLUE, SKY, RED, LILAC, OR][k]);
            ink(f, x + 8, h - 20, s, 1);
            x += wd + 4;
        }
        if x < w - 12 { blob(f, x, h - 26, w - 8, h - 8, [0, 9, 9, 0], BLUE); }
        // What is here, and the pick.
        let mut line = format!("{} FOLDERS   {} FILES   {}", self.city.dirs, self.city.items.len() - self.city.dirs, human(self.city.bytes));
        if self.city.more > 0 { line += &format!("   (THE FIRST {MOST}; {} MORE NOT SHOWN)", self.city.more); }
        if let Some(e) = &self.city.error { line = format!("CANNOT READ: {e}"); }
        say(f, 64, 34, &line, SKY, 1);
        match self.city.items.get(self.sel) {
            Some(it) => {
                say(f, 64, h - 66, &fit(&it.e.name, 56), it.e.kind.color(), 2);
                let mut info = if it.e.kind == Kind::Dir { "folder".to_string() } else { format!("{}   {}", it.e.kind.word(), human(it.e.size)) };
                info += &format!("   {}   changed {}", perms(it.e.mode), ago(it.e.mtime, now()));
                if let Some(l) = &it.e.link { info += &format!("   -> {l}"); }
                say(f, 64, h - 42, &fit(&info, 130).to_uppercase(), PEACH, 1);
                let n = format!("{} / {}", self.sel + 1, self.city.items.len());
                say(f, w - 12 - Frame::text_width(&n, true, 2), h - 66, &n, OR, 2);
                self.brackets(f, it);
            }
            None if self.city.error.is_none() => say(f, 64, h - 66, "AN EMPTY FOLDER", SKY, 2),
            None => {}
        }
        if let Some((i, pic)) = &self.screen {
            if *i == self.sel { screen(f, pic); }
        }
    }

    /// Corners round the pick, where the camera sees it.
    fn brackets(&self, f: &mut Frame, it: &Item) {
        if self.trans.is_some() { return; }
        let p = self.shown.view().apply(it.at);
        if p.z < 1.0 { return; }
        let (cx, cy) = (W as f32 / 2.0 + p.x * FOCAL / p.z, H as f32 / 2.0 - p.y * FOCAL / p.z);
        let r = (it.h * FOCAL / p.z + 6.0 * U as f32) as i32;
        let (cx, cy) = (cx as i32, cy as i32);
        let (l, t) = ((r / 3).max(8 * U), 2 * U);
        for (sx, sy) in [(-1, -1), (1, -1), (1, 1), (-1, 1)] {
            let (x, y) = (cx + sx * r, cy + sy * r);
            f.rect(if sx < 0 { x } else { x - l }, if sy < 0 { y } else { y - t }, l, t, PEACH);
            f.rect(if sx < 0 { x } else { x - t }, if sy < 0 { y } else { y - l }, t, l, PEACH);
        }
    }
}

/// What the pick shows, on a screen with a lilac rim at the top right.
fn screen(f: &mut Frame, pic: &Pic) {
    let wd = 220;
    let ht = ((wd as f32 * pic.tall) as i32).clamp(40, 200);
    let (x0, y0) = (VW - 14 - wd, 48);
    blob(f, x0 - 6, y0 - 6, x0 + wd + 6, y0 + ht + 6, [10; 4], LILAC);
    let (px0, py0, pw, ph) = (x0 * U, y0 * U, wd * U, ht * U);
    for y in 0..ph {
        for x in 0..pw {
            let c = pic.tex.smooth_texel((x as f32 + 0.5) / pw as f32, (y as f32 + 0.5) / ph as f32 * pic.v1);
            f.px[((py0 + y) * W + px0 + x) as usize] = if c == CUTOUT { BLACK } else { c };
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn entry(name: &str, kind: Kind, size: u64) -> Entry { Entry { name: name.into(), kind, size, mtime: 0, mode: 0, link: None } }

    #[test]
    fn bodies_never_touch() {
        let radii: Vec<f32> = [0u64, 10, 3000, 90_000, 5_000_000, 1 << 32, 100, 0, 60 << 20].iter().cycle().take(200).map(|&s| radius(&entry("f", Kind::Code, s))).collect();
        let at = orbits(&radii);
        for i in 0..at.len() {
            for j in i + 1..at.len() {
                let d = at[i].0.sub(at[j].0).len();
                assert!(d > radii[i] + radii[j] + 2.0, "bodies {i} and {j} touch: {d} apart");
            }
            assert!(at[i].0.len() > STAR + radii[i] + 10.0, "body {i} is in the star");
        }
    }

    #[test]
    fn a_ball_faces_out() {
        let m = ball(14, 8, Mat::Flat(WHITE));
        for (t, _) in &m.tris {
            let (a, b, c) = (m.verts[t[0] as usize].p, m.verts[t[1] as usize].p, m.verts[t[2] as usize].p);
            let n = b.sub(a).cross(c.sub(a));
            if n.len() < 1e-6 { continue; }
            assert!(n.dot(a.add(b).add(c)) > 0.0, "a face looks in");
        }
    }

    #[test]
    fn the_ship_stops_at_its_berth_facing_the_body() {
        let mut s = Ship::new();
        s.p = V3::new(200.0, 30.0, -90.0);
        let (spot, face) = (V3::new(10.0, 2.0, 5.0), V3::new(0.0, 0.0, 1.0));
        let mut n = 0;
        while !s.settled(spot, face) {
            s.steer(spot, face, 1.0 / 30.0);
            n += 1;
            assert!(n < 300, "the ship never stopped");
        }
        assert!(s.p.sub(spot).len() < 0.02);
    }

    #[test]
    fn rounded_bars_stay_in_their_box() {
        let mut f = Frame::new(W, H);
        blob(&mut f, 10, 10, 60, 40, [20, 9, 9, 20], WHITE);
        for y in 0..H {
            for x in 0..W {
                if f.px[(y * W + x) as usize] == WHITE { assert!(x >= 10 * U && x < 60 * U && y >= 10 * U && y < 40 * U); }
            }
        }
        assert_eq!(f.px[(10 * U * W + 10 * U) as usize], BLACK, "the round corner is cut");
        assert_eq!(f.px[(25 * U * W + 35 * U) as usize], WHITE);
    }
}
