//! Nur für die Entwicklung: Wert eines Bausteins der eigenen Figur. Aufruf: baustein <Name> [Länge hex]
use gamemem::{Reader, rotation};

fn main() {
    let name = std::env::args().nth(1).expect("Name");
    let len = std::env::args().nth(2).map_or(0x40, |l| usize::from_str_radix(&l, 16).expect("hex"));
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, bytes) = gamemem::image(pid).expect("Abbild");
    let r = Reader::open_for_scan(pid).expect("Lesen");
    gamemem::roots::for_tools();
    let t = rotation::types(base, &bytes).expect("Namen");
    let own = rotation::find(&r, &t).expect("Figur");
    let name: &'static str = Box::leak(name.into_boxed_str());
    let info = rotation::info_of(base, &bytes, name).expect("Name im Programm");
    let (stores, _) = own.stores(&r, &[(name, info)]);
    let v = own.value(&r, stores[0].as_ref().expect("Speicher"), len).expect("Wert");
    for (i, w) in v.as_chunks::<8>().0.iter().enumerate() {
        println!("+{:03x} {:016x}", i * 8, u64::from_le_bytes(*w));
    }
}
