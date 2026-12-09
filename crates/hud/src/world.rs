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

    fn line(&self, a: Vec3, b: Vec3, width: f32, color: [f32; 4], out: &mut Vec<Draw>) {
        if let Some((from, to)) = self.segment(a, b) {
            // Weit außerhalb nicht zeichnen; Direct2D mag riesige Zahlen nicht.
            let far = |p: (f32, f32)| p.0.abs() > 1e5 || p.1.abs() > 1e5;
            if !far(from) && !far(to) {
                out.push(Draw::Line { from, to, width, color });
            }
        }
    }
}

/// Chunk, in dem ein Punkt liegt.
pub fn chunk_of(x: f32, z: f32) -> (i32, i32) {
    ((x.floor() as i32).div_euclid(16), (z.floor() as i32).div_euclid(16))
}

/// Grenzen des eigenen Chunks: senkrechte Linien alle vier Blöcke, waagrechte Ringe alle vier Blöcke rund ums Auge.
pub fn chunk_borders(cam: &Camera, unit: f32, out: &mut Vec<Draw>) {
    let (cx, cz) = chunk_of(cam.eye[0], cam.eye[2]);
    let (x0, z0) = ((cx * 16) as f32, (cz * 16) as f32);
    let (x1, z1) = (x0 + 16.0, z0 + 16.0);
    // Nur um die Füße herum: Ringe unter dem Boden schienen durch, weil es keine Tiefe gibt.
    let feet = cam.eye[1] - EYE;
    let low = (feet / 2.0).floor() * 2.0;
    let (low, high) = (low.max(-64.0), (low + 16.0).min(320.0));
    let edge = rgb(0xF0D040, 0.9);
    let corner = rgb(0x4080FF, 1.0);
    let w = unit.max(1.0);
    for i in 0..=4 {
        let o = i as f32 * 4.0;
        let (c, width) = if i == 0 || i == 4 { (corner, 2.0 * w) } else { (edge, w) };
        for (x, z) in [(x0 + o, z0), (x0 + o, z1), (x0, z0 + o), (x1, z0 + o)] {
            cam.line([x, low, z], [x, high, z], width, c, out);
        }
    }
    let mut y = low;
    while y <= high {
        for (a, b) in [([x0, z0], [x1, z0]), ([x1, z0], [x1, z1]), ([x1, z1], [x0, z1]), ([x0, z1], [x0, z0])] {
            cam.line([a[0], y, a[1]], [b[0], y, b[1]], w, edge, out);
        }
        y += 2.0;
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
        chunk_borders(&Camera { eye: [8.0, 70.0, 8.0], ..cam(0.0, 0.0) }, 1.0, &mut out);
        assert!(out.len() > 20 && out.iter().all(|d| matches!(d, Draw::Line { .. })));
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
