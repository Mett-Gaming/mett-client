//! Beitritt zu einem eigenen Server ohne Link. Seit 1.26.70 kennt Minecraft den Link `minecraft://connect` nicht mehr;
//! sein Menü (Ore UI) meldet stattdessen Funktionen für sein JavaScript an. Diese drei Stellen findet Mett hier:
//! - die Funktion hinter `joinExternalServer` (Objekt der Oberfläche, Nummer als Text) über ihren Namen,
//! - die Funktion, die `addExternalServerWorld` aufruft (Liste, Ergebnis, Name, Adresse, Port), über ihren Namen,
//! - die Funktionstabelle des Objekts der Oberfläche über den Code, der sie beim Anlegen einträgt.
//!
//! Was dazwischen liegt (Abstände im Objekt und in der Liste), steht in [`LAYOUT`], gemessen mit 1.26.70. Jede Stufe
//! muss genau einen Treffer haben; sonst ist nur der Beitritt aus.
use crate::image::Image;
use iced_x86::{Decoder, DecoderOptions, FlowControl};
use std::collections::HashSet;

const JOIN: &str = "joinExternalServer";
const ADD: &str = "addExternalServerWorld";

/// Abstände in den Objekten, gemessen mit 1.26.70.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// Objekt der Oberfläche → Modell.
    pub model: u64,
    /// Modell → Liste der eigenen Server.
    pub list: u64,
    /// Liste → Einträge (Anfang, Ende).
    pub entries: u64,
    /// Größe eines Eintrags.
    pub stride: u64,
    /// Im Eintrag: Nummer (32 Bit), dahinter der Port (32 Bit).
    pub id: u64,
    /// Im Eintrag: Adresse (Text im Aufbau von MSVC).
    pub address: u64,
    /// Eintrag der Funktionstabelle, den das Spiel beim Öffnen von „Spielen“ aufruft.
    pub called: u64,
}

pub const LAYOUT: Layout =
    Layout { model: 0x18, list: 0x2E0, entries: 0x38, stride: 0x600, id: 0xD0, address: 0x148, called: 3 };

/// Die drei Stellen als Abstände zum Anfang des Abbilds.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Join {
    pub table: usize,
    pub join: usize,
    pub add: usize,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Missing {
    Name,
    Join,
    Add,
    Table,
}

impl Missing {
    pub fn text(self) -> &'static str {
        match self {
            Missing::Name => "Namen der Menüfunktionen nicht eindeutig",
            Missing::Join => "Funktion zum Beitreten nicht erkannt",
            Missing::Add => "Funktion zum Eintragen nicht erkannt",
            Missing::Table => "Objekt des Menüs nicht erkannt",
        }
    }
}

pub fn find(i: &Image) -> Result<Join, Missing> {
    let join = handler(i, JOIN).ok_or(Missing::Join)?;
    let add = handler(i, ADD).and_then(|h| first_call(i, h)).ok_or(Missing::Add)?;
    let table = table(i).ok_or(Missing::Table)?;
    Ok(Join { table, join, add })
}

/// Der Name als eigener Text in den Konstanten: genau einer.
fn text(i: &Image, name: &str) -> Option<usize> {
    let key: Vec<u8> = name.bytes().chain([0]).collect();
    let hits: Vec<usize> = i.find(&key, &i.rdata).into_iter().filter(|at| i.code(at - 1..*at) == Some(&[0])).collect();
    only(hits)
}

/// Beim Anmelden: `lea rcx, Funktion; mov [rax+0x10], rcx` kurz vor `lea rdx, Name`.
fn handler(i: &Image, name: &str) -> Option<usize> {
    let t = text(i, name)?;
    let (at, _) = only(i.lea_to(&HashSet::from([t])))?;
    let before = i.code(at.checked_sub(0x30)?..at)?;
    let hits: Vec<usize> = (0..before.len().saturating_sub(10))
        .filter(|k| {
            before[*k..].starts_with(&[0x48, 0x8D, 0x0D]) && before[k + 7..].starts_with(&[0x48, 0x89, 0x48, 0x10])
        })
        .filter_map(|k| {
            let rel = i32::from_le_bytes(before[k + 3..k + 7].try_into().ok()?) as i64;
            usize::try_from((at - 0x30 + k) as i64 + 7 + rel).ok()
        })
        .collect();
    only(hits).filter(|h| i.text.contains(h))
}

