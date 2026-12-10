//! Nur für die Entwicklung: Code, der mit RIP-Abstand auf eine Adresse im Programm zeigt. Aufruf: codeauf <Adresse hex>
fn main() {
    let target = u64::from_str_radix(&std::env::args().nth(1).expect("Adresse"), 16).expect("hex");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let t = (target - base) as i64;
    for i in 3..b.len().saturating_sub(4) {
        let d = i32::from_le_bytes(b[i..i + 4].try_into().unwrap()) as i64;
        if i as i64 + 4 + d == t && b[i - 2] == 0x8d {
            println!("{:x}: {:02x?}", base + i as u64 - 3, &b[i - 3..i]);
        }
    }
}
