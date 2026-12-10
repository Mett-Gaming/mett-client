//! Nur für die Entwicklung: Wo steht ein Text im Programm, und welcher Code verweist darauf (lea/mov mit RIP-Abstand)?
//! Aufruf: xref <Text>
fn main() {
    let word = std::env::args().nth(1).expect("Text");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let mut key = word.as_bytes().to_vec();
    key.push(0);
    let texts: Vec<usize> = b
        .windows(key.len())
        .enumerate()
        .filter(|(i, w)| {
            *w == key.as_slice()
                && (*i == 0 || !(b[i - 1].is_ascii_alphanumeric() || b[i - 1] == b'_' || b[i - 1] == b':'))
        })
        .map(|(i, _)| i)
        .collect();
    println!("Text bei {:x?}", texts.iter().map(|t| base + *t as u64).collect::<Vec<_>>());
    for t in &texts {
        // Verweise als Zeiger im Datenbereich.
        let at = base + *t as u64;
        let ptrs: Vec<u64> = b
            .as_chunks::<8>()
            .0
            .iter()
            .enumerate()
            .filter(|(_, w)| u64::from_le_bytes(**w) == at)
            .map(|(i, _)| base + i as u64 * 8)
            .collect();
        println!("Zeiger darauf {:x?}", &ptrs[..ptrs.len().min(10)]);
        // RIP-relative Verweise: 4-Byte-Abstand, gerechnet vom Ende des Befehls (Abstand + 4).
        let mut code = vec![];
        for i in 0..b.len().saturating_sub(4) {
            let d = i32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as i64;
            if (i as i64 + 4 + d) as usize == *t && i >= 3 {
                code.push((base + i as u64 - 3, b[i - 3..i].to_vec()));
            }
        }
        for (a, op) in code.iter().take(10) {
            println!("Code bei {a:x}: {op:02x?}");
        }
    }
}
