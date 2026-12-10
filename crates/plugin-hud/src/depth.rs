//! Tiefenpuffer des Spiels finden (erst nur messen). Wie die Bildausgabe kommen die Stellen aus eigenen Probe-Objekten
//! von Windows: ein Gerät und eine Befehlsliste. Eingehängt wird in drei Standardaufrufe von Direct3D 12:
//! `CreateDepthStencilView` (Ansicht → Puffer), `OMSetRenderTargets` und `ClearDepthStencilView` (welche Ansicht das
//! Spiel gerade benutzt). Die Haken zählen nur und merken sich die letzte Ansicht; sie verändern nichts.
use std::collections::HashMap;
use std::mem::offset_of;
use std::sync::Mutex;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::SeqCst};
use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_11_0;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT;
use windows::Win32::System::Memory::*;
use windows::core::{BOOL, Interface, Result};

/// Für die Messung lesbar: [Ansichten angelegt, Bindungen mit Tiefe, Leerungen, letzte gebundene Ansicht,
/// Puffer zur letzten Ansicht, Breite, Höhe, Format].
#[unsafe(no_mangle)]
pub static METT_DEPTH: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

type CreateDsv = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    *mut core::ffi::c_void,
    *const D3D12_DEPTH_STENCIL_VIEW_DESC,
    D3D12_CPU_DESCRIPTOR_HANDLE,
);
type SetTargets = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    u32,
    *const D3D12_CPU_DESCRIPTOR_HANDLE,
    BOOL,
    *const D3D12_CPU_DESCRIPTOR_HANDLE,
);
type ClearDsv = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    D3D12_CPU_DESCRIPTOR_HANDLE,
    D3D12_CLEAR_FLAGS,
    f32,
    u8,
    u32,
    *const windows::Win32::Foundation::RECT,
);

struct Slot {
    at: AtomicUsize,
    old: AtomicUsize,
}

const CREATE: usize = 0;
const SET: usize = 1;
const CLEAR: usize = 2;
const LEGACY: usize = 3;
const ENHANCED: usize = 4;
const COPY_SIMPLE: usize = 5;
const COPY_MANY: usize = 6;
const COMMITTED: usize = 7;
const COMMITTED1: usize = 8;
const COMMITTED2: usize = 9;
const PLACED: usize = 10;
const PLACED1: usize = 11;
static SLOTS: [Slot; 12] = [const { Slot { at: AtomicUsize::new(0), old: AtomicUsize::new(0) } }; 12];

/// Angelegte Tiefenpuffer, die letzten acht: je (Puffer, Anfangszustand | Art << 32, Breite | Höhe << 32).
/// Art: 1 committed, 2 committed1, 3 committed2, 4 placed, 5 placed1.
#[unsafe(no_mangle)]
pub static METT_DEPTH_MADE: [AtomicU64; 24] = [const { AtomicU64::new(0) }; 24];
static MADE: AtomicUsize = AtomicUsize::new(0);

fn made(
    kind: u64,
    flags: D3D12_RESOURCE_FLAGS,
    width: u64,
    height: u32,
    state: D3D12_RESOURCE_STATES,
    out: *mut *mut core::ffi::c_void,
    ok: bool,
) {
    if !ok || out.is_null() || flags.0 & D3D12_RESOURCE_FLAG_ALLOW_DEPTH_STENCIL.0 == 0 {
        return;
    }
    let i = MADE.fetch_add(1, SeqCst) % 8;
    METT_DEPTH_MADE[i * 3].store(unsafe { *out } as u64, SeqCst);
    METT_DEPTH_MADE[i * 3 + 1].store(state.0 as u32 as u64 | kind << 32, SeqCst);
    METT_DEPTH_MADE[i * 3 + 2].store(width | (height as u64) << 32, SeqCst);
}

type Committed = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    *const D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_FLAGS,
    *const D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_STATES,
    *const D3D12_CLEAR_VALUE,
    *const windows::core::GUID,
    *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT;
type Committed1 = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    *const D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_FLAGS,
    *const D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_STATES,
    *const D3D12_CLEAR_VALUE,
    *mut core::ffi::c_void,
    *const windows::core::GUID,
    *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT;
type Committed2 = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    *const D3D12_HEAP_PROPERTIES,
    D3D12_HEAP_FLAGS,
    *const D3D12_RESOURCE_DESC1,
    D3D12_RESOURCE_STATES,
    *const D3D12_CLEAR_VALUE,
    *mut core::ffi::c_void,
    *const windows::core::GUID,
    *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT;
type Placed = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    *mut core::ffi::c_void,
    u64,
    *const D3D12_RESOURCE_DESC,
    D3D12_RESOURCE_STATES,
    *const D3D12_CLEAR_VALUE,
    *const windows::core::GUID,
    *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT;
