//! Anker: In den Funktionstabellen des HUD-Controllers merken kleine Fangstellen, welches Objekt aufgerufen wurde, und
//! springen ins Original weiter. Argumente, Stapel und Rückgabe bleiben unberührt. Von diesem Objekt aus findet der Client
//! alles Weitere über Verweise, ohne den ganzen Speicher zu durchsuchen. Beim Entladen kommt jede Tabelle zurück.
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, Ordering::SeqCst};
use windows::Win32::System::Memory::*;

/// Zuletzt aufgerufenes Objekt je Tabelle, für den Client lesbar.
#[unsafe(no_mangle)]
pub static METT_ANCHOR: [AtomicU64; SLOTS] = [const { AtomicU64::new(0) }; SLOTS];

/// Eine Stelle je Tabelle.
pub const SLOTS: usize = 64;

/// Stand beim Legen, für Client und Diagnose: fertig (alle Bits gesetzt), Einträge, Mikrosekunden.
#[unsafe(no_mangle)]
pub static METT_ANCHOR_INFO: [AtomicU64; 4] = [const { AtomicU64::new(0) }; 4];

/// So viele Einträge einer Tabelle höchstens.
const MOST: usize = 128;
const THUNK: usize = 32;

struct Hooked {
    slot: u64,
    original: u64,
    thunk: u64,
}

static HOOKED: Mutex<Vec<Hooked>> = Mutex::new(Vec::new());

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// `mov rax, ziel; mov [rax], rcx; mov rax, original; jmp rax`. `rax` ist beim Eintritt frei.
fn thunk(seen: u64, original: u64) -> [u8; THUNK] {
    let mut c = [0xCC; THUNK];
    c[0..2].copy_from_slice(&[0x48, 0xB8]);
    c[2..10].copy_from_slice(&seen.to_le_bytes());
    c[10..13].copy_from_slice(&[0x48, 0x89, 0x08]);
    c[13..15].copy_from_slice(&[0x48, 0xB8]);
    c[15..23].copy_from_slice(&original.to_le_bytes());
    c[23..25].copy_from_slice(&[0xFF, 0xE0]);
    c
}

/// Einträge von Funktionstabellen tauschen: (Stelle, neuer Wert). Die Tabellen liegen schreibgeschützt; entsperrt wird
/// je Speicherseite einmal, nicht je Eintrag und nicht der ganze Bereich dazwischen.
unsafe fn swap_all(writes: &[(u64, u64)]) -> bool {
    let mut pages: Vec<u64> = writes.iter().map(|w| w.0 & !0xFFF).collect();
    pages.sort_unstable();
    pages.dedup();
    let mut all = true;
    for page in pages {
        unsafe {
            let mut old = PAGE_PROTECTION_FLAGS::default();
            if VirtualProtect(page as *const _, 0x1000, PAGE_READWRITE, &mut old).is_err() {
                all = false;
                continue;
            }
            for (slot, value) in writes.iter().filter(|w| w.0 & !0xFFF == page) {
                AtomicU64::from_ptr(*slot as *mut u64).store(*value, SeqCst);
            }
            let mut ignored = PAGE_PROTECTION_FLAGS::default();
            let _ = VirtualProtect(page as *const _, 0x1000, old, &mut ignored);
        }
    }
    all
}

