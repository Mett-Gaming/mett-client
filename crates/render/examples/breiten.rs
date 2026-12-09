//! Nur für die Entwicklung: Breiten der Spielschrift je Zeichen. Aufruf: breiten <Pfad zu Mojangles.ttf> <Text>
fn main() {
    let path = std::env::args().nth(1).expect("Pfad");
    let text =
        std::env::args().nth(2).unwrap_or_else(|| " !\"'(),.:;<>@I[]`fiklt{|}~You have 0 friends online.".into());
    let m = render::Metrics::load(std::path::Path::new(&path));
    let none = hud::symbols::Symbols::default();
    let all: Vec<String> = text.chars().map(|c| format!("{c}={}", m.advance(c, &none))).collect();
    println!("{}", all.join(" "));
    println!("Summe {}", text.chars().map(|c| m.advance(c, &none)).sum::<f32>());
}
