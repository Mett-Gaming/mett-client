//! Nur lesen, für die Entwicklung: sucht ab einem Objekt (einen Verweis tief) drei Zahlen nahe einer Position.
//! Aufruf: kamerasuche <Objekt hex> <x> <y> <z> [Fenster hex]
fn main() {
    let mut a = std::env::args().skip(1);
    let root = u64::from_str_radix(&a.next().expect("Objekt"), 16).expect("hex");
    let p: Vec<f32> = (0..3).map(|_| a.next().expect("Zahl").parse().expect("Zahl")).collect();
    let window = a.next().map_or(0x1000, |s| usize::from_str_radix(&s, 16).expect("hex"));
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = gamemem::Reader::open(pid).expect("Lesen");
    let near = |b: &[u8], from: u64, label: String| {
        for i in (0..b.len().saturating_sub(12)).step_by(4) {
            let f = |k: usize| f32::from_le_bytes(b[i + k * 4..i + k * 4 + 4].try_into().unwrap());
            if (0..3).all(|k| (f(k) - p[k]).abs() < 2.0) {
                println!("{label} +{i:x} ({:x}): {:.3} {:.3} {:.3}", from + i as u64, f(0), f(1), f(2));
            }
        }
    };
    let mut b = vec![0u8; window];
    if r.read(root as usize, &mut b).is_err() {
        return println!("nicht lesbar");
    }
    near(&b, root, "direkt".into());
    for o in (0..window).step_by(8) {
        let v = u64::from_le_bytes(b[o..o + 8].try_into().unwrap());
        if v < 0x10000 || !v.is_multiple_of(8) {
            continue;
        }
        let mut c = vec![0u8; window];
        if r.read(v as usize, &mut c).is_ok() {
            near(&c, v, format!("+{o:x} ->"));
        }
    }
}
