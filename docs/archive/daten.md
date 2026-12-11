> Historical document (German), kept for reference. Current rules: [AGENTS.md](../../AGENTS.md), decisions: [decisions.md](../decisions.md).

# Welche Spieldaten Mett braucht (Stand 09.12.2026)

Grundlage für den Umbau „keine Suche durch den ganzen Speicher mehr“. Heute findet jedes Lesemodul seine Objekte über eine
eigene Suche durch den Spielspeicher (`Reader::scan`). Künftig kommen sie von wenigen Wurzeln aus, die ein Plugin im
Spiel einfängt.

| # | Daten | Wofür (Module) | Heute gefunden über | Suchen | Künftig |
|---|---|---|---|---|---|
| 1 | Eigenes Inventar und Rüstung: Name, Anzahl, Schaden, Platz | Armor HUD, Gegenstandszähler, Warnungen | `inventory.rs`: Namen der Gegenstände mit Prüfsumme, eigene Stapel an der Server-Nummer | 5 | Eigene Figur → Inventar |
| 2 | Eigene Effekte: Art, Restzeit | Effekte | `inventory.rs` (`own_effects`) | 1 | Eigene Figur → `MobEffectsComponent` |
| 3 | Eigene Werte: Hunger, Sättigung, Erschöpfung, Leben | AppleSkin, Warnung „wenig Leben“ | `attributes.rs`: Namen der Werte | 3 | Eigene Figur → Werteliste |
| 4 | Eigene Figur: Blickrichtung, Position, Dimension, Tod, eigene Welt | Kompass, F3, Wegpunkte, Chunk-Grenzen | `rotation.rs`: Typnamen (EnTT) | 2–4 | Verzeichnis der Bausteine über die Spielinstanz; Kamera direkt im Plugin |
| 5 | Chat-Modell zum Senden | Eigene Chat-Eingabe | `model.rs`: Tabellen des HUD-Controllers | 1 | Anker: HUD-Controller eingefangen, Modell bei +0xd48 |
| 6 | Chat-Nachrichten | Chat-Verlauf | `sources/chat.rs`: Form der Nachrichtenlisten | 1 | Spielinstanz → Nachrichtenliste |
| 7 | Befehlsliste | Befehlshinweise im Chat | `commands.rs` | 2 | Spielinstanz → Befehle |
| 8 | Spielerliste: Namen, Gesichter | Tab-Liste | `players.rs`: Form der Liste | 1 | Spielinstanz → Welt → Spielerliste |
| 9 | Server-Adresse | Ping, F3, Wegpunkte je Server, „Aktuellen Server anpinnen“ | `server.rs`: Klassenname `webrtc::ProxyConnection` | 1 | Spielinstanz → Netzwerk |
| 10 | Zahlen-Einstellungen (Sichtfeld, Helligkeit, Chat-Werte), lesen und schreiben | Zoom, Fullbright, Java-Aussehen | `options.rs`, `named.rs`: Namen der Einstellungen | 6 | Spielinstanz → Einstellungen |
| 11 | Oberfläche: Chat-Anzeige, Fadenkreuz, Schnellleiste, Hungerleiste, Sichtbarkeit | Chat-Anzeige verschieben, Crosshair, Armor an der Leiste, AppleSkin-Lage | `uitree.rs`: Namen der Elemente | 6 | Spielinstanz → Bildschirme → Elementbaum |
| 12 | Symboltafeln `font/glyph_XX` | Server-Symbole in Chat und Tab-Liste | `sheets.rs`: Name im Verzeichnis | 1 | Spielinstanz → Schriften |

## Ohne Suche durch den Speicher (bleibt)
- Sende- und Befehlsfunktion des Chats, HUD-Controller-Tabellen, Typbeschreibungen: aus dem Programmabbild (`compat`).
  Das Abbild (~340 MB) wird bisher bei jedem Bedarf neu gelesen; künftig einmal je Spielstart.
- Zeichnen (DXGI), Eingaben (Fensternachrichten, GameInput), Zoom-Tasten, Screenshots, angepinnte Server (Bildschirmerkennung).

## Wurzeln
- **HUD-Controller**: Ein Plugin hängt in seine Funktionstabelle kleine Fangstellen, die nur das aufgerufene Objekt
  merken und weiterspringen. Daraus: Chat-Modell (+0xd48) → Spielinstanz (Modell +0x58).
- **Spielinstanz**: Von ihr aus werden alle übrigen Daten erreicht, indem Mett den Verweisen folgt (begrenzte Tiefe und
  Menge, wenige Megabyte), statt Gigabytes zu durchsuchen. Die Erkenner der Module bleiben, sie bekommen nur diese Blöcke.

## Stand nach dem Umbau (09.12.2026, geprüft in eigener Welt und auf Lifeboat)
| Daten | Weg | Stand |
|---|---|---|
| Chat-Modell (Eingabe) | Anker: HUD-Controller +0xd48 | läuft |
| Figur, Position, Dimension, Tod | Verzeichnis der Bausteine, gefunden über den Eintrag der Figur | läuft |
| Inventar, Rüstung | Figur (`ActorOwnerComponent`) als Wurzel, Inventar einen Schritt darunter | läuft |
| Einstellungen | Spielinstanz 0x208 → 0x278 → 0x3e0, alle Einstellungen als Felder | läuft |
| Oberfläche (Chat-Anzeige, Crosshair, Leisten) | HUD-Controller +0x10; Wege von der Spielinstanz wechseln | läuft |
| Server-Adresse | Spielinstanz 0x1c8 → 0x88 → 0x1e0 | läuft |
| Befehlsliste | Spielinstanz 0x1e0 → 0xd8 | eingetragen, ungeprüft |
| Effekte | Effektliste der Figur als Wurzel | ungeprüft (kein Effekt aktiv) |
| Chat-Verlauf | Chat-Anzeige (`chat_panel` → `chat_text`, Text im Baustein bei +0x1a0); jede sichtbare Zeile wird mitgeschrieben, nur im Arbeitsspeicher | läuft (seit 1.26.70 keine Nachrichtenliste mehr) |
| Werte (AppleSkin) | Namen im Programm (Text, dann Länge); Liste der Figur aus `AttributesComponent` (0x50 Bytes, Liste ab +0x18) als Wurzel | läuft |
| Symboltafeln | Spielinstanz 0x1b0 → 0x1e8 (Verzeichnis der Bilder) | läuft |

Werkzeuge zum Bestimmen der Wege: `wege`, `figurwege`, `pfad`, `zeiger`, `worte`, `lauf` (Beispiele in `crates/mett-client/examples`).
Nur sie dürfen mit `gamemem::roots::for_tools()` noch den ganzen Speicher durchsuchen.