/// Fangstellen in die Tabellen legen; `is_function` prüft jeden Eintrag (zeigt er in Code des Spiels?). Zahl der
/// Einträge; schon gelegte zählen mit. Alle Tabellen werden in einem Stück entsperrt: Jeder Schutzwechsel hält alle
/// Kerne des Spiels kurz an.
pub fn install(tables: &[u64], is_function: &dyn Fn(u64) -> bool, word: &dyn Fn(u64) -> Option<u64>) -> u32 {
    let started = std::time::Instant::now();
    let mut hooked = lock(&HOOKED);
    if !hooked.is_empty() {
        return hooked.len() as u32;
    }
    // Erst sammeln: (Stelle, Original, Platz). Liegen Tabellen aneinander, zählt jede Stelle einmal.
    let mut taken = std::collections::HashSet::new();
    let mut all: Vec<(u64, u64, usize)> = vec![];
    for (k, table) in tables.iter().take(METT_ANCHOR.len()).enumerate() {
        let entries = (0..MOST)
            .map(|i| table + i as u64 * 8)
            .map_while(|slot| word(slot).filter(|f| is_function(*f)).map(|f| (slot, f)));
        all.extend(entries.filter(|(slot, _)| taken.insert(*slot)).map(|(slot, f)| (slot, f, k)));
    }
    METT_ANCHOR_INFO[1].store(all.len() as u64, SeqCst);
    if all.is_empty() {
        METT_ANCHOR_INFO[0].store(u64::MAX, SeqCst);
        return 0;
    }
    let size = all.len() * THUNK;
    let code = unsafe { VirtualAlloc(None, size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as *mut u8;
    if code.is_null() {
        return 0;
    }
    for (i, (_, original, k)) in all.iter().enumerate() {
        let c = thunk(METT_ANCHOR[*k].as_ptr() as u64, *original);
        unsafe { std::ptr::copy_nonoverlapping(c.as_ptr(), code.add(i * THUNK), THUNK) };
    }
    let mut old = PAGE_PROTECTION_FLAGS::default();
    if unsafe { VirtualProtect(code as *const _, size, PAGE_EXECUTE_READ, &mut old) }.is_err() {
        return 0;
    }
    let now: Vec<Hooked> = all
        .into_iter()
        .enumerate()
        .map(|(i, (slot, original, _))| Hooked { slot, original, thunk: code as u64 + (i * THUNK) as u64 })
        .collect();
    let writes: Vec<(u64, u64)> = now.iter().map(|h| (h.slot, h.thunk)).collect();
    if unsafe { swap_all(&writes) } {
        hooked.extend(now);
    }
    METT_ANCHOR_INFO[0].store(u64::MAX, SeqCst);
    METT_ANCHOR_INFO[1].store(hooked.len() as u64, SeqCst);
    METT_ANCHOR_INFO[2].store(started.elapsed().as_micros() as u64, SeqCst);
    hooked.len() as u32
}

/// Zuletzt aufgerufenes Objekt je Eintrag einer weiteren Tabelle (`catch_table`), für den Client lesbar.
#[unsafe(no_mangle)]
pub static METT_CATCH: [AtomicU64; CATCH] = [const { AtomicU64::new(0) }; CATCH];

/// So viele Einträge hat eine weitere Tabelle höchstens.
pub const CATCH: usize = 32;

/// Fangstellen in eine weitere Tabelle: je Eintrag eine eigene Stelle in `METT_CATCH`. Gelegt wird nur einmal.
pub fn catch_table(table: u64, is_function: &dyn Fn(u64) -> bool, word: &dyn Fn(u64) -> Option<u64>) -> u32 {
    static DONE: Mutex<bool> = Mutex::new(false);
    let mut done = lock(&DONE);
    if *done {
        return 0;
    }
    let entries: Vec<(u64, u64)> = (0..CATCH)
        .map(|i| table + i as u64 * 8)
        .map_while(|slot| word(slot).filter(|f| is_function(*f)).map(|f| (slot, f)))
        .collect();
    if entries.is_empty() {
        return 0;
    }
    let size = entries.len() * THUNK;
    let code = unsafe { VirtualAlloc(None, size, MEM_COMMIT | MEM_RESERVE, PAGE_READWRITE) } as *mut u8;
    if code.is_null() {
        return 0;
    }
    for (i, (_, original)) in entries.iter().enumerate() {
        let c = thunk(METT_CATCH[i].as_ptr() as u64, *original);
        unsafe { std::ptr::copy_nonoverlapping(c.as_ptr(), code.add(i * THUNK), THUNK) };
    }
    let mut old = PAGE_PROTECTION_FLAGS::default();
    if unsafe { VirtualProtect(code as *const _, size, PAGE_EXECUTE_READ, &mut old) }.is_err() {
        return 0;
    }
    let now: Vec<Hooked> = entries
        .into_iter()
        .enumerate()
        .map(|(i, (slot, original))| Hooked { slot, original, thunk: code as u64 + (i * THUNK) as u64 })
        .collect();
    let writes: Vec<(u64, u64)> = now.iter().map(|h| (h.slot, h.thunk)).collect();
    if !unsafe { swap_all(&writes) } {
        return 0;
    }
    let n = now.len() as u32;
    lock(&HOOKED).extend(now);
    *done = true;
    n
}

/// Alles zurück. Die Fangstellen selbst bleiben im Speicher: Ein Aufruf könnte gerade hindurchlaufen.
pub fn remove() {
    let hooked: Vec<Hooked> = lock(&HOOKED).drain(..).collect();
    // Nur, was noch unsere Fangstelle ist; je Tabelle ein Stück.
    let back: Vec<(u64, u64)> = hooked
        .iter()
        .filter(|h| unsafe { AtomicU64::from_ptr(h.slot as *mut u64).load(SeqCst) } == h.thunk)
        .map(|h| (h.slot, h.original))
        .collect();
    unsafe { swap_all(&back) };
    METT_ANCHOR.iter().for_each(|a| a.store(0, SeqCst));
    METT_CATCH.iter().for_each(|a| a.store(0, SeqCst));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[repr(C)]
    struct Object {
        table: *const u64,
        value: u64,
    }

    #[inline(never)]
    unsafe extern "system" fn get(this: *const Object, add: u64) -> u64 {
        unsafe { (*this).value + add }
    }

    #[test]
    fn fangstelle_merkt_objekt_und_ruft_original() {
        // Eigene Tabelle im beschreibbaren Speicher, wie die des Spiels aufgebaut.
        let table = Box::leak(Box::new([get as *const () as u64, 0u64]));
        let object = Object { table: table.as_ptr(), value: 40 };
        let n = install(&[table.as_ptr() as u64], &|f| f == get as *const () as u64, &|at| {
            Some(unsafe { *(at as *const u64) })
        });
        assert_eq!(n, 1);
        assert_ne!(table[0], get as *const () as u64);
        let f: unsafe extern "system" fn(*const Object, u64) -> u64 =
            unsafe { std::mem::transmute(*object.table as usize) };
        assert_eq!(unsafe { f(&object, 2) }, 42);
        assert_eq!(METT_ANCHOR[0].load(SeqCst), &object as *const Object as u64);
        remove();
        assert_eq!(table[0], get as *const () as u64);
        assert_eq!(METT_ANCHOR[0].load(SeqCst), 0);
    }
}
