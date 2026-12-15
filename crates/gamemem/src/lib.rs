//! Zugriff auf den Speicher des Spiels von außen. Liest nur. Gesucht wird nicht mehr im ganzen Speicher, sondern nur in
//! dem, was von den Wurzeln aus über Verweise erreichbar ist (siehe `roots`).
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
/// Das Programmabbild des Spiels, einmal je Spielstart gelesen und dann geteilt (gut 300 MB). In den ersten Sekunden
/// nach dem Start ist es noch nicht vollständig; dann wird es nicht behalten.
pub fn image(pid: u32) -> Result<(u64, std::sync::Arc<Vec<u8>>)> {
    let mut kept = KEPT.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((p, base, bytes)) = kept.as_ref()
        && *p == pid
    {
        return Ok((*base, bytes.clone()));
    }
    let m = first_module(pid)?;
    let reader = Reader::open(pid)?;
    let (base, mut bytes) = (m.modBaseAddr as usize, vec![0u8; m.modBaseSize as usize]);
    // Am Stück lesen; was nicht geht, seitenweise. Einzelne Seiten dürfen fehlen.
    for (i, part) in bytes.chunks_mut(1 << 20).enumerate() {
        let at = base + i * (1 << 20);
        if reader.read(at, part).is_err() {
            for (k, page) in part.chunks_mut(4096).enumerate() {
                let _ = reader.read(at + k * 4096, page);
            }
        }
    }
    let bytes = std::sync::Arc::new(bytes);
    if reader.age().is_some_and(|a| a > std::time::Duration::from_secs(20)) {
        *kept = Some((pid, base as u64, bytes.clone()));
    }
    Ok((base as u64, bytes))
}

/// Process, start, content of the program image kept by [`image`].
type Kept = (u32, u64, std::sync::Arc<Vec<u8>>);
static KEPT: std::sync::Mutex<Option<Kept>> = std::sync::Mutex::new(None);

