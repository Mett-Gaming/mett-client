//! Hitboxen wie in Java (F3 + B): die echten Kästen, mit denen Minecraft rechnet (`AABBShapeComponent`), dazu
//! Augenhöhe und Blickrichtung. Gelesen werden die Bausteinspeicher des Spiels (EnTT); hier nur Lesen über eine
//! übergebene Funktion und Rechnen, damit es ohne Spiel prüfbar ist. Nichts wird behalten.
//!
//! Ein Speicher hat eine Liste der Wesen (je 4 Byte) und eine Liste von Seiten mit den Werten (je [`PAGE`] Werte).
//! Gelöschte Wesen bleiben als Grabstein in der Liste stehen und werden übersprungen.
use std::collections::HashMap;

/// Werte je Seite eines Speichers.
pub const PAGE: usize = 128;
/// So viel eines Speichers wird gelesen.
const HEAD: usize = 0x80;
/// Mehr Wesen liest niemand.
const MOST: usize = 20_000;
/// Wesensteil einer Kennung; alle Bits gesetzt heißt Grabstein.
const ENTITY: u32 = 0x3FFFF;
/// Nur Wesen in dieser Entfernung zum Auge.
pub const REACH: f32 = 64.0;

pub type Read<'a> = &'a dyn Fn(u64, &mut [u8]) -> bool;
/// Linie: von, bis, Farbe, verdeckt.
pub type Line = ([f32; 3], [f32; 3], [f32; 4], bool);

/// Lage der Bausteinspeicher im Spiel und ihr Aufbau. Gilt nur für den laufenden Prozess.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spots {
    pub aabb: u64,
    pub render: u64,
    pub state: u64,
    pub rotation: u64,
    pub head: u64,
    /// Speicher mit genau der eigenen Figur.
    pub local: u64,
    /// Abstände im Speicher: Liste der Wesen, Liste der Seiten.
    pub list: u64,
    pub pages: u64,
}

impl Spots {
    pub fn to_words(self) -> [u64; 8] {
        [self.aabb, self.render, self.state, self.rotation, self.head, self.local, self.list, self.pages]
    }

    pub fn from_words(w: [u64; 8]) -> Option<Spots> {
        w.iter().all(|v| *v != 0).then_some(Spots {
            aabb: w[0],
            render: w[1],
            state: w[2],
            rotation: w[3],
            head: w[4],
            local: w[5],
            list: w[6],
            pages: w[7],
        })
    }
}

fn long(b: &[u8], o: usize) -> u64 {
    b.get(o..o + 8).map_or(0, |b| u64::from_le_bytes(b.try_into().unwrap_or_default()))
}

/// Liste wie bei C++ (Anfang, Ende, Platz) mit Einträgen dieser Größe: Anfang und Anzahl.
fn vector(b: &[u8], o: usize, size: u64) -> Option<(u64, usize)> {
    let (from, to, end) = (long(b, o), long(b, o + 8), long(b, o + 16));
    let fits = from >= 0x10000 && from.is_multiple_of(4) && from <= to && to <= end && (to - from).is_multiple_of(size);
    let n = fits.then(|| ((to - from) / size) as usize)?;
    (n <= MOST).then_some((from, n))
}

/// Alle Werte eines Speichers je Wesen (`size` Byte). Leer, wenn etwas nicht passt.
pub fn values(read: Read, store: u64, list: u64, pages: u64, size: usize) -> HashMap<u32, Vec<u8>> {
    let mut out = HashMap::new();
    let mut head = [0u8; HEAD];
    if size == 0 || !read(store, &mut head) {
        return out;
    }
    let (Some((ids_at, n)), Some((pages_at, np))) = (vector(&head, list as usize, 4), vector(&head, pages as usize, 8))
    else {
        return out;
    };
    if n == 0 || n > np * PAGE {
        return out;
    }
    let mut ids = vec![0u8; n * 4];
    let mut table = vec![0u8; np * 8];
    if !read(ids_at, &mut ids) || !read(pages_at, &mut table) {
        return out;
    }
    let ids: Vec<u32> = ids.as_chunks::<4>().0.iter().map(|b| u32::from_le_bytes(*b)).collect();
    for (p, page) in table.as_chunks::<8>().0.iter().map(|b| u64::from_le_bytes(*b)).enumerate() {
        let first = p * PAGE;
        if first >= n {
            break;
        }
        let count = (n - first).min(PAGE);
        let mut b = vec![0u8; count * size];
        if page < 0x10000 || !read(page, &mut b) {
            continue;
        }
        for (k, v) in b.chunks_exact(size).enumerate() {
            let id = ids[first + k];
            if id & ENTITY != ENTITY {
                out.insert(id, v.to_vec());
            }
        }
    }
    out
}

