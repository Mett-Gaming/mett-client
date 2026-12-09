//! Nur lesen, für die Entwicklung: Reicht es, von der Spielinstanz aus Verweisen zu folgen, statt den ganzen Speicher zu
//! durchsuchen? Findet einmal (mit Suche) den HUD-Controller, dann geht es nur noch über Verweise weiter und zählt,
//! nach wie vielen Bytes und in welcher Tiefe bekannte Dinge auftauchen.
use compat::image::Image;
use gamemem::{Reader, model, rotation};
use std::collections::{HashMap, HashSet, VecDeque};

const BLOCK: usize = 0x400;
const MOST_BYTES: usize = 512 << 20;

fn word(b: &[u8], o: usize) -> u64 {
    u64::from_le_bytes(b[o..o + 8].try_into().unwrap())
}

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, bytes) = gamemem::image(pid).expect("Abbild");
    let i = Image::new(base, &bytes).expect("Abbild");
    let send = compat::chat_send::find(&i).expect("Senden");
    let tables: HashSet<u64> =
        compat::hud_model::tables(&i).expect("Tabellen").into_iter().map(|t| base + t as u64).collect();
    let image = base..base + bytes.len() as u64;
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let found = model::find(&r, &tables, send.model_offset, &image).expect("HUD-Controller");
    let mut b8 = [0u8; 8];
    r.read((found.model + 0x58) as usize, &mut b8).unwrap();
    let client = u64::from_le_bytes(b8);
    println!("Controller {:x}, Modell {:x}, Spielinstanz {client:x}", found.controller, found.model);

    // Ziele: Beschreibungen von Bausteinen, kurze Namen von Oberflächenelementen, lange Texte.
    let infos: Vec<(&str, u64)> =
        ["LocalPlayerComponent", "RenderPositionComponent", "MobEffectsComponent", "ActorOwnerComponent"]
            .iter()
            .filter_map(|n| Some((*n, rotation::info_of(base, &bytes, n)?)))
            .collect();
    let short = |s: &str| {
        let mut k = [0u8; 32];
        k[..s.len()].copy_from_slice(s.as_bytes());
        k[16..24].copy_from_slice(&s.len().to_le_bytes());
        k[24..].copy_from_slice(&15usize.to_le_bytes());
        k
    };
    let names: Vec<(&str, [u8; 32])> =
        ["chat_panel", "root_panel", "hotbar_grid", "cursor"].iter().map(|n| (*n, short(n))).collect();
    let texts = ["gfx_field_of_view", "minecraft:diamond", "minecraft:stone", "glyph_E1", "/gamemode", "player.hunger"];
    let mut seen: HashMap<String, (usize, usize)> = HashMap::new();

    let regions = r.writable_regions();
    let inside = |p: u64| {
        let i = regions.partition_point(|(s, _)| *s as u64 <= p);
        i > 0 && p < (regions[i - 1].0 + regions[i - 1].1) as u64
    };
    let mut queue = VecDeque::from([(client, 0usize), (found.controller, 0)]);
    let mut visited: HashSet<u64> = HashSet::from([client, found.controller]);
    let (mut total, mut objects) = (0usize, 0usize);
    let started = std::time::Instant::now();
    let mut buf = vec![0u8; BLOCK];
    while let Some((at, depth)) = queue.pop_front() {
        if total >= MOST_BYTES {
            break;
        }
        if r.read(at as usize, &mut buf).is_err() {
            // Am Ende eines Bereichs: kürzer lesen.
            continue;
        }
        total += BLOCK;
        objects += 1;
        let mut mark = |what: String| {
            seen.entry(what).or_insert((total, depth));
        };
        for o in (0..BLOCK - 8).step_by(8) {
            let v = word(&buf, o);
            if let Some((n, _)) = infos.iter().find(|x| x.1 == v) {
                mark(format!("Baustein {n}"));
            }
            if v >= 0x10000 && v.is_multiple_of(8) && inside(v) && depth < 12 && visited.insert(v) {
                queue.push_back((v, depth + 1));
            }
        }
        for (n, k) in &names {
            if buf.windows(32).step_by(8).any(|w| w == k) {
                mark(format!("Element {n}"));
            }
        }
        for t in texts {
            if buf.windows(t.len()).any(|w| w == t.as_bytes()) {
                mark(format!("Text {t}"));
            }
        }
    }
    println!("{objects} Objekte, {} MB, {:?}", total >> 20, started.elapsed());
    let mut list: Vec<_> = seen.into_iter().collect();
    list.sort_by_key(|x| x.1.0);
    for (what, (at, depth)) in list {
        println!("  {what}: nach {} MB, Tiefe {depth}", at >> 20);
    }
}
