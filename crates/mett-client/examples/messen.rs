//! Nur für die Entwicklung: misst die Bildzeiten von Minecraft über den Zähler des HUD-Plugins, dazu Rechenzeit und
//! Zeichenzeit von Mett. Liest nur.
//! Aufruf: messen <Sekunden> <Pfad zu hud.dll>
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::System::Threading::*;
use windows::core::{PCWSTR, s};

fn cpu(h: HANDLE) -> u64 {
    let (mut a, mut b, mut k, mut u) = Default::default();
    unsafe {
        let _ = GetProcessTimes(h, &mut a, &mut b, &mut k, &mut u);
    }
    let t = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    (t(k) + t(u)) / 10
}

fn client() -> Option<u32> {
    // Der Client ist der Prozess mit Fenster der Klasse „MettClient“.
    use windows::Win32::UI::WindowsAndMessaging::{FindWindowW, GetWindowThreadProcessId};
    let hwnd = unsafe { FindWindowW(windows::core::w!("MettClient"), PCWSTR::null()) }.ok()?;
    let mut pid = 0;
    unsafe { GetWindowThreadProcessId(hwnd, Some(&mut pid)) };
    (pid != 0).then_some(pid)
}

fn main() {
    let mut args = std::env::args().skip(1);
    let secs: u64 = args.next().and_then(|a| a.parse().ok()).unwrap_or(30);
    let dll = std::path::PathBuf::from(args.next().expect("Pfad zu hud.dll"));
    let Some(&mc) = gamemem::find_processes("Minecraft.Windows.exe").unwrap_or_default().first() else {
        return println!("kein Minecraft");
    };
    let link = hudlink::Client::open(mc).expect("kein HUD-Plugin");
    let mett = client().and_then(|p| unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, p) }.ok());
    let flags = CREATE_WAITABLE_TIMER_HIGH_RESOLUTION;
    let timer = unsafe { CreateWaitableTimerExW(None, PCWSTR::null(), flags, TIMER_ALL_ACCESS.0) }.unwrap();
    let hud = |out: &mut [u8; 24]| mett_inject::read_export(mc, &dll, s!("METT_HUD"), out).is_ok();
    let start = Instant::now();
    let (mut last, mut at) = (link.counts().0, Instant::now());
    let (mut gaps, mut spikes) = (vec![], vec![]);
    let mut c0 = mett.map_or(0, cpu);
    let (cpu0, mut t0) = (c0, Instant::now());
    let mut draw = vec![];
    while start.elapsed() < Duration::from_secs(secs) {
        unsafe {
            let _ = SetWaitableTimer(timer, &-5000, 0, None, None, false);
            WaitForSingleObject(timer, 10);
        }
        let n = link.counts().0;
        if n != last {
            let now = Instant::now();
            let ms = (now - at).as_secs_f32() * 1000.0 / n.wrapping_sub(last).max(1) as f32;
            gaps.push((start.elapsed().as_secs_f32(), ms));
            (last, at) = (n, now);
        }
        if t0.elapsed() >= Duration::from_millis(100) {
            if let Some(h) = mett {
                let c = cpu(h);
                spikes.push((start.elapsed().as_secs_f32(), (c - c0) as f32 / 1000.0));
                c0 = c;
            }
            let mut b = [0u8; 24];
            if hud(&mut b) {
                draw.push(u32::from_le_bytes(b[16..20].try_into().unwrap()) as f32 / 1e6);
            }
            t0 = Instant::now();
        }
    }
    let mut ms: Vec<f32> = gaps.iter().map(|g| g.1).collect();
    if ms.is_empty() {
        return println!("keine Bilder");
    }
    ms.sort_by(f32::total_cmp);
    let p = |q: f32| ms[((ms.len() - 1) as f32 * q) as usize];
    let mean = ms.iter().sum::<f32>() / ms.len() as f32;
    let med = p(0.5);
    let bad: Vec<_> = gaps.iter().filter(|g| g.1 > (med * 2.5).max(20.0)).collect();
    let used = mett.map_or(0, cpu) - cpu0;
    draw.sort_by(f32::total_cmp);
    println!(
        "{} Bilder, {:.0} FPS, Mitte {med:.2} ms, 1% {:.2}, 0.1% {:.2}, max {:.1}; Ruckler {}; Mett {:.2}% eines Kerns; Zeichnen im Mittel {:.3} ms",
        ms.len(),
        1000.0 / mean,
        p(0.99),
        p(0.999),
        ms[ms.len() - 1],
        bad.len(),
        used as f32 / 10_000.0 / secs as f32,
        draw.get(draw.len() / 2).copied().unwrap_or(0.0),
    );
    for g in bad.iter().take(20) {
        let near = spikes.iter().filter(|s| (s.0 - g.0).abs() < 0.25).map(|s| s.1).fold(0.0, f32::max);
        println!("  {:.2}s {:.0} ms, Mett rechnete dabei {near:.0} ms je 100 ms", g.0, g.1);
    }
}
