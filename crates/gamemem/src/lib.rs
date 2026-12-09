//! Einziger Ort mit Zugriff auf fremden Prozessspeicher. Liest nur.
use windows::Win32::Foundation::{CloseHandle, ERROR_PARTIAL_COPY, HANDLE};
use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
use windows::Win32::System::Diagnostics::ToolHelp::*;
use windows::Win32::System::Memory::*;
use windows::Win32::System::Threading::*;
use windows::core::Result;

pub mod attributes;
pub mod chat;
pub mod commands;
pub mod inventory;
pub mod model;
pub mod options;
pub mod players;
pub mod rotation;
pub mod server;
pub mod sheets;
pub mod uisizes;
pub mod uitree;

/// Alle Prozesse mit diesem Dateinamen.
pub fn find_processes(exe: &str) -> Result<Vec<u32>> {
    let mut found = vec![];
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let mut e = PROCESSENTRY32W { dwSize: size_of::<PROCESSENTRY32W>() as u32, ..Default::default() };
        let mut ok = Process32FirstW(snap, &mut e).is_ok();
        while ok {
            let len = e.szExeFile.iter().position(|c| *c == 0).unwrap_or(e.szExeFile.len());
            if String::from_utf16_lossy(&e.szExeFile[..len]).eq_ignore_ascii_case(exe) {
                found.push(e.th32ProcessID);
            }
            ok = Process32NextW(snap, &mut e).is_ok();
        }
        let _ = CloseHandle(snap);
    }
    Ok(found)
}

/// Adressbereich des Programms.
pub fn image_range(pid: u32) -> Result<std::ops::Range<u64>> {
    let m = first_module(pid)?;
    Ok(m.modBaseAddr as u64..m.modBaseAddr as u64 + m.modBaseSize as u64)
}

fn first_module(pid: u32) -> Result<MODULEENTRY32W> {
    let mut m = MODULEENTRY32W { dwSize: size_of::<MODULEENTRY32W>() as u32, ..Default::default() };
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPMODULE, pid)?;
        // Das erste Modul ist das Programm selbst.
        let first = Module32FirstW(snap, &mut m);
        let _ = CloseHandle(snap);
        first?;
    }
    Ok(m)
}

/// Abbild des Programms, wie es im Speicher liegt, mit Anfangsadresse.
pub fn image(pid: u32) -> Result<(u64, Vec<u8>)> {
    let m = first_module(pid)?;
    let reader = Reader::open(pid)?;
    let (base, mut bytes) = (m.modBaseAddr as usize, vec![0u8; m.modBaseSize as usize]);
    // Einzelne Seiten dürfen fehlen.
    for (i, page) in bytes.chunks_mut(4096).enumerate() {
        let _ = reader.read(base + i * 4096, page);
    }
    Ok((base as u64, bytes))
}

pub struct Reader(HANDLE);

impl Reader {
    pub fn open(pid: u32) -> Result<Self> {
        unsafe { OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_LIMITED_INFORMATION, false, pid).map(Self) }
    }

    /// Zusätzlich mit Auskunft über Speicherbereiche, weiterhin nur lesend.
    pub fn open_for_scan(pid: u32) -> Result<Self> {
        unsafe { OpenProcess(PROCESS_VM_READ | PROCESS_QUERY_INFORMATION, false, pid).map(Self) }
    }

    /// Kennung des gelesenen Prozesses.
    pub fn pid(&self) -> u32 {
        unsafe { windows::Win32::System::Threading::GetProcessId(self.0) }
    }

    /// Private, beschreibbare Bereiche (dort liegen Spieldaten), höchstens 4 MB je Stück.
    pub fn writable_regions(&self) -> Vec<(usize, usize)> {
        let mut found = vec![];
        let mut at = 0usize;
        let mut info = MEMORY_BASIC_INFORMATION::default();
        let size = size_of::<MEMORY_BASIC_INFORMATION>();
        while unsafe { VirtualQueryEx(self.0, Some(at as *const _), &mut info, size) } == size {
            let start = info.BaseAddress as usize;
            if info.State == MEM_COMMIT && info.Type == MEM_PRIVATE && info.Protect == PAGE_READWRITE {
                let step = 4 << 20;
                found.extend((0..info.RegionSize).step_by(step).map(|o| (start + o, step.min(info.RegionSize - o))));
            }
            match start.checked_add(info.RegionSize) {
                Some(next) if next > at => at = next,
                _ => break,
            }
        }
        found
    }

    pub fn read(&self, address: usize, buf: &mut [u8]) -> Result<()> {
        let mut n = 0;
        unsafe {
            ReadProcessMemory(self.0, address as *const _, buf.as_mut_ptr().cast(), buf.len(), Some(&mut n))?;
        }
        if n == buf.len() { Ok(()) } else { Err(ERROR_PARTIAL_COPY.into()) }
    }
}

