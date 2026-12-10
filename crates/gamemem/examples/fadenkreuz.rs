//! Nur für die Entwicklung: Wo liegt Minecrafts Fadenkreuz in der Oberfläche? Durchsucht nur hier den ganzen Speicher.
use gamemem::{Reader, uitree};

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = Reader::open_for_scan(pid).expect("Lesen");
    gamemem::roots::for_tools();
    let range = gamemem::image_range(pid).expect("Abbild");
    let l = uitree::layout(&r, &range).unwrap_or_else(|| panic!("Aufbau: {}", uitree::report()));
    println!("Fadenkreuz {:x?}", uitree::crosshair(&r, &l));
    let p = uitree::panel(&r, &l).expect("Chat");
    let root = uitree::root_of(&r, &l, &p);
    println!("Wurzel {root:x?}");
    print!("{}", uitree::visible_debug(&r, &l, None));
    let starts: Vec<u64> = std::env::args().skip(1).map(|a| u64::from_str_radix(&a, 16).expect("hex")).collect();
    let t = std::time::Instant::now();
    println!("Ab den Wurzeln {:x?} in {:?}", uitree::crosshair_from(&r, &l, &starts), t.elapsed());
    let t = std::time::Instant::now();
    println!("Über den Baum {:x?} in {:?}", root.map(|w| uitree::crosshair_in(&r, &l, w)), t.elapsed());
    println!("Sichtbar (Suche) {:?}", uitree::visible(&r, &l));
    if let Some(w) = root {
        let nodes = uitree::subtree(&r, &l, w, 20_000);
        println!("{} Elemente unter der Wurzel", nodes.len());
        for n in nodes.iter().filter(|n| n.depth <= 2) {
            println!("{}{} {:x}", "  ".repeat(n.depth as usize), n.name, n.at);
        }
    }
    if let Some(c) = uitree::crosshair(&r, &l) {
        println!("Kette {:x?}", uitree::chain_names(&r, &l, c.at));
    }
}
