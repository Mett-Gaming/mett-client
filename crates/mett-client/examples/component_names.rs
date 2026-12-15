//! Development only, read-only: are the component descriptions readable in a fresh image of the game, and in which
//! section do they live? Descriptions in the writable section may be created only when the game first uses them.
use gamemem::rotation;

fn main() {
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("processes")[0];
    let (base, image) = gamemem::image(pid).expect("image");
    let i = compat::image::Image::new(base, &image).expect("sections");
    println!("types: {}", rotation::types(base, &image).is_some());
    for name in [
        "LocalPlayerComponent",
        "ActorRotationComponent",
        "RenderPositionComponent",
        "AABBShapeComponent",
        "StateVectorComponent",
        "ActorOwnerComponent",
    ] {
        let at = rotation::info_of(base, &image, name);
        let section = at.map(|a| (a - base) as usize).map(|o| {
            if i.data.contains(&o) {
                "data (writable)"
            } else if i.rdata.contains(&o) {
                "rdata (constant)"
            } else {
                "other"
            }
        });
        println!("{name}: {section:?}");
    }
}
