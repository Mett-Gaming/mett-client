//! Verlauf für „Diagnose kopieren“: was Mett tut und wann, nur im Arbeitsspeicher und nur solange der Client läuft.
//! Hinein kommen Zustandswechsel der Funktionen, Laden der Plugins und Welten betreten und verlassen. Nie Chat,
//! Eingaben, Namen oder Daten anderer Spieler.
use std::collections::VecDeque;
use std::sync::Mutex;
use windows::Win32::System::SystemInformation::GetLocalTime;

/// So viele Zeilen bleiben; ältere fallen weg.
const MOST: usize = 2000;

static LINES: Mutex<VecDeque<String>> = Mutex::new(VecDeque::new());

/// Eine Zeile mit Uhrzeit.
pub fn line(text: impl AsRef<str>) {
    let t = unsafe { GetLocalTime() };
    let stamp = format!("{:02}:{:02}:{:02}.{:03}", t.wHour, t.wMinute, t.wSecond, t.wMilliseconds);
    let mut l = LINES.lock().unwrap_or_else(|e| e.into_inner());
    if l.len() >= MOST {
        l.pop_front();
    }
    l.push_back(format!("{stamp} {}", text.as_ref()));
}

/// Alle Zeilen, älteste zuerst.
pub fn all() -> Vec<String> {
    LINES.lock().unwrap_or_else(|e| e.into_inner()).iter().cloned().collect()
}
