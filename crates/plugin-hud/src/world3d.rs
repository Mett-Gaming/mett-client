//! Zeichnen in der Welt mit Minecrafts eigenem Renderer (Test, Feature `welt3d`). Die Stellen findet der Client
//! (`compat::world3d`) und gibt sie über die Verbindung.
//!
//! - Das Plugin trägt sich in den Platz von `InGamePlayScreen::render` in dessen Funktionstabelle ein. Nur von dort
//!   aus (über `_renderLevel`) läuft das eigentliche Zeichnen der Welt.
//! - Dieses (`LevelRenderer::renderLevel`) ruft das Spiel direkt auf; es wird umgeleitet. Umgeleitet und
//!   zurückgebaut wird nur, während der Zeichen-Thread in unserem `render` vor dem Original steht oder das Entladen
//!   die Sperre hält: Dann ist sicher niemand in den geänderten Bytes.
//! - Nach Minecrafts eigenem Zeichnen der Welt, solange Kamera und Tiefe noch gelten, zeichnet es Linien über den
//!   Tessellator des `ScreenContext` mit dem Material `selection_overlay`; die Verdeckung macht dann das Spiel.
//!
//! Gezeichnet werden die Linien mit Tiefe aus der Szene des Clients (z. B. Chunk-Grenzen), je Farbe ein Durchgang.
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::SeqCst};
use windows::Win32::System::Memory::*;

/// Abstände im `ScreenContext` (gemessen mit 1.26.70): Zeiger auf die Farbe und auf den Tessellator.
const COLOR: u64 = 0x30;
const TESSELLATOR: u64 = 0xB0;
/// Art „Linien“ für `Tessellator::begin`.
const LINES: u8 = 4;
/// Kamera des Bilds (gemessen mit 1.26.70, wie Latite, dort 8 Byte früher): `LevelRenderer` → Spielerteil → Position.
/// Minecraft zeichnet relativ zu ihr; das Auge der Figur weicht davon ab (Wackeln beim Gehen, anderer Zeitpunkt).
const LEVEL_PLAYER: u64 = 0x488;
const CAMERA: u64 = 0x660;
/// Weiter weg vom Auge ist es nicht die Kamera.
const CAMERA_NEAR: f32 = 4.0;

/// [gezeichnete Bilder, Haken gelegt, Material angelegt, ohne Auge, ohne Kontext, ohne Linien, Aufrufe,
/// umgeleitet, fremder Tessellator, zuletzt gesehener `LevelRenderer` (nur zum Messen)].
#[unsafe(no_mangle)]
pub static METT_WORLD3D: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];

/// Stellen: Tabellenplatz, Abschicken, begin, vertex, Material, Gruppe, Kennung, Zeichnen der Welt, verschiebbare Bytes.
static SPOTS: [AtomicU64; 9] = [const { AtomicU64::new(0) }; 9];
/// Umleitung des Weltzeichnens: Rücksprungstelle (0: keine) und die Bytes, die vorher dort standen.
static TRAMPOLINE: AtomicUsize = AtomicUsize::new(0);
static PATCH: Mutex<Option<Vec<u8>>> = Mutex::new(None);
/// Tessellator aus dem Kontext von `render`; das Weltzeichnen muss denselben haben.
static OUTER_TESS: AtomicU64 = AtomicU64::new(0);
const JUMP: usize = 14;
static SLOT: AtomicUsize = AtomicUsize::new(0);
static OLD: AtomicUsize = AtomicUsize::new(0);
static INSIDE: AtomicU64 = AtomicU64::new(0);
/// Beim Entladen gesetzt: Ein Bild, das gerade noch gezeichnet wird, hängt sich nicht wieder ein.
static STOPPED: AtomicBool = AtomicBool::new(false);
/// Einhängen und Aushängen nie gleichzeitig.
static SWAP: Mutex<()> = Mutex::new(());
/// Auge, für Linien relativ zur Kamera.
static EYE: Mutex<Option<[f32; 3]>> = Mutex::new(None);
/// Weltlinien: von, bis, Farbe, verdeckt.
type Line = ([f32; 3], [f32; 3], [f32; 4], bool);
static LINES_NOW: Mutex<Vec<Line>> = Mutex::new(Vec::new());

