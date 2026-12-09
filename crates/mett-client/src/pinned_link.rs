//! Angepinnte Server: findet im Hauptmenü den Platz, den das Mett-Pack über „Spielen“ freihält. Das Pack zieht unten
//! an den Platz eine dünne Linie in der Farbe des Mett-Knopfs im Pausenmenü; die wird im Bild gesucht, ohne Spieldaten. Die Knöpfe zeichnet
//! Mett selbst darüber, so gilt jede Änderung sofort.
use windows::Win32::Foundation::RECT;
use windows::Win32::Graphics::Gdi::*;

/// Die Farbe des Mett-Knopfs im Pausenmenü (`mett_hover.png`); ein eigenes Bild dafür zeigte das Spiel nicht an.
pub const COLOR: [u8; 3] = crate::marker::COLOR;
/// Breite des Platzes in Einheiten der Oberfläche, wie im Pack.
pub const WIDTH: f32 = 150.0;
/// Höhe des Platzes und der Linie an seinem unteren Rand, wie im Pack.
pub const HEIGHT: f32 = 64.0;
const LINE: f32 = 2.0;
/// Eine Zeile je Server.
pub const ROW: f32 = 32.0;
const TOP: f32 = 2.0;
/// Kürzere Läufe sind Zufall im Bild dahinter.
const LEAST_RUN: usize = 100;

/// Die Linie unten am Platz: links, oben, Breite, in Bildpunkten des Fensters.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Line {
    pub x: f32,
    pub y: f32,
    pub w: f32,
}

/// Fensterinhalt lesen und die Linie suchen. `area`: Innenfläche des Spielfensters auf dem Bildschirm.
pub fn find(area: RECT) -> Option<Line> {
    let (w, h) = (area.right - area.left, area.bottom - area.top);
    if w <= 0 || h <= 0 {
        return None;
    }
    let px = capture(area.left, area.top, w, h)?;
    find_in(&px, w as usize, h as usize, COLOR)
}

/// Vier Byte je Punkt (Blau, Grün, Rot, -), Zeilen von unten nach oben wie bei GDI.
fn find_in(px: &[u8], w: usize, h: usize, c: [u8; 3]) -> Option<Line> {
    let near = |p: &[u8]| p[2].abs_diff(c[0]) <= 3 && p[1].abs_diff(c[1]) <= 3 && p[0].abs_diff(c[2]) <= 3;
    let mut found: Vec<(usize, usize, usize)> = vec![];
    // Von oben: die erste Zeile der Linie.
    for y in 0..h {
        let row = &px[(h - 1 - y) * w * 4..(h - y) * w * 4];
        let (mut start, mut best) = (None, (0, 0));
        for x in 0..=w {
            let hit = x < w && near(&row[x * 4..x * 4 + 4]);
            match (hit, start) {
                (true, None) => start = Some(x),
                (false, Some(s)) => {
                    if x - s > best.1 - best.0 {
                        best = (s, x);
                    }
                    start = None;
                }
                _ => {}
            }
        }
        if best.1 - best.0 >= LEAST_RUN {
            found.push((y, best.0, best.1 - best.0));
        }
    }
    let (y, x, len) = *found.first()?;
    // Alle Treffer müssen zu dieser einen, dünnen Linie gehören.
    let thin = found.iter().all(|f| f.0 < y + 12 && f.1.abs_diff(x) <= 2 && f.2.abs_diff(len) <= 4);
    thin.then_some(Line { x: x as f32, y: y as f32, w: len as f32 })
}

