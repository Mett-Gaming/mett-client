//! Eigene Figur: Blickrichtung, Position, Dimension und ob man tot ist, aus dem laufenden Spiel. Liest nur, und nur die
//! eigene Figur. Läuft in einem eigenen Thread.
use gamemem::Reader;
use gamemem::rotation::{self, Own, Store, Types};
use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender, channel};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// Beim Spielen etwa je Bild.
const FRESH: Duration = Duration::from_millis(15);
const IDLE: Duration = Duration::from_millis(250);
const FIRST: Duration = Duration::from_secs(1);
const SLOWEST: Duration = Duration::from_secs(30);
/// So many fresh images without the component names mean: doesn't fit this game version.
const GIVE_UP: u32 = 5;

/// Position fürs gezeigte Bild, zwischen den Spieltakten weitergerechnet; die Spielposition springt 20-mal je Sekunde.
const POSITION: &str = "RenderPositionComponent";
const DIMENSION: &str = "DimensionTypeComponent";
const DEAD: &str = "IsDeadFlagComponent";
/// Verweis auf das Objekt der Figur; darunter liegen Inventar und Werte.
const ACTOR: &str = "ActorOwnerComponent";
/// Liste der eigenen Effekte.
const EFFECTS: &str = "MobEffectsComponent";
/// Eigene Werte (Hunger, Sättigung, Leben): je Figur 0x50 Bytes, darin ab +0x18 eine Liste mit Einträgen zu 0x88 Bytes.
/// Gemessen mit 1.26.70; passt die Form nicht, gibt es diese Wurzel nicht.
const ATTRIBUTES: &str = "AttributesComponent";
const ATTRIBUTES_SIZE: usize = 0x50;
/// Für Hitboxen (Ausnahme des Nutzers, 10.12.2026): echte Kästen, Spielposition, Blick und die eigene Figur.
const AABB: &str = "AABBShapeComponent";
const STATE: &str = "StateVectorComponent";
const ROTATION: &str = "ActorRotationComponent";
const HEAD: &str = "ActorHeadRotationComponent";
const LOCAL: &str = "LocalPlayerComponent";
const NAMES: [&str; 11] = [POSITION, DIMENSION, DEAD, ACTOR, EFFECTS, ATTRIBUTES, AABB, STATE, ROTATION, HEAD, LOCAL];
const ATTRIBUTE_LIST: usize = 0x18;
const ATTRIBUTE_ENTRY: u64 = 0x88;

/// Prozess und ob gerade gespielt wird.
type Want = Option<(u32, bool)>;

/// Was über die eigene Figur bekannt ist.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Body {
    pub yaw: f32,
    pub pitch: f32,
    /// Augenhöhe, wie Minecraft sie führt.
    pub eye: Option<[f32; 3]>,
    /// Blöcke je Sekunde.
    pub speed: Option<f32>,
    pub dimension: Option<i32>,
    pub dead: Option<bool>,
    /// Eigene Welt: Dann führt das Spiel ein zweites Verzeichnis der Bausteine für die eingebaute Welt.
    pub local: Option<bool>,
    /// Stellen von Blickrichtung und Auge im Spiel, für das HUD-Plugin. Gelten nur kurz.
    pub spots: Option<(u64, u64)>,
    /// Stellen für Hitboxen (`hud::hitbox::Spots` als Wörter), solange die Figur gefunden ist.
    pub hitbox: Option<[u64; 8]>,
}

#[derive(Clone, Copy, Debug)]
struct Shared {
    state: &'static str,
    /// Stand der Position für das Menü.
    place: &'static str,
    body: Option<Body>,
}