// Nur lesende Aufrufe auf einem Prozess-Handle; Windows erlaubt sie aus mehreren Threads.
unsafe impl Send for Reader {}
unsafe impl Sync for Reader {}

impl Reader {
    /// Geht alle beschreibbaren Bereiche mit mehreren Threads durch. `f` bekommt Adresse und Inhalt.
    #[track_caller]
    pub fn scan<T: Send>(&self, f: &(dyn Fn(usize, &[u8]) -> Vec<T> + Sync)) -> Vec<T> {
        let from = std::panic::Location::caller();
        if scans::stopped() {
            return vec![];
        }
        // Immer nur eine Suche zugleich, mit Pause danach: Das Spiel bekommt den Speicher und die Kerne zurück.
        let _turn = scans::turn();
        let started = std::time::Instant::now();
        let found = self.scan_all(f);
        scans::note(from, started);
        found
    }

    fn scan_all<T: Send>(&self, f: &(dyn Fn(usize, &[u8]) -> Vec<T> + Sync)) -> Vec<T> {
        // Dem Spiel bleiben genug Kerne.
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let threads = (cores / 8).clamp(1, 2);
        let regions = self.writable_regions();
        let next = std::sync::atomic::AtomicUsize::new(0);
        std::thread::scope(|t| {
            let work = || {
                // Das Spiel geht vor.
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_LOWEST);
                }
                let (mut out, mut buf) = (vec![], vec![]);
                while let Some((at, size)) =
                    regions.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).filter(|_| !scans::stopped())
                {
                    buf.resize(*size, 0);
                    if self.read(*at, &mut buf).is_ok() {
                        out.extend(f(*at, &buf));
                    }
                }
                out
            };
            let handles: Vec<_> = (0..threads).map(|_| t.spawn(work)).collect();
            handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
        })
    }
}

/// Wann und von wo der ganze Speicher durchsucht wurde. Nur für die Diagnose, nur im Arbeitsspeicher.
pub mod scans {
    use std::panic::Location;
    use std::sync::Mutex;
    use std::time::{Duration, Instant};

