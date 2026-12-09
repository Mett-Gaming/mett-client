//! Nur lesen, für die Entwicklung: die ersten Einträge einer Funktionstabelle und ob jeder ein Funktionsanfang ist.
//! Aufruf: tabelle <Abstand hex>
use compat::image::Image;

fn main() {
    let at = usize::from_str_radix(&std::env::args().nth(1).expect("Abstand"), 16).expect("hex");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, bytes) = gamemem::image(pid).expect("Abbild");
    let i = Image::new(base, &bytes).expect("Abbild");
    let tables = compat::hud_model::tables(&i).expect("Tabellen");
    println!("in der Liste: {}", tables.contains(&at));
    let r = gamemem::Reader::open(pid).expect("Lesen");
    for k in 0..12 {
        let mut b = [0u8; 8];
        let live = r.read(base as usize + at + k * 8, &mut b).map(|_| u64::from_le_bytes(b)).unwrap_or(0);
        println!("  im Spiel: {live:x} (Abbild {:x})", base);
        let p = i.pointer(at + k * 8);
        let start = p.and_then(|p| i.function(p)).is_some();
        let around = p.and_then(|p| i.function_around(p)).map(|f| f.start);
        println!("  {k}: {p:x?} Anfang {start} umgebend {around:x?}");
    }
}
