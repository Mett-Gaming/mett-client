//! Nur lesen, für die Entwicklung: zeigt den Speicher eines Bausteins und probiert jede Liste darin als Seiten aus.
//! Aufruf: treffer [Name]
use gamemem::{Reader, rotation};

fn word(r: &Reader, at: u64) -> u64 {
    let mut b = [0u8; 8];
    r.read(at as usize, &mut b).map_or(0, |_| u64::from_le_bytes(b))
}

fn main() {
    let name = std::env::args().nth(1).unwrap_or("HitResultComponent".into());
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let (base, image) = gamemem::image(pid).expect("Abbild");
    let t = rotation::types(base, &image).expect("Namen");
    let own = rotation::find(&r, &t).expect("eigene Figur");
    let info = rotation::info_of(base, &image, &name).expect("Name");
    if let Some(s) = own.store(&r, &name, info)
        && let Some(v) = own.value(&r, &s, 16)
    {
        for k in 0..2 {
            let p = u64::from_le_bytes(v[k * 8..k * 8 + 8].try_into().unwrap());
            let mut b = [0u8; 0xC0];
            if r.read(p as usize, &mut b).is_err() {
                continue;
            }
            let f: Vec<String> =
                b.chunks(4).map(|c| format!("{:.2}", f32::from_le_bytes(c.try_into().unwrap()))).collect();
            let i: Vec<i32> = b.chunks(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect();
            println!("Zeiger {k}: {p:x}\n  {}\n  {:?}", f.join(" "), i);
        }
    }
    for s in own.stores_of(&r, info) {
        println!("Speicher {s:x}, Platz {:?}", own.place_in(&r, s));
        for o in (0..0x180).step_by(8) {
            let w = word(&r, s + o);
            print!("{:03x}:{w:x} ", o);
            if o % 0x40 == 0x38 {
                println!();
            }
        }
        // Jede Folge von drei Zeigern als Liste von Seiten.
        for o in (0..0x168).step_by(8) {
            let (a, b, c) = (word(&r, s + o), word(&r, s + o + 8), word(&r, s + o + 16));
            if a > 0x10000 && a < b && b <= c && (b - a) % 8 == 0 && (b - a) / 8 < 64 {
                let page = word(&r, a);
                let mut v = [0u8; 0x80];
                if r.read(page as usize, &mut v).is_err() {
                    continue;
                }
                let f: Vec<String> =
                    v.chunks(4).map(|c| format!("{:.2}", f32::from_le_bytes(c.try_into().unwrap()))).collect();
                let i: Vec<i32> = v.chunks(4).map(|c| i32::from_le_bytes(c.try_into().unwrap())).collect();
                println!("Liste bei +{o:x}, {} Seiten, Seite {page:x}\n  {}\n  {:?}", (b - a) / 8, f.join(" "), i);
            }
        }
    }
}