/// Nur die Wesen eines Speichers (auch für Bausteine ohne Werte, etwa die eigene Figur).
pub fn ids(read: Read, store: u64, list: u64) -> Vec<u32> {
    let mut head = [0u8; HEAD];
    if !read(store, &mut head) {
        return vec![];
    }
    let Some((at, n)) = vector(&head, list as usize, 4) else { return vec![] };
    let mut b = vec![0u8; n * 4];
    if !read(at, &mut b) {
        return vec![];
    }
    b.as_chunks::<4>().0.iter().map(|x| u32::from_le_bytes(*x)).filter(|id| id & ENTITY != ENTITY).collect()
}

fn floats<const N: usize>(b: &[u8]) -> Option<[f32; N]> {
    let mut out = [0f32; N];
    for (i, o) in out.iter_mut().enumerate() {
        *o = f32::from_le_bytes(b.get(i * 4..i * 4 + 4)?.try_into().ok()?);
    }
    out.iter().all(|v| v.is_finite()).then_some(out)
}

/// Ein Wesen, wie es gezeichnet wird.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Body {
    /// Kasten im Bild: untere und obere Ecke.
    pub low: [f32; 3],
    pub high: [f32; 3],
    /// Augenhöhe über der Unterkante, wenn bekannt.
    pub eye: Option<f32>,
    /// Neigung und Richtung des Kopfs in Grad.
    pub look: Option<(f32, f32)>,
}

/// Kasten aus `AABBShapeComponent` (untere Ecke, obere Ecke, Breite, Höhe), verschoben um den Unterschied zwischen
/// Bildposition und Spielposition, damit er sich so glatt bewegt wie das Wesen.
pub fn body(aabb: &[u8], state: Option<&[u8]>, render: Option<&[u8]>, look: Option<(f32, f32)>) -> Option<Body> {
    let v: [f32; 8] = floats(aabb)?;
    let (mut low, mut high) = ([v[0], v[1], v[2]], [v[3], v[4], v[5]]);
    // Nur echte Kästen: Ecken in der richtigen Reihenfolge, Größe passt dazu.
    let (w, h) = (v[6], v[7]);
    let sane = (0..3).all(|i| high[i] >= low[i] && high[i] - low[i] < 64.0)
        && (high[0] - low[0] - w).abs() < 0.01
        && (high[1] - low[1] - h).abs() < 0.01;
    if !sane || w <= 0.0 && h <= 0.0 {
        return None;
    }
    let pos: Option<[f32; 3]> = state.and_then(floats::<3>);
    if let (Some(p), Some(r)) = (pos, render.and_then(floats::<3>)) {
        let d = [r[0] - p[0], r[1] - p[1], r[2] - p[2]];
        // Mehr als ein Schritt Unterschied ist kein Glätten, sondern etwas anderes (Teleport): dann nicht verschieben.
        if d.iter().all(|v| v.abs() < 4.0) {
            (0..3).for_each(|i| {
                low[i] += d[i];
                high[i] += d[i];
            });
        }
    }
    // Bei Spielern steht die Spielposition auf Augenhöhe, bei anderen Wesen an den Füßen: dort ist sie nicht bekannt.
    let eye = pos.map(|p| p[1] - v[1]).filter(|e| *e > 0.05 && *e <= h + 0.01);
    Some(Body { low, high, eye, look: look.filter(|l| l.0.is_finite() && l.1.is_finite()) })
}

