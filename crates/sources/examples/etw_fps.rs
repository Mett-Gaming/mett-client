//! Nur für die Entwicklung: FPS von Minecraft über Windows' Ereignisprotokoll, ganz ohne Mett im Spiel. Braucht das Recht
//! „Leistungsprotokollbenutzer“ oder Administratorrechte.
//! Aufruf: etw_fps <höchstens Sekunden> <Ausgabedatei>. Endet früher, wenn Minecraft endet oder `<Ausgabedatei>.stopp` existiert.
use std::io::Write;

fn main() {
    let mut args = std::env::args().skip(1);
    let secs: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(30);
    let path = std::path::PathBuf::from(args.next().unwrap_or_else(|| "etw_fps.txt".into()));
    let mut out = std::fs::File::create(&path).expect("Ausgabe");
    let Some(&pid) = gamemem::find_processes("Minecraft.Windows.exe").unwrap_or_default().first() else {
        let _ = writeln!(out, "kein Minecraft");
        return;
    };
    let s = match sources::etw::FpsSession::start(pid) {
        Ok(s) => s,
        Err(e) => {
            let _ = writeln!(out, "{e}");
            return;
        }
    };
    let stop = path.with_extension("stopp");
    let (mut now, mut low) = (vec![], vec![]);
    for t in 0..secs {
        std::thread::sleep(std::time::Duration::from_secs(1));
        if stop.exists() || gamemem::find_processes("Minecraft.Windows.exe").unwrap_or_default().first() != Some(&pid) {
            break;
        }
        if let Some(f) = s.fps() {
            now.push(f.now);
            low.push(f.low);
            let _ = writeln!(out, "{t} {} {}", f.now, f.low);
        }
    }
    if now.is_empty() {
        let _ = writeln!(out, "keine Bilder");
        return;
    }
    let mean = |v: &[u32]| v.iter().sum::<u32>() as f32 / v.len() as f32;
    let mut sorted = now.clone();
    sorted.sort_unstable();
    let _ = writeln!(
        out,
        "ERGEBNIS: FPS im Mittel {:.0}, Median {}, 1%-Tief im Mittel {:.0}, Sekunden {}",
        mean(&now),
        sorted[sorted.len() / 2],
        mean(&low),
        now.len()
    );
}
