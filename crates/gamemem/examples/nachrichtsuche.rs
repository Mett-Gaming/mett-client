//! Nur für die Entwicklung: Wo stehen Texte mit dem eigenen Testwort als C++-Text, und was liegt um diese Texte?
//! Gibt nur Adressen, Längen und Abstände aus, keine Texte. Aufruf: nachrichtsuche <Testwort>
use std::collections::HashMap;

fn main() {
    let word = std::env::args().nth(1).expect("Testwort");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = gamemem::Reader::open_for_scan(pid).expect("Lesen");
    gamemem::roots::for_tools();
    // Anfang jedes Texts, der das Wort enthält, mit seiner Länge.
    let starts: HashMap<u64, u64> = r
        .scan(&|at, b| {
            let mut out = vec![];
            for (i, _) in b.windows(word.len()).enumerate().filter(|(_, w)| *w == word.as_bytes()) {
                let s = b[..i].iter().rposition(|c| *c == 0).map_or(0, |p| p + 1);
                let e = i + b[i..].iter().position(|c| *c == 0).unwrap_or(0);
                if e > s {
                    out.push(((at + s) as u64, (e - s) as u64));
                }
            }
            out
        })
        .into_iter()
        .collect();
    println!("{} Texte", starts.len());
    let mut by: std::collections::BTreeMap<u64, usize> = Default::default();
    starts.values().for_each(|l| *by.entry(*l).or_default() += 1);
    println!("Längen {by:?}");
    if std::env::args().nth(2).is_some() {
        let odd: Vec<String> = starts.iter().filter(|s| *s.1 != 37).map(|s| format!("{:x}:{}", s.0, s.1)).collect();
        println!("{}", odd.join(" "));
        return;
    }
    // Verweise mit passender Länge dahinter: C++-Texte.
    let sites = r.scan(&|at, b| {
        let w = b.as_chunks::<8>().0;
        let mut out = vec![];
        for i in 0..w.len().saturating_sub(4) {
            let v = u64::from_le_bytes(w[i]);
            if let Some(len) = starts.get(&v) {
                let (l, c) = (u64::from_le_bytes(w[i + 2]), u64::from_le_bytes(w[i + 3]));
                if l == *len && c >= l {
                    out.push(((at + i * 8) as u64, l));
                }
            }
        }
        out
    });
    println!("{} Texte mit Verweis", sites.len());
    for (s, l) in &sites {
        // Weitere C++-Texte in der Nähe: Abstände relativ zu diesem.
        let mut b = vec![0u8; 0x300];
        if r.read(*s as usize - 0x180, &mut b).is_err() {
            continue;
        }
        let w = b.as_chunks::<8>().0;
        let mut near = vec![];
        for i in 0..w.len() - 4 {
            let (l2, c2) = (u64::from_le_bytes(w[i + 2]), u64::from_le_bytes(w[i + 3]));
            let p = u64::from_le_bytes(w[i]);
            let small = c2 == 15 && l2 <= 15;
            let heap = c2 > 15 && c2 < 0x10000 && l2 <= c2 && p > 0x10000;
            if (small || heap) && l2 > 0 {
                near.push(format!("{:+x}:{l2}", i as i64 * 8 - 0x180));
            }
        }
        let before: Vec<String> = (1..=4).map(|k| format!("{:x}", u64::from_le_bytes(w[0x30 - k]))).collect();
        let ui = (0x28..0x30).any(|i| {
            u64::from_le_bytes(w[i]) & 0xffff_ffff == 0x3f80_0000 || u64::from_le_bytes(w[i]) >> 32 == 0x3f80_0000
        });
        if !ui {
            println!("{s:x} Länge {l}; davor {}; Texte daneben {}", before.join(" "), near.join(" "));
        }
    }
}
