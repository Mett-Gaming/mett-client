//! Nur lesen: Werte der eigenen Figur (Position, Dimension, Tod, angeschauter Block) für die Entwicklung ausgeben.
//! Aufruf: figur [Name eines Bausteins] [Byte]
use gamemem::{Reader, rotation};

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    gamemem::roots::for_tools();
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let (base, image) = gamemem::image(pid).expect("Abbild");
    let t = rotation::types(base, &image).expect("Namen");
    let own = rotation::find(&r, &t).expect("eigene Figur");
    println!("Blick {:?}", own.read(&r));
    let mut args = std::env::args().skip(1);
    let names: Vec<(String, usize)> = match args.next() {
        Some(n) => vec![(n, args.next().and_then(|s| s.parse().ok()).unwrap_or(64))],
        None => [
            ("StateVectorComponent", 36),
            ("DimensionTypeComponent", 8),
            ("IsDeadFlagComponent", 0),
            ("DeathTickingComponent", 8),
            ("HitResultComponent", 160),
            ("FallDistanceComponent", 4),
        ]
        .map(|(n, s)| (n.to_string(), s))
        .into(),
    };
    for (name, size) in names {
        let Some(info) = rotation::info_of(base, &image, &name) else {
            println!("{name}: Name nicht eindeutig");
            continue;
        };
        let all = own.stores_of(&r, info);
        let places: Vec<_> = all.iter().map(|s| own.place_in(&r, *s)).collect();
        println!("{name}: Speicher {all:x?}, Platz {places:?}");
        let Some(s) = own.store(&r, &name, info) else {
            println!("{name}: Speicher nicht eindeutig");
            continue;
        };
        println!("{name}: hat {:?}", own.has(&r, &s));
        if size == 0 {
            continue;
        }
        let Some(v) = own.value(&r, &s, size) else { continue };
        for (k, c) in v.chunks(16).enumerate() {
            let f: Vec<String> = c
                .chunks(4)
                .map(|w| f32::from_le_bytes(w.try_into().unwrap_or_default()))
                .map(|f| format!("{f:.3}"))
                .collect();
            let i: Vec<i32> = c.chunks(4).map(|w| i32::from_le_bytes(w.try_into().unwrap_or_default())).collect();
            println!("  +{:03x}: {:?}  {:?}", k * 16, f, i);
        }
    }
}
