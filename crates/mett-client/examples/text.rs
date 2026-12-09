//! Nur lesen, für die Entwicklung: wo ein Text im Speicher steht (nur hier wird der ganze Speicher durchsucht).
//! Aufruf: text <Text>
fn main() {
    let word = std::env::args().nth(1).expect("Text");
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let r = gamemem::Reader::open_for_scan(pid).expect("Lesen");
    for (at, size) in r.writable_regions() {
        let mut buf = vec![0u8; size];
        if r.read(at, &mut buf).is_err() {
            continue;
        }
        for (i, w) in buf.windows(word.len()).enumerate() {
            if w == word.as_bytes() {
                println!("{:x}", at + i);
            }
        }
    }
}
