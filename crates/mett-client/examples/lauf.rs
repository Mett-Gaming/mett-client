//! Nur lesen, für die Entwicklung: Wie viel muss von den Wurzeln aus gelesen werden, bis bekannte Dinge drin sind, und
//! wie lange dauert das? Wurzeln wie im Client: vom Anker eingefangene Objekte mit gültigem Modell.
use compat::image::Image;
use gamemem::{Reader, model, rotation};
use std::collections::HashSet;

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, bytes) = gamemem::image(pid).expect("Abbild");
    let i = Image::new(base, &bytes).expect("Abbild");
    let offset = compat::chat_send::find(&i).expect("Senden").model_offset;
    let image = base..base + bytes.len() as u64;
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let _ = &i;
    let dll = std::path::PathBuf::from(std::env::args().nth(1).expect("Pfad zu chat.dll"));
    let mut b = [0u8; 512];
    mett_inject::read_export(pid, &dll, windows::core::s!("METT_ANCHOR"), &mut b).expect("Anker");
    let seen: Vec<u64> = b.as_chunks::<8>().0.iter().map(|w| u64::from_le_bytes(*w)).filter(|c| *c > 0x10000).collect();
    // Die Tabellen tragen gerade Fangstellen; hier gilt jede Tabelle, die ein gesehenes Objekt hat.
    let tables: HashSet<u64> = seen
        .iter()
        .filter_map(|c| {
            let mut w = [0u8; 8];
            r.read(*c as usize, &mut w).ok().map(|_| u64::from_le_bytes(w))
        })
        .collect();
    let found: Vec<_> = seen.iter().filter_map(|c| model::at(&r, &tables, *c, offset, &image)).collect();
    println!(
        "{} gesehen, {} mit Modell: {:x?}",
        seen.len(),
        found.len(),
        found.iter().map(|f| f.controller).collect::<Vec<_>>()
    );
    let Some(f) = found.first() else { return };
    let client = model::client(&r, f.model, &image).expect("Spielinstanz");
    let mut roots = vec![client];
    roots.extend(found.iter().map(|f| f.controller));
    gamemem::roots::set(pid, roots);
    gamemem::roots::set_limit(12288);
    let check: Vec<u64> = std::env::args().skip(2).filter_map(|x| u64::from_str_radix(&x, 16).ok()).collect();
    if !check.is_empty() {
        let t = std::time::Instant::now();
        let covered: Vec<(u64, bool)> = check
            .iter()
            .map(|c| {
                (
                    *c,
                    !r.scan(&|at, b| {
                        if (at as u64..at as u64 + b.len() as u64).contains(c) { vec![()] } else { vec![] }
                    })
                    .is_empty(),
                )
            })
            .collect();
        println!("abgedeckt: {covered:x?} nach {:?}", t.elapsed());
    }
    let t = std::time::Instant::now();
    let types = rotation::types(base, &bytes).expect("Namen");
    let hash = "LocalPlayerComponent".bytes().fold(0x811C_9DC5u32, |h, c| (h ^ c as u32).wrapping_mul(0x0100_0193));
    let pairs: Vec<(u64, u64)> = r.scan(&|at, b| {
        let w = b.as_chunks::<8>().0.windows(2).enumerate();
        w.filter(|(_, w)| u64::from_le_bytes(w[0]) as u32 == hash)
            .map(|(i, w)| ((at + i * 8) as u64, u64::from_le_bytes(w[1])))
            .collect()
    });
    println!("Einträge mit der Kennung der Figur im Gelesenen: {pairs:x?}");
    let own = rotation::find(&r, &types);
    println!("Figur {:?} nach {:?}", own.as_ref().and_then(|o| o.read(&r)), t.elapsed());
    if let Some(o) = &own {
        let dir = o.directory(&r);
        println!("Verzeichnis: {:?} Einträge nach {:?}", dir.as_ref().map(Vec::len), t.elapsed());
        let names = ["RenderPositionComponent", "DimensionTypeComponent", "IsDeadFlagComponent", "MobEffectsComponent"];
        let wanted: Vec<(&str, u64)> =
            names.iter().filter_map(|n| Some((*n, rotation::info_of(base, &bytes, n)?))).collect();
        let (stores, _) = o.stores(&r, &wanted);
        for ((n, _), s) in wanted.iter().zip(&stores) {
            let v = s.as_ref().and_then(|s| o.value(&r, s, 12));
            println!(
                "  {n}: {:?} {:?}",
                s.is_some(),
                v.map(|v| v.chunks(4).map(|c| f32::from_le_bytes(c.try_into().unwrap())).collect::<Vec<_>>())
            );
        }
    }
    let local = rotation::info_of(base, &bytes, "LocalPlayerComponent").expect("Name");
    let render = rotation::info_of(base, &bytes, "RenderPositionComponent").expect("Name");
    for blocks in [6144usize, 12288, 24576] {
        gamemem::roots::set_limit(blocks);
        let t = std::time::Instant::now();
        let hits: Vec<(u64, &str)> = r.scan(&|at, buf| {
            let mut out = vec![];
            for (k, w) in buf.as_chunks::<8>().0.iter().enumerate() {
                let v = u64::from_le_bytes(*w);
                let what = if v == local {
                    "LocalPlayer"
                } else if v == render {
                    "RenderPosition"
                } else {
                    continue;
                };
                out.push(((at + k * 8) as u64, what));
            }
            for name in [&b"chat_panel"[..], b"gfx_field_of_view", b"player.hunger"] {
                if buf.windows(name.len()).any(|x| x == name) {
                    out.push((at as u64, std::str::from_utf8(name).unwrap_or("?")));
                }
            }
            out
        });
        let mut kinds: Vec<&str> = hits.iter().map(|h| h.1).collect();
        kinds.sort_unstable();
        kinds.dedup();
        println!("{blocks} Blöcke ({} MB): {:?}, gefunden {kinds:?}", (blocks * 16) >> 10, t.elapsed());
    }
}
