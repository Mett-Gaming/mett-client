//! Nur für die Entwicklung: Elemente unter Minecrafts Chat-Anzeige, mit den Längen der Texte in ihnen und ihren Bausteinen.
//! Texte selbst nur, wenn sie das eigene Testwort enthalten. Aufruf: chatbaum [Testwort]
use gamemem::{Reader, uitree};

fn strings(r: &Reader, at: u64, span: usize, word: &str) -> Vec<String> {
    let mut b = vec![0u8; span];
    if r.read(at as usize, &mut b).is_err() {
        return vec![];
    }
    let w = b.as_chunks::<8>().0;
    let mut out = vec![];
    for i in 0..w.len().saturating_sub(3) {
        let (p, len, cap) = (u64::from_le_bytes(w[i]), u64::from_le_bytes(w[i + 2]), u64::from_le_bytes(w[i + 3]));
        if len == 0 || len > 4096 || cap < len || (cap == 15) != (len <= 15) {
            continue;
        }
        let mut t = vec![0u8; len as usize];
        let ok = if cap == 15 {
            t.copy_from_slice(&b[i * 8..i * 8 + len as usize]);
            true
        } else {
            p > 0x10000 && r.read(p as usize, &mut t).is_ok()
        };
        if ok && std::str::from_utf8(&t).is_ok() {
            let mine = !word.is_empty() && t.windows(word.len()).any(|x| x == word.as_bytes());
            out.push(format!("+{:x}:{len}{}", i * 8, if mine { "*" } else { "" }));
        }
    }
    out
}

fn main() {
    let word = std::env::args().nth(1).unwrap_or_default();
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = Reader::open_for_scan(pid).expect("Lesen");
    gamemem::roots::for_tools();
    let range = gamemem::image_range(pid).expect("Abbild");
    let l = uitree::layout(&r, &range).unwrap_or_else(|| panic!("Aufbau: {}", uitree::report()));
    let p = uitree::panel(&r, &l).expect("chat_panel");
    println!("Aufbau {l:x?}");
    // Warten, bis eine Zeile zu sehen ist (höchstens 3 Minuten).
    let mut nodes = uitree::subtree(&r, &l, p.at, 400);
    for _ in 0..360 {
        if nodes.len() > 2 {
            break;
        }
        std::thread::sleep(std::time::Duration::from_millis(500));
        nodes = uitree::subtree(&r, &l, p.at, 400);
    }
    for n in nodes {
        let parts: Vec<String> =
            n.parts.iter().map(|q| format!("[{}]", strings(&r, *q, 0x200, &word).join(" "))).collect();
        println!(
            "{}{} {:x} Texte {} Bausteine {}",
            "  ".repeat(n.depth as usize),
            n.name,
            n.at,
            strings(&r, n.at, 0x400, &word).join(" "),
            parts.join("")
        );
    }
}
