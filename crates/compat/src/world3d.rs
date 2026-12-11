//! Zeichnen in der Welt mit Minecrafts eigenem Renderer (wie Flarial und Latite): Haken in
//! `InGamePlayScreen::render` (ruft `_renderLevel` direkt auf), Linien über den Tessellator des `ScreenContext`, abgeschickt mit
//! `MeshHelpers::renderMeshImmediately` und dem Material `selection_overlay`. Verdeckung macht dann das Spiel.
//!
//! Jede Stelle kommt über einen Namen im Programm:
//! - der Platz von `render` in seiner Funktionstabelle über die Funktionssignatur, die das Spiel für Zeitmessung
//!   behält (eine Beschreibung mit Zeiger auf den Text; der Code, der sie lädt, liegt in der Funktion selbst),
//! - das eigentliche Zeichnen der Welt (`LevelRenderer::renderLevel`): `_renderLevel` (ebenso über seine Signatur)
//!   ruft es direkt auf und gibt ihm das Bild (`FrameRenderObject`) weiter. Nur dort gelten Kamera und Tiefe der
//!   Welt; danach zeichnet Minecraft die Oberfläche. Es wird umgeleitet: Die ersten Befehle (ohne Bezug auf ihre
//!   eigene Adresse) wandern in eine Rücksprungstelle, an ihrer Stelle springt das Spiel zu Mett.
//! - `renderMeshImmediately` über den Namen, den es seinem Netz gibt (`RenderMeshImmediately`),
//! - `Tessellator::begin` und `vertex` über die kleinste Funktion, die `renderMeshImmediately` aufruft (ein
//!   farbiges Viereck: begin, viermal vertex),
//! - das Material über den Code, der `selection_overlay` holt (Kennung, Gruppe, Aufruf).
//!
//! Jede Stufe muss genau einen Treffer haben; sonst ist nur das Zeichnen in der Welt aus.
use crate::image::Image;
use iced_x86::{Decoder, DecoderOptions, FlowControl, Instruction, Mnemonic, OpKind, Register};
use std::collections::HashSet;

/// `render` ruft `_renderLevel` direkt auf (nicht über die Tabelle) und macht danach kaum noch etwas; über seinen
/// Tabellenplatz zeichnet Mett gleich nach der Welt.
const RENDER: &str = "virtual void __cdecl InGamePlayScreen::render(ScreenContext &, const FrameRenderObject &)";
const RENDER_LEVEL: &str =
    "virtual void __cdecl InGamePlayScreen::_renderLevel(ScreenContext &, const FrameRenderObject &)";
/// Länge eines Sprungs an eine beliebige Adresse (`jmp [rip+0]` und Ziel).
pub const JUMP: usize = 14;
const IMMEDIATE: &str = "RenderMeshImmediately";
const MATERIAL: &str = "selection_overlay";

/// Abstände im `ScreenContext`, gemessen mit 1.26.70.
pub const COLOR: u64 = 0x30;
pub const TESSELLATOR: u64 = 0xB0;
/// Art „Linien“ für `Tessellator::begin`.
pub const LINES: u8 = 4;
/// Camera of the frame (measured with 1.26.70; Latite has the same path 8 bytes earlier):
/// `LevelRenderer` → its player part → position. Minecraft draws relative to it; the player's eye differs from it
/// (view bobbing, another moment in time).
pub const LEVEL_PLAYER: u64 = 0x488;
pub const CAMERA: u64 = 0x660;

/// Abstände zum Anfang des Abbilds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct World3d {
    /// Platz von `InGamePlayScreen::render` in der Funktionstabelle.
    pub slot: usize,
    pub immediate: usize,
    pub begin: usize,
    pub vertex: usize,
    /// `MaterialPtr(&Ziel, Gruppe, &HashedString)`.
    pub material: usize,
    pub group: usize,
    /// Kennung des Namens `selection_overlay`.
    pub hash: u64,
    /// `LevelRenderer::renderLevel(LevelRenderer, ScreenContext, FrameRenderObject)`.
    pub level: usize,
    /// So viele Bytes am Anfang von `level` lassen sich verschieben (mindestens [`JUMP`]).
    pub steal: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Missing {
    RenderLevel,
    Immediate,
    Tessellator,
    Material,
}

impl Missing {
    pub fn text(self) -> &'static str {
        match self {
            Missing::RenderLevel => "Zeichnen der Welt nicht gefunden",
            Missing::Immediate => "Abschicken von Netzen nicht gefunden",
            Missing::Tessellator => "Tessellator nicht gefunden",
            Missing::Material => "Material nicht gefunden",
        }
    }
}

