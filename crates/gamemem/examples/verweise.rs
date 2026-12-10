//! Nur lesen, für die Entwicklung: Stellen im ganzen beschreibbaren Speicher, die auf eine der Adressen zeigen.
//! Aufruf: verweise <Adresse hex>...
fn main() {
    let targets: Vec<u64> = std::env::args().skip(1).map(|s| u64::from_str_radix(&s, 16).expect("hex")).collect();
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    gamemem::roots::for_tools();
    let r = gamemem::Reader::open_for_scan(pid).expect("Lesen");
    let hits = r.scan(&|at, b| {
        let mut out = vec![];
        for (i, w) in b.as_chunks::<8>().0.iter().enumerate() {
            let v = u64::from_le_bytes(*w);
            if targets.contains(&v) {
                out.push(((at + i * 8) as u64, v));
            }
        }
        out
    });
    for (at, v) in hits {
        println!("{at:x} -> {v:x}");
    }
}
