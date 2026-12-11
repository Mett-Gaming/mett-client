//! Zustand des Clients: folgt dem Spiel, zählt Eingaben und schickt die Anzeige ins HUD-Plugin.
use crate::apple_link::AppleLink;
use crate::chat_keys;
use crate::chat_link::ChatLink;
use crate::cross_link::CrossLink;
use crate::editor::{self, Action, Editor, View};
use crate::focus;
use crate::game::{self, Status, Watcher};
use crate::gear_link::{self, GearLink};
use crate::marker;
use crate::named;
use crate::panel_link::{Goal, PanelLink, State as PanelState, Want};
use crate::ping_link::PingLink;
use crate::pinned_link;
use crate::players_link::{self, PlayersLink};
use crate::plugins::Plugins;
use crate::screen::Screen;
use crate::shots::Shots;
use crate::style_link::StyleLink;
use crate::turn_link::{Body, TurnLink};
use crate::value_link::ValueLink;
use crate::window;
use crate::zoom_link::ZoomLink;
use hud::chat_input::{ChatInput, Key};
use hud::hints::Hints;
use hud::lang::t;
use hud::ui::Input;
use hud::{Draw, Keys, Kind, java_chat};
use hudlink::{Event, control};
use render::Metrics;
use sources::presence::Presence;
use sources::{CpsCounter, Hub, Reading, Stopwatch, Wanted};
use std::path::PathBuf;
use std::time::{Duration, Instant};
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Gdi::ClientToScreen;
use windows::Win32::System::SystemInformation::GetLocalTime;
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::WindowsAndMessaging::*;

/// Sichtfeld im Bild gegenüber dem Wert in Minecrafts Einstellungen.
const FOV_SCALE: f32 = 1.1;
/// Ladezustand: so lange höchstens, so lange voll stehen lassen, Fehler so lange zeigen, so lange ausblenden.
const LOADING_MOST: Duration = Duration::from_secs(60);
const LOADING_LEAST: Duration = Duration::from_secs(3);
const LOADING_HOLD: f32 = 1.5;
const LOADING_FAILED: f32 = 8.0;
const LOADING_FADE: f32 = 0.6;

/// States for the loading bar: a feature that already had a result during this load counts as done, even if it is
/// searching again (retry).
fn settle(
    states: &[(&'static str, &'static str)],
    settled: &std::collections::BTreeSet<&'static str>,
) -> Vec<(&'static str, &'static str)> {
    let busy = |s: &str| hud::loading::class(s) == hud::loading::Class::Loading;
    states.iter().map(|&(n, s)| if busy(s) && settled.contains(n) { (n, "läuft") } else { (n, s) }).collect()
}

/// Laden nach dem Betreten einer Welt.
struct Loading {
    start: Instant,
    finished: Option<Instant>,
    /// Gezeigter Anteil.
    shown: f32,
    /// Was beim Abschluss fehlgeschlagen war.
    failed: Vec<String>,
    /// Features that already had a result (running or failed) during this load; going back to searching afterwards
    /// (retries) does not hold the load up any more.
    settled: std::collections::BTreeSet<&'static str>,
}

/// So oft wird im Hauptmenü nach dem Platz der angepinnten Server gesehen.
const PIN_LOOK: Duration = Duration::from_millis(500);

pub struct App {
    pub hwnd: HWND,
    pub hud_on: bool,
    pub timed_out: bool,
    pub save_failed: bool,
    exe: String,
    config: config::Config,
    /// `None`, wenn die Einstellungen nicht lesbar waren: dann nie überschreiben.
    path: Option<PathBuf>,
    watcher: Watcher,
    /// Minecrafts Schrift aus der Installation; wird nicht mitgeliefert.
    font: Option<Metrics>,
    /// `None` in der Entwicklung: dort wird nichts ins Spiel geladen.
    screen: Option<Screen>,
    shown: bool,
    /// Letzter Stand, solange Minecraft vorne war: ein Menü ist offen.
    in_menu: bool,
    fps: Option<u32>,
    status: String,
    game: HWND,
    editor: Option<Editor>,
    mouse: Input,
    keys: Keys,
    left: CpsCounter,
    right: CpsCounter,
    right_shift: bool,
    /// Wo auf dem nativen Knopf gedrückt wurde.
    armed: Option<POINT>,
    open_after_menu: Option<Instant>,
    hub: Hub,
    stopwatch: Stopwatch,
    /// Seit wann Minecraft läuft.
    started: Option<Instant>,
    presence: Option<Presence>,
    held: Option<VIRTUAL_KEY>,
    link: Option<ChatLink>,
    panel: Option<PanelLink>,
    style: Option<StyleLink>,
    players: Option<PlayersLink>,
    zoom: Option<ZoomLink>,
    apple: Option<AppleLink>,
    ping: Option<PingLink>,
    cross: Option<CrossLink>,
    values: Option<ValueLink>,
    gear: Option<GearLink>,
    turn: Option<TurnLink>,
    /// Platz der angepinnten Server im Fenster, und wann zuletzt nachgesehen.
    pin_line: Option<pinned_link::Line>,
    pin_looked: Option<Instant>,
    /// Für die Diagnose: Klicks, davon auf einem Knopf, losgelassen auf demselben, Link geöffnet.
    pin_counts: [u32; 4],
    /// Gedrückte F3-Taste, und ob dabei eine zweite kam (F3+G).
    f3: Option<bool>,
    /// F3-Menü gerade an; gilt nur für diesen Spielstart.
    debug_on: bool,
    /// Zuletzt gesehen: tot.
    was_dead: bool,
    waypoint_held: bool,
    /// Entwicklung: so tun, als würde gespielt, auch wenn Minecraft nicht vorne ist.
    dev_play: bool,
    /// Stand jedes Moduls, wie ihn das Menü zeigt.
    states: [(&'static str, &'static str); 14],
    /// Ladezustand nach dem Betreten einer Welt: XP-Leiste als Balken.
    loading: Option<Loading>,
    /// In dieser Welt wurde schon geladen; zurück auf `false`, wenn die Figur verschwindet.
    world_seen: bool,
    /// Die eigene Figur war in dieser Welt schon bekannt.
    body_seen: bool,
    /// Seit wann in dieser Welt, und auf welchem Server (für den Verlauf beim Verlassen, etwa nach einem Kick).
    world_since: Option<(Instant, Option<std::net::Ipv4Addr>)>,
    /// Zuletzt war die eigene Figur bekannt, und wann sie verschwand.

    /// Auf diesem angepinnten Server wurde gedrückt.
    pin_armed: Option<usize>,
    /// Sichtfeld aus Minecrafts Einstellungen, und wann es gelesen wurde.
    fov: Option<(f32, Instant)>,
    shots: Shots,
    /// Zuletzt gezeichneter Stand der eigenen Figur.
    drawn_body: Option<Body>,
    /// Zuletzt gezeichnete Richtung.
    drawn: Option<f32>,
    /// Tab wird beim Spielen gehalten.
    tab: bool,
    /// Das Pack dieses Spielstarts blendet Minecrafts Anzeige aus; dann gibt es nichts zu verschieben.
    pack_hides: bool,
    keys_read: Instant,
    /// Für bewegte Farben.
    born: Instant,
    chat_input: ChatInput,
    hints: Hints,
    /// Offen seit.
    chat_open: Option<Instant>,
    /// Verlauf: Zeilen nach oben geblättert, alle Zeilen und Zeilen im Bild.
    scroll: (usize, usize, usize),
    history: &'static str,
    /// Eigene Meldungen im Chat.
    notes: Vec<sources::Line>,
}

impl App {
    pub fn new(
        hwnd: HWND,
        exe: String,
        limited: bool,
        (config, path): (config::Config, Option<PathBuf>),
        plugins: Option<Plugins>,
    ) -> Self {
        let pack_hides = crate::pack::hides_chat();
        Self {
            hwnd,
            hud_on: true,
            timed_out: false,
            save_failed: false,
            watcher: Watcher::new(exe.clone(), limited),
            exe,
            config,
            path,
            font: None,
            screen: plugins.clone().map(|p| Screen::start(hwnd, p)),
            shown: false,
            in_menu: true,
            fps: None,
            status: String::new(),
            game: HWND::default(),
            editor: None,
            mouse: Input::default(),
            keys: Keys::default(),
            left: CpsCounter::default(),
            right: CpsCounter::default(),
            right_shift: false,
            armed: None,
            open_after_menu: None,
            hub: Hub::start(),
            stopwatch: Stopwatch::default(),
            started: None,
            presence: None,
            held: None,
            panel: plugins.clone().map(PanelLink::start),
            style: plugins.clone().map(StyleLink::start),
            players: plugins.is_some().then(PlayersLink::start),
            zoom: plugins.clone().map(ZoomLink::start),
            apple: plugins.is_some().then(AppleLink::start),
            ping: plugins.is_some().then(PingLink::start),
            cross: plugins.clone().map(CrossLink::start),
            values: plugins.clone().map(ValueLink::start),
            gear: plugins.is_some().then(GearLink::start),
            turn: plugins.is_some().then(TurnLink::start),
            pin_line: None,
            pin_looked: None,
            pin_counts: [0; 4],
            f3: None,
            debug_on: false,
            was_dead: false,
            pin_armed: None,
            waypoint_held: false,
            dev_play: false,
            states: [("", ""); 14],
            loading: None,
            world_seen: false,
            body_seen: false,
            world_since: None,

            fov: None,
            shots: Shots::default(),
            drawn_body: None,
            drawn: None,
            tab: false,
            link: plugins.map(ChatLink::start),
            pack_hides,
            keys_read: Instant::now(),
            born: Instant::now(),
            chat_input: ChatInput::default(),
            hints: Hints::default(),
            chat_open: None,
            scroll: (0, 0, 0),
            history: "wartet auf offenen Chat",
            notes: vec![],
        }
    }

    pub fn tick(&mut self) {
        match self.watcher.poll(Instant::now()) {
            Status::Exited => {
                self.close_editor();
                return unsafe { PostQuitMessage(0) };
            }
            Status::TimedOut => {
                self.timed_out = true;
                return unsafe { PostQuitMessage(1) };
            }
            Status::Running if self.started.is_none() => {
                self.started = Some(Instant::now());
                self.presence = Presence::connect("Minecraft Bedrock");
            }
            _ => {}
        }
        #[cfg(feature = "entwicklung")]
        crate::dev::tick(self);
        self.want();
        self.track_death();
        self.photos();
        self.follow();
        self.open_pending();
        self.chat_tick();
        self.paint();
    }

    fn module(&self, k: Kind) -> bool {
        self.config.profile().modules.get(&k).is_some_and(|m| m.enabled)
    }

    fn chat_module(&self) -> bool {
        self.module(Kind::Chat)
    }

