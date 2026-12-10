//! Zeichnen in der Welt: Punkte der Welt auf den Bildschirm bringen, Chunk-Grenzen und Wegpunkte. Nur Rechnen.
//! Gerechnet wird aus der eigenen Augenposition, der Blickrichtung und dem Sichtfeld, ohne Daten des Spiels zur Kamera.
use crate::{Draw, Rect, rgb};

/// So nah vor dem Auge wird abgeschnitten.
const NEAR: f32 = 0.05;
/// Höhe des Auges über den Füßen.
pub const EYE: f32 = 1.62;

pub type Vec3 = [f32; 3];

/// Kamera aus Minecrafts Sicht: Richtung 0 ist Süden (+Z), 90 Westen; Neigung positiv nach unten.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Camera {
    pub eye: Vec3,
    pub yaw: f32,
    pub pitch: f32,
    /// Senkrechtes Sichtfeld in Grad.
    pub fov: f32,
    pub screen: (f32, f32),
}

fn dot(a: Vec3, b: Vec3) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn sub(a: Vec3, b: Vec3) -> Vec3 {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

impl Camera {
    /// Vorne, rechts, oben.
    fn axes(&self) -> [Vec3; 3] {
        let (sy, cy) = self.yaw.to_radians().sin_cos();
        let (sp, cp) = self.pitch.to_radians().sin_cos();
        [[-sy * cp, -sp, cy * cp], [-cy, 0.0, -sy], [-sy * sp, cp, cy * sp]]
    }

    /// Lage vor dem Auge: rechts, oben, vorne.
    fn local(&self, p: Vec3) -> Vec3 {
        let d = sub(p, self.eye);
        let [f, r, u] = self.axes();
        [dot(d, r), dot(d, u), dot(d, f)]
    }

    fn on_screen(&self, l: Vec3) -> (f32, f32) {
        let k = self.screen.1 / 2.0 / (self.fov.clamp(10.0, 170.0).to_radians() / 2.0).tan();
        (self.screen.0 / 2.0 + l[0] / l[2] * k, self.screen.1 / 2.0 - l[1] / l[2] * k)
    }

    /// Bildschirmpunkt und Entfernung; `None` hinter dem Auge.
    pub fn project(&self, p: Vec3) -> Option<(f32, f32, f32)> {
        let l = self.local(p);
        (l[2] >= NEAR).then(|| {
            let (x, y) = self.on_screen(l);
            (x, y, l[2])
        })
    }

    /// Strecke, vorn abgeschnitten.
    pub fn segment(&self, a: Vec3, b: Vec3) -> Option<((f32, f32), (f32, f32))> {
        let (mut la, mut lb) = (self.local(a), self.local(b));
        if la[2] < NEAR && lb[2] < NEAR {
            return None;
        }
        let cut = |from: Vec3, to: Vec3| {
            let t = (NEAR - from[2]) / (to[2] - from[2]);
            [from[0] + (to[0] - from[0]) * t, from[1] + (to[1] - from[1]) * t, NEAR]
        };
        if la[2] < NEAR {
            la = cut(la, lb);
        } else if lb[2] < NEAR {
            lb = cut(lb, la);
        }
        Some((self.on_screen(la), self.on_screen(lb)))
    }

    /// Strecke in der Welt; umgerechnet wird erst beim Zeichnen (`resolve`).
    fn line(&self, a: Vec3, b: Vec3, width: f32, color: [f32; 4], depth: bool, out: &mut Vec<Draw>) {
        out.push(Draw::World { from: a, to: b, width, color, depth });
    }

    fn screen_line(&self, a: Vec3, b: Vec3, width: f32, color: [f32; 4], out: &mut Vec<Draw>) {
        // Am Bildrand abschneiden: Nah am Auge liegen die Enden langer Linien weit draußen, Direct2D mag riesige Zahlen
        // nicht, und verwerfen würde die ganze Linie verschwinden lassen.
        let edge = (-MARGIN, -MARGIN, self.screen.0 + MARGIN, self.screen.1 + MARGIN);
        if let Some((from, to)) = self.segment(a, b).and_then(|(p, q)| clip(p, q, edge)) {
            out.push(Draw::Line { from, to, width, color });
        }
    }
}

/// So weit über den Bildrand hinaus wird gezeichnet.
const MARGIN: f32 = 64.0;

/// Strecke auf ein Rechteck (links, oben, rechts, unten) kürzen (Liang-Barsky). `None`, wenn sie ganz draußen liegt.
fn clip(p: (f32, f32), q: (f32, f32), r: (f32, f32, f32, f32)) -> Option<((f32, f32), (f32, f32))> {
    let (dx, dy) = (q.0 - p.0, q.1 - p.1);
    let (mut t0, mut t1) = (0.0f32, 1.0f32);
    for (d, e) in [(-dx, p.0 - r.0), (dx, r.2 - p.0), (-dy, p.1 - r.1), (dy, r.3 - p.1)] {
        if !(d.is_finite() && e.is_finite()) {
            return None;
        }
        if d == 0.0 {
            if e < 0.0 {
                return None;
            }
        } else {
            let t = e / d;
            if d < 0.0 {
                t0 = t0.max(t);
            } else {
                t1 = t1.min(t);
            }
        }
    }
    (t0 <= t1).then_some(((p.0 + t0 * dx, p.1 + t0 * dy), (p.0 + t1 * dx, p.1 + t1 * dy)))
}

/// So weit darf das Auge, das das Plugin liest, von dem des Clients abweichen. Weiter heißt: Die Stelle gehört nicht
/// mehr zur eigenen Figur (das Spiel hat umsortiert), dann gilt die Kamera des Clients.
const LIVE_DRIFT: f32 = 4.0;

/// Weltstrecken in Bildschirmlinien umrechnen. Die Kamera kommt aus `Draw::Camera`; `live` (Auge, Richtung, Neigung),
/// wie das Plugin sie gerade gelesen hat, ersetzt sie, wenn das Auge nah genug an dem des Clients liegt.
/// `in_world`: Alle Weltlinien zeichnet das Plugin schon mit Minecrafts Renderer; sie fallen hier weg.
pub fn resolve(items: &[Draw], screen: (f32, f32), live: Option<(Vec3, f32, f32)>, in_world: bool) -> Vec<Draw> {
    let mut cam: Option<Camera> = None;
    let mut out = Vec::with_capacity(items.len());
    for d in items {
        match d {
            Draw::Camera { eye, yaw, pitch, fov } => {
                let mut c = Camera { eye: *eye, yaw: *yaw, pitch: *pitch, fov: *fov, screen };
                if let Some((e, y, p)) = live {
                    let d = sub(e, *eye);
                    let sane = e.iter().all(|v| v.is_finite()) && y.is_finite() && p.abs() <= 90.5;
                    if sane && dot(d, d).sqrt() <= LIVE_DRIFT {
                        (c.eye, c.yaw, c.pitch) = (e, y, p);
                    }
                }
                cam = Some(c);
            }
            Draw::World { .. } if in_world => {}
            Draw::World { from, to, width, color, .. } => {
                if let Some(c) = &cam {
                    c.screen_line(*from, *to, *width, *color, &mut out);
                }
            }
            other => out.push(other.clone()),
        }
    }
    out
}

/// Weltlinien für das Zeichnen mit Minecrafts Renderer: von, bis, Farbe, verdeckt.
pub fn world_lines(items: &[Draw]) -> Vec<(Vec3, Vec3, [f32; 4], bool)> {
    items
        .iter()
        .filter_map(|d| match d {
            Draw::World { from, to, color, depth, .. } => Some((*from, *to, *color, *depth)),
            _ => None,
        })
        .collect()
}

/// Enthält die Szene Dinge in der Welt? Dann muss sie jedes Bild neu gerechnet werden.
pub fn has_world(items: &[Draw]) -> bool {
    items.iter().any(|d| matches!(d, Draw::World { .. }))
}

/// Chunk, in dem ein Punkt liegt.
pub fn chunk_of(x: f32, z: f32) -> (i32, i32) {
    ((x.floor() as i32).div_euclid(16), (z.floor() as i32).div_euclid(16))
}

/// Höhe der Welt je Dimension (0 Oberwelt, 1 Nether, 2 End): unterste und oberste Blockgrenze.
pub fn heights(dimension: i32) -> (f32, f32) {
    if dimension == 0 { (-64.0, 320.0) } else { (0.0, 256.0) }
}

/// Chunk-Grenzen wie in Java (F3+G), fest in der Welt über die ganze Höhe:
/// - rot: Ecken des eigenen Chunks und der Nachbar-Chunks,
/// - am eigenen Chunk senkrecht alle 2 Blöcke gelb, alle 4 türkis,
/// - waagrecht alle 2 Blöcke gelb, alle 8 türkis,
/// - blau: Grenzen der 16 Blöcke hohen Abschnitte und die Ecken des eigenen Chunks.
pub fn chunk_borders(cam: &Camera, unit: f32, dimension: i32, out: &mut Vec<Draw>) {
    let (cx, cz) = chunk_of(cam.eye[0], cam.eye[2]);
    let (x0, z0) = ((cx * 16) as f32, (cz * 16) as f32);
    let (x1, z1) = (x0 + 16.0, z0 + 16.0);
    let (low, high) = heights(dimension);
    let (red, yellow, aqua, blue) = (rgb(0xFF0000, 1.0), rgb(0xFFFF00, 1.0), rgb(0x00AAAA, 1.0), rgb(0x3F3FFF, 1.0));
    let (thin, thick) = (unit.max(1.0), 2.0 * unit.max(1.0));
    // Wie in Java verschwinden alle Linien hinter Blöcken, bis auf die blauen Ecken des eigenen Chunks.
    let up = |x: f32, z: f32, width: f32, color, depth: bool, out: &mut Vec<Draw>| {
        cam.line([x, low, z], [x, high, z], width, color, depth, out)
    };
    for dx in [-16.0, 0.0, 16.0, 32.0] {
        for dz in [-16.0, 0.0, 16.0, 32.0] {
            up(x0 + dx, z0 + dz, thick, red, true, out);
        }
    }
    for k in (2..16).step_by(2) {
        let (o, c) = (k as f32, if k % 4 == 0 { aqua } else { yellow });
        for (x, z) in [(x0 + o, z0), (x0 + o, z1), (x0, z0 + o), (x1, z0 + o)] {
            up(x, z, thin, c, true, out);
        }
    }
    let ring = |y: f32, width: f32, color, out: &mut Vec<Draw>| {
        for (a, b) in [([x0, z0], [x1, z0]), ([x1, z0], [x1, z1]), ([x1, z1], [x0, z1]), ([x0, z1], [x0, z0])] {
            cam.line([a[0], y, a[1]], [b[0], y, b[1]], width, color, true, out);
        }
    };
    let mut y = low;
    while y <= high {
        ring(y, thin, if (y as i32).rem_euclid(8) == 0 { aqua } else { yellow }, out);
        y += 2.0;
    }
    let mut y = low;
    while y <= high {
        ring(y, thick, blue, out);
        y += 16.0;
    }
    for (x, z) in [(x0, z0), (x1, z0), (x0, z1), (x1, z1)] {
        up(x, z, thick, blue, false, out);
    }
}

/// Ein Wegpunkt, wie ihn das HUD zeigt.
#[derive(Clone, Debug, PartialEq)]
pub struct Mark {
    pub name: String,
    /// Mitte des Blocks auf Fußhöhe.
    pub at: Vec3,
    pub color: u32,
}

/// Raute mit Namen und Entfernung über jedem sichtbaren Wegpunkt; die nächsten liegen oben.
pub fn waypoints(cam: &Camera, marks: &[Mark], dpi: f32, out: &mut Vec<Draw>) {
    let mut shown: Vec<(f32, &Mark, (f32, f32))> = marks
        .iter()
        .filter_map(|m| {
            let target = [m.at[0], m.at[1] + 1.0, m.at[2]];
            let (x, y, _) = cam.project(target)?;
            let inside = x > -50.0 && x < cam.screen.0 + 50.0 && y > -50.0 && y < cam.screen.1 + 50.0;
            let d = sub(target, cam.eye);
            inside.then_some((dot(d, d).sqrt(), m, (x, y)))
        })
        .collect();
    shown.sort_by(|a, b| b.0.total_cmp(&a.0));
    for (dist, m, (x, y)) in shown {
        let s = 7.0 * dpi;
        let color = rgb(m.color, 1.0);
        for (from, to) in
            [((x, y - s), (x + s, y)), ((x + s, y), (x, y + s)), ((x, y + s), (x - s, y)), ((x - s, y), (x, y - s))]
        {
            out.push(Draw::Line { from, to, width: 2.0 * dpi, color });
        }
        let text = format!("{} ({} m)", m.name, dist.round() as i64);
        let w = (text.chars().count() as f32 * 7.5 + 12.0) * dpi;
        let rect = Rect { x: x - w / 2.0, y: y - s - 24.0 * dpi, w, h: 20.0 * dpi };
        out.push(Draw::Box { rect, radius: 4.0 * dpi, color: rgb(0x000000, 0.55) });
        out.push(Draw::Text { rect, size: 12.0 * dpi, color, align: crate::Align::Center, text });
    }
}

/// Himmelsrichtung wie im F3-Menü: Name und Achse.
pub fn facing(yaw: f32) -> (&'static str, &'static str) {
    match ((yaw.rem_euclid(360.0) + 45.0) / 90.0) as i32 % 4 {
        0 => ("Süden", "+Z"),
        1 => ("Westen", "−X"),
        2 => ("Norden", "−Z"),
        _ => ("Osten", "+X"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cam(yaw: f32, pitch: f32) -> Camera {
        Camera { eye: [0.0, 0.0, 0.0], yaw, pitch, fov: 90.0, screen: (1000.0, 800.0) }
    }

    fn near(a: (f32, f32), b: (f32, f32)) -> bool {
        (a.0 - b.0).abs() < 0.01 && (a.1 - b.1).abs() < 0.01
    }

    #[test]
    fn geradeaus_ist_die_mitte() {
        // Richtung 0 schaut nach Süden (+Z), 90 nach Westen (−X).
        let (x, y, d) = cam(0.0, 0.0).project([0.0, 0.0, 10.0]).unwrap();
        assert!(near((x, y), (500.0, 400.0)) && (d - 10.0).abs() < 1e-4);
        let (x, y, _) = cam(90.0, 0.0).project([-10.0, 0.0, 0.0]).unwrap();
        assert!(near((x, y), (500.0, 400.0)));
        assert!(cam(0.0, 0.0).project([0.0, 0.0, -10.0]).is_none());
    }

    #[test]
    fn osten_liegt_links_wenn_man_nach_sueden_schaut() {
        let (x, _, _) = cam(0.0, 0.0).project([5.0, 0.0, 10.0]).unwrap();
        assert!(x < 500.0);
        let (_, y, _) = cam(0.0, 0.0).project([0.0, 5.0, 10.0]).unwrap();
        assert!(y < 400.0);
    }

    #[test]
    fn nach_unten_schauen_hebt_den_boden_in_die_mitte() {
        // 45° nach unten: ein Punkt 10 vor und 10 unter dem Auge liegt genau in der Mitte.
        let (x, y, _) = cam(0.0, 45.0).project([0.0, -10.0, 10.0]).unwrap();
        assert!(near((x, y), (500.0, 400.0)));
    }

    #[test]
    fn sichtfeld_bestimmt_den_rand() {
        // 90° senkrecht: 45° über der Mitte ist der obere Rand.
        let (_, y, _) = cam(0.0, 0.0).project([0.0, 10.0, 10.0]).unwrap();
        assert!((y - 0.0).abs() < 0.01);
    }

    #[test]
    fn strecken_hinter_dem_auge_werden_gekuerzt() {
        let c = cam(0.0, 0.0);
        assert!(c.segment([0.0, 0.0, -5.0], [1.0, 0.0, -1.0]).is_none());
        let (a, b) = c.segment([1.0, 0.0, -5.0], [1.0, 0.0, 5.0]).unwrap();
        assert!(a.0.is_finite() && b.0.is_finite());
    }

    #[test]
    fn chunks_auch_im_negativen() {
        assert_eq!(chunk_of(0.5, 15.9), (0, 0));
        assert_eq!(chunk_of(-0.1, -16.0), (-1, -1));
        assert_eq!(chunk_of(-16.1, 32.0), (-2, 2));
    }

    #[test]
    fn chunk_grenzen_zeichnen_linien() {
        let mut out = vec![];
        let c = Camera { eye: [8.0, 70.0, 8.0], ..cam(0.0, 0.0) };
        chunk_borders(&c, 1.0, 0, &mut out);
        assert!(out.len() > 20 && out.iter().all(|d| matches!(d, Draw::World { .. })));
        // Ohne Kamera nichts, mit Kamera Linien auf dem Bildschirm.
        assert!(resolve(&out, c.screen, None, false).is_empty());
        let mut scene = vec![Draw::Camera { eye: c.eye, yaw: 0.0, pitch: 0.0, fov: 90.0 }];
        scene.extend(out);
        let lines = resolve(&scene, c.screen, None, false);
        assert!(lines.len() > 10 && lines.iter().all(|d| matches!(d, Draw::Line { .. })));
        // Wie in Java gehen nur die blauen Ecken des eigenen Chunks ohne Verdeckung durch: vier Linien.
        let flat = scene.iter().filter(|d| matches!(d, Draw::World { depth: false, .. })).count();
        assert_eq!(flat, 4);
        assert_eq!(world_lines(&scene).iter().filter(|l| l.3).count(), scene.len() - 1 - 4);
        // Zeichnet das Plugin in der Welt, bleibt fürs Bild nichts.
        assert!(resolve(&scene, c.screen, None, true).is_empty());
    }

    #[test]
    fn chunk_grenzen_haengen_nicht_an_der_hoehe() {
        // Springen ändert nichts: Die Linien stehen fest in der Welt, über die ganze Höhe.
        let at = |y: f32| {
            let mut out = vec![];
            chunk_borders(&Camera { eye: [8.0, y, 8.0], ..cam(0.0, 0.0) }, 1.0, 0, &mut out);
            out
        };
        assert_eq!(at(70.0), at(71.3));
        let ys: Vec<f32> = at(70.0)
            .iter()
            .filter_map(|d| if let Draw::World { from, .. } = d { Some(from[1]) } else { None })
            .collect();
        assert!(ys.contains(&-64.0) && ys.contains(&318.0));
    }

    #[test]
    fn lange_linien_werden_am_rand_gekuerzt_statt_verworfen() {
        // Senkrechte Linie dicht vor dem Auge über die ganze Höhe: Ihre Enden liegen weit außerhalb des Bilds.
        let c = cam(0.0, 0.0);
        let mut out = vec![];
        c.screen_line([0.0, -100.0, 0.2], [0.0, 300.0, 0.2], 1.0, [1.0; 4], &mut out);
        let [Draw::Line { from, to, .. }] = out[..] else { panic!("{out:?}") };
        assert!(from.1 >= -MARGIN && to.1 <= c.screen.1 + MARGIN && (from.0 - 500.0).abs() < 0.01);
        assert_eq!(clip((-10.0, -10.0), (-5.0, -5.0), (0.0, 0.0, 10.0, 10.0)), None);
        assert_eq!(clip((-10.0, 5.0), (20.0, 5.0), (0.0, 0.0, 10.0, 10.0)), Some(((0.0, 5.0), (10.0, 5.0))));
    }

    #[test]
    fn gelesene_kamera_ersetzt_die_des_clients_nur_in_der_naehe() {
        let scene = [
            Draw::Camera { eye: [0.0, 0.0, 0.0], yaw: 0.0, pitch: 0.0, fov: 90.0 },
            Draw::World { from: [0.0, 0.0, 10.0], to: [0.0, 1.0, 10.0], width: 1.0, color: [1.0; 4], depth: true },
        ];
        let x = |live| match resolve(&scene, (1000.0, 800.0), live, false)[..] {
            [Draw::Line { from, .. }] => Some(from.0),
            _ => None,
        };
        assert!((x(None).unwrap() - 500.0).abs() < 0.01);
        // Etwas gedreht: Die Linie wandert zur Seite.
        assert!((x(Some(([0.0, 0.0, 0.5], 10.0, 0.0))).unwrap() - 500.0).abs() > 20.0);
        // Weit weg: gehört nicht zur eigenen Figur, die Kamera des Clients gilt.
        assert!((x(Some(([50.0, 0.0, 0.0], 10.0, 0.0))).unwrap() - 500.0).abs() < 0.01);
    }

    #[test]
    fn wegpunkte_nur_vor_dem_auge() {
        let marks = [
            Mark { name: "Haus".into(), at: [0.0, -1.0, 20.0], color: 0xFF0000 },
            Mark { name: "Hinten".into(), at: [0.0, -1.0, -20.0], color: 0x00FF00 },
        ];
        let mut out = vec![];
        waypoints(&cam(0.0, 0.0), &marks, 1.0, &mut out);
        let texts: Vec<&String> =
            out.iter().filter_map(|d| if let Draw::Text { text, .. } = d { Some(text) } else { None }).collect();
        assert_eq!(texts, [&"Haus (20 m)".to_string()]);
    }

    #[test]
    fn himmelsrichtungen() {
        assert_eq!(facing(0.0).0, "Süden");
        assert_eq!(facing(90.0).0, "Westen");
        assert_eq!(facing(-90.0).0, "Osten");
        assert_eq!(facing(180.0).0, "Norden");
        assert_eq!(facing(-170.0).0, "Norden");
    }
}