/// Erster direkter Aufruf in den ersten Befehlen einer Funktion.
fn first_call(i: &Image, f: usize) -> Option<usize> {
    let code = i.code(f..f + 0x40)?;
    let mut d = Decoder::with_ip(64, code, f as u64, DecoderOptions::NONE);
    while d.can_decode() {
        let ins = d.decode();
        match ins.flow_control() {
            FlowControl::Call => return usize::try_from(ins.near_branch_target()).ok().filter(|t| i.text.contains(t)),
            FlowControl::Return | FlowControl::UnconditionalBranch => return None,
            _ => {}
        }
    }
    None
}

/// Beim Anlegen: `lea rcx, Tabelle; mov [r13], rcx; mov [r13+0x18], rdi; mov [r13+0x20], rsi; mov [r13+0x28], rax`.
const AFTER: [u8; 16] =
    [0x49, 0x89, 0x4D, 0x00, 0x49, 0x89, 0x7D, 0x18, 0x49, 0x89, 0x75, 0x20, 0x49, 0x89, 0x45, 0x28];

fn table(i: &Image) -> Option<usize> {
    let hits: Vec<usize> = i
        .find(&AFTER, &i.text)
        .into_iter()
        .filter_map(|at| {
            (i.code(at.checked_sub(7)?..at - 4)? == [0x48, 0x8D, 0x0D]).then_some(())?;
            let rel = i32::from_le_bytes(i.code(at - 4..at)?.try_into().ok()?) as i64;
            usize::try_from(at as i64 + rel).ok()
        })
        .collect();
    // Die Tabelle liegt in den Konstanten. Ihre Einträge können schon Fangstellen des Plugins sein.
    only(hits).filter(|t| i.rdata.contains(t))
}

fn only<T>(v: Vec<T>) -> Option<T> {
    let mut it = v.into_iter();
    let first = it.next()?;
    it.next().is_none().then_some(first)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::image::tests::{BASE, blank, put};

    #[test]
    fn findet_die_drei_stellen() {
        let mut b = blank();
        let (text, rdata) = (0x1000usize, 0x2000usize);
        put(&mut b, rdata + 0x100, b"\0joinExternalServer\0");
        put(&mut b, rdata + 0x200, b"\0addExternalServerWorld\0");
        // Anmeldung von joinExternalServer: lea rcx, Funktion; mov [rax+0x10], rcx; …; lea rdx, Name.
        let lea = |from: usize, to: usize, reg: u8| {
            let rel = (to as i64 - (from as i64 + 7)) as i32;
            [&[0x48, 0x8D, reg][..], &rel.to_le_bytes()].concat()
        };
        let at = text + 0x100;
        put(&mut b, at, &lea(at, text + 0x400, 0x0D));
        put(&mut b, at + 7, &[0x48, 0x89, 0x48, 0x10]);
        put(&mut b, at + 0x20, &lea(at + 0x20, rdata + 0x101, 0x15));
        // Anmeldung von addExternalServerWorld, die Funktion ruft gleich die Eintragsfunktion auf.
        let at = text + 0x200;
        put(&mut b, at, &lea(at, text + 0x500, 0x0D));
        put(&mut b, at + 7, &[0x48, 0x89, 0x48, 0x10]);
        put(&mut b, at + 0x20, &lea(at + 0x20, rdata + 0x201, 0x15));
        let call = (text + 0x600) as i64 - (text + 0x500 + 4 + 5) as i64;
        put(
            &mut b,
            text + 0x500,
            &[&[0x56, 0x57, 0x90, 0x90, 0xE8][..], &(call as i32).to_le_bytes(), &[0xC3]].concat(),
        );
        // Anlegen des Objekts: lea rcx, Tabelle; dann die bekannten Befehle; Tabelle zeigt auf Code.
        let at = text + 0x300;
        put(&mut b, at, &lea(at, rdata + 0x400, 0x0D));
        put(&mut b, at + 7, &AFTER);
        put(&mut b, rdata + 0x400, &(BASE + text as u64 + 0x700).to_le_bytes());
        let i = Image::new(BASE, &b).unwrap();
        assert_eq!(find(&i), Ok(Join { table: rdata + 0x400, join: text + 0x400, add: text + 0x600 }));
        // Doppelt angelegt: lieber aus.
        put(&mut b, text + 0x380, &lea(text + 0x380, rdata + 0x400, 0x0D));
        put(&mut b, text + 0x387, &AFTER);
        let i = Image::new(BASE, &b).unwrap();
        assert_eq!(find(&i), Err(Missing::Table));
    }
}
