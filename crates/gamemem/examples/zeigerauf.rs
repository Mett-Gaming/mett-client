//! Nur für die Entwicklung: Zeiger im Programm (8 Byte) auf eine Adresse, und Code, der auf diese Zeiger verweist.
//! Aufruf: zeigerauf <Adresse hex>
fn main() {
    let target = u64::from_str_radix(&std::env::args().nth(1).expect("Adresse"), 16).expect("hex");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let words = b.as_chunks::<8>().0;
    for (i, _) in words.iter().enumerate().filter(|(_, w)| u64::from_le_bytes(**w) == target) {
        let at = i * 8;
        let refs: Vec<String> = (3..b.len().saturating_sub(4))
            .filter(|k| {
                let d = i32::from_le_bytes(b[*k..k + 4].try_into().unwrap()) as i64;
                let to = *k as i64 + 4 + d;
                (at as i64 - 0x40..=at as i64).contains(&to) && b[k - 2] == 0x8D
            })
            .map(|k| format!("{:x}", base + k as u64 - 3))
            .take(6)
            .collect();
        println!("Zeiger bei {:x}; Code: {}", base + at as u64, refs.join(" "));
    }
}
