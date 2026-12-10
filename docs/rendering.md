# 🎨 Zeichnen in der Welt mit Tiefe (Plan, 10.12.2026)

Ziel: Linien und Flächen in der Welt, die hinter Blöcken verschwinden, für spätere Funktionen. Chunk-Grenzen bleiben wie
in Java ohne Tiefe. Hitboxen oder Umrisse anderer Spieler bleiben ausgeschlossen (`AGENTS.md`).

## Weg
Nur Standardaufrufe von Direct3D 12, keine Stellen in Minecrafts Renderer:
1. **Tiefenpuffer finden:** Haken in `CreateDepthStencilView`, `OMSetRenderTargets`, `ClearDepthStencilView`
   (Tabellen aus eigenen Probe-Objekten, wie bei der Bildausgabe). Erst messen: Wann legt Minecraft Ansichten an, welche
   bindet es beim Zeichnen der Welt, welche Größe und welches Format?
2. **Kameramatrix:** aus Position, Blick und Sichtfeld nachrechnen (wie heute) und mit der Tiefe abgleichen, oder die
   Matrix des Spiels lesen. Offen: Nah- und Fernebene, umgekehrte Tiefe, Kamerawackeln.
3. **Eigene Pipeline:** Linien/Flächen als Dreiecke, Tiefentest gegen eine Kopie des Spieltiefenpuffers, vor `Present`.
4. **Erste Anwendung:** z. B. Wegpunkte als Säulen, die hinter Blöcken verschwinden.

## Stand
- Schritt 1 gebaut als Feature `messen` von `plugin-hud` (`depth.rs`, gelesen über `METT_DEPTH` mit dem Werkzeug
  `zaehler`). Offen: ob Minecraft nach dem Start (z. B. beim Betreten einer Welt) neue Ansichten anlegt; sonst sieht
  der Haken die Zuordnung Ansicht → Puffer nie.

## Messung 10.12.2026
- Direkt nach dem Laden: 0 angelegte Ansichten, ~108 000 Bindungen mit Tiefe, ~9 200 Leerungen.
- Nach Verlassen und Betreten der Welt und F11 hin und zurück: 27 Ansichten angelegt. Die zuletzt gebundene Ansicht
  gehört zu einem Puffer mit **2560 × 1440, Format 45 (`D24_UNORM_S8_UINT`)**, also in Bildgröße.
- Offen: Welcher Anlass legt neu an (Welt oder Fenstergröße)? Ist die zuletzt gebundene Ansicht die der Welt oder die
  der Oberfläche? Dafür je Ansicht zählen, wie oft sie gebunden wird, und welche vor `Present` zuletzt.

## Messung 2 (10.12.2026)
- Minecraft benutzt zwei Tiefen-Ansichten: `…180` (rund 94 % der Bindungen, die Welt) und `…1a0` (Nebenpass).
- **Schon das Betreten einer Welt legt die Ansichten neu an** (10 Stück), ohne F11. Nach dem Start über den Launcher
  sieht das Plugin die Zuordnung also, sobald man eine Welt betritt.
- Puffer der Welt: 2560 × 1440, Format 44 (`R24G8_TYPELESS`): lässt sich als `R24_UNORM_X8_TYPELESS` lesen.

## Nächste Schritte
1. Zustand des Puffers beim `Present` klären (Barrieren), dann jedes Bild eine Kopie in eine eigene Textur.
2. Tiefe des Spiels in Abstand umrechnen: Nah-/Fernebene und Richtung (umgekehrt?) an bekannten Abständen messen.
3. Eigene Pipeline: Dreiecke/Linien mit unserer Kamera, im Pixel-Shader gegen die Kopie prüfen.

## Messung 3 (10.12.2026): Probe
- Die Probe hat nicht gegriffen: Die Ansicht der Welt (`…180`) wird beim Betreten einer Welt **nicht** neu angelegt,
  nur Nebenansichten (`…188`, `…190`, 2560 × 1440, Format 44). Neu angelegt wurde `…180` nur nach F11 (Fenstergröße).
  Die früheren Werte zu „Puffer der Welt“ stammten aus diesen Nebenansichten.