    /// Im Spiel, kein Menü. Öffnen wir selbst etwas, ist der Zeiger auch frei.
    fn playing(&self) -> bool {
        if self.dev_play {
            return self.editor.is_none();
        }
        self.in_front() && self.editor.is_none() && (self.chat_open.is_some() || !cursor_visible())
    }

    fn in_front(&self) -> bool {
        !self.game.is_invalid() && unsafe { GetForegroundWindow() } == self.game
    }

    /// Damit sich der Kompass weich bewegt: öfter zeichnen, aber nur wenn er sich dreht.
    pub fn smooth(&mut self) {
        let now = self.turn.as_ref().filter(|_| self.shown && self.editor.is_none()).and_then(TurnLink::degrees);
        let body = self.world_view().then(|| self.body()).flatten();
        // Ladebalken zieht nach und blendet aus: solange er da ist, jedes Mal neu.
        let loading = self.loading.is_some() && self.shown;
        if loading || (now.is_some() && now != self.drawn) || (body.is_some() && body != self.drawn_body) {
            self.paint();
        }
    }

    /// Wird gerade etwas in die Welt gezeichnet, das jeder Bewegung folgen muss?
    fn world_view(&self) -> bool {
        let debug = self.module(Kind::Debug) && self.debug_on;
        self.shown
            && self.editor.is_none()
            && (debug || self.module(Kind::Waypoints) || self.module(Kind::ChunkBorders) || self.module(Kind::Hitboxes))
    }

    fn body(&self) -> Option<Body> {
        self.turn.as_ref()?.body()
    }

    /// Module, die die eigene Position brauchen.
    fn needs_place(&self) -> bool {
        self.module(Kind::Debug)
            || self.module(Kind::Waypoints)
            || self.module(Kind::ChunkBorders)
            || self.module(Kind::Hitboxes)
    }

    /// Eigene Welt? Sagt es die Figur nicht, dann die Server-Erkennung: Hat sie gesucht und keinen Server gefunden, ist
    /// es eine eigene Welt.
    fn local(&self, b: &Body) -> Option<bool> {
        b.local.or_else(|| {
            let p = self.ping.as_ref()?;
            match p.server() {
                Some(_) => Some(false),
                None => p.looked().then_some(true),
            }
        })
    }

    /// Augenposition, wenn sie benutzt werden darf: in eigenen Welten immer, auf Servern nur mit Erlaubnis.
    fn allowed_eye(&self, b: &Body) -> Option<[f32; 3]> {
        let local = self.local(b);
        let ok = local == Some(true) || (local == Some(false) && self.config.coords_on_servers);
        b.eye.filter(|_| ok)
    }

    /// Wozu Wegpunkte gehören: eigene Welten zusammen, Server nach Adresse.
    fn world_key(&self, b: &Body) -> Option<String> {
        match self.local(b)? {
            true => Some("lokal".into()),
            false => self.ping.as_ref()?.server().map(|ip| ip.to_string()),
        }
    }

    /// Hier einen Wegpunkt setzen: Füße, Dimension, Welt.
    fn here(&self) -> Option<([f32; 3], i32, String)> {
        let b = self.body()?;
        let eye = self.allowed_eye(&b)?;
        Some(([eye[0], eye[1] - hud::world::EYE, eye[2]], b.dimension.unwrap_or(0), self.world_key(&b)?))
    }

    /// Beim Sterben den Ort merken, als Wegpunkt „Tod“; der vorige Todesort derselben Welt fällt weg.
    fn track_death(&mut self) {
        let dead = self.body().is_some_and(|b| b.dead == Some(true));
        if dead
            && !self.was_dead
            && self.module(Kind::Waypoints)
            && let Some((at, dimension, world)) = self.here()
        {
            let name = t("Tod");
            self.config.waypoints.retain(|w| !(w.world == world && w.name == name));
            crate::menu::add_waypoint(&mut self.config, at, dimension, world, Some(name));
            self.save();
            self.note("Todesort als Wegpunkt gespeichert");
        }
        self.was_dead = dead;
    }

    fn save(&mut self) {
        if let Some(p) = &self.path {
            self.save_failed = config::save(p, &self.config).is_err();
        }
    }

    /// Kurze eigene Meldung im Chat.
    fn note(&mut self, text: &str) {
        self.notes.push(sources::Line { text: format!("§e{}", t(text)), at: Some(Instant::now()) });
    }

    /// Vorschaubilder nur, solange die Seite offen ist.
    fn photos(&mut self) {
        let open = self.editor.as_ref().is_some_and(|e| e.page == crate::menu::Page::Photos);
        if !open {
            return;
        }
        self.shots.update();
        if let Some(s) = &mut self.screen {
            s.show_photos(self.shots.sheet.as_ref());
        }
        let n = self.shots.list.len().min(crate::shots::MOST);
        if let Some(e) = &mut self.editor {
            e.photos = if self.shots.sheet.is_some() { n } else { 0 };
        }
    }

    /// Sichtfeld höchstens alle fünf Sekunden aus der Datei.
    fn fov(&mut self) -> f32 {
        match self.fov {
            Some((v, at)) if at.elapsed() < Duration::from_secs(5) => v,
            _ => {
                // Gemessen am 09.12.2026 mit zwei Blöcken an Chunk-Ecken: Bei 110 in der Datei zeichnet das Spiel mit
                // etwa 121° senkrecht.
                let v = focus::user_fov().unwrap_or(60.0) * FOV_SCALE;
                self.fov = Some((v, Instant::now()));
                v
            }
        }
    }

