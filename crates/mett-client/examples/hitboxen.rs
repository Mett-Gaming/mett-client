//! Nur lesen, für die Entwicklung: Hitboxen wie das Plugin sie zeichnen würde. Gibt nur Anzahlen aus.
use gamemem::{Reader, rotation};

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    gamemem::roots::for_tools();
    let r = Reader::open_for_scan(pid).expect("Lesen");
    let (base, image) = gamemem::image(pid).expect("Abbild");
    let t = rotation::types(base, &image).expect("Namen");
    let own = rotation::find(&r, &t).expect("eigene Figur");
    let names = [
        "AABBShapeComponent",
        "RenderPositionComponent",
        "StateVectorComponent",
        "ActorRotationComponent",
        "ActorHeadRotationComponent",
        "LocalPlayerComponent",
    ];
    let wanted: Vec<(&str, u64)> =
        names.iter().map(|n| (*n, rotation::info_of(base, &image, n).expect("Beschreibung"))).collect();
    let (stores, _) = own.stores(&r, &wanted);
    let at: Vec<u64> = stores.iter().map(|s| s.map_or(0, |s| s.at())).collect();
    println!("Speicher {at:x?}");
    let (list, pages) = own.layout();
    let s = hud::hitbox::Spots {
        aabb: at[0],
        render: at[1],
        state: at[2],
        rotation: at[3],
        head: at[4],
        local: at[5],
        list,
        pages,
    };
    let read = |a: u64, o: &mut [u8]| r.read(a as usize, o).is_ok();
    for (k, size) in [(0, 32), (1, 12), (2, 12), (3, 8), (4, 4)] {
        println!("{}: {} Werte", names[k], hud::hitbox::values(&read, at[k], list, pages, size).len());
    }
    println!("eigene: {:?}", hud::hitbox::ids(&read, s.local, list));
    let me = hud::hitbox::ids(&read, s.local, list)[0];
    let st = hud::hitbox::values(&read, s.state, list, pages, 12);
    let p = &st[&me];
    let f = |i: usize| f32::from_le_bytes(p[i * 4..i * 4 + 4].try_into().unwrap());
    let all = hud::hitbox::all(&read, &s, [f(0), f(1), f(2)]);
    let white = all.iter().filter(|l| l.2 == [1.0; 4]).count() / 12;
    let red = all.iter().filter(|l| l.2[1] == 0.0 && l.2[0] == 1.0).count() / 12;
    println!("In Reichweite: {white} Kästen, {red} mit Augenhöhe");
}