- Ohne Zuordnung Ansicht → Puffer gibt es keinen Puffer zum Kopieren. Wege: Fenstergröße einmal ändern (F11 oder durch
  Mett), Plugin früher laden (vor dem Anlegen), oder die Zuordnung anders gewinnen.

## Früh laden und Absturz der Probe (10.12.2026)
- **Früh laden klappt:** Der Client lädt das HUD-Plugin 200 ms nach dem Prozessstart. Das Plugin sah danach das Anlegen
  der Tiefenansichten (4 Stück, Bildgröße, `D24_UNORM_S8_UINT`).
- **Die Probe hat Minecraft aufgehängt:** Nach zwei Kopien (Barriere `DEPTH_WRITE → COPY_SOURCE`, Kopie, zurück) stand
  das Spiel schwarz und reagierte nicht mehr. Vermutung: Minecraft benutzt die neuen Barrieren von Direct3D 12
  (`ID3D12GraphicsCommandList7::Barrier`, Layouts statt Zustände); alte Barrieren auf solche Puffer führen zum Hänger.
  Oder der angenommene Zustand stimmt beim Start nicht.
- Bis das geklärt ist: **keine Befehle in Minecrafts Listen schreiben.** Die Probe bleibt im Feature `messen` und ist
  nicht in den normalen Fassungen.

## Nächster Schritt
Erst nur messen, nichts schreiben: Haken auf `ResourceBarrier` und `Barrier` (neue Barrieren) zählen, welche Art
Minecraft für den Tiefenpuffer benutzt und in welchem Zustand/Layout er beim Leeren und vor `Present` ist.

## Messung 4 (10.12.2026)
- Minecraft benutzt nur alte Barrieren (`ResourceBarrier`), keine neuen.
- Die meistgebundene Tiefenansicht (Welt) wird nicht mit `CreateDepthStencilView` angelegt, auch nicht beim frühen
  Laden; vermutlich kopiert Minecraft sie aus einem Vorrat (`CopyDescriptors*`). Gemessen wurde bisher ein Nebenpuffer
  (`COMMON → DEPTH_WRITE`); die abgestürzte Probe hatte wohl auch diesen.
- **Absturz beim Einspielen** der Fassung mit Haken in `CopyDescriptors*`: `0xC0000409`, Unterart 10 (Control Flow
  Guard). Vermutlich ein Aufruf in die gerade entladene alte Fassung. Fassungen mit diesen Haken nur noch mit frischem
  Start testen, nie im laufenden Spiel austauschen; vor dem Einbau in die normale Fassung das Entladen absichern.

## Messung 5 (10.12.2026, frischer Start)
- **Welt-Tiefenpuffer:** meistgebundene Ansicht, beim frühen Laden direkt mit `CreateDepthStencilView` angelegt (keine
  Kopien). Puffer 2560 × 1440, Format **`D24_UNORM_S8_UINT`** (fest, nicht typlos).
- **Keine Barrieren** auf diesem Puffer: Er bleibt dauerhaft im selben Zustand. Den Anfangszustand misst die nächste
  Fassung über `CreateCommittedResource*`/`CreatePlacedResource*` (`METT_DEPTH_MADE`).
- Lesen: Kopie in einen eigenen Puffer `R24G8_TYPELESS` (gleiche Formatfamilie), dann als `R24_UNORM_X8_TYPELESS`.

## Messung 6 (10.12.2026, frischer Start)
- Alle Tiefenpuffer legt Minecraft mit `CreateCommittedResource` an, **Anfangszustand `COMMON` (0)**, darunter der
  Welt-Tiefenpuffer (2560 × 1440, `D24_UNORM_S8_UINT`). Zusammen mit „keine Barrieren“ heißt das: Minecraft führt ihn
  dauerhaft als `COMMON` und zeichnet trotzdem hinein (der Treiber verzeiht das ohne Prüfschicht).
- Folge für die Kopie: Barrieren müssen von `COMMON` ausgehen (`COMMON → COPY_SOURCE → COMMON`), nicht von
  `DEPTH_WRITE` wie bei der abgestürzten Probe.

