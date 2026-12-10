//! Nur für die Entwicklung: Fangstellen in eine Funktionstabelle legen und 30 s mitlesen, welche Einträge mit welchem
//! Objekt aufgerufen werden. Aufruf: fangen <chat.dll> <Tabelle hex>
use windows::core::s;

fn main() {
    let mut a = std::env::args().skip(1);
    let dll = std::path::PathBuf::from(a.next().expect("chat.dll"));
    let table = a.next().expect("Tabelle");
    let seconds: u64 = a.next().map_or(30, |s| s.parse().expect("Sekunden"));
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    println!("gelegt: {:?}", mett_inject::call_export_text(pid, &dll, s!("mett_chat_catch"), &table));
    for _ in 0..seconds / 2 {
        std::thread::sleep(std::time::Duration::from_secs(2));
        let mut b = [0u8; 32 * 8];
        if mett_inject::read_export(pid, &dll, s!("METT_CATCH"), &mut b).is_ok() {
            let seen: Vec<String> = b
                .as_chunks::<8>()
                .0
                .iter()
                .enumerate()
                .filter(|(_, w)| u64::from_le_bytes(**w) != 0)
                .map(|(i, w)| format!("[{i}] {:x}", u64::from_le_bytes(*w)))
                .collect();
            println!("{}", seen.join("  "));
        }
    }
}
