//! Nur für die Entwicklung: Findet `compat::world3d` die Stellen im laufenden Spiel?
fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let i = compat::image::Image::new(base, &b).expect("Abbild");
    match compat::world3d::find(&i) {
        Ok(w) => {
            let a = |o: usize| format!("{:x}", base + o as u64);
            println!(
                "Platz {} Abschicken {} begin {} vertex {} Material {} Gruppe {} Kennung {:x} Welt {} verschiebbar {}",
                a(w.slot),
                a(w.immediate),
                a(w.begin),
                a(w.vertex),
                a(w.material),
                a(w.group),
                w.hash,
                a(w.level),
                w.steal
            );
        }
        Err(m) => println!("{}", m.text()),
    }
}
