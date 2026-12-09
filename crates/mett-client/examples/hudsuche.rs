//! Nur lesen: Welche lebenden Objekte tragen bei `model_offset` ein gültiges Chat-Modell, und welche Tabellen
//! setzt der Code rund um die Knöpfe des HUD? Hilft, den Einstieg für die Chat-Eingabe nach einem Update zu finden.
use compat::image::{Image, name_id};
use gamemem::{Reader, model};
use std::collections::{BTreeMap, HashSet};

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, bytes) = gamemem::image(pid).expect("Abbild");
    let i = Image::new(base, &bytes).expect("Abbild");
    let send = compat::chat_send::find(&i).expect("Senden");
    let offset = send.model_offset;
    println!("Senden {:x}, Modell bei +{offset:x}", send.chat);
    let image = base..base + bytes.len() as u64;
    let rdata = (base + i.rdata.start as u64)..(base + i.rdata.end as u64);
    let r = Reader::open_for_scan(pid).expect("Lesen");

    // Teil A: lebende Objekte mit Tabelle vorn und gültigem Modell bei +offset.
    // Hier im Werkzeug ausnahmsweise durch den ganzen Speicher.
    let mut found: Vec<(u64, u64, u64)> = vec![];
    for (at, size) in r.writable_regions() {
        let mut buf = vec![0u8; size];
        if r.read(at, &mut buf).is_err() {
            continue;
        }
        let words = buf.as_chunks::<8>().0;
        for (k, w) in words.iter().enumerate() {
            let t = u64::from_le_bytes(*w);
            if !rdata.contains(&t) || t % 8 != 0 {
                continue;
            }
            let Some(m) = words.get(k + offset / 8).map(|w| u64::from_le_bytes(*w)) else { continue };
            if m > 0x10000 && m % 8 == 0 && model::valid(&r, m, &image) {
                found.push(((at + k * 8) as u64, t, m));
            }
        }
    }
    let mut by: BTreeMap<u64, Vec<(u64, u64)>> = BTreeMap::new();
    found.iter().for_each(|(o, t, m)| by.entry(*t).or_default().push((*o, *m)));
    println!("Teil A: {} Objekte, {} Tabellen", found.len(), by.len());
    for (t, v) in &by {
        let models: HashSet<u64> = v.iter().map(|x| x.1).collect();
        println!("  Tabelle +{:x}: {} Objekte, {} Modelle {:x?}", t - base, v.len(), models.len(), models);
    }

    let w = |at: u64| {
        let mut b = [0u8; 8];
        r.read(at as usize, &mut b).ok().map(|_| u64::from_le_bytes(b))
    };
    let models: std::collections::BTreeSet<u64> = found.iter().map(|f| f.2).collect();
    for m in models {
        let n = found.iter().filter(|f| f.2 == m).count();
        println!(
            "  Modell {m:x}: Tabelle +{:x?}, +58 {:x?}, {n} Objekte",
            w(m).map(|t| t.wrapping_sub(base)),
            w(m + 0x58)
        );
    }
    if let Some(ts) = compat::hud_model::tables(&i) {
        let ts: HashSet<u64> = ts.into_iter().map(|t| base + t as u64).collect();
        println!("Einstieg: {} Tabellen -> {:x?}", ts.len(), model::find(&r, &ts, offset, &image));
    }
    // Teil B: Funktionen, die HUD-Knöpfe anmelden, ihre Aufrufer und die Tabellen, die sie setzen.
    let live: HashSet<usize> = by.keys().map(|t| (t - base) as usize).collect();
    for name in ["button.chat", "button.open_main_menu", "button.hotbar_inventory_button", "button.emote"] {
        let mut pattern = vec![0xBA];
        pattern.extend(name_id(name).to_le_bytes());
        let hits = i.find(&pattern, &i.text);
        println!("{name}: {} Stellen", hits.len());
        for h in hits {
            let Some(f) = i.function_around(h) else { continue };
            let callers = calls_to(&i, f.start);
            println!("  in {:x}..{:x}, Aufrufer {:x?}", f.start, f.end, callers);
            let mut fs = vec![f.clone()];
            fs.extend(callers.iter().filter_map(|c| i.function_around(*c)));
            for g in fs {
                let all: Vec<usize> = i
                    .lea_targets(&g)
                    .into_iter()
                    .filter(|t| {
                        t % 8 == 0
                            && i.rdata.contains(t)
                            && (0..4).all(|k| i.pointer(t + k * 8).is_some_and(|p| i.text.contains(&p)))
                    })
                    .collect();
                println!("    {:x}..{:x}: Tabellen {:x?}", g.start, g.end, all);
                let ts: Vec<usize> = i.lea_targets(&g).into_iter().filter(|t| live.contains(t)).collect();
                if !ts.is_empty() {
                    println!("    {:x}: lebende Tabellen {:x?}", g.start, ts);
                }
            }
        }
    }
}

fn calls_to(i: &Image, target: usize) -> Vec<usize> {
    let code = i.code(i.text.clone()).unwrap_or_default();
    code.windows(5)
        .enumerate()
        .filter(|(_, w)| w[0] == 0xE8)
        .filter(|(k, w)| {
            let at = i.text.start + k;
            at as i64 + 5 + i32::from_le_bytes([w[1], w[2], w[3], w[4]]) as i64 == target as i64
        })
        .map(|(k, _)| i.text.start + k)
        .collect()
}
