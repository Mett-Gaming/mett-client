//! Nur für die Entwicklung: Findet die Tafelsuche mit nur diesen Wurzeln dasselbe wie mit dem ganzen Speicher?
//! Gibt nur Nummern aus. Aufruf: tafelwurzel <Wurzel hex>...
use gamemem::{Reader, sheets};

fn main() {
    let roots: Vec<u64> = std::env::args().skip(1).map(|t| u64::from_str_radix(&t, 16).expect("hex")).collect();
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = Reader::open_for_scan(pid).expect("Lesen");
    gamemem::roots::set(pid, roots);
    let t = std::time::Instant::now();
    let few: Vec<u8> = sheets::find(&r).iter().map(|s| s.id).collect();
    println!("Wurzeln: {} Tafeln nach {:?}: {few:02X?}", few.len(), t.elapsed());
    gamemem::roots::for_tools();
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let all: Vec<u8> = sheets::find(&r).iter().map(|s| s.id).collect();
    println!("Ganzer Speicher: {} Tafeln: {all:02X?}", all.len());
}
