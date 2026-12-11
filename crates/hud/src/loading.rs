//! Ladezustand beim Betreten einer Welt: Die XP-Leiste wird zum Ladebalken der Mett-Funktionen, darüber steht links
//! (über den Herzen), woran Mett gerade ist, und rechts (über dem Hunger), was nicht geklappt hat.
use crate::appleskin::Atlas;
use crate::{Draw, Rect, SHEET_XP, rgb};
use std::sync::OnceLock;

/// Größe der XP-Leiste in Spielpixeln.
const XP: (f32, f32) = (182.0, 5.0);

/// XP-Leiste aus Minecraft Java (`assets/minecraft`): oben die leere, darunter die volle in Graustufen, damit sie sich
/// in der Mett-Farbe einfärben lässt und hell und dunkel behält.
pub fn atlas() -> Option<&'static Atlas> {
    static ATLAS: OnceLock<Option<Atlas>> = OnceLock::new();
    ATLAS
        .get_or_init(|| {
            let back = Atlas::load(include_bytes!("../../../assets/minecraft/experience_bar_background.png"))?;
            let full = Atlas::load(include_bytes!("../../../assets/minecraft/experience_bar_progress.png"))?;
            if (back.width, back.height) != (full.width, full.height) {
                return None;
            }
            let luma = |p: &[u8; 4]| (299 * p[0] as u32 + 587 * p[1] as u32 + 114 * p[2] as u32) / 1000;
            let px = full.rgba.as_chunks::<4>().0;
            let brightest = px.iter().filter(|p| p[3] > 0).map(luma).max()?.max(1);
            let mut rgba = back.rgba.clone();
            for p in px {
                let v = (luma(p) * 255 / brightest).min(255) as u8;
                rgba.extend([v, v, v, p[3]]);
            }
            Some(Atlas { width: back.width, height: back.height * 2, rgba })
        })
        .as_ref()
}

/// Was ein Zustandstext einer Funktion bedeutet.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    /// Läuft oder hat gerade nichts zu tun.
    Ready,
    /// Wird noch gesucht oder vorbereitet.
    Loading,
    /// Ausgeschaltet oder hier nicht möglich.
    Off,
    /// Hat nicht geklappt.
    Failed,
}

/// Einteilung der Zustandstexte des Clients.
pub fn class(state: &str) -> Class {
    let s = state.trim();
    if s.is_empty() || s == "aus" || s.starts_with("nur ") {
        return Class::Off;
    }
    let busy = s.starts_with("wird ") || s.contains(" wird ") || s.starts_with("wartet auf Minecraft");
    if busy || s == "nicht bereit" || s.starts_with("lädt") {
        return Class::Loading;
    }
    let ready = s.starts_with("läuft")
        || s.starts_with("bereit")
        || s.starts_with("ausgeblendet")
        || s.starts_with("gefunden")
        // Nichts zu tun, bis der Spieler etwas macht.
        || s.starts_with("wartet")
        || s.starts_with("keine Effekte")
        || s.starts_with("keine Hungerleiste");
    if ready { Class::Ready } else { Class::Failed }
}

/// Stand aller Funktionen.
#[derive(Clone, Debug, PartialEq)]
pub struct Progress {
    /// Fertig (läuft oder fehlgeschlagen) von allen, die etwas zu tun haben.
    pub done: usize,
    pub total: usize,
    /// Die erste Funktion, die noch lädt.
    pub current: Option<String>,
    /// Name und Grund je fehlgeschlagener Funktion.
    pub failed: Vec<(String, String)>,
}

impl Progress {
    pub fn finished(&self) -> bool {
        self.done >= self.total
    }

    pub fn fraction(&self) -> f32 {
        if self.total == 0 { 1.0 } else { self.done as f32 / self.total as f32 }
    }
}

pub fn progress(states: &[(&str, &str)]) -> Progress {
    let mut p = Progress { done: 0, total: 0, current: None, failed: vec![] };
    for (name, state) in states {
        match class(state) {
            Class::Off => continue,
            Class::Ready => p.done += 1,
            Class::Loading => {
                if p.current.is_none() {
                    p.current = Some((*name).to_string());
                }
            }
            Class::Failed => {
                p.done += 1;
                p.failed.push(((*name).to_string(), (*state).to_string()));
            }
        }
        p.total += 1;
    }
    p
}

/// Farben: Füllung, Hintergrund, Schrift.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Colors {
    pub fill: u32,
    pub back: u32,
    pub text: u32,
}

/// Zeichnet über die XP-Leiste. `bar` ist die Schnellleiste (182 × 22 Spielpixel), `filled` der gezeigte Anteil,
/// `alpha` die Deckkraft. `status` steht in Spielschrift rechtsbündig direkt über dem Hunger, in einer Zeile ohne
/// Umbruch wie Meldungen im Spiel (links über den Herzen liegt bei Rüstung deren Leiste). `advance` ist die Breite
/// eines Zeichens in Spielpixeln.
pub fn draw(
    bar: Rect,
    filled: f32,
    alpha: f32,
    status: &str,
    c: Colors,
    advance: &dyn Fn(char) -> f32,
    out: &mut Vec<Draw>,
) {
    if alpha <= 0.0 {
        return;
    }
    let u = bar.w / 182.0;
    // Wie in Java: XP-Leiste 5 Pixel hoch, 2 Pixel über der Schnellleiste; Herzen und Hunger 10 Pixel darüber.
    // Die Grafik ist die echte; nur die Füllung trägt die Mett-Farbe.
    let xp = Rect { x: bar.x, y: bar.y - 7.0 * u, w: bar.w, h: 5.0 * u };
    let back = Rect { x: 0.0, y: 0.0, w: XP.0, h: XP.1 };
    out.push(Draw::Icon { sheet: SHEET_XP, rect: xp, from: back, color: [1.0, 1.0, 1.0, alpha] });
    // Ganze Spielpixel, wie das Spiel füllt.
    let px = (XP.0 * filled.clamp(0.0, 1.0)).round();
    if px > 0.0 {
        let from = Rect { x: 0.0, y: XP.1, w: px, h: XP.1 };
        let rect = Rect { w: px * u, ..xp };
        out.push(Draw::Icon { sheet: SHEET_XP, rect, from, color: rgb(c.fill, alpha) });
    }
    if !status.is_empty() {
        right(bar, 0, rgb(c.text, alpha), status, advance, out);
    }
}

