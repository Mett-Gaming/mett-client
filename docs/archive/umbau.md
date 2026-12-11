> Historical document (German), kept for reference. Current rules: [AGENTS.md](../../AGENTS.md), decisions: [decisions.md](../decisions.md).

# Umbauplan: Mischform (Stand 28.11.2026, noch nicht begonnen)

Ziel: Den Einstieg über Namen behalten, aber Lesen und Zeichnen dorthin verlegen, wo sie am wenigsten kosten. Der Nutzer
hat nach dem Vergleich mit Flarial und Latite zugestimmt, einen Plan zu schreiben; die Regeln in `AGENTS.md` sind
dafür noch **nicht** geändert.

## 📏 Messung vorher (Mett-Debug, 2560 × 1440, Werkzeug `messen`)
- 🎨 Zeichnen im Spiel: 0,66 ms je Bild, mit HUD deutlich mehr Ruckler (41 statt 1–10 in 30 s). Seit dem Zwischenspeicher
  (`render::native`, neu gezeichnet wird nur bei Änderung): 0,29 ms.
- 🔎 Speichersuchen: in den ersten Minuten nach dem Betreten einer Welt bis zu 50 s Suchzeit je 5 Minuten, Client bis 68 %
  eines Kerns; Ruckler fielen mit Suchen zusammen. Seitdem: eine Suche zugleich, danach sechsmal so lange Pause
  (`gamemem::scans`), Rüstung nur nach Inventaränderung, Schrifttafeln nur beim Öffnen des Chats, Einstellungssuche
  in einem statt zehn Durchgängen. Beenden des Clients: 1,4 s statt bis zu 51 s.
- ⚠️ Die Messungen schwanken stark, solange am PC gearbeitet wird (Fokuswechsel). Für Vergleiche nur ruhige Läufe nehmen.

## 🧭 Was die Mischform ändert
| Teil | Heute | Mischform |
|---|---|---|
| Finden (Namen, Abstände ableiten) | Client, von außen | bleibt im Client: einmal je Welt, darf langsam sein |
| Laufendes Lesen (Richtung, Inventar, Werte) | Client, `ReadProcessMemory` alle 15–500 ms | Plugin liest die gefundenen Stellen direkt, je Bild, ohne Prozesswechsel |
| Zeichnen | Client baut die Szene, Plugin zeichnet | gleich; das Plugin setzt nur frische Werte ein (z. B. Kompass) |
| Prüfen vor jedem Lesen | im Client | im Plugin, wie heute schon vor jedem Schreiben (`usable`, Klasse, Name) |

## 🪜 Schritte
1. **Regeln anpassen (Nutzer):** „`gamemem` ist der einzige Ort mit Prozesszugriff“ erweitern um: „Plugins dürfen
   Stellen lesen, die der Client über Namen gefunden und übergeben hat, und prüfen sie vor jedem Lesen.“
2. **Übergabe:** Ein Auftrag je Funktion wie heute bei Zoom und Fullbright (`mett_plugin::*::Order`), mit Stelle,
   Kennung und erwarteter Klasse. Unbekanntes wird abgelehnt.
3. **Erstes Modul: Blickrichtung.** Größter Gewinn (heute alle 15 ms von außen). Danach Rüstung und Effekte.
4. **Messen** mit `messen` und den Entwicklerbefehlen, jeweils mit und ohne Modul.
5. **Später, nur nach Rückfrage:** Dinge, die nur im Spiel gehen (Bewegungsunschärfe, Block-Umrandung, Freelook).

## ⚖️ Abwägung
- ✅ Kein Prozesswechsel je Wert, keine Verzögerung, weniger Last im Client.
- ✅ Updates treffen weiter nur einzelne Funktionen, weil das Finden über Namen bleibt.
- ❌ Ein Fehler beim Lesen im Spiel kann das Spiel treffen; deshalb vor jedem Lesen prüfen wie bei `chatui`.
- ❌ Mehr Code im Spiel, mehr Angriffsfläche für Anti-Cheat-Heuristiken (Server sehen davon weiterhin nichts).

## 🛠️ Werkzeuge für Tests ohne Nutzer (nur Entwicklung)
- Feature `entwicklung` (`crates/mett-client/src/dev.rs`, nie im Paket): Befehle in `%LOCALAPPDATA%\MettGaming\MettClient\dev\befehle.txt`,
  Antworten in `antwort.txt`: `modul`, `schalter`, `hud`, `menue`, `chat`, `diagnose`, `vorne`, `welt <Ordner>`,
  `server <Adresse> [Port]` (Server nur mit Erlaubnis des Nutzers).
- Welten und Server über Minecrafts eigene Links: `minecraft://?load=<Ordner>`, `minecraft://connect/?serverUrl=…`,
  `minecraft:` holt das Spiel nach vorn. Kein Eingriff ins Spiel, keine simulierten Eingaben.
- `cargo run --release -p mett-client --example messen -- <Sekunden> <hud.dll>`: Bildzeiten, Ruckler, Rechenzeit des
  Clients, Zeichenzeit des Plugins.
- Diagnose-Zeile „Speichersuchen“: Suchen der letzten 5 Minuten je Stelle im Code.

## 🔥 Messung 08.12.2026: Lifeboat-PvP mit und ohne Mett
- Ohne Mett (Ereignisprotokoll, 9 Minuten): 178 FPS im Mittel, 1%-Tief 111. Mit Mett (Stand von v0.5.1): 109 FPS, 1%-Tief 43.
- Ursache, einzeln abgeschaltet in Mett-Debug: der Hilfsthread von `chatui` weckte den Hauptthread des Spiels alle 10 ms
  per `SendMessageTimeout`, solange Chat-Anzeige oder Java-Aussehen aktiv waren (FPS 176 → 87). Jetzt nur noch bei neuem
  Auftrag, wenn der Client verschwindet, und für die Chat-Anzeige alle 250 ms: 173–177 FPS mit Chat gegenüber 168–179 ohne.
- Rest: das HUD-Zeichnen kostet noch etwa 10 % (158 FPS mit allem an). Nächster Schritt: Zeichnen ohne D3D11On12.