pub struct TurnLink {
    jobs: Sender<Option<Want>>,
    shared: Arc<Mutex<Shared>>,
    last: Want,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl TurnLink {
    pub fn start() -> Self {
        let (jobs, inbox) = channel();
        let shared = Arc::new(Mutex::new(Shared { state: "aus", place: "aus", body: None }));
        let s = shared.clone();
        let thread = std::thread::spawn(move || Worker::new(s).run(inbox));
        Self { jobs, shared, last: None, thread: Some(thread) }
    }

    pub fn want(&mut self, want: Want) {
        if want != self.last {
            self.last = want;
            let _ = self.jobs.send(Some(want));
        }
    }

    fn get(&self) -> Shared {
        *self.shared.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn state(&self) -> &'static str {
        self.get().state
    }

    /// Stand der Position, der Dimension und des Tods.
    pub fn place_state(&self) -> &'static str {
        self.get().place
    }

    /// Grad wie auf einem Kompass: 0 ist Norden, 90 Osten.
    pub fn degrees(&self) -> Option<f32> {
        self.get().body.map(|b| compass(b.yaw))
    }

    pub fn body(&self) -> Option<Body> {
        self.get().body
    }
}

impl Drop for TurnLink {
    fn drop(&mut self) {
        let _ = self.jobs.send(None);
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

/// Speicher der weiteren Werte; fehlt einer, fehlt nur dieser Wert.
#[derive(Clone, Copy, Debug)]
struct Stores {
    position: Option<Store>,
    dimension: Option<Store>,
    dead: Option<Store>,
    actor: Option<Store>,
    effects: Option<Store>,
    attributes: Option<Store>,
    local: Option<bool>,
    /// Kasten, Spielposition, Drehung, Kopf, eigene Figur.
    hitbox: [Option<Store>; 5],
}

struct Worker {
    shared: Arc<Mutex<Shared>>,
    want: Want,
    reader: Option<Reader>,
    types: Option<Types>,
    own: Option<Own>,
    /// Beschreibungen der weiteren Bausteine; je Spielstart.
    infos: Option<[Option<u64>; 11]>,
    stores: Option<Stores>,
    /// Fresh images in a row without the component names.
    misses: u32,
    next: Instant,
    wait: Duration,
    last: Option<([f32; 3], Instant)>,
}

impl Worker {
    fn new(shared: Arc<Mutex<Shared>>) -> Self {
        Self {
            shared,
            want: None,
            reader: None,
            types: None,
            own: None,
            infos: None,
            stores: None,
            misses: 0,
            next: Instant::now(),
            wait: FIRST,
            last: None,
        }
    }

    fn run(mut self, inbox: Receiver<Option<Want>>) {
        loop {
            let busy = self.own.is_some() && self.want.is_some_and(|w| w.1);
            match inbox.recv_timeout(if busy { FRESH } else { IDLE }) {
                Ok(None) | Err(RecvTimeoutError::Disconnected) => return,
                Ok(Some(w)) => {
                    if w.map(|w| w.0) != self.want.map(|w| w.0) {
                        (self.reader, self.types, self.own, self.infos, self.stores) = (None, None, None, None, None);
                        (self.next, self.wait) = (Instant::now(), FIRST);
                    }
                    self.want = w;
                }
                Err(RecvTimeoutError::Timeout) => {}
            }
            let (state, body) = self.step();
            let place = self.place_state(body.as_ref());
            *self.shared.lock().unwrap_or_else(|e| e.into_inner()) = Shared { state, place, body };
        }
    }

    fn place_state(&self, body: Option<&Body>) -> &'static str {
        match (body, &self.stores) {
            (Some(b), _) if b.eye.is_some() => "läuft",
            (_, Some(s)) if s.position.is_none() => "Position nicht eindeutig gefunden",
            _ if self.infos.is_some_and(|i| i[0].is_none()) => "passt nicht zu dieser Spielversion",
            _ => "wird in der Welt gesucht",
        }
    }

    fn step(&mut self) -> (&'static str, Option<Body>) {
        let Some((pid, playing)) = self.want else { return ("aus", None) };
        if self.reader.is_none() {
            self.reader = Reader::open_for_scan(pid).ok();
        }
        let Some(r) = &self.reader else { return ("Spiel nicht lesbar", None) };
        if let Some(o) = &self.own {
            match o.read(r) {
                Some((pitch, yaw)) => {
                    if self.stores.is_none() {
                        // Some components appear only later (first effect, first hitbox): read the missing ones afresh,
                        // once per world.
                        if self.infos.is_some_and(|i| i.contains(&None)) {
                            gamemem::forget_image();
                            if let Ok((base, image)) = gamemem::image(pid) {
                                self.infos = Some(NAMES.map(|n| rotation::info_of(base, &image, n)));
                            }
                        }
                        self.stores = Some(find_stores(r, o, self.infos.unwrap_or_default()));
                    }
                    let body = self.body(pitch, yaw);
                    return ("läuft", Some(body));
                }
                // Welt gewechselt oder verlassen.
                None => {
                    (self.own, self.stores, self.last) = (None, None, None);
                    (self.next, self.wait) = (Instant::now() + FIRST, FIRST);
                }
            }
        }
        if playing && Instant::now() >= self.next {
            if self.types.is_none()
                && let Ok((base, image)) = gamemem::image(pid)
            {
                self.types = rotation::types(base, &image);
                self.infos = Some(NAMES.map(|n| rotation::info_of(base, &image, n)));
                if self.types.is_none() {
                    // The game may not have created them yet: read a fresh image next time.
                    gamemem::forget_image();
                    self.misses += 1;
                    self.next = Instant::now() + self.wait;
                    self.wait = (self.wait * 2).min(SLOWEST);
                    return (self.missing(), None);
                }
                self.misses = 0;
            }
            self.own = self.types.as_ref().and_then(|t| rotation::find(r, t));
            self.next = Instant::now() + self.wait;
            self.wait = (self.wait * 2).min(SLOWEST);
        }
        (self.missing(), None)
    }

    /// Only after several fresh reads is it really the game version.
    fn missing(&self) -> &'static str {
        if self.types.is_none() && self.misses >= GIVE_UP {
            "passt nicht zu dieser Spielversion"
        } else {
            "wird in der Welt gesucht"
        }
    }

