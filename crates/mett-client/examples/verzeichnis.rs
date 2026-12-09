//! Nur lesen, für die Entwicklung: Wie hängt der Speicher der eigenen Figur mit seinem Verzeichnis zusammen? Sucht
//! (nur hier im Werkzeug) den Eintrag (Kennung, Speicher) im ganzen Speicher und dann Verweise vom Speicher dorthin.
use gamemem::{Reader, rotation};

fn word(r: &Reader, at: u64) -> u64 {
    let mut b = [0u8; 8];
    r.read(at as usize, &mut b).map_or(0, |_| u64::from_le_bytes(b))
}

fn main() {
    let store: u64 = u64::from_str_radix(&std::env::args().nth(1).expect("Speicher hex"), 16).expect("hex");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, bytes) = gamemem::image(pid).expect("Abbild");
    let hash = "LocalPlayerComponent".bytes().fold(0x811C_9DC5u32, |h, c| (h ^ c as u32).wrapping_mul(0x0100_0193));
    let _ = rotation::info_of(base, &bytes, "LocalPlayerComponent");
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let mut nodes = vec![];
    for (at, size) in r.writable_regions() {
        let mut buf = vec![0u8; size];
        if r.read(at, &mut buf).is_err() {
            continue;
        }
        for (k, w) in buf.as_chunks::<8>().0.windows(2).enumerate() {
            if u64::from_le_bytes(w[0]) as u32 == hash && u64::from_le_bytes(w[1]) == store {
                nodes.push((at + k * 8) as u64);
            }
        }
    }
    println!("Einträge mit (Kennung, Speicher): {nodes:x?}");
    // Verweise vom Speicher aus, bis zu zwei Schritte weit, die in die Nähe eines Eintrags zeigen.
    for (o, q) in (0..0x400u64).step_by(8).map(|o| (o, word(&r, store + o))) {
        for n in &nodes {
            if q <= *n && n - q < 0x100000 {
                println!("  Speicher+{o:x} = {q:x}, Eintrag {:x} dahinter", n - q);
            }
        }
        for (o2, q2) in (0..0x200u64).step_by(8).map(|o2| (o2, word(&r, q + o2))) {
            for n in &nodes {
                if q2 <= *n && n - q2 < 0x100000 && q2 > 0x10000 {
                    println!("  Speicher+{o:x} -> {q:x} +{o2:x} = {q2:x}, Eintrag {:x} dahinter", n - q2);
                }
            }
        }
    }
}
