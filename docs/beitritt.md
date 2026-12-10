# 🔌 Server-Beitritt ohne Link (Untersuchung, 10.12.2026, Minecraft 1.26.70)

Der Link `minecraft://connect?serverUrl=…` ist entfernt: Den Text `serverUrl` gibt es im Programm nicht mehr. Links gehen
über `GameLaunchHelper.exe`; `addExternalServer` kommt beim laufenden Spiel ebenfalls nicht an.

## Was Minecraft selbst benutzt
- Die neue Oberfläche (Ore UI) meldet für ihr JavaScript Funktionen an, u. a. `joinExternalServer`, `addExternalServerWorld`,
  `editExternalServer`, `removeExternalServerWorld`, `clearJoinExternalServerTaskState`.
- Anmeldung: `lea rdx, "joinExternalServer"`, dann `rsi->vtable[4](rsi, Name, Funktor)`. Der Funktor (0x18 Byte) hält
  das Objekt der Oberfläche (+0), einen zweiten Wert (+8) und die Funktion (+0x10).
- Die Funktion bekommt `rcx` = Objekt, `rdx` = Argument aus JavaScript (wird unverändert weitergereicht). Sie setzt den
  Stand der Aufgabe (`[Objekt+0x118]`: +0x10 = 1, +0x14 = 1 „läuft“) und ruft
  `Beitritt(rcx = [Objekt+0x18], rdx = Argument, r8/r9 = Rückmeldungen)`.
- `Beitritt` reicht an `[Objekt+0x18]+0x268` weiter; dort wird mit dem Argument zuerst in `[+0x78]` nachgesehen
  (vermutlich die Liste der eigenen Server, Argument = Kennung des Eintrags).

## Offen
1. Was genau `rdx` ist (Kennung als Zahl, Text oder Zeiger auf ein Objekt der Oberfläche).
2. Wie das Plugin das Objekt der Oberfläche findet, auch wenn der Spielen-Bildschirm nicht offen ist.
3. Wie ein Server ohne Eintrag in der Liste verbunden wird (vermutlich erst `addExternalServerWorld`).
4. Aufruf im Hauptthread des Spiels (wie beim Senden im Chat-Plugin), mit eigenen Mustern in `compat`.

Werkzeuge: `xref <Text>` (Text und Code, der darauf verweist), `bytes <Adresse> <Länge>` (Bytes aus dem Abbild, zum
Zerlegen mit capstone).

## Stand 10.12.2026 (Fortsetzung)
- Menü-Skript (`data/gui/dist/hbui/index-*.js`): `joinExternalServer(id)` mit der **Nummer eines Eintrags**;
  `addExternalServerWorld(Name, Adresse, parseInt(Port))` legt einen Eintrag an, danach steht `addedServerId` bereit.
- Funktor von `joinExternalServer` (0x18 Byte): +0 Beschreibung im Programm, **+8 Objekt der Oberfläche F**, +0x10 Funktion.
  F hat eine eigene Funktionstabelle im Programm; Klassennamen (RTTI) gibt es nicht.
  F+0x18: Modell M; F+0x118: Stand der Aufgabe (+0x14 = 1 „läuft“).
- `joinExternalServer`-Funktion: `(rcx = F, rdx = Nummer)` → `Beitritt(M, Nummer, …)` → `M+0x268`; die Liste der Server
  liegt bei `[M+0x2E0]` (L). Nachschlagen: `L.find(&aus, Nummer)`.
- `addExternalServerWorld`-Funktion: `(rcx = F2, rdx = &Ergebnis, r8 = &Name, r9 = &Adresse, 5. = Port)` →
  `L.add(&aus, &Name, &Adresse, Port)`; Name und Adresse sind `std::string` (Größe +0x10, Platz +0x18). Ergebnis
  `{i32 Nummer oder Fehler, bool ok}`; F2+0x40 = `addedServerId`.
- Im Hauptmenü gibt es keinen HUD-Controller, also keinen Anker und keine Spielinstanz.

## Nächster Schritt
F finden, ohne den Speicher zu durchsuchen: Fangstellen in F's Funktionstabelle (wie beim Anker). Die Tabelle steht
im Funktor nicht; sie kommt über den Code, der F anlegt (Muster in `compat` neben dem Namen `joinExternalServer`).
Erst prüfen, ob das Spiel im Hauptmenü überhaupt Funktionen aus dieser Tabelle aufruft.

## Fangstelle getestet (10.12.2026)
- Im ruhenden Hauptmenü ruft Minecraft keine Funktion von F auf. Beim Öffnen von **Spielen** ruft es **Eintrag 3** von
  F's Funktionstabelle auf; die Fangstelle (`mett_chat_catch`, `METT_CATCH`) hält dann F fest. Danach bleibt F gültig.
- Liste: `L = [[F+0x18]+0x2E0]`. `L.add` prüft Name (leer → 0), Adresse (leer → 1), Zeichen (→ 2) und Port (→ 3),
  dann `[L+0x10]->vtable[4](&aus, &Name, &Adresse, Port)` (die Datei der eigenen Server). Fehler daraus werden zu 4, 5
  (vermutlich „gibt es schon“) oder 6.

## Noch zu bauen
1. F's Funktionstabelle über ein Muster in `compat` finden (Code, der sie beim Anlegen einträgt).
2. Im Hauptthread: Eintrag anlegen (oder vorhandenen finden), dann `joinExternalServer`-Funktion mit (F, Nummer).
   Offen: wie ein vorhandener Eintrag gefunden wird, wenn `add` „gibt es schon“ meldet.
3. Ohne gefangenes F (Spielen noch nie geöffnet): Hinweis im Menü statt Beitritt.

## ✅ Umgesetzt (10.12.2026)
- `compat::join` findet die drei Stellen (Tabelle über Muster, Beitreten und Eintragen über ihre Namen), Abstände in
  `compat::join::LAYOUT`.
- Das Chat-Plugin legt beim Start eine Fangstelle in die Tabelle (`mett_chat_catch`) und tritt auf Auftrag
  (`mett_chat_join`) im Hauptthread bei: vorhandenen Eintrag nach Adresse und Port suchen, sonst anlegen, dann beitreten.
- Bedingung: „Spielen“ muss in der Sitzung einmal geöffnet worden sein; vorher meldet der Knopf das.
- Auf Lifeboat geprüft: Klick auf den angepinnten Knopf verbindet.
