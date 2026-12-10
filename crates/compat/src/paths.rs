//! Feste Wege von der Spielinstanz zu den Daten einzelner Module, je Spielversion bestimmt (Entscheidung des Nutzers,
//! 09.12.2026). Jeder Schritt liest einen Verweis an einem Abstand. Am Ende steht ein Objekt nahe bei den Daten; dort
//! suchen die Module wie bisher über Namen und Form. Bricht ein Weg, fällt nur sein Modul aus.

/// Weg zu einem Zwischenobjekt.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Path {
    pub name: &'static str,
    /// Abstände, an denen der nächste Verweis steht.
    pub steps: &'static [u64],
}

/// Bestimmt mit Minecraft 1.26.70 (Werkzeug `pfad`).
pub const PATHS: &[Path] = &[
    // Einstellungen: Die Spielinstanz hält sie als gemeinsamen Zeiger (Objekt, Verwaltungsblock). Darin stehen die
    // einzelnen Einstellungen als Felder bis über +0x1000, deshalb wird das Objekt selbst zur Wurzel (großes Fenster).
    // Frühere Wege über Umwege wechselten mit jedem Spielstart.
    Path { name: "Einstellungen", steps: &[0xeb0] },
    // Befehlsliste: einen Schritt davor.
    Path { name: "Befehle", steps: &[0x1e0, 0xd8] },
    // Verbindung zum Server: zwei Schritte davor.
    Path { name: "Server", steps: &[0x1c8, 0x88, 0x1e0] },
    // Verzeichnis der geladenen Bilder: darin die Symboltafeln der Server (`font/glyph_XX`).
    Path { name: "Schrifttafeln", steps: &[0x1b0, 0x1e8] },
];

/// Wege vom HUD-Controller aus: Die Oberfläche wird umgebaut, Wege von der Spielinstanz dorthin wechseln; vom
/// Controller aus bleibt dieser kurz.
pub const FROM_CONTROLLER: &[Path] = &[Path { name: "Oberfläche des HUD", steps: &[0x10] }];

/// Dem Weg folgen. `word` liest einen Verweis; `None`, wenn etwas unterwegs nicht lesbar ist.
pub fn follow(root: u64, path: &Path, word: &dyn Fn(u64) -> Option<u64>) -> Option<u64> {
    path.steps
        .iter()
        .try_fold(root, |at, step| word(at.checked_add(*step)?).filter(|p| *p > 0x10000 && p.is_multiple_of(8)))
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashMap;

    #[test]
    fn folgt_den_abstaenden() {
        let mem: HashMap<u64, u64> = [(0x1_0008, 0x2_0000), (0x2_0010, 0x3_0000)].into();
        let word = |at: u64| mem.get(&at).copied();
        let p = Path { name: "x", steps: &[8, 0x10] };
        assert_eq!(follow(0x1_0000, &p, &word), Some(0x3_0000));
        assert_eq!(follow(0x1_0008, &p, &word), None);
    }
}
