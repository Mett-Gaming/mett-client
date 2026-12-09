//! Nur lesen, für die Entwicklung: Wörter ab einer Adresse.
//! Aufruf: worte <Adresse hex> <Anzahl>
fn main() {
    let mut a = std::env::args().skip(1);
    let at = u64::from_str_radix(&a.next().expect("Adresse"), 16).expect("hex");
    let n: u64 = a.next().and_then(|s| s.parse().ok()).unwrap_or(16);
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = gamemem::Reader::open(pid).expect("Lesen");
    for k in 0..n {
        let mut b = [0u8; 8];
        let v = r.read((at + k * 8) as usize, &mut b).map(|_| u64::from_le_bytes(b)).unwrap_or(0);
        println!("+{:03x}: {v:x}", k * 8);
    }
}
