//! Beitritt zu einem eigenen Server, wie Minecrafts Menü ihn auslöst: Eintrag in der Liste suchen (oder anlegen), dann
//! die Funktion hinter `joinExternalServer` mit dem Objekt des Menüs und der Nummer als Text aufrufen. Läuft nur im
//! Hauptthread des Spiels; jede Stelle wird vorher geprüft. Die Stellen findet der Client (`compat::join`).
use crate::{StdString, is_function, word};

/// Auftrag: Stellen, Abstände und Ziel. Als Text: Zahlen in Hex, durch Leerzeichen getrennt, dann Port, Adresse und
/// zuletzt der Name (darf Leerzeichen enthalten).
#[derive(Clone, Debug, PartialEq)]
pub struct Join {
    pub table: u64,
    pub join: u64,
    pub add: u64,
    /// Modell, Liste, Einträge, Eintragsgröße, Nummer, Adresse.
    pub layout: [u64; 6],
    pub port: u16,
    pub host: String,
    pub name: String,
}

pub mod answer {
    pub const OK: u32 = 1;
    pub const BAD: u32 = 2;
    /// „Spielen“ wurde in diesem Spiel noch nicht geöffnet: Das Objekt des Menüs ist noch nicht bekannt.
    pub const NO_MENU: u32 = 3;
    /// Etwas passt nicht zum bekannten Aufbau.
    pub const STALE: u32 = 4;
    /// Minecraft wollte den Server nicht eintragen.
    pub const NOT_ADDED: u32 = 5;
    pub const NOT_REACHED: u32 = 6;
}

impl Join {
    pub fn decode(text: &str) -> Option<Self> {
        let mut it = text.splitn(12, ' ');
        let mut hex = || u64::from_str_radix(it.next()?, 16).ok();
        let (table, join, add) = (hex()?, hex()?, hex()?);
        let layout = [hex()?, hex()?, hex()?, hex()?, hex()?, hex()?];
        let port: u16 = it.next()?.parse().ok()?;
        let host = it.next()?.to_string();
        let name = it.next().unwrap_or(&host).to_string();
        let fine = |s: &str| !s.is_empty() && s.len() < 256 && !s.chars().any(char::is_control);
        (fine(&host) && fine(&name) && port > 0).then_some(Self { table, join, add, layout, port, host, name })
    }
}

/// 32 Bit, wenn lesbar.
fn short(at: u64) -> Option<u32> {
    let w = word(at & !7)?;
    (at & 7 <= 4).then_some((w >> ((at & 7) * 8)) as u32)
}

/// Text im Aufbau von MSVC, wenn er lesbar ist und vernünftig lang.
fn text(at: u64) -> Option<String> {
    let (len, cap) = (word(at + 16)?, word(at + 24)?);
    if len > 255 || cap < len {
        return None;
    }
    let from = if cap < 16 { at } else { word(at)? };
    let words: Option<Vec<u64>> = (0..len.div_ceil(8)).map(|i| word(from.checked_add(i * 8)?)).collect();
    let bytes: Vec<u8> = words?.iter().flat_map(|w| w.to_le_bytes()).take(len as usize).collect();
    String::from_utf8(bytes).ok()
}

/// Objekt des Menüs: zuletzt gefangen, mit unserer Tabelle.
fn menu(table: u64, seen: u64) -> Option<u64> {
    (seen > 0x10000 && word(seen) == Some(table)).then_some(seen)
}

/// Nummer des Eintrags mit dieser Adresse und diesem Port.
fn find(list: u64, j: &Join) -> Result<Option<u32>, u32> {
    let [_, _, entries, stride, id, address] = j.layout;
    let (from, to) = (word(list + entries).ok_or(answer::STALE)?, word(list + entries + 8).ok_or(answer::STALE)?);
    let size = to.checked_sub(from).ok_or(answer::STALE)?;
    if stride == 0 || !size.is_multiple_of(stride) || size / stride > 1000 {
        return Err(answer::STALE);
    }
    for e in (0..size / stride).map(|k| from + k * stride) {
        let (Some(n), Some(port), Some(host)) = (short(e + id), short(e + id + 4), text(e + address)) else {
            return Err(answer::STALE);
        };
        if port == j.port as u32 && host.eq_ignore_ascii_case(&j.host) {
            return Ok(Some(n));
        }
    }
    Ok(None)
}

/// Im Hauptthread: alles prüfen, eintragen falls nötig, beitreten.
pub fn run(j: &Join, seen: u64) -> u32 {
    if !is_function(j.join) || !is_function(j.add) {
        return answer::STALE;
    }
    let Some(f) = menu(j.table, seen) else { return answer::NO_MENU };
    let [model, list, ..] = j.layout;
    let Some(list) = word(f + model).and_then(|m| word(m + list)) else { return answer::STALE };
    let id = match find(list, j) {
        Ok(Some(id)) => id,
        Ok(None) => {
            let name: Vec<u8> = j.name.bytes().chain([0]).collect();
            let host: Vec<u8> = j.host.bytes().chain([0]).collect();
            let (name, host) = (StdString::new(&name), StdString::new(&host));
            let mut out = [0u8; 8];
            type Add = unsafe extern "system" fn(u64, *mut [u8; 8], *const StdString, *const StdString, u32) -> u64;
            unsafe { std::mem::transmute::<u64, Add>(j.add)(list, &mut out, &name, &host, j.port as u32) };
            if out[4] != 1 {
                return answer::NOT_ADDED;
            }
            u32::from_le_bytes([out[0], out[1], out[2], out[3]])
        }
        Err(a) => return a,
    };
    let number: Vec<u8> = id.to_string().bytes().chain([0]).collect();
    let number = StdString::new(&number);
    type JoinFn = unsafe extern "system" fn(u64, *const StdString);
    unsafe { std::mem::transmute::<u64, JoinFn>(j.join)(f, &number) };
    answer::OK
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auftrag_hin_und_zurueck() {
        let j = Join::decode("10 20 30 18 2e0 38 600 d0 148 19132 play.lbsg.net Mett Lifeboat").unwrap();
        assert_eq!((j.table, j.join, j.add), (0x10, 0x20, 0x30));
        assert_eq!(j.layout, [0x18, 0x2E0, 0x38, 0x600, 0xD0, 0x148]);
        assert_eq!((j.port, j.host.as_str(), j.name.as_str()), (19132, "play.lbsg.net", "Mett Lifeboat"));
        // Ohne Name gilt die Adresse.
        assert_eq!(Join::decode("10 20 30 18 2e0 38 600 d0 148 19132 a.b").unwrap().name, "a.b");
        assert!(Join::decode("10 20 30 18 2e0 38 600 d0 148 0 a.b").is_none());
        assert!(Join::decode("10 20 30").is_none());
    }
}
