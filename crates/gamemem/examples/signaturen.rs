//! Nur für die Entwicklung: vollständige Funktionssignaturen (`__FUNCSIG__`) im Programm, die einen Teil enthalten,
//! mit Adresse und Code, der darauf verweist. Aufruf: signaturen <Teil>
fn main() {
    let part = std::env::args().nth(1).expect("Teil");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let mut seen = std::collections::BTreeSet::new();
    for (i, _) in b.windows(part.len()).enumerate().filter(|(_, w)| *w == part.as_bytes()) {
        let s = b[..i].iter().rposition(|c| *c == 0).map_or(0, |p| p + 1);
        let e = i + b[i..].iter().position(|c| *c == 0).unwrap_or(0);
        if e - s > 300 || !seen.insert(s) {
            continue;
        }
        let text = String::from_utf8_lossy(&b[s..e]);
        let refs: Vec<String> = (3..b.len().saturating_sub(4))
            .filter(|k| {
                b[k - 2] == 0x8D && (k + 4 + i32::from_le_bytes(b[*k..k + 4].try_into().unwrap()) as usize) == s
            })
            .map(|k| format!("{:x}", base + k as u64 - 3))
            .take(4)
            .collect();
        println!("{:x} [{}]: {text}", base + s as u64, refs.join(" "));
    }
}
