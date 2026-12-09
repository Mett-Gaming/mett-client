//! Screenshots, die Minecraft selbst macht (Taste im Spiel, meist F2), als Vorschaubilder fürs Menü. Liest nur
//! Minecrafts Screenshot-Ordner; nichts wird kopiert oder hochgeladen.
use hud::symbols::Sheet;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};
use windows::Win32::Graphics::Imaging::*;
use windows::Win32::System::Com::*;
use windows::core::HSTRING;

/// Vorschaubild in Bildpunkten.
pub const THUMB: (u32, u32) = (128, 72);
const SIDE: u32 = 512;
const COLUMNS: u32 = SIDE / THUMB.0;
/// So viele passen auf eine Tafel.
pub const MOST: usize = (COLUMNS * (SIDE / THUMB.1)) as usize;
const LOOK: Duration = Duration::from_secs(3);

#[derive(Clone, Debug, PartialEq)]
pub struct Shot {
    pub path: PathBuf,
    pub when: SystemTime,
}

/// Ordner aller Konten.
fn folders() -> Vec<PathBuf> {
    let Some(appdata) = std::env::var_os("APPDATA") else { return vec![] };
    let users = PathBuf::from(appdata).join("Minecraft Bedrock").join("Users");
    let Ok(dirs) = std::fs::read_dir(users) else { return vec![] };
    dirs.flatten()
        .map(|e| e.path().join("games").join("com.mojang").join("Screenshots"))
        .filter(|p| p.is_dir())
        .collect()
}

/// Bilder in einem Ordner und seinen Unterordnern, neueste zuerst.
fn list_in(dirs: &[PathBuf]) -> Vec<Shot> {
    let mut out = vec![];
    let mut todo: Vec<PathBuf> = dirs.to_vec();
    while let Some(d) = todo.pop() {
        let Ok(entries) = std::fs::read_dir(&d) else { continue };
        for e in entries.flatten() {
            let p = e.path();
            if p.is_dir() {
                todo.push(p);
            } else if p.extension().is_some_and(|x| {
                x.eq_ignore_ascii_case("jpeg") || x.eq_ignore_ascii_case("jpg") || x.eq_ignore_ascii_case("png")
            }) {
                let when = e.metadata().and_then(|m| m.modified()).unwrap_or(SystemTime::UNIX_EPOCH);
                out.push(Shot { path: p, when });
            }
        }
    }
    out.sort_by_key(|s| std::cmp::Reverse(s.when));
    out.truncate(MOST);
    out
}

/// Ausschnitt eines Vorschaubilds auf der Tafel.
pub fn cell(i: usize) -> hud::Rect {
    let (col, row) = (i as u32 % COLUMNS, i as u32 / COLUMNS);
    hud::Rect { x: (col * THUMB.0) as f32, y: (row * THUMB.1) as f32, w: THUMB.0 as f32, h: THUMB.1 as f32 }
}

/// Verkleinert ein Bild auf die Größe eines Vorschaubilds, vier Byte je Punkt (Blau, Grün, Rot, Deckkraft).
fn thumb(f: &IWICImagingFactory, path: &Path) -> Option<Vec<u8>> {
    unsafe {
        let d = f
            .CreateDecoderFromFilename(&HSTRING::from(path), None, GENERIC_READ_ACCESS, WICDecodeMetadataCacheOnDemand)
            .ok()?;
        let frame = d.GetFrame(0).ok()?;
        let scaler = f.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, THUMB.0, THUMB.1, WICBitmapInterpolationModeFant).ok()?;
        let conv = f.CreateFormatConverter().ok()?;
        conv.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppPBGRA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )
        .ok()?;
        let mut px = vec![0u8; (THUMB.0 * THUMB.1 * 4) as usize];
        conv.CopyPixels(std::ptr::null(), THUMB.0 * 4, &mut px).ok()?;
        Some(px)
    }
}

const GENERIC_READ_ACCESS: windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS =
    windows::Win32::Foundation::GENERIC_ACCESS_RIGHTS(0x8000_0000);

/// Tafel mit allen Vorschaubildern; ein unlesbares Bild bleibt leer.
fn sheet(shots: &[Shot]) -> Option<Sheet> {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
        let f: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let mut px = vec![0u8; (SIDE * SIDE * 4) as usize];
        for (i, s) in shots.iter().enumerate() {
            let Some(t) = thumb(&f, &s.path) else { continue };
            let c = cell(i);
            for y in 0..THUMB.1 as usize {
                let from = y * THUMB.0 as usize * 4;
                let to = ((c.y as usize + y) * SIDE as usize + c.x as usize) * 4;
                px[to..to + THUMB.0 as usize * 4].copy_from_slice(&t[from..from + THUMB.0 as usize * 4]);
            }
        }
        Sheet::new(hud::PHOTO_PAGE, SIDE, px)
    }
}

/// Hält die Liste aktuell, solange die Seite offen ist. Gerechnet wird in einem eigenen Thread.
#[derive(Default)]
pub struct Shots {
    pub list: Vec<Shot>,
    pub sheet: Option<Sheet>,
    looked: Option<Instant>,
    job: Option<std::thread::JoinHandle<(Vec<Shot>, Option<Sheet>)>>,
}

impl Shots {
    /// `true`, wenn sich etwas geändert hat.
    pub fn update(&mut self) -> bool {
        if let Some(j) = self.job.take_if(|j| j.is_finished())
            && let Ok((list, sheet)) = j.join()
        {
            (self.list, self.sheet) = (list, sheet);
            return true;
        }
        if self.job.is_some() || self.looked.is_some_and(|t| t.elapsed() < LOOK) {
            return false;
        }
        self.looked = Some(Instant::now());
        let now = list_in(&folders());
        if now == self.list && (self.sheet.is_some() || now.is_empty()) {
            return false;
        }
        self.job = Some(std::thread::spawn(move || {
            let sheet = sheet(&now);
            (now, sheet)
        }));
        false
    }

    /// Ordner, in den Minecraft gerade speichert.
    pub fn folder(&self) -> Option<PathBuf> {
        self.list.first().and_then(|s| s.path.parent().map(Path::to_path_buf)).or_else(|| folders().into_iter().next())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn vorschaubilder_passen_auf_die_tafel() {
        assert_eq!(MOST, 28);
        let last = cell(MOST - 1);
        assert!(last.x + last.w <= SIDE as f32 && last.y + last.h <= SIDE as f32);
        assert_eq!(cell(5), hud::Rect { x: 128.0, y: 72.0, w: 128.0, h: 72.0 });
    }

    #[test]
    fn neueste_zuerst_auch_in_unterordnern() {
        let dir = std::env::temp_dir().join(format!("mett-shots-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(dir.join("a")).unwrap();
        std::fs::write(dir.join("a").join("alt.jpeg"), b"x").unwrap();
        std::thread::sleep(Duration::from_millis(30));
        std::fs::write(dir.join("neu.png"), b"x").unwrap();
        std::fs::write(dir.join("notiz.json"), b"x").unwrap();
        let l = list_in(std::slice::from_ref(&dir));
        assert_eq!(
            l.iter().map(|s| s.path.file_name().unwrap().to_str().unwrap()).collect::<Vec<_>>(),
            ["neu.png", "alt.jpeg"]
        );
        let _ = std::fs::remove_dir_all(&dir);
    }
}
