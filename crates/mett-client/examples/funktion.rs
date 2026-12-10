//! Nur für die Entwicklung: Grenzen der Funktion um eine Adresse (aus den Abwicklungsdaten) und ihre direkten Aufrufe.
//! Aufruf: funktion <Adresse hex>
use iced_x86::{Decoder, DecoderOptions, FlowControl, Formatter, IntelFormatter};

fn main() {
    let at = u64::from_str_radix(&std::env::args().nth(1).expect("Adresse"), 16).expect("hex");
    let full = std::env::args().nth(2).is_some();
    let pid = gamemem::find_processes("Minecraft.Windows.exe").expect("Prozesse")[0];
    let (base, b) = gamemem::image(pid).expect("Abbild");
    let i = compat::image::Image::new(base, &b).expect("Abbild");
    let f = i.function_around((at - base) as usize).expect("keine Funktion");
    println!("Funktion {:x}..{:x} ({} Byte)", base + f.start as u64, base + f.end as u64, f.len());
    let code = &b[f.clone()];
    let mut d = Decoder::with_ip(64, code, base + f.start as u64, DecoderOptions::NONE);
    let mut fmt = IntelFormatter::new();
    let mut out = String::new();
    while d.can_decode() {
        let ins = d.decode();
        if full || ins.flow_control() == FlowControl::Call || ins.flow_control() == FlowControl::IndirectCall {
            out.clear();
            fmt.format(&ins, &mut out);
            println!("{:x} {out}", ins.ip());
        }
    }
}
