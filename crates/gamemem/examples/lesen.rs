//! Nur für die Entwicklung: Wörter an Adressen ausgeben. Aufruf: lesen <Länge hex> <Adresse hex>...
fn main() {
    let mut a = std::env::args().skip(1).map(|s| u64::from_str_radix(&s, 16).expect("hex"));
    let len = a.next().expect("Länge") as usize;
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = gamemem::Reader::open_for_scan(pid).expect("Lesen");
    for at in a {
        let mut b = vec![0u8; len];
        if r.read(at as usize, &mut b).is_err() {
            println!("{at:x}: nicht lesbar");
            continue;
        }
        println!("{at:x}:");
        for (i, w) in b.as_chunks::<8>().0.iter().enumerate() {
            let text: String = w.iter().map(|c| if c.is_ascii_graphic() { *c as char } else { '.' }).collect();
            println!("  +{:03x} {:016x} {text}", i * 8, u64::from_le_bytes(*w));
        }
    }
}
