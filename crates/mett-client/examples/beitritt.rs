//! Nur für die Entwicklung: Findet `compat::join` die drei Stellen im laufenden Spiel?
fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let i = compat::image::Image::new(base, &b).expect("Abbild");
    match compat::join::find(&i) {
        Ok(j) => println!(
            "Tabelle {:x}, Beitreten {:x}, Eintragen {:x}",
            base + j.table as u64,
            base + j.join as u64,
            base + j.add as u64
        ),
        Err(m) => println!("{}", m.text()),
    }
}