/// Drop the kept image, the next [`image`] reads it again. Needed when something was not found: descriptions of game
/// components live in the writable section and are created only when the game first uses them (e.g. on entering the
/// first world), so an image read in the main menu lacks them for good.
pub fn forget_image() {
    *KEPT.lock().unwrap_or_else(|e| e.into_inner()) = None;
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

    /// Seit wann der Prozess läuft.
    pub fn age(&self) -> Option<std::time::Duration> {
        let (mut created, mut a, mut b, mut c) = Default::default();
        unsafe { GetProcessTimes(self.0, &mut created, &mut a, &mut b, &mut c) }.ok()?;
        let created: windows::Win32::Foundation::FILETIME = created;
        let since = ((created.dwHighDateTime as u64) << 32 | created.dwLowDateTime as u64) / 10;
        let now = unsafe { windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime() };
        let now = ((now.dwHighDateTime as u64) << 32 | now.dwLowDateTime as u64) / 10;
        Some(std::time::Duration::from_micros(now.checked_sub(since)?))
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
    /// Sucht in allem, was von den Wurzeln aus erreichbar ist. `f` bekommt Adresse und Inhalt je Block. Ohne Wurzel gibt
    /// es nichts: Durch den ganzen Speicher wird nie gesucht.
    #[track_caller]
    pub fn scan<T: Send>(&self, f: &(dyn Fn(usize, &[u8]) -> Vec<T> + Sync)) -> Vec<T> {
        let from = std::panic::Location::caller();
        if roots::tools() {
            return self.everything(f);
        }
        let roots = roots::get(self.pid());
        if scans::stopped() || roots.is_empty() {
            return vec![];
        }
        let _turn = scans::turn();
        let started = std::time::Instant::now();
        let snap = roots::snapshot(self, &roots);
        let found = snap.iter().flat_map(|(at, b)| f(*at, b)).collect();
        scans::note(from, started);
        found
    }

    /// Nur für Entwicklerwerkzeuge (`roots::for_tools`): der ganze Speicher, wie früher. Mett selbst sucht so nie.
    fn everything<T: Send>(&self, f: &(dyn Fn(usize, &[u8]) -> Vec<T> + Sync)) -> Vec<T> {
        let mut out = vec![];
        for (at, size) in self.writable_regions() {
            let mut buf = vec![0u8; size];
            if self.read(at, &mut buf).is_ok() {
                out.extend(f(at, &buf));
            }
        }
        out
    }

    /// Private, beschreibbare Bereiche am Stück: Anfang und Ende, aufsteigend.
    fn heap(&self) -> Vec<(u64, u64)> {
        let mut found = vec![];
        let mut at = 0usize;
        let mut info = MEMORY_BASIC_INFORMATION::default();
        let size = size_of::<MEMORY_BASIC_INFORMATION>();
        while unsafe { VirtualQueryEx(self.0, Some(at as *const _), &mut info, size) } == size {
            let start = info.BaseAddress as usize;
            if info.State == MEM_COMMIT && info.Type == MEM_PRIVATE && info.Protect == PAGE_READWRITE {
                found.push((start as u64, (start + info.RegionSize) as u64));
            }
            match start.checked_add(info.RegionSize) {
                Some(next) if next > at => at = next,
                _ => break,
            }
        }
        found
    }

    /// Von den Wurzeln aus den Verweisen folgen, nahe zuerst. Gelesen wird je Verweis ein Fenster ab der Stelle, auf die er
    /// zeigt, und jede Liste (Anfang, Ende, Platz wie bei C++) ganz. Was sich überlappt, wird am Ende zu Stücken
    /// zusammengefasst, damit kein Abgleich etwas doppelt sieht.
    fn walk(&self, roots: &[u64]) -> Vec<(usize, Vec<u8>)> {
        let heap = self.heap();
        let region = |p: u64| {
            let i = heap.partition_point(|r| r.0 <= p);
            (i > 0 && p < heap[i - 1].1).then(|| heap[i - 1])
        };
        let budget = roots::limit() * roots::BLOCK;
        let cores = std::thread::available_parallelism().map_or(4, |n| n.get());
        let threads = (cores / 4).clamp(1, 6);
        let mut seen: std::collections::HashSet<u64> = roots.iter().copied().collect();
        // Ebene für Ebene: (Anfang, Länge).
        // Wurzeln sind oft große Objekte mit vielen Feldern, etwa die Einstellungen.
        let mut level: Vec<(u64, u64)> = roots.iter().map(|r| (*r, roots::ROOT_WINDOW as u64)).collect();
        let mut pieces: Vec<(u64, Vec<u8>)> = vec![];
        let mut total = 0usize;
        for depth in 0..=roots::DEPTH {
            if level.is_empty() || total >= budget || scans::stopped() {
                break;
            }
            let follow = depth < roots::DEPTH;
            let next = std::sync::atomic::AtomicUsize::new(0);
            let work = || {
                unsafe {
                    let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_BELOW_NORMAL);
                }
                let mut got: Vec<Read> = vec![];
                while let Some((at, len)) = level.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)).copied()
                {
                    let Some((_, end)) = region(at) else { continue };
                    let mut buf = vec![0u8; len.min(end - at) as usize];
                    if self.read(at as usize, &mut buf).is_err() {
                        continue;
                    }
                    let mut out = vec![];
                    if follow {
                        let words: Vec<u64> = buf.as_chunks::<8>().0.iter().map(|w| u64::from_le_bytes(*w)).collect();
                        for (k, v) in words.iter().copied().enumerate() {
                            if v < 0x10000 || !v.is_multiple_of(8) {
                                continue;
                            }
                            let Some(reg) = region(v) else { continue };
                            // Liste wie bei C++ (Anfang, Ende, Platz): ganz lesen, nicht nur den Anfang.
                            let list = match (words.get(k + 1).copied(), words.get(k + 2).copied()) {
                                (Some(e), Some(cap))
                                    if v < e && e <= cap && cap <= reg.1 && e - v <= roots::MOST_LIST as u64 =>
                                {
                                    e - v
                                }
                                _ => 0,
                            };
                            out.push((v, list.max(roots::WINDOW as u64)));
                        }
                    }
                    got.push((at, buf, out));
                }
                got
            };
            let results: Vec<_> = std::thread::scope(|t| {
                let handles: Vec<_> = (0..threads).map(|_| t.spawn(work)).collect();
                handles.into_iter().flat_map(|h| h.join().unwrap_or_default()).collect()
            });
            let mut upcoming = vec![];
            for (at, buf, out) in results {
                total += buf.len();
                pieces.push((at, buf));
                upcoming.extend(out.into_iter().filter(|(v, _)| seen.insert(*v)));
            }
            // Nicht mehr annehmen, als noch gelesen werden darf.
            let room = budget.saturating_sub(total) / roots::WINDOW;
            upcoming.truncate(room);
            level = upcoming;
        }
        merge(pieces)
    }
}