    fn body(&mut self, pitch: f32, yaw: f32) -> Body {
        let (Some(r), Some(o), Some(s)) = (&self.reader, &self.own, &self.stores) else {
            return Body { yaw, pitch, ..Default::default() };
        };
        let eye_at = s.position.and_then(|p| o.value_at(r, &p, 12));
        let eye = eye_at.and_then(|at| {
            let mut v = [0u8; 12];
            r.read(at as usize, &mut v).ok().and_then(|_| position(&v))
        });
        let spots = o.turn_at(r).zip(eye_at.filter(|_| eye.is_some()));
        let now = Instant::now();
        // Aus zwei Messungen, mindestens 100 ms auseinander.
        let speed = match (eye, self.last) {
            (Some(e), Some((before, at))) if now - at >= Duration::from_millis(100) => {
                let d = ((e[0] - before[0]).powi(2) + (e[2] - before[2]).powi(2)).sqrt();
                self.last = Some((e, now));
                Some(d / (now - at).as_secs_f32())
            }
            (Some(e), None) => {
                self.last = Some((e, now));
                None
            }
            _ => None,
        };
        let dimension = s
            .dimension
            .and_then(|d| o.value(r, &d, 4))
            .map(|v| i32::from_le_bytes([v[0], v[1], v[2], v[3]]))
            .filter(|d| (0..=2).contains(d));
        let dead = s.dead.and_then(|d| o.has(r, &d));
        // Objekt der Figur, Liste der Effekte und der Werte als Wurzeln: Inventar, Werte und Effekte liegen dort.
        // Beide Bausteine beginnen mit einem Verweis; gelesen wird je Figur ein Wort.
        let pointer = |st: Option<Store>| {
            let v = o.value(r, &st?, 8)?;
            Some(u64::from_le_bytes(v[..8].try_into().ok()?)).filter(|p| *p > 0x10000 && p.is_multiple_of(8))
        };
        let list = s.attributes.and_then(|st| o.value(r, &st, ATTRIBUTES_SIZE)).and_then(|v| {
            let w = |i: usize| Some(u64::from_le_bytes(v.get(ATTRIBUTE_LIST + i * 8..)?.get(..8)?.try_into().ok()?));
            let (from, to, room): (u64, u64, u64) = (w(0)?, w(1)?, w(2)?);
            let fits = from > 0x10000 && from <= to && to <= room && (to - from).is_multiple_of(ATTRIBUTE_ENTRY);
            fits.then_some(from)
        });
        gamemem::attributes::set_list(r.pid(), list);
        let roots: Vec<u64> = [pointer(s.actor), pointer(s.effects), list].into_iter().flatten().collect();
        gamemem::roots::set_group(r.pid(), "figur", roots);
        // Hitboxen: alle Speicher gefunden, dazu ihr Aufbau; das Plugin liest sie je Bild selbst.
        let hitbox = match (s.position, s.hitbox) {
            (Some(p), [Some(a), Some(st), Some(rot), Some(h), Some(l)]) => {
                let (list, pages) = o.layout();
                Some([a.at(), p.at(), st.at(), rot.at(), h.at(), l.at(), list, pages])
            }
            _ => None,
        };
        Body { yaw, pitch, eye, speed, dimension, dead, local: s.local, spots, hitbox }
    }
}

