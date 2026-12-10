//! Nur für die Entwicklung (Feature `entwicklung`, nie im Paket): Befehle aus einer Datei, damit Tests ohne Klicks laufen.
//! `befehle.txt` im Ordner `dev` neben den Einstellungen wird gelesen und gelöscht, Antworten stehen in `antwort.txt`.
//!
//! - `modul <name> an|aus`, `schalter <name> an|aus` (chat_input, chat_history, chat_java, hide_in_menus)
//! - `hud an|aus`, `menue auf|zu`, `chat auf|zu`, `diagnose`
//! - `vorne` holt Minecraft nach vorn, `welt <Ordner>` öffnet eine eigene Welt, `server <Adresse> [Port]` verbindet. Beides über Minecrafts eigene Links
//!   (`minecraft://`), ohne Eingriff ins Spiel. Server nur mit Erlaubnis des Nutzers.
use crate::app::App;
use crate::editor::View;
use hud::Kind;
use std::fs;
use std::io::Write;
use std::path::PathBuf;

fn dir() -> Option<PathBuf> {
    Some(PathBuf::from(std::env::var_os("LOCALAPPDATA")?).join("MettGaming").join("MettClient").join("dev"))
}

pub fn tick(app: &mut App) {
    let Some(dir) = dir() else { return };
    let file = dir.join("befehle.txt");
    let Ok(text) = fs::read_to_string(&file) else { return };
    let _ = fs::remove_file(&file);
    let mut out = String::new();
    for line in text.lines().map(str::trim).filter(|l| !l.is_empty()) {
        let answer = run(app, line).unwrap_or_else(|e| format!("Fehler: {e}"));
        out += &format!("> {line}\n{answer}\n");
    }
    if let Ok(mut f) = fs::OpenOptions::new().create(true).append(true).open(dir.join("antwort.txt")) {
        let _ = f.write_all(out.as_bytes());
    }
}

fn on(word: Option<&str>) -> Result<bool, String> {
    match word {
        Some("an" | "auf") => Ok(true),
        Some("aus" | "zu") => Ok(false),
        w => Err(format!("an oder aus erwartet, nicht {w:?}")),
    }
}

fn run(app: &mut App, line: &str) -> Result<String, String> {
    let mut w = line.split_whitespace();
    match w.next() {
        Some("modul") => {
            let name = w.next().ok_or("Name fehlt")?;
            let kind: Kind = serde_json::from_value(name.into()).map_err(|_| format!("unbekannt: {name}"))?;
            let value = on(w.next())?;
            app.dev_module(kind, value);
            Ok("ok".into())
        }
        Some("schalter") => {
            let name = w.next().ok_or("Name fehlt")?;
            app.dev_switch(name, on(w.next())?)?;
            Ok("ok".into())
        }
        Some("hud") => {
            app.hud_on = on(w.next())?;
            Ok("ok".into())
        }
        Some("menue") => {
            if on(w.next())? {
                app.open_editor(View::Full)
            } else {
                app.close_editor()
            }
            Ok("ok".into())
        }
        Some("chat") => {
            app.dev_chat(on(w.next())?);
            Ok("ok".into())
        }
        // Testnachricht oder Testbefehl, nur in Mett-Debug benutzen.
        Some("senden") => {
            let text = line.trim_start().strip_prefix("senden").unwrap_or_default().trim();
            // Befehle nur für die Testwelt: Figur versetzen, Blöcke setzen, sterben.
            let allowed = ["/tp ", "/setblock ", "/kill @s", "/time ", "/gamemode "];
            if text.is_empty() || (text.starts_with('/') && !allowed.iter().any(|a| text.starts_with(a))) {
                return Err("nur Text oder Testbefehle".into());
            }
            app.dev_send(text.into())?;
            Ok("ok".into())
        }
        // So tun, als würde gespielt, auch im Hintergrund.
        Some("spielen") => {
            app.dev_playing(on(w.next())?);
            Ok("ok".into())
        }
        Some("f3") => {
            app.dev_debug(on(w.next())?);
            Ok("ok".into())
        }
        // Server anpinnen oder alle lösen: `anpinnen <Adresse[:Port]>`, `anpinnen -`.
        Some("anpinnen") => app.dev_pin(w.next().ok_or("Adresse fehlt")?).map(|_| "ok".into()),
        Some("wegpunkt") => app.dev_waypoint().map(|_| "ok".into()),
        // Stand der eigenen Figur und des Platzes im Hauptmenü.
        Some("figur") => Ok(app.dev_body()),
        Some("diagnose") => Ok(app.dev_report()),
        Some("stand") => Ok(app.dev_states()),
        // Holt Minecraft nach vorn, ohne etwas zu tun.
        Some("vorne") => link("minecraft:"),
        Some("welt") => {
            let name = w.next().ok_or("Ordner fehlt")?;
            if !name.chars().all(|c| c.is_ascii_alphanumeric() || "-_=+".contains(c)) {
                return Err("ungültiger Ordner".into());
            }
            link(&format!("minecraft://?load={name}"))
        }
        Some("server") => {
            let host = w.next().ok_or("Adresse fehlt")?;
            let port: u16 = w.next().map_or(Ok(19132), str::parse).map_err(|_| "Port ungültig")?;
            if !host.chars().all(|c| c.is_ascii_alphanumeric() || ".-".contains(c)) {
                return Err("ungültige Adresse".into());
            }
            app.dev_join(host, port);
            Ok("Beitritt angefordert".into())
        }
        other => Err(format!("unbekannter Befehl {other:?}")),
    }
}

fn link(url: &str) -> Result<String, String> {
    if crate::window::open(url) { Ok(format!("geöffnet: {url}")) } else { Err("Link ließ sich nicht öffnen".into()) }
}