/// Kann das Plugin in der Welt zeichnen? Dann fallen Linien mit Tiefe aus dem Bild weg.
pub fn active() -> bool {
    SLOT.load(SeqCst) != 0 && TRAMPOLINE.load(SeqCst) != 0
}

/// Linien für die nächsten Bilder.
pub fn set_lines(lines: Vec<Line>) {
    *lock(&LINES_NOW) = lines;
}

/// Stellen der Bausteinspeicher für Hitboxen; `None`: aus.
static HITBOX: Mutex<Option<hud::hitbox::Spots>> = Mutex::new(None);

pub fn set_hitbox(spots: Option<[u64; 8]>) {
    *lock(&HITBOX) = spots.and_then(hud::hitbox::Spots::from_words);
}

/// Hitboxen dieses Bilds, frisch aus den Speichern des Spiels. Gelesen über `ReadProcessMemory` auf den eigenen
/// Prozess: Ist etwas inzwischen frei, schlägt das nur fehl, statt abzustürzen.
fn hitboxes(eye: [f32; 3]) -> Vec<Line> {
    use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows::Win32::System::Threading::GetCurrentProcess;
    let Some(s) = *lock(&HITBOX) else { return vec![] };
    let read = |at: u64, out: &mut [u8]| unsafe {
        at >= 0x10000
            && ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), out.len(), None).is_ok()
    };
    hud::hitbox::all(&read, &s, eye)
}

/// Text im Aufbau von MSVC.
#[repr(C)]
struct StdString {
    data: [u8; 16],
    len: u64,
    cap: u64,
}

/// `HashedString` wie im Spiel angelegt: Kennung, Text, Merker, Zwischenspeicher. Ist der Merker 1, ist der Text nur
/// geliehen: Zeiger und Länge stehen dann vorn im Textbereich (+0x08, +0x10), so legt das Spiel es selbst an.
#[repr(C)]
struct HashedString {
    hash: u64,
    text: StdString,
    flag: u64,
    last: u64,
}

/// `mce::MaterialPtr`; Größe sicherheitshalber großzügig, nie freigegeben.
#[repr(C, align(16))]
struct Material([u8; 0x40]);

/// Angelegte Materialien: verdeckt, ohne Verdeckung.
static MATERIALS: Mutex<[Option<Box<Material>>; 2]> = Mutex::new([None, None]);
/// Deckende Linien hinter Blöcken verdeckt (wie Latites Chunk-Grenzen); ohne Verdeckung ein Oberflächen-Material.
static NAMES: [&[u8]; 2] = [b"selection_box\0", b"ui_fill_color\0"];

/// Kennung eines `HashedString`: FNV-1 über 64 Bit (geprüft an `selection_overlay`).
fn hash(name: &[u8]) -> u64 {
    name.iter().fold(0xcbf2_9ce4_8422_2325, |h: u64, b| h.wrapping_mul(0x0100_0000_01b3) ^ *b as u64)
}

type RenderLevel = unsafe extern "system" fn(u64, u64, u64);
type Begin = unsafe extern "system" fn(u64, u64, u8, i32, u8);
type Vertex = unsafe extern "system" fn(u64, f32, f32, f32);
/// Viertes Argument: `OffscreenCaptureDescription` (eine Auswahl, 0x58 Byte); alles null heißt „ins Bild“.
/// Großzügig bemessen, damit der Merker der Auswahl sicher null ist.
type Immediate = unsafe extern "system" fn(u64, u64, *const Material, *mut [u8; 0x100]);
type MakeMaterial = unsafe extern "system" fn(*mut Material, u64, *const HashedString) -> u64;

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Liest ein Wort, wenn der Speicher lesbar ist.
fn word(at: u64) -> Option<u64> {
    if at < 0x10000 || !at.is_multiple_of(8) {
        return None;
    }
    let mut m = MEMORY_BASIC_INFORMATION::default();
    let n = unsafe { VirtualQuery(Some(at as *const _), &mut m, size_of::<MEMORY_BASIC_INFORMATION>()) };
    let readable = [PAGE_READWRITE, PAGE_READONLY, PAGE_EXECUTE_READ, PAGE_WRITECOPY].contains(&m.Protect);
    let fits = at + 8 <= m.BaseAddress as u64 + m.RegionSize as u64;
    (n != 0 && m.State == MEM_COMMIT && readable && fits).then(|| unsafe { *(at as *const u64) })
}

