//! Nur lesen, für die Entwicklung: kürzester Weg über Verweise von einer Wurzel zu einer Adresse. Gelesen wird je Objekt
//! ein Fenster ab der Stelle, auf die verwiesen wird.
//! Aufruf: pfad <Wurzel hex> <Ziel hex> [Fenster hex]
use std::collections::{HashMap, VecDeque};

fn main() {
    let mut a = std::env::args().skip(1).map(|s| u64::from_str_radix(&s, 16).expect("hex"));
    let (root, target) = (a.next().expect("Wurzel"), a.next().expect("Ziel"));
    let window = a.next().unwrap_or(0x400) as usize;
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = gamemem::Reader::open_for_scan(pid).expect("Lesen");
    let regions = r.writable_regions();
    let inside = |p: u64| {
        let i = regions.partition_point(|(s, _)| *s as u64 <= p);
        i > 0 && p < (regions[i - 1].0 + regions[i - 1].1) as u64
    };
    let mut from: HashMap<u64, (u64, u64)> = HashMap::new();
    let mut queue = VecDeque::from([(root, 0u32)]);
    from.insert(root, (0, 0));
    let mut buf = vec![0u8; window];
    let (mut n, t) = (0usize, std::time::Instant::now());
    while let Some((at, depth)) = queue.pop_front() {
        n += 1;
        if n > 3_000_000 || depth > 10 {
            break;
        }
        if r.read(at as usize, &mut buf).is_err() {
            continue;
        }
        for (k, w) in buf.as_chunks::<8>().0.iter().enumerate() {
            let v = u64::from_le_bytes(*w);
            if v.is_multiple_of(8) && v > 0x10000 && inside(v) && !from.contains_key(&v) {
                from.insert(v, (at, k as u64 * 8));
                if target >= v && target < v + window as u64 {
                    // Weg zurück.
                    let mut path = vec![format!("{v:x} (Ziel +{:x})", target - v)];
                    let mut cur = v;
                    while let Some((p, o)) = from.get(&cur).copied().filter(|p| p.0 != 0) {
                        path.push(format!("{p:x} +{o:x}"));
                        cur = p;
                    }
                    path.reverse();
                    println!(
                        "gefunden nach {n} Objekten, Tiefe {}, {:?}:\n  {}",
                        depth + 1,
                        t.elapsed(),
                        path.join("\n  ")
                    );
                    return;
                }
                queue.push_back((v, depth + 1));
            }
        }
    }
    println!("nicht gefunden nach {n} Objekten, {:?}", t.elapsed());
}