/// Gelesenes Stück: Anfang, Inhalt, Verweise darin (Ziel, wie viel dort zu lesen ist).
type Read = (u64, Vec<u8>, Vec<(u64, u64)>);

/// Überlappende Stücke zu einem zusammenfassen; Ergebnis aufsteigend und ohne Überschneidung.
fn merge(mut pieces: Vec<(u64, Vec<u8>)>) -> Vec<(usize, Vec<u8>)> {
    pieces.sort_by_key(|p| p.0);
    let mut out: Vec<(usize, Vec<u8>)> = vec![];
    for (at, bytes) in pieces {
        if let Some((start, buf)) = out.last_mut() {
            let end = *start as u64 + buf.len() as u64;
            if at <= end {
                let skip = (end - at) as usize;
                if skip < bytes.len() {
                    buf.extend_from_slice(&bytes[skip..]);
                }
                continue;
            }
        }
        out.push((at as usize, bytes));
    }
    out
}

/// Wurzeln: Objekte des Spiels, die ein Plugin im Spiel eingefangen hat (der HUD-Controller und die Spielinstanz).
/// Gelten nur für den laufenden Prozess.
pub mod roots {
    use super::Reader;
    use std::sync::{Arc, Mutex};
    use std::time::{Duration, Instant};

    /// Höchstens so viel wird gelesen (Blöcke dieser Größe), höchstens so viele Verweise weit; je Verweis ein Fenster.
    pub(crate) const BLOCK: usize = 0x4000;
    pub(crate) const WINDOW: usize = 0x400;
    pub(crate) const ROOT_WINDOW: usize = 0x4000;
    pub(crate) const MOST_BLOCKS: usize = 12288;
    static LIMIT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(MOST_BLOCKS);

    /// Für Messungen: so viele Blöcke höchstens.
    pub fn set_limit(blocks: usize) {
        LIMIT.store(blocks, std::sync::atomic::Ordering::SeqCst);
        *READ.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }

    pub(crate) fn limit() -> usize {
        LIMIT.load(std::sync::atomic::Ordering::SeqCst)
    }
    pub(crate) const DEPTH: u32 = 4;
    /// Längere Listen werden nicht ganz gelesen.
    pub(crate) const MOST_LIST: usize = 512 << 10;
    /// So lange nutzen alle Suchen dasselbe Gelesene.
    const FRESH: Duration = Duration::from_secs(10);

    type Blocks = Arc<Vec<(usize, Vec<u8>)>>;