fn capture(left: i32, top: i32, w: i32, h: i32) -> Option<Vec<u8>> {
    unsafe {
        let screen = GetDC(None);
        let mem = CreateCompatibleDC(Some(screen));
        let bmp = CreateCompatibleBitmap(screen, w, h);
        let old = SelectObject(mem, bmp.into());
        let copied = BitBlt(mem, 0, 0, w, h, Some(screen), left, top, SRCCOPY).is_ok();
        SelectObject(mem, old);
        let mut info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: w,
                biHeight: h,
                biPlanes: 1,
                biBitCount: 32,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut px = vec![0u8; (w * h * 4) as usize];
        let rows = GetDIBits(mem, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut info, DIB_RGB_COLORS);
        let _ = DeleteObject(bmp.into());
        let _ = DeleteDC(mem);
        ReleaseDC(None, screen);
        (copied && rows == h).then_some(px)
    }
}

/// Knöpfe in Bildpunkten des Spielbilds; `scale`: Bildpunkte des Bilds je Bildpunkt des Fensters. Sie rücken nach
/// unten an „Spielen“; ist nur einer angepinnt, bleibt oben Platz, wie über dem Knopf ohnehin.
pub fn rows(line: Line, scale: (f32, f32), count: usize) -> Vec<hud::Rect> {
    let u = line.w / WIDTH;
    let n = count.min(2);
    (0..n)
        .map(|i| hud::Rect {
            x: line.x * scale.0,
            y: (line.y + (TOP + (2 - n + i) as f32 * ROW - (HEIGHT - LINE)) * u) * scale.1,
            w: line.w * scale.0,
            h: (ROW - 4.0) * u * scale.1,
        })
        .collect()
}

/// Link, mit dem Minecraft dem Server beitritt. Mit Schrägstrich vor dem „?“ reagiert 1.26.70 nicht.
pub fn url(host: &str, port: u16) -> String {
    format!("minecraft://connect?serverUrl={host}&serverPort={port}")
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Bild 400 × 100, Linie ab (50, 20), 300 breit, 2 hoch.
    fn picture(line: bool, noise: bool) -> Vec<u8> {
        let (w, h) = (400usize, 100usize);
        let mut px = vec![30u8; w * h * 4];
        let mut put = |x: usize, y: usize, c: [u8; 3]| {
            let at = ((h - 1 - y) * w + x) * 4;
            px[at..at + 3].copy_from_slice(&[c[2], c[1], c[0]]);
        };
        if line {
            for y in 20..22 {
                (50..350).for_each(|x| put(x, y, COLOR));
            }
        }
        if noise {
            // Kurze Flecken gleicher Farbe im Bild dahinter.
            (10..40).for_each(|x| put(x, 70, COLOR));
        }
        px
    }

    #[test]
    fn findet_die_linie() {
        let found = Line { x: 50.0, y: 20.0, w: 300.0 };
        assert_eq!(find_in(&picture(true, true), 400, 100, COLOR), Some(found));
        assert_eq!(find_in(&picture(false, true), 400, 100, COLOR), None);
        assert_eq!(find_in(&picture(true, true), 400, 100, [139, 61, 110]), None);
    }

    #[test]
    fn knoepfe_folgen_der_linie() {
        // 300 Bildpunkte für 150 Einheiten: zweifach. Bild doppelt so groß wie das Fenster.
        // Platz oben bei 74, die Linie 62 Einheiten (124 Bildpunkte) tiefer.
        let r = rows(Line { x: 50.0, y: 74.0 + 124.0, w: 300.0 }, (2.0, 2.0), 2);
        assert_eq!(r[0], hud::Rect { x: 100.0, y: (74.0 + 4.0) * 2.0, w: 600.0, h: 112.0 });
        assert_eq!(r[1].y, r[0].y + 128.0);
        assert_eq!(rows(Line { x: 0.0, y: 0.0, w: 150.0 }, (1.0, 1.0), 5).len(), 2);
        // Einer allein steht unten, direkt über „Spielen“.
        assert_eq!(rows(Line { x: 50.0, y: 74.0 + 124.0, w: 300.0 }, (2.0, 2.0), 1), vec![r[1]]);
    }

    #[test]
    fn link_zum_beitreten() {
        assert_eq!(url("play.lbsg.net", 19132), "minecraft://connect?serverUrl=play.lbsg.net&serverPort=19132");
    }
}
