//! Nur für die Entwicklung: Welche Funktionen laden einen Text (auch ohne Null am Ende)? Aufruf: textladen <Text>
use std::collections::{BTreeMap, HashSet};
fn main() {
    let s = std::env::args().nth(1).expect("Text");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let i = compat::image::Image::new(base, &b).expect("Abbild");
    let t: HashSet<usize> = i.find(s.as_bytes(), &i.rdata).into_iter().collect();
    println!("{} Stellen", t.len());
    let mut f: BTreeMap<usize, Vec<String>> = BTreeMap::new();
    for (at, to) in i.lea_to(&t) {
        let start = i.function_around(at).map_or(0, |f| f.start);
        f.entry(start).or_default().push(format!("{:x}->{:x}", base + at as u64, base + to as u64));
    }
    for (s, v) in f {
        println!("{:x} ({}): {}", base + s as u64, i.function(s).map_or(0, |f| f.len()), v.join(" "));
    }
}
