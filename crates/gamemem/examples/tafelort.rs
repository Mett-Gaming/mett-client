//! Nur für die Entwicklung: Wo stehen die Einträge der Symboltafeln (`font/glyph_XX`) mit gültigem Bild? Nur Adressen.
fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = gamemem::Reader::open_for_scan(pid).expect("Lesen");
    gamemem::roots::for_tools();
    let hits = r.scan(&|at, b| {
        (0..b.len().saturating_sub(31))
            .step_by(8)
            .filter(|o| b[*o..].starts_with(b"font/glyph_") && b[o + 16] == 13 && b[o + 24] == 15)
            .map(|o| ((at + o) as u64, String::from_utf8_lossy(&b[o + 11..o + 13]).into_owned()))
            .collect()
    });
    let word = |at: u64| {
        let mut b = [0u8; 8];
        r.read(at as usize, &mut b).ok().map(|_| u64::from_le_bytes(b))
    };
    for (at, id) in hits {
        let Some(img) = word(at + 0x30).filter(|o| *o > 0x10000) else { continue };
        let mut b = [0u8; 0x28];
        if r.read(img as usize, &mut b).is_err() {
            continue;
        }
        let s = |o: usize| u32::from_le_bytes(b[o..o + 4].try_into().unwrap());
        if s(0x18) == s(0x1c) && s(0x18) >= 16 && s(0x20) == 28 {
            println!("{at:x} {id} Bild {img:x} Kante {}", s(0x18));
        }
    }
}
