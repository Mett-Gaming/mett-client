//! Nur lesen, für die Entwicklung: Wo steht ein Verweis auf diese Adressen (oder knapp davor)? Durchsucht nur hier den
//! ganzen Speicher.
//! Aufruf: zeiger <Abstand bis hex> <Adresse hex>...
fn main() {
    let mut a = std::env::args().skip(1).map(|s| u64::from_str_radix(&s, 16).expect("hex"));
    let reach = a.next().expect("Abstand");
    let targets: Vec<u64> = a.collect();
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = gamemem::Reader::open_for_scan(pid).expect("Lesen");
    for (at, size) in r.writable_regions() {
        let mut buf = vec![0u8; size];
        if r.read(at, &mut buf).is_err() {
            continue;
        }
        for (k, w) in buf.as_chunks::<8>().0.iter().enumerate() {
            let v = u64::from_le_bytes(*w);
            for t in &targets {
                if *t >= v && t - v <= reach {
                    println!("{:x} -> {v:x} (Ziel {t:x} +{:x})", at + k * 8, t - v);
                }
            }
        }
    }
}