    /// Mauszeiger in Bildpunkten des Spielbilds.
    fn cursor_in_frame(&self) -> Option<(f32, f32)> {
        let size = self.screen.as_ref().and_then(Screen::size)?;
        let area = client_area(self.game)?;
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p) }.ok()?;
        let (w, h) = ((area.right - area.left) as f32, (area.bottom - area.top) as f32);
        Some(((p.x - area.left) as f32 * size.0 / w, (p.y - area.top) as f32 * size.1 / h))
    }

    /// Knöpfe der angepinnten Server, solange ihr Platz im Hauptmenü zu sehen ist.
    fn pin_rows(&self) -> Vec<hud::Rect> {
        // Auch ohne Fokus: Das Hauptmenü bleibt zu sehen, wenn ein anderes Fenster vorne ist.
        if !self.module(Kind::Pinned) || self.editor.is_some() || !self.in_menu || self.config.pinned.is_empty() {
            return vec![];
        }
        let (Some(line), Some(size), Some(area)) =
            (self.pin_line, self.screen.as_ref().and_then(Screen::size), client_area(self.game))
        else {
            return vec![];
        };
        let scale = (size.0 / (area.right - area.left) as f32, size.1 / (area.bottom - area.top) as f32);
        pinned_link::rows(line, scale, self.config.pinned.len())
    }

    fn pinned_draw(&self, out: &mut Vec<Draw>) {
        let rows = self.pin_rows();
        let cursor = self.cursor_in_frame();
        let font = self.font.as_ref();
        let none = hud::symbols::Symbols::default();
        for (i, r) in rows.iter().enumerate() {
            let Some(text) = self.config.pinned.get(i).map(|p| p.name.clone()) else { continue };
            let u = r.h / (pinned_link::ROW - 4.0);
            let hover = self.config.pinned.get(i).is_some() && cursor.is_some_and(|c| r.contains(c));
            out.push(Draw::Box {
                rect: *r,
                radius: 0.0,
                color: hud::rgb(if hover { 0x6B6B6B } else { 0x4A4A4A }, 0.95),
            });
            let border = if hover { 0xFFFFFF } else { 0x1E1E1E };
            out.push(Draw::Outline { rect: *r, radius: 0.0, width: u, color: hud::rgb(border, 1.0) });
            let w: f32 = text.chars().map(|c| font.map_or(6.0, |f| f.advance(c, &none))).sum::<f32>() * u;
            let (x, y) = (r.x + (r.w - w) / 2.0, r.y + (r.h - 8.0 * u) / 2.0);
            out.push(Draw::Game { x: x + u, y: y + u, unit: u, color: hud::rgb(0x3F3F3F, 1.0), text: text.clone() });
            out.push(Draw::Game { x, y, unit: u, color: hud::rgb(0xFFFFFF, 1.0), text });
        }
    }

    /// Klick auf einen angepinnten Server: dort drücken und loslassen.
    fn pin_click(&mut self, flags: u32) {
        if flags & (RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_LEFT_BUTTON_UP) == 0 {
            return;
        }
        let rows = self.pin_rows();
        let at = self.cursor_in_frame();
        let hit = at.and_then(|c| rows.iter().position(|r| r.contains(c))).filter(|i| *i < self.config.pinned.len());
        if flags & RI_MOUSE_LEFT_BUTTON_DOWN != 0 {
            self.pin_armed = hit;
            self.pin_counts[0] += 1;
            self.pin_counts[1] += hit.is_some() as u32;
            return;
        }
        if let Some(i) = self.pin_armed.take()
            && hit == Some(i)
        {
            let p = &self.config.pinned[i];
            self.pin_counts[2] += 1;
            // Den Link `minecraft://connect` gibt es seit 1.26.70 nicht mehr: Beitritt wie Minecrafts Menü.
            if let Some(l) = &self.link {
                l.join(&p.host, p.port, &p.name);
                self.pin_counts[3] += 1;
            }
        }
    }

    /// F3, F3+G und die Taste für Wegpunkte, nur beim Spielen.
    fn world_key_event(&mut self, key: VIRTUAL_KEY, down: bool) {
        if cursor_visible() {
            return;
        }
        match key {
            VK_F3 if down => {
                self.f3.get_or_insert(false);
            }
            VK_F3 => {
                if self.f3.take() == Some(false) && self.module(Kind::Debug) {
                    self.debug_on = !self.debug_on;
                }
            }
            // Wie in Java: die Tastenkürzel im Chat, hier nur die, die Mett kann.
            VK_Q if down && self.f3.is_some() => {
                self.f3 = Some(true);
                let now = Some(Instant::now());
                let debug = |text: &str| sources::Line { text: format!("§e§l[Debug]:§r {}", t(text)), at: now };
                self.notes.push(debug("Tastenkürzel:"));
                let keys = ["F3 + B = Hitboxen zeigen", "F3 + G = Chunk-Grenzen zeigen", "F3 + Q = Diese Liste zeigen"];
                self.notes.extend(keys.map(|k| sources::Line { text: t(k).to_string(), at: now }));
            }
            VK_B if down && self.f3.is_some() => {
                self.f3 = Some(true);
                if let Some(m) = self.config.profile_mut().modules.get_mut(&Kind::Hitboxes) {
                    m.enabled = !m.enabled;
                }
                self.save();
            }
            VK_G if down && self.f3.is_some() => {
                self.f3 = Some(true);
                if let Some(m) = self.config.profile_mut().modules.get_mut(&Kind::ChunkBorders) {
                    m.enabled = !m.enabled;
                }
                self.save();
            }
            k if down && k.0 == self.config.waypoint_key as u16 && k.0 != 0 && self.module(Kind::Waypoints) => {
                // Gehaltene Taste zählt einmal.
                if std::mem::replace(&mut self.waypoint_held, true) {
                    return;
                }
                match self.here() {
                    Some((at, dimension, world)) => {
                        crate::menu::add_waypoint(&mut self.config, at, dimension, world, None);
                        self.save();
                        self.note("Wegpunkt gesetzt");
                    }
                    None => self.note("Wegpunkt geht hier nicht: Position unbekannt oder auf Servern aus"),
                }
            }
            k if !down && k.0 == self.config.waypoint_key as u16 => self.waypoint_held = false,
            _ => {}
        }
    }

    /// Chunk-Grenzen, Wegpunkte und F3-Menü.
    fn world(&mut self, screen: (f32, f32), dpi: f32, data: &sources::Snapshot, out: &mut Vec<Draw>) {
        let off = |s: &Option<crate::screen::Screen>| {
            if let Some(s) = s {
                s.set_hitbox(None);
            }
        };
        if self.editor.is_some() || (self.in_menu && self.chat_open.is_none()) {
            off(&self.screen);
            return;
        }
        let Some(b) = self.body() else {
            off(&self.screen);
            return;
        };
        self.drawn_body = Some(b);
        let fov = self.fov();
        let eye = self.allowed_eye(&b);
        let cam = eye.map(|e| hud::world::Camera { eye: e, yaw: b.yaw, pitch: b.pitch, fov, screen });
        if let Some(c) = cam.as_ref().filter(|_| self.module(Kind::ChunkBorders)) {
            // Das Plugin rechnet die Linien beim Zeichnen mit der Kamera um, die es selbst liest.
            out.push(Draw::Camera { eye: c.eye, yaw: c.yaw, pitch: c.pitch, fov: c.fov });
            hud::world::chunk_borders(c, dpi, b.dimension.unwrap_or(0), out);
        }
        if let Some(s) = &self.screen {
            s.set_camera(b.spots.filter(|_| cam.is_some()));
            // Hitboxen liest und zeichnet das Plugin selbst, je Bild mit Minecrafts Renderer.
            s.set_hitbox(b.hitbox.filter(|_| cam.is_some() && self.module(Kind::Hitboxes)));
        }
        if let (Some(c), Some(world)) = (cam.as_ref().filter(|_| self.module(Kind::Waypoints)), self.world_key(&b)) {
            let dim = b.dimension.unwrap_or(0);
            let marks: Vec<hud::world::Mark> = self
                .config
                .waypoints
                .iter()
                .filter(|w| w.world == world && w.dimension == dim)
                .map(|w| hud::world::Mark { name: w.name.clone(), at: w.at, color: w.color })
                .collect();
            hud::world::waypoints(c, &marks, dpi, out);
        }
        if self.module(Kind::Debug) && self.debug_on {
            let (left, right) = self.debug_lines(&b, eye, screen, data);
            let font = self.font.as_ref();
            let symbols = &data.symbols;
            let advance = |c: char| font.map_or(6.0, |f| f.advance(c, symbols));
            hud::debug::draw(screen, java_chat::unit(screen), &left, &right, &advance, out);
        }
    }

    fn debug_lines(
        &self,
        b: &Body,
        eye: Option<[f32; 3]>,
        screen: (f32, f32),
        data: &sources::Snapshot,
    ) -> (Vec<String>, Vec<String>) {
        use hud::debug::fixed;
        let version = game::version().unwrap_or("?".into());
        let mut left = vec![
            format!("Minecraft {version} (Mett-Client {})", env!("CARGO_PKG_VERSION")),
            self.fps.map_or("… fps".into(), |f| format!("{f} fps")),
            String::new(),
        ];
        match eye {
            Some(e) => {
                let feet = [e[0], e[1] - hud::world::EYE, e[2]];
                let block = feet.map(|v| v.floor() as i32);
                let (cx, cz) = hud::world::chunk_of(feet[0], feet[2]);
                left.push(format!("XYZ: {} / {} / {}", fixed(feet[0], 3), fixed(feet[1], 5), fixed(feet[2], 3)));
                left.push(format!("Block: {} {} {}", block[0], block[1], block[2]));
                let inner = (block[0].rem_euclid(16), block[1].rem_euclid(16), block[2].rem_euclid(16));
                left.push(format!(
                    "Chunk: {} {} {} {} {} {} {}",
                    inner.0,
                    inner.1,
                    inner.2,
                    t("in"),
                    cx,
                    block[1].div_euclid(16),
                    cz
                ));
            }
            None if self.local(b) == Some(false) => {
                left.push(t("Koordinaten: auf Servern aus (im Mett-Menü erlauben)").into())
            }
            None => left.push(t("Koordinaten: …").into()),
        }
        let (name, axis) = hud::world::facing(b.yaw);
        left.push(format!(
            "{}: {} ({axis}) ({} / {})",
            t("Richtung"),
            t(name),
            fixed(b.yaw.rem_euclid(360.0) - if b.yaw.rem_euclid(360.0) > 180.0 { 360.0 } else { 0.0 }, 1),
            fixed(b.pitch, 1)
        ));
        if let Some(v) = b.speed {
            left.push(format!("{}: {} {}", t("Tempo"), fixed(v, 2), t("Blöcke/s")));
        }
        if let Some(d) = b.dimension {
            left.push(format!("{}: {}", t("Dimension"), t(crate::menu::dimension(d))));
        }
        left.push(String::new());
        let ping = match &data.ping {
            Reading::Ready(ms) => format!(" ({ms} ms)"),
            _ => String::new(),
        };
        left.push(match (self.local(b), self.ping.as_ref().and_then(PingLink::server)) {
            (Some(true), _) => t("Welt: eigene Welt").into(),
            (_, Some(ip)) => format!("Server: {ip}{ping}"),
            _ => t("Server: …").into(),
        });
        let mut right = vec![];
        if let Reading::Ready(v) = &data.system {
            right.push(format!("CPU: {} %", v.cpu));
            right.push(format!("RAM: {} %", v.ram));
            if let Some(g) = v.gpu {
                right.push(format!("GPU: {g} %"));
            }
        }
        right.push(String::new());
        right.push(format!("{}: {} × {}", t("Bild"), screen.0 as u32, screen.1 as u32));
        let lt = unsafe { GetLocalTime() };
        right.push(format!("{}: {:02}:{:02}:{:02}", t("Uhrzeit"), lt.wHour, lt.wMinute, lt.wSecond));
        let played = sources::clock_text(self.started.map_or(Duration::ZERO, |s| s.elapsed()));
        right.push(format!("{}: {played}", t("Spielzeit")));
        (left, right)
    }

    /// Warnungen: Rüstung unter der Grenze, und Totems.
    fn warning_rows(&self, gear: &gear_link::View, sample: bool) -> Vec<hud::gear::Row> {
        let below = self.config.warn_below;
        match &gear.own {
            Some(o) => {
                let worn: Vec<(u64, &str, i32)> = o.worn.iter().map(|s| (s.slot, s.name.as_str(), s.damage)).collect();
                let totem = |s: &&gamemem::inventory::Stack| s.name.ends_with("totem_of_undying");
                let totems = o.main.iter().chain(&o.worn).filter(totem).map(|s| s.count as u32).sum();
                hud::gear::warnings(&worn, totems, below)
            }
            None if sample => hud::gear::warnings(&[(0, "diamond_helmet", 340)], 2, below),
            None => vec![],
        }
    }

    fn chat_tick(&mut self) {
        let module = self.chat_module();
        let playing = self.playing();
        let on = self.config.chat_input && module;
        // Immer bereithalten, damit die Eingabe beim Einschalten sofort geht.
        let pid = self.watcher.pid();
        let now = Instant::now();
        if let Some(l) = &mut self.link {
            l.want(pid.map(|p| (p, playing && on)));
            self.notes.extend(
                l.notes().into_iter().map(|t| sources::Line { text: format!("§c{}", hud::lang::t(t)), at: Some(now) }),
            );
        }
        let extra = self.notes.len().saturating_sub(10);
        self.notes.drain(..extra);
        let state = match &self.link {
            None => "nur beim Start über den Mett Launcher",
            Some(_) if self.config.chat_input && !module => "Chat-Modul ist aus",
            Some(l) => l.state().text(),
        };
        let panel = match &self.panel {
            None => "nur beim Start über den Mett Launcher",
            Some(_) if !module => "Chat-Modul ist aus",
            Some(_) if self.pack_hides => "ab dem nächsten Spielstart",
            Some(p) => p.state().text(),
        };
        let goal = self.panel_goal();
        if let Some(p) = &mut self.panel {
            p.want(self.watcher.pid().zip(goal).map(|(pid, goal)| Want { pid, playing, goal }));
        }
        let java = self.watcher.pid().filter(|_| self.config.chat_java && module);
        if let Some(s) = &mut self.style {
            s.want(java);
        }
        let style = self.style.as_ref().map_or("nur beim Start über den Mett Launcher", StyleLink::state);
        let wanted = self.module(Kind::Ping) || self.needs_place() || self.module(Kind::Pinned);
        let ping = self.watcher.pid().filter(|_| wanted).map(|pid| (pid, playing));
        if let Some(p) = &mut self.ping {
            p.want(ping);
        }
        let apple = self.watcher.pid().filter(|_| self.module(Kind::AppleSkin)).map(|pid| (pid, playing));
        if let Some(a) = &mut self.apple {
            a.want(apple);
        }
        let apple = self.apple.as_ref().map_or("nur beim Start über den Mett Launcher", AppleLink::state);
        // Nur wenn unseres auch wirklich zu sehen ist.
        let drawn = self.hud_on && self.screen.as_ref().and_then(Screen::size).is_some();
        let on = drawn && self.module(Kind::Crosshair);
        let cross = self.watcher.pid().filter(|_| on).map(|pid| (pid, playing));
        if let Some(c) = &mut self.cross {
            c.want(cross);
        }
        let cross = self.cross.as_ref().map_or("nur beim Start über den Mett Launcher", CrossLink::state);
        let wish = [self.module(Kind::Fullbright).then_some(self.config.fullbright)];
        let values = self.watcher.pid().map(|pid| (pid, wish));
        if let Some(v) = &mut self.values {
            v.want(values);
        }
        let bright = self.values.as_ref().map_or("nur beim Start über den Mett Launcher", |v| v.state(0));
        let items = self.module(Kind::Armor) || self.module(Kind::Items) || self.module(Kind::Warnings);
        let effects = self.module(Kind::Potions);
        let gear = self.watcher.pid().filter(|_| items || effects);
        let bar = self.module(Kind::Armor) && self.config.profile().armor.sticky;
        if let Some(g) = &mut self.gear {
            let body = self.turn.as_ref().is_some_and(|t| t.body().is_some());
            g.want(gear.map(|pid| gear_link::Want { pid, playing, items, effects, bar, body }));
        }
        let gear = self.gear.as_ref().map_or(["nur beim Start über den Mett Launcher"; 2], GearLink::states);
        let history = match (&self.link, self.config.chat_input) {
            (None, _) => "nur beim Start über den Mett Launcher",
            (_, false) => "Eigene Eingabe ist aus",
            _ if !self.config.chat_history => "aus",
            _ => self.history,
        };
        // Die Figur sagt auch, ob eine Welt offen ist; ohne sie wird im Hauptmenü nach den angepinnten Servern gesehen.
        let body = self.module(Kind::Direction) || self.needs_place() || self.module(Kind::Pinned);
        let turn = self.watcher.pid().filter(|_| body).map(|pid| (pid, playing));
        if let Some(l) = &mut self.turn {
            l.want(turn);
        }
        // Im Hauptmenü: Menü offen, keine Welt. Gesucht wird im Bild, ohne Speichersuche, und nur mit Minecraft vorne;
        // sonst gilt der letzte Stand, denn ein anderes Fenster könnte davor liegen.
        let menu = self.body().is_none() && self.in_menu && self.editor.is_none();
        let front = self.in_front() && cursor_visible();
        if menu && self.module(Kind::Pinned) && self.screen.is_some() {
            if front && self.pin_looked.is_none_or(|t| t.elapsed() >= PIN_LOOK) {
                self.pin_looked = Some(Instant::now());
                self.pin_line = client_area(self.game).and_then(pinned_link::find);
            }
        } else {
            self.pin_line = None;
        }
        let place_state = self.turn.as_ref().map_or("nur beim Start über den Mett Launcher", TurnLink::place_state);
        let pin_state = match (self.screen.is_some(), self.pin_line) {
            (false, _) => "nur beim Start über den Mett Launcher",
            (_, Some(_)) => "läuft",
            _ => "wird im Hauptmenü gesucht",
        };
        let server = self.ping.as_ref().and_then(PingLink::server).map(|ip| ip.to_string());
        let here = self.here();
        let world = self.body().and_then(|b| self.world_key(&b));
        let turn = self.turn.as_ref().map_or("nur beim Start über den Mett Launcher", TurnLink::state);
        let held = self.tab;
        let zoom = self.watcher.pid().filter(|_| self.module(Kind::Zoom)).map(|pid| (pid, self.config.zoom.sane()));
        if let Some(z) = &mut self.zoom {
            z.want(zoom);
        }
        let zoom = self.zoom.as_ref().map_or("nur beim Start über den Mett Launcher", ZoomLink::state);
        let players = self.watcher.pid().filter(|_| self.module(Kind::Players));
        if let Some(p) = &mut self.players {
            p.want(players.map(|pid| players_link::Want { pid, playing, held }));
        }
        let tab = self.players.as_ref().map_or("nur beim Start über den Mett Launcher", PlayersLink::state);
        if let Some(e) = &mut self.editor {
            e.tab_state = tab;
            e.zoom_state = zoom;
            e.apple_state = apple;
            e.cross_state = cross;
            e.bright_state = bright;
            e.turn_state = turn;
            e.gear_states = gear;
            e.place_state = place_state;
            e.pin_state = pin_state;
            e.server = server;
            e.here = here;
            e.world = world;
            e.time = self.born.elapsed().as_secs_f32();
            e.style_state = style;
            e.chat_state = state;
            e.history_state = history;
            e.panel_state = panel;
        }
        let before = self.states;
        self.states = [
            ("Chat-Eingabe", state),
            ("Chat-Anzeige", panel),
            ("Verlauf", history),
            ("Java-Aussehen", style),
            ("Zoom", zoom),
            ("Fullbright", bright),
            ("Crosshair", cross),
            ("AppleSkin", apple),
            ("Blickrichtung", turn),
            ("Position", place_state),
            ("Spielerliste", tab),
            ("Gegenstände", gear[0]),
            ("Effekte", gear[1]),
            (
                "Angepinnte Server",
                self.link.as_ref().map_or("nur beim Start über den Mett Launcher", ChatLink::join_state),
            ),
        ];
        for (old, new) in before.iter().zip(self.states.iter()) {
            if !old.0.is_empty() && old.1 != new.1 {
                crate::log::line(format!("{}: {} → {}", new.0, old.1, new.1));
            }
        }
        self.track_loading();
        self.sync();
    }

    /// Zustände, die beim Betreten einer Welt etwas zu laden haben. Angepinnte Server gehören zum Hauptmenü.
    fn loading_states(&self) -> Vec<(&'static str, &'static str)> {
        self.states.iter().copied().filter(|s| s.0 != "Angepinnte Server" && !s.0.is_empty()).collect()
    }

    /// Welt betreten: Laden beginnt. Fertig, wenn nichts mehr lädt, spätestens nach einer Minute.
    fn track_loading(&mut self) {
        // Verlassen erst, wenn die Figur schon bekannt war und wieder verschwindet; vorher wird sie noch gesucht.
        if self.body().is_some() {
            self.body_seen = true;
        } else if self.body_seen {
            self.body_seen = false;
            self.world_seen = false;
            self.loading = None;
            // Ein Kick zeigt sich hier: Welt verlassen, ohne dass Mett davor etwas getan hat.
            let (since, server) = self.world_since.take().map_or((None, None), |(t, s)| (Some(t), s));
            let time = since.map_or(String::new(), |t| {
                let s = t.elapsed().as_secs();
                format!(" nach {} min {} s", s / 60, s % 60)
            });
            let place = server.map_or("eigene Welt oder Server unbekannt".into(), |ip| format!("Server {ip}"));
            crate::log::line(format!("Welt verlassen{time} ({place})"));
        }
        if let (Some(w), Some(ip)) = (self.world_since.as_mut(), self.ping.as_ref().and_then(PingLink::server)) {
            w.1 = Some(ip);
        }
        if self.playing() && !self.world_seen {
            self.world_seen = true;
            self.world_since = Some((Instant::now(), self.ping.as_ref().and_then(PingLink::server)));
            crate::log::line("Welt betreten");
            self.loading = Some(Loading {
                start: Instant::now(),
                finished: None,
                shown: 0.0,
                failed: vec![],
                settled: Default::default(),
            });
        }
        let raw = self.loading_states();
        let Some(l) = self.loading.as_mut().filter(|l| l.finished.is_none()) else { return };
        use hud::loading::{Class, class};
        l.settled.extend(raw.iter().filter(|s| matches!(class(s.1), Class::Ready | Class::Failed)).map(|s| s.0));
        let states = settle(&raw, &l.settled);
        let p = hud::loading::progress(&states);
        // Gleich nach dem Betreten haben viele Funktionen noch gar nicht angefangen.
        let started = l.start.elapsed() >= LOADING_LEAST;
        if started && p.finished() || l.start.elapsed() >= LOADING_MOST {
            l.finished = Some(Instant::now());
            let late = states.iter().filter(|s| hud::loading::class(s.1) == hud::loading::Class::Loading);
            l.failed = p
                .failed
                .iter()
                .map(|(n, s)| format!("{}: {}", t(n), t(s)))
                .chain(late.map(|s| format!("{}: {}", t(s.0), t("dauert zu lange"))))
                .collect();
            crate::log::line(format!(
                "Laden fertig nach {:.1} s: {} von {} bereit, {} fehlgeschlagen",
                l.start.elapsed().as_secs_f32(),
                p.done - p.failed.len(),
                p.total,
                l.failed.len()
            ));
        }
    }

    /// XP-Leiste als Ladebalken, Status über den Herzen, Fehler über dem Hunger.
    fn loading_draw(&mut self, screen: (f32, f32), bar: Option<hud::Rect>, out: &mut Vec<Draw>) {
        if self.editor.is_some() || self.in_menu && self.chat_open.is_none() {
            return;
        }
        let raw = self.loading_states();
        let style = self.config.profile().design.style;
        let Some(l) = self.loading.as_mut() else { return };
        let p = hud::loading::progress(&settle(&raw, &l.settled));
        let target = if l.finished.is_some() { 1.0 } else { p.fraction() };
        // Wie Minecrafts XP-Leiste: sofort auf dem echten Stand.
        l.shown = target;
        let since = l.finished.map_or(0.0, |f| f.elapsed().as_secs_f32());
        let bar_alpha = (1.0 - (since - LOADING_HOLD) / LOADING_FADE).clamp(0.0, 1.0);
        let fail_alpha = (1.0 - (since - LOADING_FAILED) / LOADING_FADE).clamp(0.0, 1.0);
        if bar_alpha <= 0.0 && (fail_alpha <= 0.0 || l.failed.is_empty()) {
            self.loading = None;
            return;
        }
        let unit = java_chat::unit(screen);
        let standard = hud::Rect {
            x: (screen.0 - 182.0 * unit) / 2.0,
            y: screen.1 - 24.0 * unit,
            w: 182.0 * unit,
            h: 22.0 * unit,
        };
        let bar = bar.unwrap_or(standard);
        let status = match (&l.finished, &p.current) {
            (Some(_), _) => format!("{} {}/{}", t("Mett bereit"), p.done - p.failed.len(), p.total),
            (None, Some(c)) => format!("{} {} ({}/{})", t("Lädt"), t(c), p.done, p.total),
            (None, None) => format!("{} {}/{}", t("Lädt"), p.done, p.total),
        };
        let colors = hud::loading::Colors { fill: style.accent, back: style.background, text: style.text };
        // Rot erst am Ende: Vieles, was unterwegs nicht klappt, klappt ein paar Sekunden später.
        let failed: Vec<String> = if l.finished.is_some() { l.failed.clone() } else { vec![] };
        let none = hud::symbols::Symbols::default();
        let font = self.font.as_ref();
        let advance = |c: char| font.map_or(6.0, |f| f.advance(c, &none));
        hud::loading::draw(bar, l.shown, bar_alpha, &status, colors, &advance, out);
        // Fehler eine Zeile über dem Status; ist der Balken schon weg, rücken sie direkt über den Hunger.
        let above = (bar_alpha > 0.0) as usize;
        hud::loading::draw_failed(bar, &failed, above, fail_alpha, &advance, out);
    }

    /// Wohin mit Minecrafts Chat-Anzeige? Sie ist die einzige, wir zeigen selbst keine Nachrichten.
    fn panel_goal(&self) -> Option<Goal> {
        let c = &self.config;
        if !self.chat_module() || self.pack_hides {
            return None;
        }
        // Im Editor stehen dort Beispiele, bei offenem Chat der Verlauf; echte Nachrichten lägen darunter.
        if self.editor.is_some() || self.scroll.1 > 0 && self.history_wanted() {
            return Some(Goal::Hide);
        }
        let size = self.screen.as_ref().and_then(Screen::size)?;
        let dpi = unsafe { GetDpiForWindow(self.game) }.max(96) as f32 / 96.0;
        let (_, at) =
            editor::items(c.profile(), size, dpi, self.native(size)).into_iter().find(|i| i.0 == Kind::Chat)?;
        Some(Goal::Place {
            // Ganze Pixel, sonst verwischen die Ränder.
            x: at.x.round(),
            bottom: (at.y + at.h).round(),
            height: size.1,
            rows: c.chat_entries(),
            sudden: !c.chat_fade,
            size: (at.w, at.h),
            java: self.java().is_some(),
        })
    }

    /// Der Java-Stil gilt gerade.
    fn java(&self) -> Option<java_chat::Native> {
        self.style.as_ref().filter(|s| s.on()).map(|_| java_chat::JAVA)
    }

    /// Größe von Minecrafts Anzeige, wenn sie den Platz unseres Chats einnimmt.
    fn native(&self, screen: (f32, f32)) -> Option<(f32, f32)> {
        let look = self.panel.as_ref().filter(|_| self.panel_shows())?.look(screen.1)?;
        // Mit bekannten Regeln ist sie so frei wie jedes andere Modul.
        if look.free {
            return None;
        }
        Some((
            look.width,
            java_chat::native_height(
                look.unit,
                self.config.chat_entries() as usize,
                self.java().unwrap_or(java_chat::BEDROCK),
            ),
        ))
    }

    /// Gehört uns Minecrafts Anzeige gerade?
    fn panel_shows(&self) -> bool {
        let ready = self.panel.as_ref().is_some_and(|p| p.state() == PanelState::Ready);
        self.chat_module() && !self.pack_hides && ready
    }

    /// Wünsche ans Plugin, mindestens einmal je Takt als Lebenszeichen.
    fn sync(&mut self) {
        let mut c = 0;
        let on = self.config.chat_input && self.chat_module();
        // T gehört uns, sobald Senden mit dieser Spielversion geht. Das Plugin prüft selbst, ob gerade gespielt wird.
        if on
            && let Some(l) = &self.link
            && l.state().usable()
        {
            c |= control::CHAT;
            if l.commands() {
                c |= control::COMMANDS;
            }
        }
        if self.module(Kind::Players) {
            c |= control::TAB;
        }
        let z = self.config.zoom;
        if self.module(Kind::Zoom) && self.zoom.as_ref().is_some_and(ZoomLink::on) {
            let bits = [
                (true, control::ZOOM),
                (z.scroll, control::ZOOM_WHEEL),
                (z.scroll_keys, control::ZOOM_KEYS),
                (z.second, control::ZOOM_SECOND),
            ];
            bits.iter().filter(|b| b.0).for_each(|b| c |= b.1);
        }
        if let Some(e) = &self.editor {
            c |= control::MENU | e.shape(&self.config, self.mouse.mouse) << control::SHAPE_SHIFT;
        }
        let (pid, ready) = (self.watcher.pid(), self.in_front());
        if let Some(s) = &mut self.screen {
            s.tick(pid, ready, c);
            s.set_zoom_keys([z.key, z.key_in, z.key_out, z.second_key]);
            // Die Tastenbelegung kann sich im Spiel ändern.
            if self.keys_read.elapsed() > Duration::from_secs(2) {
                self.keys_read = Instant::now();
                crate::set_language();
                let (chat, command) = chat_keys::read();
                s.set_keys(&chat, &command);
            }
        }
    }

    /// Text am Tray-Symbol.
    pub fn status(&self) -> String {
        let note = self.screen.as_ref().map_or("nur Entwicklung, keine Anzeige", |s| s.note());
        format!("Mett-Client: {}", t(note))
    }

    pub fn status_changed(&mut self) -> bool {
        let now = self.status();
        let changed = now != self.status;
        self.status = now;
        changed
    }

    fn close_chat(&mut self) {
        self.chat_open = None;
    }

    /// Eingaben aus dem Spiel.
    pub fn events(&mut self) {
        let events = self.screen.as_ref().map(Screen::events).unwrap_or_default();
        if events.is_empty() {
            return;
        }
        for e in events {
            if let Event::Tab { down } = e {
                self.tab = down;
                // Gleich lesen, nicht erst beim nächsten Takt.
                self.chat_tick();
                continue;
            }
            if self.editor.is_some() {
                self.menu_event(e);
            } else {
                self.chat_event(e);
            }
        }
        self.paint();
    }

    fn chat_event(&mut self, e: Event) {
        if let Event::Open { command } = e {
            self.chat_input.open(if command { "/" } else { "" });
            self.chat_open = Some(Instant::now());
            // Symboltafeln und Befehlsliste auffrischen: Gebraucht werden sie erst jetzt.
            self.hub.chat_opened();
            self.scroll = (0, 0, 0);
            self.keys = Keys::default();
            self.hints.clear();
            return;
        }
        if self.chat_open.is_none() {
            return;
        }
        let input = &mut self.chat_input;
        match e {
            Event::Closed => self.close_chat(),
            Event::Char(c) => input.insert(c.encode_utf8(&mut [0; 4])),
            Event::Wheel { notches, .. } if self.hints.hit(self.mouse.mouse).is_some() => {
                self.hints.scroll(notches as i32);
            }
            // Wie in Java sieben Zeilen, mit Umschalt eine.
            Event::Wheel { notches, shift } => self.scroll_chat(notches as i32 * if shift { 1 } else { 7 }),
            Event::Key { vk, shift, ctrl } => self.chat_key(VIRTUAL_KEY(vk as u16), shift, ctrl),
            Event::Move { x, y } => {
                self.mouse.mouse = self.in_picture(x, y);
                if let Some(i) = self.hints.hit(self.mouse.mouse) {
                    self.hints.select(i);
                }
            }
            Event::Button { which: 0, down: true } => {
                if let Some(i) = self.hints.hit(self.mouse.mouse) {
                    self.hints.select(i);
                    self.hints.apply(&mut self.chat_input, false);
                }
            }
            Event::Open { .. } | Event::Button { .. } | Event::Tab { .. } => {}
        }
    }

    /// Das Bild kann anders groß sein als das Fenster.
    fn in_picture(&self, x: i16, y: i16) -> (f32, f32) {
        let scale = client_area(self.game).zip(self.screen.as_ref().and_then(Screen::size));
        let (w, h) =
            scale.map_or((1.0, 1.0), |(r, s)| (s.0 / (r.right - r.left) as f32, s.1 / (r.bottom - r.top) as f32));
        (x as f32 * w, y as f32 * h)
    }

    fn scroll_chat(&mut self, by: i32) {
        let (at, total, shown) = self.scroll;
        self.scroll.0 = java_chat::scrolled(at, total, total, shown, by);
    }

    /// Nur solange unser Chat offen ist, werden Nachrichten gelesen.
    fn history_wanted(&self) -> bool {
        self.chat_open.is_some() && self.config.chat_history && self.chat_module()
    }

    fn chat_key(&mut self, vk: VIRTUAL_KEY, shift: bool, ctrl: bool) {
        let input = &mut self.chat_input;
        let key = match vk {
            VK_ESCAPE => return self.close_chat(),
            VK_RETURN => {
                let text = input.submit();
                self.close_chat();
                if let (Some(t), Some(l)) = (text, &self.link) {
                    l.send(t);
                }
                return;
            }
            VK_A if ctrl => return input.select_all(),
            VK_C | VK_X if ctrl => {
                let t = input.selected();
                if !t.is_empty() && window::set_clipboard(self.hwnd, &t).is_ok() && vk == VK_X {
                    input.insert("");
                }
                return;
            }
            VK_V if ctrl => return input.insert(&window::clipboard().unwrap_or_default()),
            VK_TAB => return self.hints.apply(input, shift),
            VK_PRIOR => return self.scroll_chat(self.scroll.2.max(2) as i32 - 1),
            VK_NEXT => return self.scroll_chat(1 - self.scroll.2.max(2) as i32),
            // Ist die Liste offen, gehören ihr die Pfeiltasten, sonst dem Verlauf.
            VK_UP if self.hints.open() => return self.hints.step(-1),
            VK_DOWN if self.hints.open() => return self.hints.step(1),
            VK_LEFT => Key::Left,
            VK_RIGHT => Key::Right,
            VK_HOME => Key::Home,
            VK_END => Key::End,
            VK_UP => Key::Up,
            VK_DOWN => Key::Down,
            VK_BACK => Key::Backspace,
            VK_DELETE => Key::Delete,
            _ => return,
        };
        input.key(key, shift, ctrl);
    }

    fn menu_event(&mut self, e: Event) {
        match e {
            Event::Char(c) => self.char(c),
            Event::Key { vk, shift, ctrl } => self.key(VIRTUAL_KEY(vk as u16), shift, ctrl),
            Event::Wheel { notches, .. } => self.mouse(None, |i| i.wheel = notches as f32),
            Event::Move { x, y } => {
                let at = self.in_picture(x, y);
                self.mouse(Some(at), |_| {});
            }
            Event::Button { which: 0, down } => self.mouse(None, |i| {
                i.down = down;
                i.pressed = down;
            }),
            Event::Button { down: true, .. } => self.mouse(None, |i| i.right_pressed = true),
            Event::Open { .. } | Event::Closed | Event::Button { .. } | Event::Tab { .. } => {}
        }
    }

    /// Nur messen, was gerade zu sehen ist.
    fn want(&mut self) {
        // Aus den gezeichneten Bildern gezählt, ohne Windows-Recht.
        if let Some(f) = self.screen.as_mut().and_then(Screen::frames) {
            self.fps = Some(f);
        }
        let p = self.config.profile();
        let server = self.ping.as_ref().and_then(PingLink::server);
        let on = |k: Kind| self.shown && p.modules.get(&k).is_some_and(|m| m.enabled);
        self.hub.want(&Wanted {
            system: on(Kind::System),
            battery: on(Kind::Battery),
            music: on(Kind::Music),
            ping: on(Kind::Ping).then(|| server.map_or(String::new(), |ip| ip.to_string())),
            // Sonst zeigt Minecraft die Nachrichten selbst.
            // Mitgeschrieben wird auch bei geschlossenem Chat: Minecraft zeigt jede Zeile nur kurz.
            chat_pid: self.watcher.pid().filter(|_| self.config.chat_history && self.chat_module()),
            fps_pid: None,
            commands_pid: self.watcher.pid().filter(|_| self.config.chat_input && self.chat_module()),
        });
    }

    /// F9 und F10 steuern die Stoppuhr, nur beim Spielen und nur, wenn sie angezeigt wird.
    fn stopwatch_key(&mut self, key: VIRTUAL_KEY, down: bool) {
        if !matches!(key, VK_F9 | VK_F10) {
            return;
        }
        // Tastenwiederholung zählt nicht.
        let first = down && self.held != Some(key);
        self.held = down.then_some(key);
        let on = self.config.profile().modules.get(&Kind::Stopwatch).is_some_and(|m| m.enabled);
        if first && on && !cursor_visible() {
            if key == VK_F9 { self.stopwatch.toggle(Instant::now()) } else { self.stopwatch.reset() }
        }
    }

    /// Gezeichnet wird im Spiel, deshalb bleibt alles stehen, auch wenn ein anderes Fenster vorne ist.
    fn follow(&mut self) {
        let front = unsafe { GetForegroundWindow() };
        let in_game = !front.is_invalid() && game::window_is(front, &self.exe);
        if in_game {
            self.game = front;
        }
        if !in_game {
            // Alt-Tab o. ä.: speichern und zumachen.
            self.close_editor();
            self.close_chat();
            self.tab = false;
        }
        let own = self.editor.is_some() || self.chat_open.is_some();
        // Der Zeiger sagt nur etwas, solange Minecraft vorne ist.
        if in_game {
            self.in_menu = cursor_visible();
        }
        if self.dev_play {
            self.in_menu = false;
        }
        let alive = in_game || (!self.game.is_invalid() && game::window_is(self.game, &self.exe));
        let menu = self.in_menu && !own;
        if !in_game {
            // Eingaben gehören jetzt einem anderen Fenster.
            self.keys = Keys::default();
            self.held = None;
        }
        let shown = alive && (own || (self.hud_on && !(self.config.hide_in_menus && menu)));
        if self.shown && !shown {
            self.keys = Keys::default();
            self.left.clear();
            self.right.clear();
        }
        self.shown = shown;
    }

    pub fn open_editor(&mut self, view: View) {
        if self.editor.is_some() || self.game.is_invalid() {
            return;
        }
        // Ohne Anzeige im Spiel wäre der Editor nicht zu sehen.
        if self.screen.as_ref().and_then(Screen::size).is_none() {
            return;
        }
        let folder = self.path.as_ref().and_then(|p| p.parent()).map(|p| p.join("Profile"));
        self.editor = Some(Editor::new(view, folder));
        self.close_chat();
        self.shown = true;
        self.keys = Keys::default();
        self.mouse = Input::default();
        self.sync();
        self.paint();
    }

    pub fn close_editor(&mut self) {
        let Some(mut e) = self.editor.take() else { return };
        e.end_typing(&mut self.config);
        if let Some(p) = &self.path {
            self.save_failed = config::save(p, &self.config).is_err();
        }
        self.sync();
    }

    /// Maus im Editor; `change` setzt, was passiert ist.
    fn mouse(&mut self, pos: Option<(f32, f32)>, change: impl FnOnce(&mut Input)) {
        if self.editor.is_none() {
            return;
        }
        if let Some(p) = pos {
            self.mouse.mouse = p;
        }
        change(&mut self.mouse);
        self.paint();
        // Das Zeigerbild soll der Maus ohne Verzug folgen.
        self.sync();
        self.mouse = Input { mouse: self.mouse.mouse, down: self.mouse.down, ..Default::default() };
    }

    fn key(&mut self, vk: VIRTUAL_KEY, shift: bool, ctrl: bool) {
        let Some(e) = &mut self.editor else { return };
        let n = if shift { 10.0 } else { 1.0 };
        let c = &mut self.config;
        match vk {
            VK_ESCAPE if e.is_typing() => e.end_typing(c),
            VK_ESCAPE if e.close_picker() => {}
            VK_ESCAPE => self.close_editor(),
            VK_BACK => e.char(c, '\u{8}'),
            VK_RETURN => e.char(c, '\r'),
            VK_Z if ctrl && !e.is_typing() => e.undo(c),
            VK_LEFT => e.nudge(c, -n, 0.0),
            VK_RIGHT => e.nudge(c, n, 0.0),
            VK_UP => e.nudge(c, 0.0, -n),
            VK_DOWN => e.nudge(c, 0.0, n),
            _ => {}
        }
    }

    fn char(&mut self, ch: char) {
        if let Some(e) = &mut self.editor {
            e.char(&mut self.config, ch);
        }
    }

    /// Rechte Umschalttaste: Menü öffnen und schließen; beim Anordnen des HUDs zurück ins Menü.
    fn hotkey(&mut self) {
        let front = self.in_front();
        match &mut self.editor {
            Some(e) if e.is_typing() => {}
            Some(e) if e.view == View::Compact => {
                e.view = View::Full;
                self.paint();
            }
            Some(_) => self.close_editor(),
            // Nur beim Spielen, damit Tippen im Chat nichts öffnet.
            None if self.shown && front && !cursor_visible() => {
                self.open_editor(View::Full);
            }
            None => {}
        }
    }

    fn scene(&mut self, screen: (f32, f32), dpi: f32) -> (Vec<Draw>, Action) {
        let mut out = vec![];
        let now = Instant::now();
        if self.editor.is_some() {
            out.push(crate::menu::backdrop(screen));
        }
        let data = self.hub.snapshot();
        if let Some(screen) = &mut self.screen {
            screen.show_symbols(&data.symbols);
        }
        let replaced = self.panel_shows();
        let look = self.panel.as_ref().filter(|_| replaced).and_then(|l| l.look(screen.1));
        let native = self.native(screen);
        let entries = self.config.chat_entries() as usize;
        let gear = self.gear.as_ref().map(GearLink::view).unwrap_or_default();
        let sample = self.editor.is_some();
        if let Some(e) = &mut self.editor {
            e.native = native;
        }
        let lines = match &data.chat {
            Reading::Ready(l) if self.history_wanted() => Some(l.clone()),
            _ => None,
        };
        if self.history_wanted() {
            self.history = match &data.chat {
                Reading::Ready(_) => "läuft",
                Reading::Pending => "wird gesucht",
                Reading::Off(why) => why,
            };
        }
        let mut scroll = (self.scroll.0, 0, 0);
        let turned = self.turn.as_ref().filter(|_| self.module(Kind::Direction)).and_then(TurnLink::degrees);
        let p = self.config.profile();
        for (kind, at) in editor::items(p, screen, dpi, native) {
            let style = &p.style(kind);
            let text = match kind {
                Kind::Keystrokes => {
                    hud::keystrokes(at, style, self.keys, &mut out);
                    continue;
                }
                Kind::Chat => {
                    let unit = kind.unit(screen, dpi) * p.modules[&kind].place.scale.clamp(0.25, 4.0);
                    let font = self.font.as_ref();
                    let symbols = &data.symbols;
                    let advance = |c: char| font.map_or(6.0, |f| f.advance(c, symbols));
                    if self.editor.is_some() {
                        let form = self.java().unwrap_or(java_chat::BEDROCK);
                        // Beispiele, damit Platz und Aussehen zu sehen sind.
                        let size = look.map_or(java_chat::unit(screen), |l| l.unit);
                        let count = entries.min(java_chat::native_rows(at.h, size, form));
                        java_chat::native_sample((at.x, at.y + at.h), (at.w, size), (count, form), &advance, &mut out);
                    } else {
                        if let Some(lines) = lines.as_deref().filter(|l| !l.is_empty()) {
                            let form = self.java().unwrap_or(java_chat::BEDROCK);
                            let size = look.map_or(java_chat::unit(screen), |l| l.unit);
                            let room = (at.w / size - 2.0 * form.left - 2.0).max(1.0);
                            let rows: Vec<java_chat::Row> = lines
                                .iter()
                                .flat_map(|l| java_chat::wrap(&java_chat::parse(&l.text, 0xFFFFFF), room, &advance))
                                .collect();
                            // Über der Eingabe, und oben im Bild.
                            let bottom = (at.y + at.h).min(screen.1 - 16.0 * java_chat::unit(screen)).round();
                            let h = form.line * size;
                            let shown = java_chat::native_rows(at.h, size, form).max(java_chat::ROWS_OPEN);
                            let shown = shown.min((bottom / h) as usize).max(1);
                            let h = shown as f32 * h;
                            let place = hud::Rect { y: bottom - h, h, ..at };
                            let before = if self.scroll.1 == 0 { rows.len() } else { self.scroll.1 };
                            let now = java_chat::scrolled(scroll.0, before, rows.len(), shown, 0);
                            scroll = (now, rows.len(), shown);
                            java_chat::history(place, (size, form), &rows, now, &advance, &mut out);
                        }
                        // Eigene Meldungen kennt Minecraft nicht; sie stehen darüber.
                        let above = hud::Rect { y: at.y - at.h, ..at };
                        let width = (at.w / unit - java_chat::MARGINS).max(1.0);
                        let rows = note_rows(&self.notes, now, width, style.text, &advance);
                        java_chat::draw((above, unit), style, &rows, &advance, &mut out);
                    }
                    continue;
                }
                Kind::Armor => {
                    // Frei platziert; sonst weiter unten an der Schnellleiste.
                    let base = hud::armor_hud::size(&p.armor);
                    let unit = (at.w / base.0).min(at.h / base.1);
                    self.armor(None, (at.x, at.y), unit, &gear, &mut out);
                    continue;
                }
                Kind::Direction => {
                    // Im Editor ein Beispiel, sonst nur mit echtem Wert.
                    if let Some(d) = turned.or(sample.then_some(0.0)) {
                        hud::compass::draw(at, style, d, &mut out);
                    }
                    continue;
                }
                Kind::Potions | Kind::Items => {
                    let rows = gear_rows(kind, &gear, &p.items, sample);
                    hud::gear::draw(at, kind.size(), style, &rows, &mut out);
                    continue;
                }
                Kind::Warnings => {
                    let rows = self.warning_rows(&gear, sample);
                    hud::gear::draw(at, kind.size(), style, &rows, &mut out);
                    continue;
                }
                Kind::Cps => format!("{} | {} CPS", self.left.value(now), self.right.value(now)),
                Kind::Clock => {
                    let t = unsafe { GetLocalTime() };
                    format!("{:02}:{:02}", t.wHour, t.wMinute)
                }
                Kind::Fps => self.fps.map_or("FPS …".into(), |f| format!("{f} FPS")),
                Kind::System => show(&data.system, "System …", |v| {
                    let gpu = v.gpu.map_or(String::new(), |g| format!("   GPU {g} %"));
                    format!("CPU {} %   RAM {} %{gpu}", v.cpu, v.ram)
                }),
                Kind::Battery => show(&data.battery, "Akku …", |b| format!("{} {b} %", t("Akku"))),
                Kind::Music => show(&data.music, "Musik …", |m| m.clone()),
                Kind::Ping => show(&data.ping, "Ping …", |ms| format!("{ms} ms")),
                Kind::Session => sources::clock_text(self.started.map_or(Duration::ZERO, |s| s.elapsed())),
                Kind::Stopwatch => sources::clock_text(self.stopwatch.value(now)),
                Kind::Note if p.note.is_empty() => t("Notiz").into(),
                Kind::Note => p.note.clone(),
                // Ohne Platz auf dem Bildschirm.
                Kind::Zoom
                | Kind::Players
                | Kind::AppleSkin
                | Kind::Crosshair
                | Kind::Fullbright
                | Kind::Debug
                | Kind::Waypoints
                | Kind::ChunkBorders
                | Kind::Pinned
                | Kind::Hitboxes => {
                    continue;
                }
            };
            hud::label(at, kind, style, &text, &mut out);
        }
        self.scroll = scroll;
        self.drawn = turned;
        if p.modules[&Kind::Armor].enabled && p.armor.sticky && (sample || !self.in_menu || self.chat_open.is_some()) {
            let unit = java_chat::unit(screen);
            // Im Editor liegt die Leiste vielleicht unter einem Menü; dann dort, wo sie üblicherweise ist.
            let standard = || {
                let y = screen.1 - 24.0 * unit;
                hud::Rect { x: (screen.0 - 182.0 * unit) / 2.0, y, w: 182.0 * unit, h: 22.0 * unit }
            };
            let h = screen.1;
            let real = gear.bar.map(|(x, y, u)| hud::Rect { x: x * h, y: y * h, w: 182.0 * u * h, h: 22.0 * u * h });
            if let Some(bar) = real.or_else(|| sample.then(standard)) {
                self.armor(Some(bar), (0.0, 0.0), bar.w / 182.0, &gear, &mut out);
            }
        }
        let h = screen.1;
        let real = gear.bar.map(|(x, y, u)| hud::Rect { x: x * h, y: y * h, w: 182.0 * u * h, h: 22.0 * u * h });
        self.loading_draw(screen, real, &mut out);
        let p = self.config.profile();
        if p.modules[&Kind::Crosshair].enabled {
            let time = self.born.elapsed().as_secs_f32();
            hud::crosshair::draw((screen.0 / 2.0, screen.1 / 2.0), &p.crosshair, dpi, time, &mut out);
        }
        self.world(screen, dpi, &data, &mut out);
        if self.editor.is_none() {
            self.pinned_draw(&mut out);
        }
        // Nicht in Menüs: Dort verdeckt das Spiel seine Leisten.
        if self.editor.is_none()
            && (self.chat_open.is_some() || !self.in_menu)
            && let Some(v) = self.apple.as_ref().filter(|_| self.module(Kind::AppleSkin)).and_then(AppleLink::view)
        {
            let h = screen.1;
            let show = hud::appleskin::Show {
                saturation: self.config.apple_saturation.then_some(v.values.saturation),
                exhaustion: self.config.apple_exhaustion.then_some(v.values.exhaustion),
            };
            hud::appleskin::draw(v.right * h, v.top * h, v.unit * h, &show, &mut out);
        }
        if self.tab && self.chat_open.is_none() && self.editor.is_none() {
            let names = self.players.as_ref().map(PlayersLink::names).unwrap_or_default();
            let font = self.font.as_ref();
            let symbols = &data.symbols;
            let advance = |c: char| font.map_or(6.0, |f| f.advance(c, symbols));
            hud::tab_list::draw(screen, java_chat::unit(screen), &names, &advance, &mut out);
        }
        if let Some(since) = self.chat_open {
            // Wie in Java blinkt der Cursor alle 300 ms.
            let blink = (since.elapsed().as_millis() / 300).is_multiple_of(2);
            match &data.commands {
                Some(c) => self.hints.update(c, &self.chat_input),
                None => self.hints.clear(),
            }
            let font = self.font.as_ref();
            let symbols = &data.symbols;
            let advance = |c: char| font.map_or(6.0, |f| f.advance(c, symbols));
            let unit = java_chat::unit(screen);
            self.chat_input.draw(screen, unit, blink, &advance, &|i| self.hints.color(i), &mut out);
            self.hints.draw(&self.chat_input, screen, unit, &advance, &mut out);
        }
        let action = match &mut self.editor {
            Some(e) => e.frame(&mut self.config, screen, dpi, &self.mouse, &mut out),
            None => Action::None,
        };
        (out, action)
    }

    /// Rüstung an der Schnellleiste oder frei.
    fn armor(&self, bar: Option<hud::Rect>, at: (f32, f32), unit: f32, gear: &gear_link::View, out: &mut Vec<Draw>) {
        use hud::armor_hud::{self, Frame, Slot};
        let Some(icons) = hud::game_icons::get() else { return };
        let mut slots: [Slot; 4] = [None; 4];
        match &gear.own {
            Some(o) if !o.worn.is_empty() => {
                for s in &o.worn {
                    if let Some(slot) = slots.get_mut(s.slot as usize) {
                        *slot = Some((s.name.as_str(), s.damage));
                    }
                }
            }
            _ if self.editor.is_some() => {
                slots = [
                    Some(("diamond_helmet", 40)),
                    Some(("netherite_chestplate", 120)),
                    Some(("iron_leggings", 215)),
                    Some(("golden_boots", 40)),
                ];
            }
            _ => {}
        }
        let font = self.font.as_ref();
        let none = hud::symbols::Symbols::default();
        let width = |t: &str| t.chars().map(|c| font.map_or(6.0, |f| f.advance(c, &none))).sum();
        // Zwanzig Takte je Sekunde.
        let tick = (self.born.elapsed().as_millis() / 50) as u32;
        let f = Frame { icons, unit, width: &width, tick };
        let s = &self.config.profile().armor;
        match bar {
            Some(bar) => armor_hud::beside(bar, s, &slots, &f, out),
            None => armor_hud::free(at, s, &slots, &f, out),
        }
    }

    fn paint(&mut self) {
        let Some(size) = self.screen.as_ref().and_then(Screen::size) else { return };
        if self.font.is_none()
            && let Some(dir) = game::directory(self.game)
        {
            hud::game_icons::init(&dir);
            self.font = Some(Metrics::load(&dir.join("data").join("fonts").join("Mojangles.ttf")));
        }
        let mut scene = vec![];
        if self.shown {
            let dpi = unsafe { GetDpiForWindow(self.game) }.max(96) as f32 / 96.0;
            let action;
            (scene, action) = self.scene(size, dpi);
            match action {
                Action::Close => return self.close_editor(),
                Action::OpenFolder => {
                    self.close_editor();
                    return window::open_folder(self.path.as_deref());
                }
                Action::CopyReport => {
                    let done = window::set_clipboard(self.hwnd, &self.report()).is_ok();
                    if let Some(e) = &mut self.editor {
                        let text =
                            if done { "Diagnose kopiert, ohne Namen und Pfade." } else { "Kopieren nicht möglich." };
                        e.note = hud::lang::t(text).into();
                    }
                }
                Action::OpenPhoto(i) => {
                    if let Some(shot) = self.shots.list.get(i) {
                        window::open(&shot.path.to_string_lossy());
                    }
                }
                Action::OpenPhotos => {
                    if let Some(dir) = self.shots.folder() {
                        window::open(&dir.to_string_lossy());
                    }
                }
                Action::None => {}
            }
        } else {
            // Die Knöpfe gehören ins Hauptmenü, auch wenn das HUD dort ausgeblendet ist.
            self.pinned_draw(&mut scene);
        }
        if let Some(s) = &mut self.screen {
            s.show(&scene);
        }
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_module(&mut self, kind: Kind, on: bool) {
        if let Some(m) = self.config.profile_mut().modules.get_mut(&kind) {
            m.enabled = on;
        }
        if let Some(p) = &self.path {
            let _ = config::save(p, &self.config);
        }
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_switch(&mut self, name: &str, on: bool) -> Result<(), String> {
        let c = &mut self.config;
        *match name {
            "chat_input" => &mut c.chat_input,
            "chat_history" => &mut c.chat_history,
            "chat_java" => &mut c.chat_java,
            "hide_in_menus" => &mut c.hide_in_menus,
            _ => return Err(format!("unbekannt: {name}")),
        } = on;
        if let Some(p) = &self.path {
            let _ = config::save(p, &self.config);
        }
        Ok(())
    }

    /// Wie Enter im Mett-Chat. Nur für Testnachrichten in der eigenen Testwelt.
    #[cfg(feature = "entwicklung")]
    pub fn dev_send(&mut self, text: String) -> Result<(), String> {
        // Wartende Nachrichten suchen das Modell auch, solange Minecraft nicht vorne ist.
        self.link.as_ref().ok_or("Chat-Verbindung fehlt")?.send(text);
        Ok(())
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_join(&self, host: &str, port: u16) {
        if let Some(l) = &self.link {
            l.join(host, port, host);
        }
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_states(&self) -> String {
        let mut lines: Vec<String> = self.states.iter().map(|(n, s)| format!("{n}: {s}")).collect();
        lines.push(format!("Speichersuchen: {}", gamemem::scans::report()));
        lines.push(format!("Wurzeln: {}", gamemem::roots::report()));
        lines.push(format!("Anker: {}", crate::chat_link::anchor_report()));
        lines.push(format!("Einstellungen: {}", crate::named::report()));
        lines.push(format!("Oberfläche: {}", gamemem::uitree::report()));
        lines.push(format!("Symboltafeln: {}", sources::symbols::report()));
        lines.join(
            "
",
        )
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_playing(&mut self, on: bool) {
        self.dev_play = on;
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_debug(&mut self, on: bool) {
        self.debug_on = on;
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_pin(&mut self, text: &str) -> Result<(), String> {
        if text == "-" {
            self.config.pinned.clear();
        } else if self.config.pinned.len() < config::MOST_PINNED {
            self.config.pinned.push(config::Pinned::parse(text).ok_or("Adresse nicht erkannt")?);
        }
        self.save();
        Ok(())
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_waypoint(&mut self) -> Result<(), String> {
        let (at, dimension, world) = self.here().ok_or("Position nicht bekannt")?;
        crate::menu::add_waypoint(&mut self.config, at, dimension, world, None);
        self.save();
        Ok(())
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_body(&self) -> String {
        let place = self.turn.as_ref().map_or("aus", TurnLink::place_state);
        let pin = format!("{} Klicks {:?}", if self.pin_line.is_some() { "läuft" } else { "gesucht" }, self.pin_counts);
        let slot = self.pin_line;
        format!(
            "Figur {:?}
Position: {place}
Welt {:?}
Platz im Menü: {pin} {slot:?} Knöpfe {:?}
im Menü {} FOV {:?}",
            self.body(),
            self.body().and_then(|b| self.world_key(&b)),
            self.pin_rows(),
            self.in_menu,
            self.fov,
        )
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_chat(&mut self, open: bool) {
        if open {
            self.chat_event(Event::Open { command: false });
        } else {
            self.close_chat();
        }
    }

    #[cfg(feature = "entwicklung")]
    pub fn dev_report(&mut self) -> String {
        let made = self.editor.is_none();
        if made {
            self.editor = Some(Editor::new(View::Full, None));
            self.want();
        }
        let text = self.report();
        if made {
            self.editor = None;
        }
        format!(
            "{text}
im Spiel: {}, angezeigt: {}",
            self.playing(),
            self.shown
        )
    }

    /// Zum Weitergeben an uns: Versionen und Zustände, nichts über den Nutzer.
    fn report(&self) -> String {
        let Some(e) = &self.editor else { return String::new() };
        let on = |k: Kind| if self.module(k) { "an" } else { "aus" };
        let z = self.config.zoom;
        let size = self.screen.as_ref().and_then(Screen::size);
        let head = [
            format!("Mett-Client {}", env!("CARGO_PKG_VERSION")),
            format!("Minecraft {}", game::version().unwrap_or("unbekannt".into())),
            format!("Start über den Launcher: {}", if self.zoom.is_some() { "ja" } else { "nein" }),
            format!("Minecraft erkannt: {}", if self.watcher.pid().is_some() { "ja" } else { "nein" }),
            format!("Bild: {size:?}"),
            format!("Konten: {}", focus::accounts()),
            format!("Einstellungen: {}", named::report()),
            format!("Letzter Ladefehler: {}", crate::plugins::report()),
            format!("Anker: {}; Wurzeln: {}", crate::chat_link::anchor_report(), gamemem::roots::report()),
            format!("Speichersuchen: {}", gamemem::scans::report()),
            format!("Zoom: {}, {} (Taste 0x{:02X}, umschalten {})", on(Kind::Zoom), e.zoom_state, z.key, z.toggle),
            format!("Fullbright: {}, {}", on(Kind::Fullbright), e.bright_state),
            format!("Chat: {}, Eingabe {}, Anzeige {}", on(Kind::Chat), e.chat_state, e.panel_state),
            format!("Verlauf: {}", e.history_state),
            format!("Java-Aussehen: {}", e.style_state),
            format!("Crosshair: {}, {}", on(Kind::Crosshair), e.cross_state),
            format!("AppleSkin: {}, {}", on(Kind::AppleSkin), e.apple_state),
            format!("Spielerliste: {}, {}", on(Kind::Players), e.tab_state),
            format!("Armor HUD: {}, {}", on(Kind::Armor), e.gear_states[0]),
            format!("Effekte: {}, {}", on(Kind::Potions), e.gear_states[1]),
            format!("Blickrichtung: {}, {}", on(Kind::Direction), e.turn_state),
        ];
        let mut lines: Vec<String> = head.into();
        lines.push(String::new());
        lines.push("Alle Funktionen:".into());
        lines.extend(self.states.iter().filter(|s| !s.0.is_empty()).map(|(n, s)| format!("  {n}: {s}")));
        lines.push(format!("Oberfläche: {}", gamemem::uitree::report()));
        lines.push(format!("Symboltafeln: {}", sources::symbols::report()));
        lines.push(String::new());
        lines.push("Verlauf:".into());
        lines.extend(crate::log::all().into_iter().map(|l| format!("  {l}")));
        lines.join("\r\n")
    }

    pub fn input(&mut self, raw: &RAWINPUT) {
        // Was in den Chat geht, zählt weder als Klick noch als Kürzel.
        if self.chat_open.is_some() {
            return;
        }
        if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
            self.shift(unsafe { raw.data.keyboard });
        }
        if raw.header.dwType == RIM_TYPEMOUSE.0 && self.editor.is_none() {
            let flags = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags } as u32;
            self.menu_click(flags);
            self.pin_click(flags);
        }
        // Tasten für andere Fenster gehen uns nichts an.
        if !self.shown || self.editor.is_some() || !self.in_front() {
            return;
        }
        let before = self.keys;
        let now = Instant::now();
        if raw.header.dwType == RIM_TYPEMOUSE.0 {
            let f = unsafe { raw.data.mouse.Anonymous.Anonymous.usButtonFlags } as u32;
            if f & RI_MOUSE_LEFT_BUTTON_DOWN != 0 {
                self.keys.lmb = true;
                self.left.click(now);
            }
            if f & RI_MOUSE_LEFT_BUTTON_UP != 0 {
                self.keys.lmb = false;
            }
            if f & RI_MOUSE_RIGHT_BUTTON_DOWN != 0 {
                self.keys.rmb = true;
                self.right.click(now);
            }
            if f & RI_MOUSE_RIGHT_BUTTON_UP != 0 {
                self.keys.rmb = false;
            }
        } else if raw.header.dwType == RIM_TYPEKEYBOARD.0 {
            let k = unsafe { raw.data.keyboard };
            let down = k.Flags as u32 & RI_KEY_BREAK == 0;
            match VIRTUAL_KEY(k.VKey) {
                VK_W => self.keys.w = down,
                VK_A => self.keys.a = down,
                VK_S => self.keys.s = down,
                VK_D => self.keys.d = down,
                VK_SPACE => self.keys.space = down,
                key => {
                    self.stopwatch_key(key, down);
                    self.world_key_event(key, down);
                }
            }
        }
        if self.keys != before {
            self.paint();
        }
    }

    /// Klick auf den nativen Knopf: auf der Knopffarbe drücken, in der Nähe loslassen.
    fn menu_click(&mut self, flags: u32) {
        if flags & (RI_MOUSE_LEFT_BUTTON_DOWN | RI_MOUSE_LEFT_BUTTON_UP) == 0 {
            return;
        }
        if flags & RI_MOUSE_LEFT_BUTTON_DOWN != 0 {
            self.armed = self.on_native_button();
            return;
        }
        // Beim Loslassen kann der Knopf schon anders aussehen; es reicht, dass der Zeiger in der Nähe blieb.
        let near = |a: POINT, b: POINT| (a.x - b.x).abs() <= 40 && (a.y - b.y).abs() <= 40;
        let mut p = POINT::default();
        let start = self.armed.take();
        if unsafe { GetCursorPos(&mut p) }.is_ok() && start.is_some_and(|s| near(s, p)) {
            self.open_after_menu = Some(Instant::now());
        }
    }

    /// Minecraft schließt sein Pausenmenü selbst. Erst danach öffnen, sonst nähme der Editor ihm den Klick weg.
    fn open_pending(&mut self) {
        let Some(since) = self.open_after_menu else { return };
        let closed = !cursor_visible();
        // Bleibt das Menü nach einem Update offen, kommt der Editor trotzdem.
        if closed || since.elapsed() > Duration::from_millis(500) {
            self.open_after_menu = None;
            if unsafe { GetForegroundWindow() } == self.game {
                self.open_editor(View::Full);
            }
        }
    }

    fn on_native_button(&self) -> Option<POINT> {
        unsafe {
            let front = GetForegroundWindow();
            let mut p = POINT::default();
            let hit = !front.is_invalid()
                && front == self.game
                && cursor_visible()
                && GetCursorPos(&mut p).is_ok()
                && WindowFromPoint(p) == front
                && marker::at(p);
            hit.then_some(p)
        }
    }

    fn shift(&mut self, k: RAWKEYBOARD) {
        if VIRTUAL_KEY(k.VKey) != VK_SHIFT {
            return;
        }
        let down = k.Flags as u32 & RI_KEY_BREAK == 0;
        if k.MakeCode != 0x36 {
            return;
        }
        // Tastenwiederholung zählt nicht.
        let first = down && !self.right_shift;
        self.right_shift = down;
        if first {
            self.hotkey();
        }
    }
}

/// Zeilen der drei Module; im Editor Beispiele, solange es nichts gibt.
fn gear_rows(kind: Kind, v: &gear_link::View, items: &str, sample: bool) -> Vec<hud::gear::Row> {
    use hud::gear;
    match (kind, &v.own, &v.effects) {
        (Kind::Potions, _, Some(e)) if !e.is_empty() => {
            gear::potions(&e.iter().map(|e| (e.id, e.left)).collect::<Vec<_>>())
        }
        (Kind::Potions, ..) if sample => gear::potions(&[(1, 1800), (5, 900), (12, 4200)]),
        (Kind::Items, Some(o), _) => {
            gear::counts(items, &o.main.iter().map(|s| (s.name.as_str(), s.count as u32)).collect::<Vec<_>>())
        }
        (Kind::Items, ..) if sample => gear::counts(items, &[]),
        _ => vec![],
    }
}

/// Frische eigene Meldungen, von alt nach neu.
fn note_rows(
    notes: &[sources::Line],
    now: Instant,
    width: f32,
    color: u32,
    advance: &dyn Fn(char) -> f32,
) -> Vec<(java_chat::Row, f32)> {
    let mut rows = vec![];
    for l in notes {
        let age = l.at.map(|t| now.saturating_duration_since(t).as_secs_f32());
        let alpha = age.map_or(0.0, java_chat::fade);
        if alpha > 0.0 {
            let wrapped = java_chat::wrap(&java_chat::parse(&l.text, color), width, advance);
            rows.extend(wrapped.into_iter().map(|w| (w, alpha)));
        }
    }
    rows
}

/// Wert, Platzhalter oder Grund, warum es hier nicht geht.
fn show<T>(r: &Reading<T>, pending: &str, f: impl FnOnce(&T) -> String) -> String {
    match r {
        Reading::Ready(v) => f(v),
        Reading::Pending => t(pending).into(),
        Reading::Off(why) => t(why).into(),
    }
}

/// Menü, Inventar und Chat zeigen den Mauszeiger, beim Spielen ist er eingefangen. Braucht keine Spieldaten.
/// Grenze: Mit Controller ist der Zeiger auch in Menüs aus.
pub fn cursor_visible() -> bool {
    let mut c = CURSORINFO { cbSize: size_of::<CURSORINFO>() as u32, ..Default::default() };
    // Im Zweifel anzeigen, damit das HUD nie wegen eines Fehlers ganz verschwindet.
    unsafe { GetCursorInfo(&mut c) }.is_ok() && c.flags.0 & CURSOR_SHOWING.0 != 0
}

fn client_area(hwnd: HWND) -> Option<RECT> {
    unsafe {
        if IsIconic(hwnd).as_bool() {
            return None;
        }
        let mut r = RECT::default();
        GetClientRect(hwnd, &mut r).ok()?;
        let mut p = POINT::default();
        ClientToScreen(hwnd, &mut p).ok().ok()?;
        let area = RECT { left: p.x, top: p.y, right: p.x + r.right, bottom: p.y + r.bottom };
        (r.right > 0 && r.bottom > 0).then_some(area)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settled_features_do_not_hold_up_loading() {
        let settled = std::collections::BTreeSet::from(["Spielerliste"]);
        let states = [("Spielerliste", "wird in der Welt gesucht"), ("Zoom", "wird gesucht")];
        let p = hud::loading::progress(&settle(&states, &settled));
        // The player list had a result before and searches again: done. Zoom never had one: still loading.
        assert_eq!((p.done, p.total, p.current.as_deref()), (1, 2, Some("Zoom")));
    }
}
