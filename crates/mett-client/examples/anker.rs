//! Nur lesen, für die Entwicklung: Welche Tabellen des HUD-Controllers haben Fangstellen, und welche benutzt das Spiel
//! gerade? Für das Zweite wird einmal der Speicher durchsucht, nur hier im Werkzeug.
use compat::image::Image;
use gamemem::{Reader, model};
use std::collections::HashMap;

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, bytes) = gamemem::image(pid).expect("Abbild");
    let i = Image::new(base, &bytes).expect("Abbild");
    let tables: Vec<u64> =
        compat::hud_model::tables(&i).expect("Tabellen").into_iter().map(|t| base + t as u64).collect();
    let offset = compat::chat_send::find(&i).expect("Senden").model_offset as u64;
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let image = base..base + bytes.len() as u64;
    let word = |at: u64| {
        let mut b = [0u8; 8];
        r.read(at as usize, &mut b).ok().map(|_| u64::from_le_bytes(b))
    };
    let mut hooked: HashMap<u64, usize> = HashMap::new();
    for t in &tables {
        let n =
            (0..256u64).filter_map(|k| word(t + k * 8)).take_while(|v| *v != 0).filter(|v| !image.contains(v)).count();
        hooked.insert(*t, n);
    }
    // Lebende Objekte mit gültigem Modell.
    let mut live: HashMap<u64, usize> = HashMap::new();
    for (start, size) in r.writable_regions() {
        let mut buf = vec![0u8; size];
        if r.read(start, &mut buf).is_err() {
            continue;
        }
        for (k, w) in buf.as_chunks::<8>().0.iter().enumerate() {
            let v = u64::from_le_bytes(*w);
            if tables.contains(&v)
                && let Some(m) = word((start + k * 8) as u64 + offset)
                && model::valid(&r, m, &image)
            {
                *live.entry(v).or_default() += 1;
            }
        }
    }
    for t in &tables {
        if hooked[t] > 0 || live.contains_key(t) {
            println!(
                "+{:x}: Fangstellen {}, lebende Objekte {}",
                t - base,
                hooked[t],
                live.get(t).copied().unwrap_or(0)
            );
        }
    }
}