    /// Je Gruppe (etwa „anker“, „figur“) Prozess und Wurzeln.
    static ROOTS: Mutex<Vec<(&'static str, u32, Vec<u64>)>> = Mutex::new(Vec::new());
    /// Prozess, Wurzeln, Zeitpunkt und Gelesenes.
    type Read = (u32, Vec<u64>, Instant, Blocks);
    static READ: Mutex<Option<Read>> = Mutex::new(None);

    static TOOLS: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

    /// Nur für Entwicklerwerkzeuge: wieder im ganzen Speicher suchen, um Wege zu bestimmen.
    pub fn for_tools() {
        TOOLS.store(true, std::sync::atomic::Ordering::SeqCst);
    }

    pub(crate) fn tools() -> bool {
        TOOLS.load(std::sync::atomic::Ordering::SeqCst)
    }

    /// Wurzeln des Ankers für einen Prozess; leer heißt: keine Suche.
    pub fn set(pid: u32, roots: Vec<u64>) {
        set_group(pid, "anker", roots);
    }

    /// Wurzeln einer Gruppe ersetzen. Ohne Wurzeln des Ankers wird trotzdem nichts gesucht.
    pub fn set_group(pid: u32, group: &'static str, roots: Vec<u64>) {
        let mut r = ROOTS.lock().unwrap_or_else(|e| e.into_inner());
        r.retain(|(g, p, _)| *g != group && *p == pid);
        if !roots.is_empty() {
            r.push((group, pid, roots));
        }
    }

    pub fn get(pid: u32) -> Vec<u64> {
        let r = ROOTS.lock().unwrap_or_else(|e| e.into_inner());
        if !r.iter().any(|(g, p, _)| *g == "anker" && *p == pid) {
            return vec![];
        }
        let mut all: Vec<u64> =
            r.iter().filter(|(_, p, _)| *p == pid).flat_map(|(_, _, v)| v.iter().copied()).collect();
        all.dedup();
        all
    }

    /// Das Gelesene der letzten Sekunden oder neu.
    pub(crate) fn snapshot(r: &Reader, roots: &[u64]) -> Blocks {
        let pid = r.pid();
        let mut read = READ.lock().unwrap_or_else(|e| e.into_inner());
        if let Some((p, v, at, blocks)) = read.as_ref()
            && *p == pid
            && v == roots
            && at.elapsed() < FRESH
        {
            return blocks.clone();
        }
        let blocks: Blocks = Arc::new(r.walk(roots));
        *read = Some((pid, roots.to_vec(), Instant::now(), blocks.clone()));
        blocks
    }

    /// Größe des zuletzt Gelesenen, für die Diagnose.
    pub fn report() -> String {
        let read = READ.lock().unwrap_or_else(|e| e.into_inner());
        match read.as_ref() {
            Some((_, v, at, b)) => format!(
                "{} Wurzeln, {} Blöcke ({} MB) vor {:.0} s",
                v.len(),
                b.len(),
                b.iter().map(|x| x.1.len()).sum::<usize>() >> 20,
                at.elapsed().as_secs_f32()
            ),
            None if get_any() => "Wurzeln da, noch nichts gelesen".into(),
            None => "keine Wurzel".into(),
        }
    }

    fn get_any() -> bool {
        !ROOTS.lock().unwrap_or_else(|e| e.into_inner()).is_empty()
    }
}

/// Wann und von wo gesucht wurde. Nur für die Diagnose, nur im Arbeitsspeicher.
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
    fn sucht_nur_was_von_den_wurzeln_erreichbar_ist() {
        // Drei eigene Bereiche: die Wurzel zeigt auf A, A auf B; C erreicht niemand.
        let alloc = || unsafe { VirtualAlloc(None, 1 << 16, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as *mut u64;
        let (root, a, b, c) = (alloc(), alloc(), alloc(), alloc());
        let mark = 0x4D45_5454_5343_414Eu64 ^ std::process::id() as u64;
        unsafe {
            root.write_volatile(a as u64);
            a.add(1).write_volatile(b as u64);
            a.add(5).write_volatile(mark);
            b.add(9).write_volatile(mark);
            c.add(3).write_volatile(mark);
        }
        let r = Reader::open_for_scan(std::process::id()).unwrap();
        let find = || {
            r.scan(&|at, buf| {
                let words = buf.as_chunks::<8>().0.iter().enumerate();
                words.filter(|(_, w)| u64::from_le_bytes(**w) == mark).map(|(i, _)| at + i * 8).collect::<Vec<_>>()
            })
        };
        assert!(find().is_empty(), "ohne Wurzel wird nichts gesucht");
        roots::set(std::process::id(), vec![root as u64]);
        let mut hits = find();
        hits.sort_unstable();
        let mut want = unsafe { [a.add(5) as usize, b.add(9) as usize] };
        want.sort_unstable();
        assert_eq!(hits, want);
        roots::set(std::process::id(), vec![]);
    }

    #[test]
    fn ungueltige_adresse_ist_fehler() {
        assert!(Reader::open(std::process::id()).unwrap().read(8, &mut [0; 4]).is_err());
    }
}