/// Linien wie Java: Kasten weiß, Augenhöhe rot, Blick blau (zwei Blöcke weit). Alle hinter Blöcken verdeckt.
pub fn lines(b: &Body, out: &mut Vec<Line>) {
    let (white, red, blue) = ([1.0, 1.0, 1.0, 1.0], [1.0, 0.0, 0.0, 1.0], [0.0, 0.0, 1.0, 1.0]);
    cuboid(b.low, b.high, white, out);
    let Some(eye) = b.eye else { return };
    let y = b.low[1] + eye;
    // Augenhöhe: flacher Kasten über die ganze Breite.
    cuboid([b.low[0], y - 0.01, b.low[2]], [b.high[0], y + 0.01, b.high[2]], red, out);
    let Some((pitch, yaw)) = b.look else { return };
    let (p, w) = (pitch.to_radians(), yaw.to_radians());
    let dir = [-w.sin() * p.cos(), -p.sin(), w.cos() * p.cos()];
    let from = [(b.low[0] + b.high[0]) / 2.0, y, (b.low[2] + b.high[2]) / 2.0];
    let to = [from[0] + dir[0] * 2.0, from[1] + dir[1] * 2.0, from[2] + dir[2] * 2.0];
    out.push((from, to, blue, true));
}

/// Die zwölf Kanten eines Quaders.
fn cuboid(l: [f32; 3], h: [f32; 3], c: [f32; 4], out: &mut Vec<Line>) {
    let p = |x: bool, y: bool, z: bool| {
        [if x { h[0] } else { l[0] }, if y { h[1] } else { l[1] }, if z { h[2] } else { l[2] }]
    };
    for (a, b) in [
        ((false, false, false), (true, false, false)),
        ((false, false, true), (true, false, true)),
        ((false, true, false), (true, true, false)),
        ((false, true, true), (true, true, true)),
        ((false, false, false), (false, false, true)),
        ((true, false, false), (true, false, true)),
        ((false, true, false), (false, true, true)),
        ((true, true, false), (true, true, true)),
        ((false, false, false), (false, true, false)),
        ((true, false, false), (true, true, false)),
        ((false, false, true), (false, true, true)),
        ((true, false, true), (true, true, true)),
    ] {
        out.push((p(a.0, a.1, a.2), p(b.0, b.1, b.2), c, true));
    }
}

