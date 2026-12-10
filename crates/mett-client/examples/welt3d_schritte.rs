//! Nur für die Entwicklung: Schritte von `compat::world3d` einzeln.
use std::collections::HashSet;
fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let i = compat::image::Image::new(base, &b).expect("Abbild");
    let s = std::env::args().nth(1).unwrap_or(
        "virtual void __cdecl InGamePlayScreen::_renderLevel(ScreenContext &, const FrameRenderObject &)".into(),
    );
    let key: Vec<u8> = s.bytes().chain([0]).collect();
    let hits = i.find(&key, &i.rdata);
    println!(
        "Text {:x?} davor {:x?}",
        hits.iter().map(|h| base + *h as u64).collect::<Vec<_>>(),
        hits.iter().map(|h| b[h - 1]).collect::<Vec<_>>()
    );
    let Some(t) = hits.first().copied() else { return };
    let pointer = (base + t as u64).to_le_bytes();
    let d = i.find(&pointer, &i.data);
    let r = i.find(&pointer, &i.rdata);
    println!(
        "Halter data {:x?} rdata {:x?}",
        d.iter().map(|h| base + *h as u64).collect::<Vec<_>>(),
        r.iter().map(|h| base + *h as u64).collect::<Vec<_>>()
    );
    let holder = *d.iter().chain(r.iter()).next().unwrap();
    let near: HashSet<usize> = (holder.saturating_sub(0x40)..=holder).collect();
    let refs = i.lea_to(&near);
    println!("Code {:x?}", refs.iter().map(|(a, t)| (base + *a as u64, base + *t as u64)).collect::<Vec<_>>());
    let starts: HashSet<usize> = refs.iter().filter_map(|(at, _)| i.function_around(*at).map(|f| f.start)).collect();
    println!("Funktionen {:x?}", starts.iter().map(|h| base + *h as u64).collect::<Vec<_>>());
}