pub fn find(i: &Image) -> Result<World3d, Missing> {
    let slot = slot(i).ok_or(Missing::RenderLevel)?;
    let level = level(i).ok_or(Missing::RenderLevel)?;
    let steal = movable(i, level).ok_or(Missing::RenderLevel)?;
    let immediate = immediate(i).ok_or(Missing::Immediate)?;
    let (begin, vertex) = tessellator(i, immediate).ok_or(Missing::Tessellator)?;
    let (material, group, hash) = material(i).ok_or(Missing::Material)?;
    Ok(World3d { slot, immediate, begin, vertex, material, group, hash, level, steal })
}

/// Genau ein Text mit Null davor und dahinter.
fn text(i: &Image, s: &str) -> Option<usize> {
    let key: Vec<u8> = s.bytes().chain([0]).collect();
    let hits: Vec<usize> = i.find(&key, &i.rdata).into_iter().filter(|at| i.code(at - 1..*at) == Some(&[0])).collect();
    only(hits)
}

/// `renderMeshImmediately(ScreenContext, Tessellator, Material, &Zusatz)`: Unter den Fassungen, die ihr Netz
/// `RenderMeshImmediately` nennen, die eine, die einen Block von 0x148 Byte leert (`mov r8d, 148h`).
fn immediate(i: &Image) -> Option<usize> {
    let t: HashSet<usize> = i.find(IMMEDIATE.as_bytes(), &i.rdata).into_iter().collect();
    let starts: HashSet<usize> =
        i.lea_to(&t).into_iter().filter_map(|(at, _)| i.function_around(at).map(|f| f.start)).collect();
    let clears = |s: &usize| {
        i.function(*s)
            .and_then(|f| i.code(f))
            .is_some_and(|c| c.windows(6).any(|w| w == [0x41, 0xB8, 0x48, 0x01, 0, 0]))
    };
    only(starts.into_iter().filter(clears).collect())
}

/// Anfang der Funktion mit dieser Signatur.
pub fn signed(i: &Image, signature: &str) -> Option<usize> {
    let t = text(i, signature)?;
    // Beschreibung (0x20 Byte) in den Konstanten, Zeiger auf den Text bei +8; der Code lädt ihren Anfang.
    let pointer = (i.base() + t as u64).to_le_bytes();
    let holder = only(i.find(&pointer, &i.rdata).into_iter().filter(|p| p % 8 == 0).collect())?;
    let starts: HashSet<usize> = i
        .lea_to(&HashSet::from([holder.checked_sub(8)?]))
        .into_iter()
        .filter_map(|(at, _)| i.function_around(at).map(|f| f.start))
        .collect();
    only(starts.into_iter().collect())
}

/// `LevelRenderer::renderLevel`: das einzige Ziel, das `_renderLevel` direkt aufruft und dem es das Bild weitergibt
/// (`mov r8, X` direkt vor dem Aufruf, wobei X am Anfang das Bild aus r8 bekam).
pub fn level(i: &Image) -> Option<usize> {
    let start = signed(i, RENDER_LEVEL)?;
    let f = i.function(start)?;
    let code = i.code(f.clone())?;
    let mut d = Decoder::with_ip(64, code, f.start as u64, DecoderOptions::NONE);
    let (mut frame, mut before, mut targets) = (None, Instruction::default(), HashSet::new());
    for n in 0.. {
        if !d.can_decode() {
            break;
        }
        let ins = d.decode();
        let reg_to_reg = ins.mnemonic() == Mnemonic::Mov && ins.op_count() == 2 && ins.op1_kind() == OpKind::Register;
        if n < 40 && frame.is_none() && reg_to_reg && ins.op1_register() == Register::R8 {
            frame = Some(ins.op0_register());
        }
        let passes = |b: &Instruction| {
            b.mnemonic() == Mnemonic::Mov
                && b.op_count() == 2
                && b.op0_kind() == OpKind::Register
                && b.op0_register() == Register::R8
                && b.op1_kind() == OpKind::Register
                && Some(b.op1_register()) == frame
        };
        if ins.flow_control() == FlowControl::Call && ins.op0_kind() == OpKind::NearBranch64 && passes(&before) {
            targets.insert(ins.near_branch_target() as usize);
        }
        before = ins;
    }
    only(targets.into_iter().collect())
}