/// Oberkante einer Textzeile über dem Hunger; Zeile 0 sitzt direkt darüber.
fn row(bar: Rect, k: usize) -> f32 {
    let u = bar.w / 182.0;
    // Hunger beginnt 17 Pixel über der Schnellleiste; Text 8 Pixel hoch, 1 Pixel Luft, Zeilen 10 Pixel auseinander.
    bar.y - 17.0 * u - 9.0 * u - k as f32 * 10.0 * u
}

/// Rechtsbündig an der Leiste, in Spielschrift mit Schatten wie im Spiel.
fn right(bar: Rect, k: usize, color: crate::Color, text: &str, advance: &dyn Fn(char) -> f32, out: &mut Vec<Draw>) {
    let u = bar.w / 182.0;
    let w: f32 = text.chars().map(advance).sum::<f32>() * u;
    let (x, y) = (bar.x + bar.w - w, row(bar, k));
    let shadow = [color[0] * 0.25, color[1] * 0.25, color[2] * 0.25, color[3]];
    out.push(Draw::Game { x: x + u, y: y + u, unit: u, color: shadow, text: text.to_string() });
    out.push(Draw::Game { x, y, unit: u, color, text: text.to_string() });
}

/// Fehlermeldungen in Rot über dem Hunger, ab Zeile `from` nach oben; sie bleiben länger stehen als der Balken.
pub fn draw_failed(
    bar: Rect,
    failed: &[String],
    from: usize,
    alpha: f32,
    advance: &dyn Fn(char) -> f32,
    out: &mut Vec<Draw>,
) {
    if alpha <= 0.0 {
        return;
    }
    for (k, f) in failed.iter().take(3).enumerate() {
        right(bar, from + k, rgb(0xFF5555, alpha), f, advance, out);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zustaende_werden_richtig_eingeteilt() {
        assert_eq!(class("läuft"), Class::Ready);
        assert_eq!(class("läuft, ausgeblendet"), Class::Ready);
        assert_eq!(class("wird in der Welt gesucht"), Class::Loading);
        assert_eq!(class("wartet auf Minecraft"), Class::Loading);
        assert_eq!(class("Minecraft wird ausgewertet"), Class::Loading);
        assert_eq!(class("wartet auf offenen Chat"), Class::Ready);
        assert_eq!(class("aus"), Class::Off);
        assert_eq!(class("nur beim Start über den Mett Launcher"), Class::Off);
        assert_eq!(class("Einstellungen nicht eindeutig gefunden"), Class::Failed);
        assert_eq!(class("passt nicht zu dieser Spielversion"), Class::Failed);
    }

    #[test]
    fn fortschritt_zaehlt_fehler_als_fertig() {
        let p =
            progress(&[("Zoom", "läuft"), ("Chat", "wird gesucht"), ("Fullbright", "nicht gefunden"), ("X", "aus")]);
        assert_eq!((p.done, p.total), (2, 3));
        assert_eq!(p.current.as_deref(), Some("Chat"));
        assert_eq!(p.failed, vec![("Fullbright".to_string(), "nicht gefunden".to_string())]);
        assert!(!p.finished());
    }

    #[test]
    fn balken_liegt_auf_der_xp_leiste() {
        let bar = Rect { x: 100.0, y: 500.0, w: 364.0, h: 44.0 };
        let mut out = vec![];
        let c = Colors { fill: 0xFF8800, back: 0x101010, text: 0xFFFFFF };
        draw(bar, 0.5, 1.0, "Lädt", c, &|_| 6.0, &mut out);
        draw_failed(bar, &["Zoom: nicht gefunden".into()], 1, 1.0, &|_| 6.0, &mut out);
        let Draw::Icon { rect, from, .. } = &out[1] else { panic!() };
        assert_eq!((rect.x, rect.y, rect.w, rect.h), (100.0, 486.0, 182.0, 10.0));
        assert_eq!((from.y, from.w), (5.0, 91.0));
        // Leer, Füllung, Status und Fehler je mit Schatten.
        assert_eq!(out.len(), 6);
        // Status rechtsbündig direkt über dem Hunger, Fehler eine Zeile darüber.
        let (Draw::Game { x, y: status, text, .. }, Draw::Game { y: failed, .. }) = (&out[3], &out[5]) else {
            panic!()
        };
        assert_eq!(*x + text.chars().count() as f32 * 6.0 * 2.0, 464.0);
        assert_eq!((*status, *failed), (500.0 - 26.0 * 2.0, 500.0 - 36.0 * 2.0));
        // Die Grafik ist eingebettet und hat beide Hälften.
        let a = atlas().unwrap();
        assert_eq!((a.width, a.height), (182, 10));
    }
}