fn write(at: usize, value: usize) -> windows::core::Result<()> {
    unsafe {
        let mut old = PAGE_PROTECTION_FLAGS::default();
        VirtualProtect(at as *const _, 8, PAGE_READWRITE, &mut old)?;
        (*(at as *const AtomicUsize)).store(value, SeqCst);
        VirtualProtect(at as *const _, 8, old, &mut old)
    }
}

/// Sprung an eine beliebige Adresse: `jmp [rip+0]`, dahinter das Ziel.
fn jump(to: u64) -> [u8; JUMP] {
    let mut j = [0xFF, 0x25, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0];
    j[6..].copy_from_slice(&to.to_le_bytes());
    j
}

/// Code überschreiben.
fn write_code(at: usize, bytes: &[u8]) -> windows::core::Result<()> {
    unsafe {
        let mut old = PAGE_PROTECTION_FLAGS::default();
        VirtualProtect(at as *const _, bytes.len(), PAGE_EXECUTE_READWRITE, &mut old)?;
        std::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len());
        VirtualProtect(at as *const _, bytes.len(), old, &mut old)?;
        let me = windows::Win32::System::Threading::GetCurrentProcess();
        windows::Win32::System::Diagnostics::Debug::FlushInstructionCache(me, Some(at as *const _), bytes.len())
    }
}

/// Weltzeichnen umleiten. Nur auf dem Zeichen-Thread vor dem Original von `render` aufrufen, mit gehaltener Sperre.
fn patch(slot: &mut Option<Vec<u8>>) {
    if slot.is_some() || STOPPED.load(SeqCst) {
        return;
    }
    let (at, steal) = (SPOTS[7].load(SeqCst) as usize, SPOTS[8].load(SeqCst) as usize);
    if !(JUMP..=32).contains(&steal) || word((at & !7) as u64).is_none() {
        return;
    }
    let old = unsafe { std::slice::from_raw_parts(at as *const u8, steal) }.to_vec();
    // Steht dort schon ein Sprung (z. B. ein anderes Programm), nicht anfassen.
    if old[0] == 0xE9 || old[0] == 0xFF || old[0] == 0xCC {
        return;
    }
    unsafe {
        let t = VirtualAlloc(None, 64, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) as usize;
        if t == 0 {
            return;
        }
        let mut code = old.clone();
        code.extend_from_slice(&jump((at + steal) as u64));
        std::ptr::copy_nonoverlapping(code.as_ptr(), t as *mut u8, code.len());
        let mut was = PAGE_PROTECTION_FLAGS::default();
        let _ = VirtualProtect(t as *const _, 64, PAGE_EXECUTE_READ, &mut was);
        TRAMPOLINE.store(t, SeqCst);
        let mut new = jump(level as *const () as u64).to_vec();
        new.resize(steal, 0x90);
        if write_code(at, &new).is_err() {
            TRAMPOLINE.store(0, SeqCst);
            let _ = VirtualFree(t as *mut _, 0, MEM_RELEASE);
            return;
        }
    }
    METT_WORLD3D[7].store(1, SeqCst);
    *slot = Some(old);
}

/// Umleitung zurückbauen, mit gehaltener Sperre. `false`: Dort steht inzwischen etwas anderes.
fn unpatch(slot: &mut Option<Vec<u8>>) -> bool {
    let Some(old) = slot.take() else { return true };
    let at = SPOTS[7].load(SeqCst) as usize;
    let mut ours = jump(level as *const () as u64).to_vec();
    ours.resize(old.len(), 0x90);
    let now = unsafe { std::slice::from_raw_parts(at as *const u8, old.len()) };
    if now != ours.as_slice() || write_code(at, &old).is_err() {
        return false;
    }
    let t = TRAMPOLINE.swap(0, SeqCst);
    if t != 0 {
        unsafe {
            let _ = VirtualFree(t as *mut _, 0, MEM_RELEASE);
        }
    }
    METT_WORLD3D[7].store(0, SeqCst);
    true
}

