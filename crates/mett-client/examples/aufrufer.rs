//! Nur für die Entwicklung: direkte Aufrufe (`call rel32`) einer Funktion, mit der Funktion, in der sie stehen.
//! Aufruf: aufrufer <Adresse hex> [höchstens]
fn main() {
    let target = u64::from_str_radix(&std::env::args().nth(1).expect("Adresse"), 16).expect("hex");
    let most: usize = std::env::args().nth(2).map_or(40, |m| m.parse().expect("Zahl"));
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let i = compat::image::Image::new(base, &b).expect("Abbild");
    let t = (target - base) as i64;
    let mut seen = std::collections::BTreeMap::new();
    for k in i.text.clone().take_while(|k| k + 5 <= b.len()) {
        if b[k] == 0xE8 {
            let d = i32::from_le_bytes(b[k + 1..k + 5].try_into().unwrap()) as i64;
            if k as i64 + 5 + d == t {
                let f = i.function_around(k).map_or((0, 0), |f| (f.start, f.len()));
                *seen.entry(f).or_insert(0) += 1;
            }
        }
    }
    println!("{} Funktionen rufen auf", seen.len());
    for ((s, len), n) in seen.iter().take(most) {
        println!("{:x} ({len} Byte) {n}x", base + *s as u64);
    }
}