## Nächster Schritt
Kopie in einer eigenen Befehlsliste auf Minecrafts Warteschlange, direkt vor `Present` (nicht in Minecrafts Listen):
`COMMON → COPY_SOURCE`, `CopyResource` in einen eigenen `R24G8_TYPELESS`-Puffer, zurück auf `COMMON`. Erst mit
frischem Start testen, mit Rücklesen eines Punkts zur Prüfung.

## Umstieg (10.12.2026): mit Minecrafts eigenem Renderer zeichnen
Recherche (Flarial dll-oss, Latite, Horion, ReShade): Alle offenen Bedrock-Clients zeichnen in der Welt über das Spiel:
Haken in `LevelRenderer::renderLevel` (Flarial, Latite), Tessellator aus dem `ScreenContext` (`begin`/`vertex`/`color`),
abschicken mit `MeshHelpers::renderMeshImmediately(ScreenContext, Tessellator, Material)`, Material z. B.
`selection_box`/`selection_overlay` aus `mce::RenderMaterialGroup`. Punkte relativ zur Kameraposition des Spiels
(`LevelRenderer`-Ursprung). Verdeckung macht dann das Spiel. Flarial kopiert die Tiefe nur unter D3D11; unter D3D12 ist
der Teil abgeschaltet. Die eigene Kopie (Feature `messen`) bleibt als Messung, kommt nicht in normale Fassungen.

### Einstiege über Namen (1.26.70)
- Das Spiel enthält vollständige Funktionssignaturen (`__FUNCSIG__`) für Zeitmessung, z. B.
  `virtual void __cdecl InGamePlayScreen::_renderLevel(ScreenContext &, const FrameRenderObject &)`. Ein Zeiger darauf
  liegt in einer Beschreibung im Datenbereich; der Code, der diese Beschreibung lädt, liegt in der Funktion selbst
  (Werkzeuge `signaturen`, `zeigerauf`, `umfeld`).
- Weitere: `InGamePlayScreen::_renderLevelPrep(ScreenContext &, LevelRenderer &, Actor &)`,
  `LevelRendererCamera::render(BaseActorRenderContext &, const ViewRenderObject &, IClientInstance &)`.
- Texte: `Untagged Tessellator Mesh` (mehrfach im Code benutzt, Kandidat für Stellen um `renderMeshImmediately`),
  `Material_RenderMaterialGroup`, Materialnamen `selection_box`, `selection_overlay`.

### Umgesetzt (10.12.2026, Feature `welt3d`, `compat::world3d`, `plugin-hud/src/world3d.rs`)
- `_renderLevel` ruft das Spiel direkt auf, ein Tabellenplatz dafür wird nie benutzt. Eingehängt wird deshalb
  `InGamePlayScreen::render` (Tabellenplatz, über seine Signatur).
- Nach `_renderLevel` ist die Welt-Kamera schon abgebaut; Linien dort landen im Bildschirmraum. Gezeichnet wird daher in
  `LevelRenderer::renderLevel`: das einzige Ziel, das `_renderLevel` direkt aufruft und dem es das Bild (`r8`) weitergibt.
  Es wird umgeleitet (erste Befehle ohne Bezug auf ihre Adresse in eine Rücksprungstelle, `jmp [rip]` an ihre Stelle).
  Geschrieben und zurückgebaut wird nur auf dem Zeichen-Thread vor dem Original von `render` bzw. unter derselben Sperre
  beim Entladen. Gezeichnet wird nach dem Original, wie bei Latite.
- `ScreenContext`: Farbe `+0x30` (4 Floats, Merker „gilt“ bei `+0x10`), Tessellator `+0xB0`. `begin(tess, 0, Art, Anzahl,
  0)`, Linien = 4. Viertes Argument von `renderMeshImmediately`: genullte Auswahl (im Spiel 0x20 Byte).
- Material: `MaterialPtr(&Ziel, Gruppe, &HashedString)`. `HashedString` = Kennung (FNV-1, 64 Bit), Zeiger `+0x08`,
  Länge `+0x10`, Merker „geliehen“ `+0x28` = 1. Verdeckt: `selection_box` (deckend); ohne Verdeckung: `ui_fill_color`.
- Punkte relativ zum Auge der Figur.

### Offen
- Linien sind 1 Pixel breit; dicke Linien bräuchten schmale Vierecke.
- Statustexte im Menü, dann aus dem Testschalter in normale Fassungen.
