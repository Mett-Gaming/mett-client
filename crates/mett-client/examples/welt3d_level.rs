//! Nur für die Entwicklung: Suche nach dem Weltzeichnen in Schritten.
fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let i = compat::image::Image::new(base, &b).expect("Abbild");
    let s = compat::world3d::signed(
        &i,
        "virtual void __cdecl InGamePlayScreen::_renderLevel(ScreenContext &, const FrameRenderObject &)",
    );
    println!("_renderLevel {:x?}", s.map(|v| base + v as u64));
    let l = compat::world3d::level(&i);
    println!("Welt {:x?}", l.map(|v| base + v as u64));
    if let Some(l) = l {
        println!("verschiebbar {:?}", compat::world3d::movable(&i, l));
    }
}
