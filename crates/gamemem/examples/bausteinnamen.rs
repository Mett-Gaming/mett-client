//! Nur für die Entwicklung: Namen im Programm, die ein Wort enthalten. Aufruf: bausteinnamen <Wort>
fn main() {
    let word = std::env::args().nth(1).expect("Wort");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (_, bytes) = gamemem::image(pid).expect("Abbild");
    let mut seen = std::collections::BTreeSet::new();
    for (i, _) in bytes.windows(word.len()).enumerate().filter(|(_, w)| *w == word.as_bytes()) {
        let s = bytes[..i]
            .iter()
            .rposition(|c| !(c.is_ascii_alphanumeric() || *c == b':' || *c == b'_'))
            .map_or(0, |p| p + 1);
        let e =
            i + bytes[i..].iter().position(|c| !(c.is_ascii_alphanumeric() || *c == b':' || *c == b'_')).unwrap_or(0);
        seen.insert(String::from_utf8_lossy(&bytes[s..e]).to_string());
    }
    seen.iter().filter(|s| s.len() < 80).for_each(|s| println!("{s}"));
}
