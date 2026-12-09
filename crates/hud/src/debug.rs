//! F3-Menü wie in der Java Edition: Zeilen links und rechts oben, jede auf grauem Grund, in Minecraft-Schrift.
use crate::{Draw, Rect, rgb};

/// Zeilenhöhe in Java-Pixeln.
const LINE: f32 = 9.0;
const PAD: f32 = 2.0;

/// `advance`: Breite eines Zeichens in Java-Pixeln. Leere Zeilen lassen eine Lücke.
pub fn draw(
    screen: (f32, f32),
    unit: f32,
    left: &[String],
    right: &[String],
    advance: &dyn Fn(char) -> f32,
    out: &mut Vec<Draw>,
) {
    for (side, lines) in [(false, left), (true, right)] {
        for (i, text) in lines.iter().enumerate() {
            if text.is_empty() {
                continue;
            }
            let w: f32 = text.chars().map(advance).sum::<f32>() + 1.0;
            let y = (PAD + i as f32 * LINE) * unit;
            let x = if side { screen.0 - (w + PAD) * unit } else { PAD * unit };
            let rect = Rect { x: x - unit, y: y - unit, w: (w + 1.0) * unit, h: LINE * unit };
            out.push(Draw::Box { rect, radius: 0.0, color: rgb(0x505050, 0.56) });
            out.push(Draw::Game { x, y, unit, color: rgb(0xE0E0E0, 1.0), text: text.clone() });
        }
    }
}

/// Zahl mit fester Stellenzahl, ohne „-0“.
pub fn fixed(v: f32, places: usize) -> String {
    let t = format!("{v:.places$}");
    if t.trim_start_matches('-').chars().all(|c| c == '0' || c == '.') { t.trim_start_matches('-').into() } else { t }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zeilen_links_und_rechts() {
        let mut out = vec![];
        let left = ["XYZ".to_string(), String::new(), "Block".to_string()];
        draw((800.0, 600.0), 2.0, &left, &["CPU".to_string()], &|_| 6.0, &mut out);
        let texts: Vec<(f32, f32)> =
            out.iter().filter_map(|d| if let Draw::Game { x, y, .. } = d { Some((*x, *y)) } else { None }).collect();
        // Die leere Zeile bleibt frei, rechts endet der Text am Rand.
        assert_eq!(texts[0], (4.0, 4.0));
        assert_eq!(texts[1], (4.0, 40.0));
        assert!((texts[2].0 - (800.0 - (19.0 + 2.0) * 2.0)).abs() < 0.01);
    }

    #[test]
    fn zahlen_ohne_minus_null() {
        assert_eq!(fixed(-0.0001, 3), "0.000");
        assert_eq!(fixed(-1.5, 1), "-1.5");
        assert_eq!(fixed(12.25, 1), "12.2");
    }
}
