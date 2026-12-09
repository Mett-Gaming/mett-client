//! Nur lesen: die eigenen Werte und die Lage der Hungerleiste.
use gamemem::{Reader, attributes, image, uitree};
use std::time::Instant;

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = Reader::open_for_scan(pid).expect("Lesen");
    gamemem::roots::for_tools();
    let (base, bytes) = image(pid).expect("Abbild");
    let t = Instant::now();
    let names = attributes::names(&r, base, &bytes);
    println!("Namen {names:x?} nach {:?}", t.elapsed());
    let t = Instant::now();
    let blocks = names.as_ref().map(|n| attributes::blocks(&r, n)).unwrap_or_default();
    println!("{} Blöcke: {:x?}", blocks.len(), &blocks[..blocks.len().min(8)]);
    for b in &blocks {
        let v: Vec<[f32; 6]> = b[..3]
            .iter()
            .map(|(at, _)| {
                let mut x = [0u8; 24];
                r.read(*at as usize + 0x60, &mut x).ok();
                std::array::from_fn(|i| f32::from_le_bytes(x[i * 4..i * 4 + 4].try_into().unwrap()))
            })
            .collect();
        println!("  {:x}: {:?}", b[0].0, v);
    }
    let own = attributes::find(&r, &blocks);
    println!("gefunden {} nach {:?}", own.is_some(), t.elapsed());
    println!("Werte {:?}", own.and_then(|o| o.read(&r)));
    let l = uitree::layout(&r, &(base..base + bytes.len() as u64));
    let spot = l.and_then(|l| uitree::spot(&r, &l, "hunger_rend").and_then(|s| s.now(&r, &l)));
    println!("Leiste {spot:?}");
}
