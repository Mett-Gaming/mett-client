//! Nur lesen, für die Entwicklung: Einstellungen suchen wie der Client, nur von den angegebenen Wurzeln aus.
//! Aufruf: einstellungen_wurzeln <options.txt> <Wurzel hex>...
use gamemem::{Reader, options};

fn main() {
    let mut a = std::env::args().skip(1);
    let file = std::fs::read_to_string(a.next().expect("options.txt")).expect("Datei");
    let roots: Vec<u64> = a.map(|s| u64::from_str_radix(&s, 16).expect("hex")).collect();
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    gamemem::roots::set(pid, roots);
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let range = gamemem::image_range(pid).expect("Abbild");
    let mut t = options::Trace::default();
    let o = options::find_traced(&r, &range, &options::parse(&file), &mut t);
    println!("{o:x?}");
    println!("Namen {} Texte {} Kandidaten {}", t.names, t.texts, t.options);
}