fn find_stores(r: &Reader, o: &Own, infos: [Option<u64>; 11]) -> Stores {
    let wanted: Vec<(&str, u64)> = NAMES.iter().zip(infos).filter_map(|(n, i)| Some((*n, i?))).collect();
    let (found, local) = o.stores(r, &wanted);
    let get = |name: &str| wanted.iter().position(|w| w.0 == name).and_then(|k| found[k]);
    // Ohne Position sagt die Zahl der Verzeichnisse nichts.
    let local = local.filter(|_| wanted.first().is_some_and(|w| w.0 == POSITION));
    Stores {
        position: get(POSITION),
        dimension: get(DIMENSION),
        dead: get(DEAD),
        actor: get(ACTOR),
        effects: get(EFFECTS),
        attributes: get(ATTRIBUTES),
        local,
        hitbox: [get(AABB), get(STATE), get(ROTATION), get(HEAD), get(LOCAL)],
    }
}

/// Drei Zahlen, wie sie in einer Welt vorkommen können.
fn position(v: &[u8]) -> Option<[f32; 3]> {
    let f = |i: usize| f32::from_le_bytes([v[i], v[i + 1], v[i + 2], v[i + 3]]);
    let p = [f(0), f(4), f(8)];
    let sane = p.iter().all(|c| c.is_finite() && c.abs() < 3.0e7) && (-128.0..1024.0).contains(&p[1]);
    sane.then_some(p)
}

/// Minecraft zählt von Süden aus über Westen.
fn compass(yaw: f32) -> f32 {
    (yaw + 180.0).rem_euclid(360.0)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn himmelsrichtungen() {
        for (yaw, want) in [(180.0, 0.0), (-180.0, 0.0), (-90.0, 90.0), (0.0, 180.0), (90.0, 270.0)] {
            assert_eq!(compass(yaw), want);
        }
    }

    #[test]
    fn nur_glaubhafte_positionen() {
        let bytes = |p: [f32; 3]| p.iter().flat_map(|f| f.to_le_bytes()).collect::<Vec<u8>>();
        assert_eq!(position(&bytes([-246.2, 70.6, -312.8])), Some([-246.2, 70.6, -312.8]));
        assert_eq!(position(&bytes([f32::NAN, 70.0, 0.0])), None);
        assert_eq!(position(&bytes([0.0, 5000.0, 0.0])), None);
        assert_eq!(position(&bytes([4.0e7, 70.0, 0.0])), None);
    }
}