/// Wie viele Bytes am Anfang lassen sich unverändert an eine andere Stelle legen? Nur gewöhnliche Befehle ohne
/// Sprung und ohne Bezug auf die eigene Adresse, zusammen mindestens [`JUMP`] Byte.
pub fn movable(i: &Image, start: usize) -> Option<usize> {
    let code = i.code(start..start + 64)?;
    let mut d = Decoder::with_ip(64, code, start as u64, DecoderOptions::NONE);
    let mut n = 0;
    while n < JUMP {
        let ins = d.decode();
        if ins.is_invalid() || ins.flow_control() != FlowControl::Next || ins.is_ip_rel_memory_operand() {
            return None;
        }
        n += ins.len();
    }
    Some(n)
}

/// Platz von `InGamePlayScreen::render` in seiner Funktionstabelle.
fn slot(i: &Image) -> Option<usize> {
    let start = signed(i, RENDER)?;
    // Genau ein Zeiger auf die Funktion in den Konstanten: ihr Platz in der Tabelle.
    let f = (i.base() + start as u64).to_le_bytes();
    only(i.find(&f, &i.rdata).into_iter().filter(|p| p % 8 == 0).collect())
}

/// Direkte Aufrufe einer Funktion, in Reihenfolge.
fn calls(i: &Image, start: usize) -> Vec<usize> {
    let Some(f) = i.function(start) else { return vec![] };
    let Some(code) = i.code(f.clone()) else { return vec![] };
    let mut d = Decoder::with_ip(64, code, f.start as u64, DecoderOptions::NONE);
    let mut out = vec![];
    while d.can_decode() {
        let ins = d.decode();
        if ins.flow_control() == FlowControl::Call && ins.op0_kind() == OpKind::NearBranch64 {
            out.push(ins.near_branch_target() as usize);
        }
    }
    out
}

/// `begin` und `vertex` aus der kleinsten Funktion, die `renderMeshImmediately` aufruft (ein farbiges Viereck):
/// erst `begin`, dann viermal `vertex`, dann das Abschicken.
fn tessellator(i: &Image, immediate: usize) -> Option<(usize, usize)> {
    let text = i.text.clone();
    let mut callers: HashSet<usize> = HashSet::new();
    for k in text.start..text.end.saturating_sub(5) {
        let Some(c) = i.code(k..k + 5) else { break };
        if c[0] == 0xE8 && (k as i64 + 5 + i32::from_le_bytes([c[1], c[2], c[3], c[4]]) as i64) == immediate as i64 {
            callers.extend(i.function_around(k).map(|f| f.start));
        }
    }
    let smallest = callers.into_iter().min_by_key(|s| i.function(*s).map_or(usize::MAX, |f| f.len()))?;
    let c = calls(i, smallest);
    let begin = *c.first()?;
    let vertex = *c.get(1)?;
    let fours = c.iter().filter(|x| **x == vertex).count() == 4;
    (fours && begin != vertex && c.contains(&immediate)).then_some((begin, vertex))
}

/// Material: `movabs rax, Kennung` … `lea rax, "selection_overlay"` … `lea rdx, Gruppe` … `call MaterialPtr`.
fn material(i: &Image) -> Option<(usize, usize, u64)> {
    let t = text(i, MATERIAL)?;
    let (at, _) = only(i.lea_to(&HashSet::from([t])))?;
    let f = i.function_around(at)?;
    let from = at.saturating_sub(0x20).max(f.start);
    let code = i.code(from..(at + 0x60).min(f.end))?;
    let mut d = Decoder::with_ip(64, code, from as u64, DecoderOptions::NONE);
    let (mut hash, mut group, mut call) = (None, None, None);
    let mut ins = Instruction::default();
    while d.can_decode() {
        d.decode_out(&mut ins);
        let ip = ins.ip() as usize;
        if ip < at && ins.mnemonic() == Mnemonic::Mov && ins.op1_kind() == OpKind::Immediate64 {
            hash = Some(ins.immediate64());
        }
        if ip > at
            && ins.mnemonic() == Mnemonic::Lea
            && ins.op0_register() == Register::RDX
            && ins.is_ip_rel_memory_operand()
        {
            group.get_or_insert(ins.ip_rel_memory_address() as usize);
        }
        if ip > at
            && group.is_some()
            && ins.flow_control() == FlowControl::Call
            && ins.op0_kind() == OpKind::NearBranch64
        {
            call = Some(ins.near_branch_target() as usize);
            break;
        }
    }
    Some((call?, group?, hash?))
}

fn only<T>(v: Vec<T>) -> Option<T> {
    let mut it = v.into_iter();
    let first = it.next()?;
    it.next().is_none().then_some(first)
}
