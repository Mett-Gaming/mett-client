//! Nur für die Entwicklung: Klassen mit diesem Namensteil und ihre Funktionstabellen. Aufruf: klassen <Teil>
fn main() {
    let part = std::env::args().nth(1).expect("Teil");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let i = compat::image::Image::new(base, &b).expect("Abbild");
    for (name, _) in i.classes(&part) {
        let t: Vec<String> = i.vtables(&name).iter().map(|v| format!("{:x}", base + *v as u64)).collect();
        println!("{name}: {}", t.join(" "));
    }
}