type Placed1 = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    *mut core::ffi::c_void,
    u64,
    *const D3D12_RESOURCE_DESC1,
    D3D12_RESOURCE_STATES,
    *const D3D12_CLEAR_VALUE,
    *const windows::core::GUID,
    *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT;

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn committed(
    this: *mut core::ffi::c_void,
    heap: *const D3D12_HEAP_PROPERTIES,
    hf: D3D12_HEAP_FLAGS,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
    clear: *const D3D12_CLEAR_VALUE,
    riid: *const windows::core::GUID,
    out: *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT {
    let _g = Guard::new();
    let old = SLOTS[COMMITTED].old.load(SeqCst);
    let hr = unsafe { std::mem::transmute::<usize, Committed>(old)(this, heap, hf, desc, state, clear, riid, out) };
    if let Some(d) = unsafe { desc.as_ref() } {
        made(1, d.Flags, d.Width, d.Height, state, out, hr.is_ok());
    }
    hr
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn committed1(
    this: *mut core::ffi::c_void,
    heap: *const D3D12_HEAP_PROPERTIES,
    hf: D3D12_HEAP_FLAGS,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
    clear: *const D3D12_CLEAR_VALUE,
    session: *mut core::ffi::c_void,
    riid: *const windows::core::GUID,
    out: *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT {
    let _g = Guard::new();
    let old = SLOTS[COMMITTED1].old.load(SeqCst);
    let hr = unsafe {
        std::mem::transmute::<usize, Committed1>(old)(this, heap, hf, desc, state, clear, session, riid, out)
    };
    if let Some(d) = unsafe { desc.as_ref() } {
        made(2, d.Flags, d.Width, d.Height, state, out, hr.is_ok());
    }
    hr
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn committed2(
    this: *mut core::ffi::c_void,
    heap: *const D3D12_HEAP_PROPERTIES,
    hf: D3D12_HEAP_FLAGS,
    desc: *const D3D12_RESOURCE_DESC1,
    state: D3D12_RESOURCE_STATES,
    clear: *const D3D12_CLEAR_VALUE,
    session: *mut core::ffi::c_void,
    riid: *const windows::core::GUID,
    out: *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT {
    let _g = Guard::new();
    let old = SLOTS[COMMITTED2].old.load(SeqCst);
    let hr = unsafe {
        std::mem::transmute::<usize, Committed2>(old)(this, heap, hf, desc, state, clear, session, riid, out)
    };
    if let Some(d) = unsafe { desc.as_ref() } {
        made(3, d.Flags, d.Width, d.Height, state, out, hr.is_ok());
    }
    hr
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn placed(
    this: *mut core::ffi::c_void,
    heap: *mut core::ffi::c_void,
    offset: u64,
    desc: *const D3D12_RESOURCE_DESC,
    state: D3D12_RESOURCE_STATES,
    clear: *const D3D12_CLEAR_VALUE,
    riid: *const windows::core::GUID,
    out: *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT {
    let _g = Guard::new();
    let old = SLOTS[PLACED].old.load(SeqCst);
    let hr = unsafe { std::mem::transmute::<usize, Placed>(old)(this, heap, offset, desc, state, clear, riid, out) };
    if let Some(d) = unsafe { desc.as_ref() } {
        made(4, d.Flags, d.Width, d.Height, state, out, hr.is_ok());
    }
    hr
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn placed1(
    this: *mut core::ffi::c_void,
    heap: *mut core::ffi::c_void,
    offset: u64,
    desc: *const D3D12_RESOURCE_DESC1,
    state: D3D12_RESOURCE_STATES,
    clear: *const D3D12_CLEAR_VALUE,
    riid: *const windows::core::GUID,
    out: *mut *mut core::ffi::c_void,
) -> windows::core::HRESULT {
    let _g = Guard::new();
    let old = SLOTS[PLACED1].old.load(SeqCst);
    let hr = unsafe { std::mem::transmute::<usize, Placed1>(old)(this, heap, offset, desc, state, clear, riid, out) };
    if let Some(d) = unsafe { desc.as_ref() } {
        made(5, d.Flags, d.Width, d.Height, state, out, hr.is_ok());
    }
    hr
}

/// Kopierte Ansichten: [einzeln kopiert, mehrfach kopiert, davon mit bekannter Quelle].
#[unsafe(no_mangle)]
pub static METT_DEPTH_COPY: [AtomicU64; 3] = [const { AtomicU64::new(0) }; 3];

type CopySimple = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    u32,
    D3D12_CPU_DESCRIPTOR_HANDLE,
    D3D12_CPU_DESCRIPTOR_HANDLE,
    D3D12_DESCRIPTOR_HEAP_TYPE,
);
type CopyMany = unsafe extern "system" fn(
    *mut core::ffi::c_void,
    u32,
    *const D3D12_CPU_DESCRIPTOR_HANDLE,
    *const u32,
    u32,
    *const D3D12_CPU_DESCRIPTOR_HANDLE,
    *const u32,
    D3D12_DESCRIPTOR_HEAP_TYPE,
);

/// Größe eines Tiefen-Eintrags im Vorrat; erst bekannt, wenn das Gerät gefragt wurde.
static DSV_STEP: AtomicUsize = AtomicUsize::new(0);

/// Zuordnung weitergeben: Ziel bekommt, was die Quelle hatte.
fn copied(dst: usize, src: usize, n: usize) {
    let step = DSV_STEP.load(SeqCst).max(1);
    let mut views = lock(&VIEWS);
    let v = views.get_or_insert_default();
    for k in 0..n {
        if let Some(found) = v.get(&(src + k * step)).copied() {
            v.insert(dst + k * step, found);
            METT_DEPTH_COPY[2].fetch_add(1, SeqCst);
        }
    }
}

unsafe extern "system" fn copy_simple(
    this: *mut core::ffi::c_void,
    n: u32,
    dst: D3D12_CPU_DESCRIPTOR_HANDLE,
    src: D3D12_CPU_DESCRIPTOR_HANDLE,
    kind: D3D12_DESCRIPTOR_HEAP_TYPE,
) {
    let _g = Guard::new();
    if kind == D3D12_DESCRIPTOR_HEAP_TYPE_DSV {
        METT_DEPTH_COPY[0].fetch_add(1, SeqCst);
        copied(dst.ptr, src.ptr, n as usize);
    }
    let old = SLOTS[COPY_SIMPLE].old.load(SeqCst);
    unsafe { std::mem::transmute::<usize, CopySimple>(old)(this, n, dst, src, kind) }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "system" fn copy_many(
    this: *mut core::ffi::c_void,
    nd: u32,
    dst: *const D3D12_CPU_DESCRIPTOR_HANDLE,
    dsizes: *const u32,
    ns: u32,
    src: *const D3D12_CPU_DESCRIPTOR_HANDLE,
    ssizes: *const u32,
    kind: D3D12_DESCRIPTOR_HEAP_TYPE,
) {
    let _g = Guard::new();
    if kind == D3D12_DESCRIPTOR_HEAP_TYPE_DSV && !dst.is_null() && !src.is_null() {
        METT_DEPTH_COPY[1].fetch_add(1, SeqCst);
        // Häufigster Fall: gleich viele Bereiche, je ein Eintrag.
        let (d, s) =
            unsafe { (std::slice::from_raw_parts(dst, nd as usize), std::slice::from_raw_parts(src, ns as usize)) };
        let size = |p: *const u32, i: usize| if p.is_null() { 1 } else { (unsafe { *p.add(i) }) as usize };
        if nd == ns {
            for i in 0..d.len() {
                copied(d[i].ptr, s[i].ptr, size(dsizes, i).min(size(ssizes, i)));
            }
        }
    }
    let old = SLOTS[COPY_MANY].old.load(SeqCst);
    unsafe { std::mem::transmute::<usize, CopyMany>(old)(this, nd, dst, dsizes, ns, src, ssizes, kind) }
}

/// Ansicht → (Puffer, Breite, Höhe, Format). Nur Zeiger, kein Verweis gehalten.
/// Puffer, Breite, Höhe, Format.
type View = (usize, u64, u32, DXGI_FORMAT);
static VIEWS: Mutex<Option<HashMap<usize, View>>> = Mutex::new(None);

/// Die vier am häufigsten gebundenen Ansichten: je (Ansicht, Bindungen, Breite | Höhe << 32, Format | bekannt << 32).
#[unsafe(no_mangle)]
pub static METT_DEPTH_TOP: [AtomicU64; 16] = [const { AtomicU64::new(0) }; 16];

/// Ansicht der Welt: die am häufigsten gebundene mit bekanntem Puffer.
static WORLD: AtomicUsize = AtomicUsize::new(0);

/// Puffer hinter der Ansicht der Welt.
static WORLD_RESOURCE: AtomicUsize = AtomicUsize::new(0);

/// Barrieren, nur gezählt: [alte Aufrufe, neue Aufrufe, alte am Welt-Tiefenpuffer, letzter Zustand davor, danach,
/// neue am Welt-Tiefenpuffer, letztes Layout davor, danach, Zugriff davor, danach].
#[unsafe(no_mangle)]
pub static METT_BARRIER: [AtomicU64; 10] = [const { AtomicU64::new(0) }; 10];

type ResourceBarrierFn = unsafe extern "system" fn(*mut core::ffi::c_void, u32, *const D3D12_RESOURCE_BARRIER);
type BarrierFn = unsafe extern "system" fn(*mut core::ffi::c_void, u32, *const D3D12_BARRIER_GROUP);

unsafe extern "system" fn resource_barrier(
    this: *mut core::ffi::c_void,
    n: u32,
    barriers: *const D3D12_RESOURCE_BARRIER,
) {
    let _g = Guard::new();
    METT_BARRIER[0].fetch_add(1, SeqCst);
    let world = WORLD_RESOURCE.load(SeqCst);
    if world != 0 && !barriers.is_null() {
        for b in unsafe { std::slice::from_raw_parts(barriers, n as usize) } {
            if b.Type != D3D12_RESOURCE_BARRIER_TYPE_TRANSITION {
                continue;
            }
            let t = unsafe { &b.Anonymous.Transition };
            if t.pResource.as_ref().is_some_and(|r| r.as_raw() as usize == world) {
                METT_BARRIER[2].fetch_add(1, SeqCst);
                METT_BARRIER[3].store(t.StateBefore.0 as u32 as u64, SeqCst);
                METT_BARRIER[4].store(t.StateAfter.0 as u32 as u64, SeqCst);
            }
        }
    }
    let old = SLOTS[LEGACY].old.load(SeqCst);
    unsafe { std::mem::transmute::<usize, ResourceBarrierFn>(old)(this, n, barriers) }
}

unsafe extern "system" fn barrier(this: *mut core::ffi::c_void, n: u32, groups: *const D3D12_BARRIER_GROUP) {
    let _g = Guard::new();
    METT_BARRIER[1].fetch_add(1, SeqCst);
    let world = WORLD_RESOURCE.load(SeqCst);
    if world != 0 && !groups.is_null() {
        for g in unsafe { std::slice::from_raw_parts(groups, n as usize) } {
            if g.Type != D3D12_BARRIER_TYPE_TEXTURE {
                continue;
            }
            let list = unsafe { g.Anonymous.pTextureBarriers };
            if list.is_null() {
                continue;
            }
            for t in unsafe { std::slice::from_raw_parts(list, g.NumBarriers as usize) } {
                if t.pResource.as_ref().is_some_and(|r| r.as_raw() as usize == world) {
                    METT_BARRIER[5].fetch_add(1, SeqCst);
                    METT_BARRIER[6].store(t.LayoutBefore.0 as u32 as u64, SeqCst);
                    METT_BARRIER[7].store(t.LayoutAfter.0 as u32 as u64, SeqCst);
                    METT_BARRIER[8].store(t.AccessBefore.0 as u32 as u64, SeqCst);
                    METT_BARRIER[9].store(t.AccessAfter.0 as u32 as u64, SeqCst);
                }
            }
        }
    }
    let old = SLOTS[ENHANCED].old.load(SeqCst);
    unsafe { std::mem::transmute::<usize, BarrierFn>(old)(this, n, groups) }
}

/// Bindungen je Ansicht.
static BINDS: Mutex<Option<HashMap<usize, u64>>> = Mutex::new(None);

/// Ab und zu die häufigsten Ansichten veröffentlichen.
fn publish() {
    let binds: Vec<(usize, u64)> = match BINDS.try_lock() {
        Ok(b) => b.as_ref().map(|m| m.iter().map(|(k, v)| (*k, *v)).collect()).unwrap_or_default(),
        Err(_) => return,
    };
    let mut top = binds;
    top.sort_by_key(|t| std::cmp::Reverse(t.1));
    let views = lock(&VIEWS);
    if let Some((h, _)) = top.iter().find(|(h, _)| views.as_ref().is_some_and(|v| v.contains_key(h))) {
        WORLD.store(*h, SeqCst);
        if let Some(v) = views.as_ref().and_then(|v| v.get(h)) {
            WORLD_RESOURCE.store(v.0, SeqCst);
        }
    }
    for (i, (h, n)) in top.iter().take(4).enumerate() {
        let v = views.as_ref().and_then(|v| v.get(h).copied());
        METT_DEPTH_TOP[i * 4].store(*h as u64, SeqCst);
        METT_DEPTH_TOP[i * 4 + 1].store(*n, SeqCst);
        METT_DEPTH_TOP[i * 4 + 2].store(v.map_or(0, |v| v.1 | (v.2 as u64) << 32), SeqCst);
        METT_DEPTH_TOP[i * 4 + 3].store(v.map_or(0, |v| v.3.0 as u32 as u64 | 1 << 32), SeqCst);
    }
}

/// Aufrufe, die gerade in unserem Code sind; vor dem Entladen muss er leer sein.
static INSIDE: AtomicU64 = AtomicU64::new(0);

struct Guard;
impl Guard {
    fn new() -> Self {
        INSIDE.fetch_add(1, SeqCst);
        Guard
    }
}
impl Drop for Guard {
    fn drop(&mut self) {
        INSIDE.fetch_sub(1, SeqCst);
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

unsafe extern "system" fn create_dsv(
    this: *mut core::ffi::c_void,
    resource: *mut core::ffi::c_void,
    desc: *const D3D12_DEPTH_STENCIL_VIEW_DESC,
    handle: D3D12_CPU_DESCRIPTOR_HANDLE,
) {
    let _g = Guard::new();
    METT_DEPTH[0].fetch_add(1, SeqCst);
    if let Some(r) = unsafe { ID3D12Resource::from_raw_borrowed(&resource) } {
        let d = unsafe { r.GetDesc() };
        lock(&VIEWS).get_or_insert_default().insert(handle.ptr, (resource as usize, d.Width, d.Height, d.Format));
    }
    let old = SLOTS[CREATE].old.load(SeqCst);
    unsafe { std::mem::transmute::<usize, CreateDsv>(old)(this, resource, desc, handle) }
}

fn seen(handle: usize) {
    METT_DEPTH[3].store(handle as u64, SeqCst);
    if let Some((r, w, h, f)) = lock(&VIEWS).as_ref().and_then(|v| v.get(&handle).copied()) {
        METT_DEPTH[4].store(r as u64, SeqCst);
        METT_DEPTH[5].store(w, SeqCst);
        METT_DEPTH[6].store(h as u64, SeqCst);
        METT_DEPTH[7].store(f.0 as u64, SeqCst);
    }
}

unsafe extern "system" fn set_targets(
    this: *mut core::ffi::c_void,
    n: u32,
    targets: *const D3D12_CPU_DESCRIPTOR_HANDLE,
    single: BOOL,
    depth: *const D3D12_CPU_DESCRIPTOR_HANDLE,
) {
    let _g = Guard::new();
    if !depth.is_null() {
        let n = METT_DEPTH[1].fetch_add(1, SeqCst);
        let h = unsafe { (*depth).ptr };
        seen(h);
        // Nicht warten: lieber eine Bindung nicht zählen als das Spiel aufhalten.
        if let Ok(mut b) = BINDS.try_lock() {
            *b.get_or_insert_default().entry(h).or_default() += 1;
        }
        if n.is_multiple_of(4096) {
            publish();
        }
    }
    let old = SLOTS[SET].old.load(SeqCst);
    unsafe { std::mem::transmute::<usize, SetTargets>(old)(this, n, targets, single, depth) }
}

unsafe extern "system" fn clear_dsv(
    this: *mut core::ffi::c_void,
    handle: D3D12_CPU_DESCRIPTOR_HANDLE,
    flags: D3D12_CLEAR_FLAGS,
    depth: f32,
    stencil: u8,
    n: u32,
    rects: *const windows::Win32::Foundation::RECT,
) {
    let _g = Guard::new();
    METT_DEPTH[2].fetch_add(1, SeqCst);
    let old = SLOTS[CLEAR].old.load(SeqCst);
    unsafe { std::mem::transmute::<usize, ClearDsv>(old)(this, handle, flags, depth, stencil, n, rects) }
}

fn write(at: usize, value: usize) -> Result<()> {
    unsafe {
        let mut old = PAGE_PROTECTION_FLAGS::default();
        VirtualProtect(at as *const _, 8, PAGE_READWRITE, &mut old)?;
        (*(at as *const AtomicUsize)).store(value, SeqCst);
        VirtualProtect(at as *const _, 8, old, &mut old)
    }
}

/// Einhängen. Schlägt etwas fehl, wird alles zurückgenommen.
pub fn install() -> Result<()> {
    unsafe {
        let mut device: Option<ID3D12Device> = None;
        D3D12CreateDevice(None, D3D_FEATURE_LEVEL_11_0, &mut device)?;
        let device = device.ok_or(windows::Win32::Foundation::E_FAIL)?;
        let alloc: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
        let list: ID3D12GraphicsCommandList =
            device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)?;
        let dv = *(device.as_raw() as *const usize);
        let lv = *(list.as_raw() as *const usize);
        let dv4 = device.cast::<ID3D12Device4>().ok().map(|d| *(d.as_raw() as *const usize));
        let dv8 = device.cast::<ID3D12Device8>().ok().map(|d| *(d.as_raw() as *const usize));
        // Die neuen Barrieren gibt es erst ab Liste 7; ohne sie wird nur die alte Art gezählt.
        let lv7 = list.cast::<ID3D12GraphicsCommandList7>().ok().map(|l| *(l.as_raw() as *const usize));
        let table = [
            (dv + offset_of!(ID3D12Device_Vtbl, CreateDepthStencilView), create_dsv as *const () as usize),
            (lv + offset_of!(ID3D12GraphicsCommandList_Vtbl, OMSetRenderTargets), set_targets as *const () as usize),
            (lv + offset_of!(ID3D12GraphicsCommandList_Vtbl, ClearDepthStencilView), clear_dsv as *const () as usize),
            (lv + offset_of!(ID3D12GraphicsCommandList_Vtbl, ResourceBarrier), resource_barrier as *const () as usize),
            (
                lv7.map_or(0, |v| v + offset_of!(ID3D12GraphicsCommandList7_Vtbl, Barrier)),
                barrier as *const () as usize,
            ),
            (dv + offset_of!(ID3D12Device_Vtbl, CopyDescriptorsSimple), copy_simple as *const () as usize),
            (dv + offset_of!(ID3D12Device_Vtbl, CopyDescriptors), copy_many as *const () as usize),
            (dv + offset_of!(ID3D12Device_Vtbl, CreateCommittedResource), committed as *const () as usize),
            (
                dv4.map_or(0, |v| v + offset_of!(ID3D12Device4_Vtbl, CreateCommittedResource1)),
                committed1 as *const () as usize,
            ),
            (
                dv8.map_or(0, |v| v + offset_of!(ID3D12Device8_Vtbl, CreateCommittedResource2)),
                committed2 as *const () as usize,
            ),
            (dv + offset_of!(ID3D12Device_Vtbl, CreatePlacedResource), placed as *const () as usize),
            (
                dv8.map_or(0, |v| v + offset_of!(ID3D12Device8_Vtbl, CreatePlacedResource1)),
                placed1 as *const () as usize,
            ),
        ];
        DSV_STEP.store(device.GetDescriptorHandleIncrementSize(D3D12_DESCRIPTOR_HEAP_TYPE_DSV) as usize, SeqCst);
        for (slot, (at, new)) in SLOTS.iter().zip(table).filter(|(_, (at, _))| *at != 0) {
            slot.old.store(*(at as *const usize), SeqCst);
            slot.at.store(at, SeqCst);
            if let Err(e) = write(at, new) {
                uninstall();
                return Err(e);
            }
        }
        Ok(())
    }
}

/// Zurücknehmen, was noch uns gehört.
pub fn uninstall() -> bool {
    let ours = [
        create_dsv as *const () as usize,
        set_targets as *const () as usize,
        clear_dsv as *const () as usize,
        resource_barrier as *const () as usize,
        barrier as *const () as usize,
        copy_simple as *const () as usize,
        copy_many as *const () as usize,
        committed as *const () as usize,
        committed1 as *const () as usize,
        committed2 as *const () as usize,
        placed as *const () as usize,
        placed1 as *const () as usize,
    ];
    let mut clean = true;
    for (slot, mine) in SLOTS.iter().zip(ours) {
        let at = slot.at.swap(0, SeqCst);
        if at == 0 {
            continue;
        }
        if unsafe { *(at as *const usize) } == mine {
            clean &= write(at, slot.old.load(SeqCst)).is_ok();
        } else {
            clean = false;
        }
    }
    // Laufende Aufrufe abwarten.
    for _ in 0..100 {
        if INSIDE.load(SeqCst) == 0 {
            std::thread::sleep(std::time::Duration::from_millis(50));
            return clean;
        }
        std::thread::sleep(std::time::Duration::from_millis(10));
    }
    false
}

/// Kopie des Welt-Tiefenpuffers, jedes Bild vor `Present`, in einer eigenen Befehlsliste auf Minecrafts Warteschlange.
/// Minecraft führt den Puffer dauerhaft als `COMMON`; nur davon gehen die Barrieren aus. Zur Prüfung wird der
/// Bildpunkt in der Mitte zurückgelesen: [Kopien, Tiefe der Mitte (24 Bit), ausgelassen weil beschäftigt, Zähler der
/// Grafikkarte, nächster eigener Wert, gewartet auf alte Kopie, neue Kopiervorlagen, Fehler beim Anlegen].
#[unsafe(no_mangle)]
pub static METT_DEPTH_COPIED: [AtomicU64; 8] = [const { AtomicU64::new(0) }; 8];

/// Letzter Fehler der Kopie: Schritt (1 Zuweiser, 2 Liste, 3 Abschluss, 4 Umwandlung, 5 Zähler) | Code << 32.
#[unsafe(no_mangle)]
pub static METT_DEPTH_FAIL: AtomicU64 = AtomicU64::new(0);

fn step<T>(n: u64, r: Result<T>) -> Result<T> {
    r.inspect_err(|e| METT_DEPTH_FAIL.store(n | (e.code().0 as u32 as u64) << 32, SeqCst))
}

const RING: usize = 3;

struct Frame {
    alloc: ID3D12CommandAllocator,
    list: ID3D12GraphicsCommandList,
    /// Wert des Zählers, wenn die Grafikkarte damit fertig ist.
    done: u64,
    /// Gehalten, bis die Grafikkarte fertig ist.
    source: Option<ID3D12Resource>,
}

struct Copier {
    device: usize,
    source: usize,
    fence: ID3D12Fence,
    next: u64,
    frames: Vec<Frame>,
    at: usize,
    target: ID3D12Resource,
    readback: ID3D12Resource,
    mapped: *const u32,
    footprint: D3D12_PLACED_SUBRESOURCE_FOOTPRINT,
    middle: (u32, u32),
}
// Nur im Thread der Bildausgabe benutzt, über den Mutex.
unsafe impl Send for Copier {}

static COPIER: Mutex<Option<Copier>> = Mutex::new(None);

fn transition(
    r: &ID3D12Resource,
    before: D3D12_RESOURCE_STATES,
    after: D3D12_RESOURCE_STATES,
) -> D3D12_RESOURCE_BARRIER {
    D3D12_RESOURCE_BARRIER {
        Type: D3D12_RESOURCE_BARRIER_TYPE_TRANSITION,
        Flags: D3D12_RESOURCE_BARRIER_FLAG_NONE,
        Anonymous: D3D12_RESOURCE_BARRIER_0 {
            Transition: std::mem::ManuallyDrop::new(D3D12_RESOURCE_TRANSITION_BARRIER {
                pResource: unsafe { std::mem::transmute_copy(r) },
                Subresource: D3D12_RESOURCE_BARRIER_ALL_SUBRESOURCES,
                StateBefore: before,
                StateAfter: after,
            }),
        },
    }
}

impl Copier {
    fn new(device: &ID3D12Device, source: &ID3D12Resource) -> Result<Self> {
        unsafe {
            let desc = source.GetDesc();
            let fence: ID3D12Fence = device.CreateFence(0, D3D12_FENCE_FLAG_NONE)?;
            let mut frames = vec![];
            for _ in 0..RING {
                let alloc: ID3D12CommandAllocator = device.CreateCommandAllocator(D3D12_COMMAND_LIST_TYPE_DIRECT)?;
                let list: ID3D12GraphicsCommandList =
                    device.CreateCommandList(0, D3D12_COMMAND_LIST_TYPE_DIRECT, &alloc, None)?;
                list.Close()?;
                frames.push(Frame { alloc, list, done: 0, source: None });
            }
            let default = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_DEFAULT, ..Default::default() };
            let tdesc = D3D12_RESOURCE_DESC {
                Format: windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_R24G8_TYPELESS,
                Flags: D3D12_RESOURCE_FLAG_NONE,
                ..desc
            };
            let mut target: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(
                &default,
                D3D12_HEAP_FLAG_NONE,
                &tdesc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut target,
            )?;
            let back = D3D12_HEAP_PROPERTIES { Type: D3D12_HEAP_TYPE_READBACK, ..Default::default() };
            let bdesc = D3D12_RESOURCE_DESC {
                Dimension: D3D12_RESOURCE_DIMENSION_BUFFER,
                Width: 256,
                Height: 1,
                DepthOrArraySize: 1,
                MipLevels: 1,
                SampleDesc: windows::Win32::Graphics::Dxgi::Common::DXGI_SAMPLE_DESC { Count: 1, Quality: 0 },
                Layout: D3D12_TEXTURE_LAYOUT_ROW_MAJOR,
                ..Default::default()
            };
            let mut readback: Option<ID3D12Resource> = None;
            device.CreateCommittedResource(
                &back,
                D3D12_HEAP_FLAG_NONE,
                &bdesc,
                D3D12_RESOURCE_STATE_COPY_DEST,
                None,
                &mut readback,
            )?;
            let readback = readback.ok_or(windows::Win32::Foundation::E_FAIL)?;
            let mut mapped = std::ptr::null_mut();
            readback.Map(0, None, Some(&mut mapped))?;
            let mut layout = D3D12_PLACED_SUBRESOURCE_FOOTPRINT::default();
            device.GetCopyableFootprints(&desc, 0, 1, 0, Some(&mut layout), None, None, None);
            let footprint = D3D12_PLACED_SUBRESOURCE_FOOTPRINT {
                Offset: 0,
                Footprint: D3D12_SUBRESOURCE_FOOTPRINT {
                    Format: layout.Footprint.Format,
                    Width: 1,
                    Height: 1,
                    Depth: 1,
                    RowPitch: 256,
                },
            };
            Ok(Self {
                device: device.as_raw() as usize,
                source: source.as_raw() as usize,
                fence,
                next: 1,
                frames,
                at: 0,
                target: target.ok_or(windows::Win32::Foundation::E_FAIL)?,
                readback,
                mapped: mapped as *const u32,
                footprint,
                middle: ((desc.Width / 2) as u32, desc.Height / 2),
            })
        }
    }

    fn run(&mut self, queue: &ID3D12CommandQueue, source: &ID3D12Resource) -> Result<()> {
        let completed = unsafe { self.fence.GetCompletedValue() };
        METT_DEPTH_COPIED[3].store(completed, SeqCst);
        METT_DEPTH_COPIED[4].store(self.next, SeqCst);
        // Ergebnis eines fertigen Bilds lesen.
        if completed > 0 {
            METT_DEPTH_COPIED[1].store((unsafe { self.mapped.read_volatile() } & 0xFF_FFFF) as u64, SeqCst);
        }
        let f = &mut self.frames[self.at];
        if f.done > completed {
            // Grafikkarte noch nicht fertig: dieses Bild auslassen, nie warten.
            METT_DEPTH_COPIED[2].fetch_add(1, SeqCst);
            return Ok(());
        }
        f.source = None;
        unsafe {
            step(1, f.alloc.Reset())?;
            step(2, f.list.Reset(&f.alloc, None))?;
            let l = &f.list;
            l.ResourceBarrier(&[transition(source, D3D12_RESOURCE_STATE_COMMON, D3D12_RESOURCE_STATE_COPY_SOURCE)]);
            l.CopyResource(&self.target, source);
            let dst = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(&self.readback),
                Type: D3D12_TEXTURE_COPY_TYPE_PLACED_FOOTPRINT,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { PlacedFootprint: self.footprint },
            };
            let src = D3D12_TEXTURE_COPY_LOCATION {
                pResource: std::mem::transmute_copy(source),
                Type: D3D12_TEXTURE_COPY_TYPE_SUBRESOURCE_INDEX,
                Anonymous: D3D12_TEXTURE_COPY_LOCATION_0 { SubresourceIndex: 0 },
            };
            let (x, y) = self.middle;
            let area = D3D12_BOX { left: x, top: y, front: 0, right: x + 1, bottom: y + 1, back: 1 };
            l.CopyTextureRegion(&dst, 0, 0, 0, &src, Some(&area));
            l.ResourceBarrier(&[transition(source, D3D12_RESOURCE_STATE_COPY_SOURCE, D3D12_RESOURCE_STATE_COMMON)]);
            step(3, l.Close())?;
            queue.ExecuteCommandLists(&[Some(step(4, l.cast())?)]);
            step(5, queue.Signal(&self.fence, self.next))?;
        }
        f.done = self.next;
        f.source = Some(source.clone());
        self.next += 1;
        self.at = (self.at + 1) % RING;
        METT_DEPTH_COPIED[0].fetch_add(1, SeqCst);
        Ok(())
    }
}

/// Vor `Present`: den Welt-Tiefenpuffer kopieren, wenn er bekannt ist und zum erwarteten Aufbau passt.
pub fn copy(queue: &ID3D12CommandQueue) {
    let raw = WORLD_RESOURCE.load(SeqCst);
    if raw == 0 {
        return;
    }
    let raw = raw as *mut core::ffi::c_void;
    let Some(source) = (unsafe { ID3D12Resource::from_raw_borrowed(&raw) }) else { return };
    let desc = unsafe { source.GetDesc() };
    let expected = desc.Format == windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_D24_UNORM_S8_UINT
        && desc.Dimension == D3D12_RESOURCE_DIMENSION_TEXTURE2D
        && desc.SampleDesc.Count == 1;
    if !expected {
        return;
    }
    let mut device: Option<ID3D12Device> = None;
    if unsafe { queue.GetDevice(&mut device) }.is_err() {
        return;
    }
    let Some(device) = device else { return };
    let mut c = lock(&COPIER);
    let fresh = c.as_ref().is_none_or(|c| c.device != device.as_raw() as usize || c.source != raw as usize);
    if fresh {
        // Alte Kopie erst verwerfen, wenn die Grafikkarte nichts mehr damit tut.
        if let Some(old) = c.as_ref()
            && unsafe { old.fence.GetCompletedValue() } + 1 < old.next
        {
            METT_DEPTH_COPIED[5].fetch_add(1, SeqCst);
            METT_DEPTH_COPIED[3].store(unsafe { old.fence.GetCompletedValue() }, SeqCst);
            return;
        }
        METT_DEPTH_COPIED[6].fetch_add(1, SeqCst);
        *c = Copier::new(&device, source)
            .inspect_err(|_| {
                METT_DEPTH_COPIED[7].fetch_add(1, SeqCst);
            })
            .ok();
    }
    if let Some(c) = c.as_mut() {
        let _ = c.run(queue, source);
    }
}
