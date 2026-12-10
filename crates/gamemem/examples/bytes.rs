//! Nur für die Entwicklung: Bytes aus dem Programmabbild als Hex. Aufruf: bytes <Adresse hex> <Länge hex>
fn main() {
    let mut a = std::env::args().skip(1).map(|s| u64::from_str_radix(&s, 16).expect("hex"));
    let (at, len) = (a.next().expect("Adresse"), a.next().expect("Länge") as usize);
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let o = (at - base) as usize;
    println!("{}", b[o..o + len].iter().map(|x| format!("{x:02x}")).collect::<String>());
}