    const KEEP: Duration = Duration::from_secs(300);
    static ALL: Mutex<Vec<(Instant, &'static str, u32, Duration)>> = Mutex::new(Vec::new());
    /// Ende und Dauer der letzten Suche.
    static LAST: Mutex<Option<(Instant, Duration)>> = Mutex::new(None);
    static TURN: Mutex<()> = Mutex::new(());
    static STOP: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// Das Programm endet: Ab jetzt findet jede Suche sofort nichts.
    pub fn stop() {
        STOP.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn stopped() -> bool {
        STOP.load(std::sync::atomic::Ordering::SeqCst)
    }
    /// Nach einer Suche so viel länger Pause, als sie gedauert hat; höchstens ein Siebtel der Zeit wird gesucht.
    const PAUSE: u32 = 6;
    const LONGEST: Duration = Duration::from_secs(3);

    pub(crate) fn turn() -> std::sync::MutexGuard<'static, ()> {
        let guard = TURN.lock().unwrap_or_else(|e| e.into_inner());
        let last = *LAST.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((end, took)) = last {
            let until = end + (took * PAUSE).min(LONGEST);
            while Instant::now() < until && !stopped() {
                std::thread::sleep(Duration::from_millis(20));
            }
        }
        guard
    }

    pub(crate) fn note(from: &'static Location<'static>, started: Instant) {
        let mut all = ALL.lock().unwrap_or_else(|e| e.into_inner());
        all.retain(|s| s.0.elapsed() < KEEP);
        all.push((started, from.file(), from.line(), started.elapsed()));
        *LAST.lock().unwrap_or_else(|e| e.into_inner()) = Some((Instant::now(), started.elapsed()));
    }

    /// Die letzten fünf Minuten je Aufrufer: Anzahl und Zeit, die meiste zuerst.
    pub fn report() -> String {
        let all = ALL.lock().unwrap_or_else(|e| e.into_inner());
        let mut by: Vec<(String, u32, Duration)> = vec![];
        for (_, file, line, took) in all.iter().filter(|s| s.0.elapsed() < KEEP) {
            let name = format!("{}:{line}", file.rsplit(['/', '\\']).next().unwrap_or(file));
            match by.iter_mut().find(|b| b.0 == name) {
                Some(b) => (b.1, b.2) = (b.1 + 1, b.2 + *took),
                None => by.push((name, 1, *took)),
            }
        }
        by.sort_by_key(|b| std::cmp::Reverse(b.2));
        let total: Duration = by.iter().map(|b| b.2).sum();
        let top: Vec<String> =
            by.iter().take(6).map(|b| format!("{} {}× {:.1}s", b.0, b.1, b.2.as_secs_f32())).collect();
        format!(
            "{:.1}s in 5 min; {}",
            total.as_secs_f32(),
            if top.is_empty() { "keine".into() } else { top.join(", ") }
        )
    }
}

impl Drop for Reader {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn liest_bekannten_wert() {
        let value = std::hint::black_box(0x4d45_5454_u32);
        let mut b = [0; 4];
        Reader::open(std::process::id()).unwrap().read(&raw const value as usize, &mut b).unwrap();
        assert_eq!(u32::from_ne_bytes(b), value);
    }

    #[test]
    fn findet_eigenen_speicher() {
        let v = std::hint::black_box(vec![7u8; 4096]);
        let r = Reader::open_for_scan(std::process::id()).unwrap();
        let at = v.as_ptr() as usize;
        assert!(r.writable_regions().iter().any(|(s, n)| (*s..s + n).contains(&at)));
    }

    #[test]
    fn suche_in_mehreren_threads_findet_alles_einmal() {
        // Eigener Bereich, den sonst niemand verändert.
        let page = unsafe { VirtualAlloc(None, 8 << 20, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) };
        let mark = 0x4D45_5454_5343_414Eu64 ^ std::process::id() as u64;
        let spots = [0usize, 4 << 20, (8 << 20) - 8].map(|o| page as usize + o);
        spots.iter().for_each(|s| unsafe { (*s as *mut u64).write_volatile(mark) });
        let r = Reader::open_for_scan(std::process::id()).unwrap();
        let hits = r.scan(&|at, b| {
            let words = b.as_chunks::<8>().0.iter().enumerate();
            words.filter(|(_, w)| u64::from_le_bytes(**w) == mark).map(|(i, _)| at + i * 8).collect()
        });
        assert!(spots.iter().all(|s| hits.iter().filter(|h| *h == s).count() == 1));
    }

    #[test]
    fn ungueltige_adresse_ist_fehler() {
        assert!(Reader::open(std::process::id()).unwrap().read(8, &mut [0; 4]).is_err());
    }
}