/// Alle Hitboxen in Reichweite des Auges, ohne die eigene Figur.
pub fn all(read: Read, s: &Spots, eye: [f32; 3]) -> Vec<Line> {
    let get = |store: u64, size: usize| values(read, store, s.list, s.pages, size);
    let aabb = get(s.aabb, 32);
    if aabb.is_empty() {
        return vec![];
    }
    let (render, state, rotation, head) = (get(s.render, 12), get(s.state, 12), get(s.rotation, 8), get(s.head, 4));
    let me = ids(read, s.local, s.list);
    let mut out = vec![];
    for (id, a) in &aabb {
        if me.contains(id) {
            continue;
        }
        // Blick: Neigung der Figur, Richtung des Kopfs (wie Java), sonst der Figur.
        let pitch = rotation.get(id).and_then(|r| floats::<2>(r)).map(|r| r[0]);
        let yaw = head.get(id).and_then(|h| floats::<1>(h)).map(|h| h[0]);
        let yaw = yaw.or_else(|| rotation.get(id).and_then(|r| floats::<2>(r)).map(|r| r[1]));
        let look = pitch.zip(yaw);
        let Some(b) = body(a, state.get(id).map(Vec::as_slice), render.get(id).map(Vec::as_slice), look) else {
            continue;
        };
        let centre = [(b.low[0] + b.high[0]) / 2.0, (b.low[1] + b.high[1]) / 2.0, (b.low[2] + b.high[2]) / 2.0];
        let d = [centre[0] - eye[0], centre[1] - eye[1], centre[2] - eye[2]];
        if d[0] * d[0] + d[1] * d[1] + d[2] * d[2] > REACH * REACH {
            continue;
        }
        lines(&b, &mut out);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    fn bytes(f: &[f32]) -> Vec<u8> {
        f.iter().flat_map(|v| v.to_le_bytes()).collect()
    }

    /// Speicher im Aufbau des Spiels: Liste der Wesen bei 0x10, Seiten bei 0x40.
    struct Mem(BTreeMap<u64, Vec<u8>>);

    impl Mem {
        fn read(&self, at: u64, out: &mut [u8]) -> bool {
            for (start, b) in &self.0 {
                if at >= *start && at + out.len() as u64 <= start + b.len() as u64 {
                    let o = (at - start) as usize;
                    out.copy_from_slice(&b[o..o + out.len()]);
                    return true;
                }
            }
            false
        }

        fn store(&mut self, at: u64, ids: &[u32], values: &[Vec<u8>]) {
            let (ids_at, table_at) = (at + 0x1000, at + 0x2000);
            let pages = values.len().div_ceil(PAGE);
            let mut head = vec![0u8; HEAD];
            let put = |h: &mut Vec<u8>, o: usize, v: u64| h[o..o + 8].copy_from_slice(&v.to_le_bytes());
            let n = ids.len() as u64;
            put(&mut head, 0x10, ids_at);
            put(&mut head, 0x18, ids_at + 4 * n);
            put(&mut head, 0x20, ids_at + 4 * n);
            put(&mut head, 0x40, table_at);
            put(&mut head, 0x48, table_at + 8 * pages as u64);
            put(&mut head, 0x50, table_at + 8 * pages as u64);
            self.0.insert(at, head);
            self.0.insert(ids_at, ids.iter().flat_map(|i| i.to_le_bytes()).collect());
            let mut table = vec![];
            for p in 0..pages {
                let page = at + 0x10000 + p as u64 * 0x10000;
                table.extend(page.to_le_bytes());
                let chunk: Vec<u8> = values.iter().skip(p * PAGE).take(PAGE).flatten().copied().collect();
                self.0.insert(page, chunk);
            }
            self.0.insert(table_at, table);
        }
    }

    #[test]
    fn liest_alle_seiten_und_ueberspringt_grabsteine() {
        let mut m = Mem(BTreeMap::new());
        let ids: Vec<u32> = (0..200).map(|i| if i == 5 { 0xFFFF_FFFF } else { i }).collect();
        let vals: Vec<Vec<u8>> = (0..200).map(|i| bytes(&[i as f32])).collect();
        m.store(0x100000, &ids, &vals);
        let v = values(&|a, o| m.read(a, o), 0x100000, 0x10, 0x40, 4);
        assert_eq!(v.len(), 199);
        assert_eq!(v[&150], bytes(&[150.0]));
        assert!(!v.contains_key(&0xFFFF_FFFF));
    }

    #[test]
    fn spieler_kasten_mit_augenhoehe_und_glaettung() {
        // Kasten wie im Spiel gelesen: 0,6 × 1,8, Spielposition auf Augenhöhe 1,62.
        let aabb = bytes(&[-512.839, 42.0, -513.641, -512.239, 43.8, -513.041, 0.6, 1.8]);
        let state = bytes(&[-512.539, 43.62, -513.341]);
        let render = bytes(&[-512.439, 43.62, -513.341]);
        let b = body(&aabb, Some(&state), Some(&render), Some((0.0, 0.0))).unwrap();
        assert!((b.low[0] - (-512.739)).abs() < 1e-3);
        assert!((b.eye.unwrap() - 1.62).abs() < 1e-3);
        let mut out = vec![];
        lines(&b, &mut out);
        // 12 Kanten weiß, 12 rot, ein Blick.
        assert_eq!(out.len(), 25);
        // Richtung 0 schaut nach +Z.
        let look = out.last().unwrap();
        assert!((look.1[2] - look.0[2] - 2.0).abs() < 1e-3);
    }

    #[test]
    fn anderes_wesen_ohne_augenhoehe_und_falsche_kaesten_fallen_weg() {
        let aabb = bytes(&[0.0, 64.0, 0.0, 0.9, 65.4, 0.9, 0.9, 1.4]);
        let state = bytes(&[0.45, 64.0, 0.45]);
        let b = body(&aabb, Some(&state), None, Some((0.0, 0.0))).unwrap();
        assert_eq!(b.eye, None);
        let mut out = vec![];
        lines(&b, &mut out);
        assert_eq!(out.len(), 12);
        // Größe passt nicht zu den Ecken.
        assert!(body(&bytes(&[0.0, 0.0, 0.0, 1.0, 1.0, 1.0, 0.5, 1.0]), None, None, None).is_none());
    }
}
