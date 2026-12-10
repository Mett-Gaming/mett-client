//! Nur für die Entwicklung: Fundstellen eines Texts im Programm mit Umfeld. Aufruf: umfeld <Text>
fn main() {
    let word = std::env::args().nth(1).expect("Text");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    for (i, _) in b.windows(word.len()).enumerate().filter(|(_, w)| *w == word.as_bytes()).take(6) {
        let s = i.saturating_sub(24);
        let t: String = b[s..i + word.len() + 24]
            .iter()
            .map(|c| if c.is_ascii_graphic() || *c == b' ' { *c as char } else { '.' })
            .collect();
        println!("{:x}: {t}", base + i as u64);
    }
}
