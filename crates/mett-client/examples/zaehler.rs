//! Nur für die Entwicklung: liest einen veröffentlichten Zähler eines Plugins zweimal und zeigt die Änderung je Sekunde.
//! Aufruf: zaehler <Pfad zur DLL> <Name> <Anzahl u32> <Sekunden>; bei 0 Sekunden die Werte selbst.
fn main() {
    let mut a = std::env::args().skip(1);
    let (dll, name) = (std::path::PathBuf::from(a.next().unwrap()), a.next().unwrap());
    let n: usize = a.next().unwrap().parse().unwrap();
    let secs: f32 = a.next().unwrap().parse().unwrap();
    let pid = gamemem::find_processes("Minecraft.Windows.exe").unwrap()[0];
    let cname = std::ffi::CString::new(name).unwrap();
    let read = || {
        let mut b = vec![0u8; n * 4];
        mett_inject::read_export(pid, &dll, windows::core::PCSTR(cname.as_ptr().cast()), &mut b).unwrap();
        b.chunks(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>()
    };
    let x = read();
    // Null Sekunden: Werte selbst zeigen, je zwei als 64-Bit-Zahl.
    if secs == 0.0 {
        let words: Vec<String> =
            x.chunks(2).map(|w| format!("{:x}", w[0] as u64 | (w.get(1).copied().unwrap_or(0) as u64) << 32)).collect();
        println!("{}", words.join(" "));
        return;
    }
    std::thread::sleep(std::time::Duration::from_secs_f32(secs));
    let y = read();
    let per: Vec<String> =
        x.iter().zip(&y).map(|(a, b)| format!("{:.0}/s", b.wrapping_sub(*a) as f32 / secs)).collect();
    println!("{}", per.join("  "));
}
