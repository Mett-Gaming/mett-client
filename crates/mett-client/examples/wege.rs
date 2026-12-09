//! Nur für die Entwicklung: bestimmt die festen Wege für `compat::paths`. Findet die Daten der Module einmal im ganzen
//! Speicher (nur hier im Werkzeug) und misst dann den kürzesten Weg über Verweise von der Spielinstanz dorthin.
//! Aufruf: wege <Pfad zu chat.dll>
use gamemem::{Reader, attributes, chat, commands, inventory, model, server};
use std::collections::{HashMap, HashSet, VecDeque};

const WINDOW: u64 = 0x400;

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, bytes) = gamemem::image(pid).expect("Abbild");
    let image = base..base + bytes.len() as u64;
    let i = compat::image::Image::new(base, &bytes).expect("Abbild");
    let offset = compat::chat_send::find(&i).expect("Senden").model_offset;
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let word = |at: u64| {
        let mut b = [0u8; 8];
        r.read(at as usize, &mut b).ok().map(|_| u64::from_le_bytes(b))
    };
    let dll = std::path::PathBuf::from(std::env::args().nth(1).expect("Pfad zu chat.dll"));
    let mut b = [0u8; 512];
    mett_inject::read_export(pid, &dll, windows::core::s!("METT_ANCHOR"), &mut b).expect("Anker");
    let seen: Vec<u64> = b.as_chunks::<8>().0.iter().map(|w| u64::from_le_bytes(*w)).filter(|c| *c > 0x10000).collect();
    let tables: HashSet<u64> = seen.iter().filter_map(|c| word(*c)).collect();
    let f = seen.iter().find_map(|c| model::at(&r, &tables, *c, offset, &image)).expect("Controller");
    let client = model::client(&r, f.model, &image).expect("Spielinstanz");
    println!("Spielinstanz {client:x}");
    gamemem::roots::for_tools();

    let mut targets: Vec<(String, u64)> = vec![];
    let short = |s: &str| {
        let mut k = [0u8; 32];
        k[..s.len()].copy_from_slice(s.as_bytes());
        k[16..24].copy_from_slice(&s.len().to_le_bytes());
        k[24..].copy_from_slice(&15usize.to_le_bytes());
        k
    };
    for name in ["chat_panel", "root_panel", "desktop_hotbar", "hunger_rend", "cursor"] {
        let key = short(name);
        let hits: Vec<u64> = r.scan(&|at, buf| {
            (0..buf.len().saturating_sub(31))
                .step_by(8)
                .filter(|o| buf[*o..*o + 32] == key)
                .map(|o| (at + o) as u64)
                .collect()
        });
        println!("{name}: {} Stellen", hits.len());
        targets.extend(hits.into_iter().take(3).map(|h| (format!("Element {name}"), h)));
    }
    if let Some(k) = inventory::kinds(&r, &image) {
        let p = inventory::find(&r, &k);
        println!("Inventar: {p:x?}");
        let text = format!("{p:x?}");
        for t in text.split(|c: char| !c.is_ascii_hexdigit()).filter(|t| t.len() >= 9).take(3) {
            targets.push(("Inventar".into(), u64::from_str_radix(t, 16).unwrap_or(0)));
        }
    }
    let fx = inventory::effects(&r);
    println!("Effektlisten: {fx:x?}");
    targets.extend(fx.iter().take(2).map(|e| ("Effekte".to_string(), *e)));
    if let Some(n) = attributes::names(&r, base, &bytes) {
        let blocks = attributes::blocks(&r, &n);
        println!("Werte: {} Blöcke", blocks.len());
        targets.extend(blocks.iter().take(2).map(|b| ("Werte".to_string(), b[0].0)));
    }
    let lists = r.scan(&|at, buf| chat::lists_in(at, buf, &|a, out: &mut [u8]| r.read(a, out).is_ok()));
    println!("Chatlisten: {lists:x?}");
    targets.extend(lists.iter().take(2).map(|l| ("Chat".to_string(), *l as u64)));
    if let Some(p) = commands::find(&r) {
        println!("Befehle: {p:x?}");
        let text = format!("{p:x?}");
        for t in text.split(|c: char| !c.is_ascii_hexdigit()).filter(|t| t.len() >= 9).take(2) {
            targets.push(("Befehle".into(), u64::from_str_radix(t, 16).unwrap_or(0)));
        }
    }
    let stables: Vec<u64> = i.vtables(server::CLASS).into_iter().map(|t| base + t as u64).collect();
    let conns = server::find(&r, &stables);
    println!("Verbindungen: {conns:x?}");
    targets.extend(conns.iter().take(2).map(|c| ("Server".to_string(), *c)));
    let texts: Vec<String> = std::env::args().skip(2).collect();
    let texts: Vec<&str> = if texts.is_empty() {
        vec!["glyph_E1", "gfx_field_of_view"]
    } else {
        texts.iter().map(String::as_str).collect()
    };
    if !texts.is_empty() && std::env::args().len() > 2 {
        targets.clear();
    }
    for t in texts {
        let hits: Vec<u64> = r.scan(&|at, buf| {
            buf.windows(t.len()).enumerate().filter(|(_, w)| *w == t.as_bytes()).map(|(o, _)| (at + o) as u64).collect()
        });
        targets.extend(hits.into_iter().take(2).map(|h| (format!("Text {t}"), h)));
    }

    // Kürzeste Wege von der Spielinstanz, je Ziel.
    let regions = r.writable_regions();
    let inside = |p: u64| {
        let i = regions.partition_point(|(s, _)| *s as u64 <= p);
        i > 0 && p < (regions[i - 1].0 + regions[i - 1].1) as u64
    };
    let mut from: HashMap<u64, (u64, u64)> = HashMap::from([(client, (0, 0))]);
    let mut queue = VecDeque::from([(client, 0u32)]);
    let mut open: Vec<(String, u64)> = targets.clone();
    let mut buf = vec![0u8; WINDOW as usize];
    let mut n = 0usize;
    let started = std::time::Instant::now();
    let path = |from: &HashMap<u64, (u64, u64)>, v: u64| {
        let mut steps = vec![];
        let mut cur = v;
        while let Some((p, o)) = from.get(&cur).copied().filter(|p| p.0 != 0) {
            steps.push(o);
            cur = p;
        }
        steps.reverse();
        steps
    };
    while let Some((at, depth)) = queue.pop_front() {
        n += 1;
        if open.is_empty() || n > 4_000_000 || depth > 9 {
            break;
        }
        if r.read(at as usize, &mut buf).is_err() {
            continue;
        }
        for (k, w) in buf.as_chunks::<8>().0.iter().enumerate() {
            let v = u64::from_le_bytes(*w);
            if !(v.is_multiple_of(8) && v > 0x10000 && inside(v)) || from.contains_key(&v) {
                continue;
            }
            from.insert(v, (at, k as u64 * 8));
            open.retain(|(name, t)| {
                if *t >= v && *t < v + WINDOW {
                    let steps: Vec<String> = path(&from, v).iter().map(|s| format!("{s:#x}")).collect();
                    println!("{name} {t:x}: Tiefe {}, Ziel +{:x}, Weg [{}]", depth + 1, t - v, steps.join(", "));
                    false
                } else {
                    true
                }
            });
            queue.push_back((v, depth + 1));
        }
    }
    println!("{n} Objekte, {:?}; nicht erreicht: {open:x?}", started.elapsed());
}