/// Stellen übernehmen und den Haken legen, einmal.
pub fn install(spots: [u64; 9]) {
    let _swap = lock(&SWAP);
    if STOPPED.load(SeqCst) || SLOT.load(SeqCst) != 0 {
        return;
    }
    SPOTS.iter().zip(spots).for_each(|(a, v)| a.store(v, SeqCst));
    let slot = spots[0] as usize;
    let Some(old) = word(slot as u64) else { return };
    if old == render_level as *const () as u64 {
        return;
    }
    OLD.store(old as usize, SeqCst);
    if write(slot, render_level as *const () as usize).is_ok() {
        SLOT.store(slot, SeqCst);
        METT_WORLD3D[1].store(1, SeqCst);
    }
}

/// Das Auge für dieses Bild.
pub fn set_eye(eye: Option<[f32; 3]>) {
    *lock(&EYE) = eye;
}

/// Zurück, was noch uns gehört; laufende Aufrufe abwarten.
pub fn uninstall() -> bool {
    let mut clean = true;
    {
        let _swap = lock(&SWAP);
        STOPPED.store(true, SeqCst);
        // Wartet, bis der Zeichen-Thread aus `render` heraus ist; danach ist niemand in den Bytes.
        clean &= unpatch(&mut lock(&PATCH));
        let slot = SLOT.swap(0, SeqCst);
        if slot != 0 {
            clean &=
                word(slot as u64) == Some(render_level as *const () as u64) && write(slot, OLD.load(SeqCst)).is_ok();
        }
    }
    for _ in 0..100 {
        if INSIDE.load(SeqCst) == 0 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            return clean;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

/// `InGamePlayScreen::render`: Umleitung legen, dann das Original; die Sperre bleibt so lange gehalten.
unsafe extern "system" fn render_level(this: u64, ctx: u64, frame: u64) {
    INSIDE.fetch_add(1, SeqCst);
    {
        let mut p = lock(&PATCH);
        patch(&mut p);
        OUTER_TESS.store(word(ctx + TESSELLATOR).unwrap_or(0), SeqCst);
        let old = OLD.load(SeqCst);
        unsafe { std::mem::transmute::<usize, RenderLevel>(old)(this, ctx, frame) };
    }
    INSIDE.fetch_sub(1, SeqCst);
}

/// `LevelRenderer::renderLevel` (umgeleitet): Original über die Rücksprungstelle, danach unsere Linien.
unsafe extern "system" fn level(this: u64, ctx: u64, frame: u64) -> u64 {
    METT_WORLD3D[9].store(this, SeqCst);
    let t = TRAMPOLINE.load(SeqCst);
    let r =
        unsafe { std::mem::transmute::<usize, unsafe extern "system" fn(u64, u64, u64) -> u64>(t)(this, ctx, frame) };
    let _ = std::panic::catch_unwind(|| draw(ctx, camera(this)));
    r
}

/// Kamera dieses Bilds aus dem `LevelRenderer`; sicher gelesen, sonst keine.
fn camera(level: u64) -> Option<[f32; 3]> {
    use windows::Win32::System::Diagnostics::Debug::ReadProcessMemory;
    use windows::Win32::System::Threading::GetCurrentProcess;
    let read = |at: u64, out: &mut [u8]| unsafe {
        at >= 0x10000
            && ReadProcessMemory(GetCurrentProcess(), at as *const _, out.as_mut_ptr().cast(), out.len(), None).is_ok()
    };
    let mut w = [0u8; 8];
    if !read(level.checked_add(LEVEL_PLAYER)?, &mut w) {
        return None;
    }
    let mut v = [0u8; 12];
    if !read(u64::from_le_bytes(w).checked_add(CAMERA)?, &mut v) {
        return None;
    }
    let f = |i: usize| f32::from_le_bytes([v[i], v[i + 1], v[i + 2], v[i + 3]]);
    let c = [f(0), f(4), f(8)];
    c.iter().all(|x| x.is_finite() && x.abs() < 3.0e7).then_some(c)
}

/// Material einmal anlegen; 0: verdeckt, 1: ohne Verdeckung.
fn material(which: usize) -> Option<*const Material> {
    let mut all = lock(&MATERIALS);
    let m = &mut all[which];
    if m.is_none() {
        let full = NAMES[which];
        let n = &full[..full.len() - 1];
        let mut text = StdString { data: [0; 16], len: n.len() as u64, cap: n.len() as u64 };
        text.data[..8].copy_from_slice(&(full.as_ptr() as u64).to_le_bytes());
        text.data[8..].copy_from_slice(&(n.len() as u64).to_le_bytes());
        let name = HashedString { hash: hash(n), text, flag: 1, last: 0 };
        let mut boxed = Box::new(Material([0; 0x40]));
        let make = SPOTS[4].load(SeqCst);
        let group = SPOTS[5].load(SeqCst);
        unsafe { std::mem::transmute::<u64, MakeMaterial>(make)(&mut *boxed, group, &name) };
        METT_WORLD3D[2].store(1, SeqCst);
        *m = Some(boxed);
    }
    m.as_ref().map(|b| &**b as *const Material)
}

fn draw(ctx: u64, camera: Option<[f32; 3]>) {
    METT_WORLD3D[6].fetch_add(1, SeqCst);
    let Some(eye) = *lock(&EYE) else {
        METT_WORLD3D[3].fetch_add(1, SeqCst);
        return;
    };
    // Relativ zur Kamera des Spiels, wenn sie nah am Auge liegt; sonst zum Auge.
    let near = |c: &[f32; 3]| (0..3).all(|i| (c[i] - eye[i]).abs() < CAMERA_NEAR);
    let origin = camera.filter(near).unwrap_or(eye);
    let mut lines = lock(&LINES_NOW).clone();
    lines.extend(hitboxes(eye));
    if lines.is_empty() {
        METT_WORLD3D[5].fetch_add(1, SeqCst);
        return;
    }
    let (Some(color), Some(tess)) = (word(ctx + COLOR), word(ctx + TESSELLATOR)) else {
        METT_WORLD3D[4].fetch_add(1, SeqCst);
        return;
    };
    // Ist es wirklich ein `ScreenContext`? Dann hat er denselben Tessellator wie der von `render`.
    if tess != OUTER_TESS.load(SeqCst) {
        METT_WORLD3D[8].fetch_add(1, SeqCst);
        return;
    }
    let [imm, begin, vertex] = [1, 2, 3].map(|i| SPOTS[i].load(SeqCst));
    // Je Material und Farbe ein Durchgang: Die Farbe gilt für das ganze Netz.
    let mut groups: Vec<([f32; 4], bool)> = vec![];
    for l in &lines {
        if !groups.contains(&(l.2, l.3)) {
            groups.push((l.2, l.3));
        }
    }
    let rel = |p: [f32; 3]| [p[0] - origin[0], p[1] - origin[1], p[2] - origin[2]];
    for (c, depth) in groups {
        let Some(mat) = material(if depth { 0 } else { 1 }) else { continue };
        let these: Vec<&Line> = lines.iter().filter(|l| l.2 == c && l.3 == depth).collect();
        unsafe {
            // Farbe; der Merker dahinter sagt, dass sie gilt.
            std::ptr::write_unaligned(color as *mut [f32; 4], c);
            *((color + 0x10) as *mut u8) = 1;
            std::mem::transmute::<u64, Begin>(begin)(tess, 0, LINES, (these.len() * 2) as i32, 0);
            let v = std::mem::transmute::<u64, Vertex>(vertex);
            for (a, b, _, _) in these {
                let (a, b) = (rel(*a), rel(*b));
                v(tess, a[0], a[1], a[2]);
                v(tess, b[0], b[1], b[2]);
            }
            let mut extra = [0u8; 0x100];
            std::mem::transmute::<u64, Immediate>(imm)(ctx, tess, mat, &mut extra);
        }
    }
    METT_WORLD3D[0].fetch_add(1, SeqCst);
}

#[cfg(test)]
mod tests {
    #[test]
    fn kennung_wie_im_spiel() {
        // Gelesen aus Minecraft 1.26.70, wo es `selection_overlay` selbst anlegt.
        assert_eq!(super::hash(b"selection_overlay"), 0xb113_6c95_6334_4e6c);
    }
}
