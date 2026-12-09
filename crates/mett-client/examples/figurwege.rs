//! Nur für die Entwicklung: Wege von der eigenen Figur (Objekt aus `ActorOwnerComponent`) zu Inventar und Werten.
//! Findet die Ziele einmal im ganzen Speicher (nur hier) und misst den kürzesten Weg über Verweise.
use gamemem::{Reader, inventory, rotation};
use std::collections::{HashMap, VecDeque};

const WINDOW: u64 = 0x400;

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, bytes) = gamemem::image(pid).expect("Abbild");
    let image = base..base + bytes.len() as u64;
    let r = Reader::open_for_scan(pid).expect("Lesen");
    gamemem::roots::for_tools();
    let t = rotation::types(base, &bytes).expect("Namen");
    let own = rotation::find(&r, &t).expect("Figur");
    let info = rotation::info_of(base, &bytes, "ActorOwnerComponent").expect("Name");
    let (stores, _) = own.stores(&r, &[("ActorOwnerComponent", info)]);
    let v = own.value(&r, stores[0].as_ref().expect("Speicher"), 16).expect("Wert");
    let actor = u64::from_le_bytes(v[..8].try_into().unwrap());
    println!("Figur-Objekt {actor:x} (Wert {:x?})", v);
    let mut targets: Vec<(String, u64)> =
        std::env::args().skip(1).map(|t| ("Ziel".to_string(), u64::from_str_radix(&t, 16).expect("hex"))).collect();
    let mut trace = String::new();
    let kinds = inventory::kinds_traced(&r, &image, &mut trace);
    println!("Arten: {trace}");
    if let Some(k) = kinds {
        let p = inventory::find(&r, &k);
        println!("Stapel: {p:x?}");
        let text = format!("{p:x?}");
        let main = text.split("worn").next().unwrap_or_default().to_string();
        for t in main.split(|c: char| !c.is_ascii_hexdigit()).filter(|t| t.len() >= 9) {
            targets.push(("Stapel".into(), u64::from_str_radix(t, 16).unwrap_or(0)));
        }
    }
    let regions = r.writable_regions();
    let inside = |p: u64| {
        let i = regions.partition_point(|(s, _)| *s as u64 <= p);
        i > 0 && p < (regions[i - 1].0 + regions[i - 1].1) as u64
    };
    let mut from: HashMap<u64, (u64, u64)> = HashMap::from([(actor, (0, 0))]);
    let mut queue = VecDeque::from([(actor, 0u32)]);
    let mut buf = vec![0u8; 0x2000];
    let mut n = 0;
    while let Some((at, depth)) = queue.pop_front() {
        n += 1;
        if targets.is_empty() || n > 2_000_000 || depth > 7 {
            break;
        }
        let len = if depth == 0 { 0x2000 } else { WINDOW as usize };
        if r.read(at as usize, &mut buf[..len]).is_err() {
            continue;
        }
        for (k, w) in buf[..len].as_chunks::<8>().0.iter().enumerate() {
            let v = u64::from_le_bytes(*w);
            if !(v.is_multiple_of(8) && v > 0x10000 && inside(v)) || from.contains_key(&v) {
                continue;
            }
            from.insert(v, (at, k as u64 * 8));
            targets.retain(|(name, t)| {
                if *t >= v && *t < v + WINDOW {
                    let mut steps = vec![];
                    let mut cur = v;
                    while let Some((p, o)) = from.get(&cur).copied().filter(|p| p.0 != 0) {
                        steps.push(format!("{o:#x}"));
                        cur = p;
                    }
                    steps.reverse();
                    println!("{name} {t:x}: Tiefe {}, Ziel +{:x}, Weg [{}]", depth + 1, t - v, steps.join(", "));
                    false
                } else {
                    true
                }
            });
            queue.push_back((v, depth + 1));
        }
    }
    println!("{n} Objekte; nicht erreicht: {}", targets.len());
}
