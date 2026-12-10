//! Zeichnet in die Bildpuffer einer fremden D3D12-Swapchain, unmittelbar bevor das Bild gezeigt wird.
use crate::{Painter, target_properties};
use hud::{Draw, Rect};
use windows::Win32::Graphics::Direct2D::Common::*;
use windows::Win32::Graphics::Direct2D::*;
use windows::Win32::Graphics::Direct3D11::*;
use windows::Win32::Graphics::Direct3D11on12::*;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM;
use windows::Win32::Graphics::Dxgi::*;
use windows::core::{IUnknown, Interface, Result};

struct Frame {
    wrapped: ID3D11Resource,
    bitmap: ID2D1Bitmap1,
}

pub struct Native {
    pub painter: Painter,
    swap: IDXGISwapChain3,
    on12: ID3D11On12Device,
    ctx11: ID3D11DeviceContext,
    frames: Vec<Frame>,
    size: (u32, u32),
    /// Das fertige HUD. Neu gezeichnet wird nur, wenn sich etwas ändert; sonst wird es nur aufgelegt.
    cache: Option<ID2D1Bitmap1>,
    /// Was zuletzt im Zwischenspeicher steht.
    cached: Vec<Draw>,
}

impl Native {
    /// `queue` muss die Warteschlange sein, mit der die Swapchain erzeugt wurde.
    pub fn new(swap: &IDXGISwapChain3, queue: &ID3D12CommandQueue) -> Result<Self> {
        unsafe {
            let device: ID3D12Device = swap.GetDevice()?;
            let (mut d11, mut ctx11) = (None, None);
            let queues = [Some(queue.cast::<IUnknown>()?)];
            let flags = D3D11_CREATE_DEVICE_BGRA_SUPPORT.0;
            D3D11On12CreateDevice(&device, flags, None, Some(&queues), 0, Some(&mut d11), Some(&mut ctx11), None)?;
            let d11 = d11.ok_or(windows::Win32::Foundation::E_FAIL)?;
            let dxgi: IDXGIDevice = d11.cast()?;
            let d2d: ID2D1Factory1 = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
            let ctx = d2d.CreateDevice(&dxgi)?.CreateDeviceContext(D2D1_DEVICE_CONTEXT_OPTIONS_NONE)?;
            let mut n = Self {
                painter: Painter::new(ctx)?,
                swap: swap.clone(),
                on12: d11.cast()?,
                ctx11: ctx11.ok_or(windows::Win32::Foundation::E_FAIL)?,
                frames: vec![],
                size: (0, 0),
                cache: None,
                cached: vec![],
            };
            n.wrap()?;
            Ok(n)
        }
    }

    fn wrap(&mut self) -> Result<()> {
        unsafe {
            let desc = self.swap.GetDesc1()?;
            self.size = (desc.Width, desc.Height);
            for i in 0..desc.BufferCount {
                let buffer: ID3D12Resource = self.swap.GetBuffer(i)?;
                let flags = D3D11_RESOURCE_FLAGS { BindFlags: D3D11_BIND_RENDER_TARGET.0 as u32, ..Default::default() };
                let mut wrapped: Option<ID3D11Resource> = None;
                let present = D3D12_RESOURCE_STATE_PRESENT;
                self.on12.CreateWrappedResource(&buffer, &flags, present, present, &mut wrapped)?;
                let wrapped = wrapped.ok_or(windows::Win32::Foundation::E_FAIL)?;
                let surface: IDXGISurface = wrapped.cast()?;
                let props = target_properties(desc.Format, D2D1_ALPHA_MODE_IGNORE);
                let bitmap = self.painter.ctx.CreateBitmapFromDxgiSurface(&surface, Some(&props))?;
                self.frames.push(Frame { wrapped, bitmap });
            }
        }
        Ok(())
    }

    /// Gehört dieses Objekt zu der Swapchain?
    pub fn is_for(&self, swap: &IDXGISwapChain3) -> bool {
        self.swap == *swap
    }

    /// Aktuelle Bildgröße, auch direkt nach einer Änderung.
    pub fn size(&mut self) -> Result<(u32, u32)> {
        if self.frames.is_empty() {
            self.wrap()?;
        }
        Ok(self.size)
    }

    /// Zeichnet über das fertige Bild. `changed`: seit dem letzten Mal ist etwas anders.
    pub fn draw(&mut self, items: &[Draw], changed: bool) -> Result<()> {
        unsafe {
            if self.frames.is_empty() {
                self.wrap()?;
            }
            let i = self.swap.GetCurrentBackBufferIndex() as usize;
            if i >= self.frames.len() {
                return Ok(());
            }
            let (kept, live) = split(items);
            if changed || self.cache.is_none() {
                // Nur den Bereich, der sich geändert hat; sonst würde bei jedem Tastendruck das ganze Bild neu gemalt.
                let area = if self.cache.is_some() { dirty(&self.cached, &kept) } else { Some(None) };
                if let Some(area) = area {
                    self.fill_cache(&kept, area)?;
                }
                self.cached = kept;
            }
            let f = &self.frames[i];
            let resource = [Some(f.wrapped.clone())];
            self.on12.AcquireWrappedResources(&resource);
            let ctx = &self.painter.ctx;
            ctx.SetTarget(&f.bitmap);
            ctx.BeginDraw();
            if let Some(c) = &self.cache {
                ctx.DrawBitmap(c, None, 1.0, D2D1_INTERPOLATION_MODE_NEAREST_NEIGHBOR, None, None);
            }
            // Umkehren braucht das Bild darunter und lässt sich nicht vorbereiten.
            let drawn = if live.is_empty() { Ok(()) } else { self.painter.items(&live) };
            let ended = self.painter.ctx.EndDraw(None, None);
            self.painter.ctx.SetTarget(None);
            // Immer zurückgeben, auch nach einem Fehler.
            self.on12.ReleaseWrappedResources(&resource);
            self.ctx11.Flush();
            drawn.and(ended)
        }
    }

    /// `area`: nur dieser Ausschnitt, `None` alles.
    fn fill_cache(&mut self, items: &[Draw], area: Option<Rect>) -> Result<()> {
        unsafe {
            let ctx = &self.painter.ctx;
            if self.cache.is_none() {
                let props = D2D1_BITMAP_PROPERTIES1 {
                    pixelFormat: D2D1_PIXEL_FORMAT {
                        format: DXGI_FORMAT_B8G8R8A8_UNORM,
                        alphaMode: D2D1_ALPHA_MODE_PREMULTIPLIED,
                    },
                    dpiX: 96.0,
                    dpiY: 96.0,
                    bitmapOptions: D2D1_BITMAP_OPTIONS_TARGET,
                    ..Default::default()
                };
                let size = D2D_SIZE_U { width: self.size.0, height: self.size.1 };
                self.cache = Some(ctx.CreateBitmap(size, None, 0, &props)?);
            }
            let Some(c) = &self.cache else { return Ok(()) };
            ctx.SetTarget(c);
            ctx.BeginDraw();
            if let Some(a) = area {
                let clip = D2D_RECT_F { left: a.x, top: a.y, right: a.x + a.w, bottom: a.y + a.h };
                ctx.PushAxisAlignedClip(&clip, D2D1_ANTIALIAS_MODE_ALIASED);
            }
            ctx.Clear(Some(&D2D1_COLOR_F::default()));
            let drawn = self.painter.items(items);
            if area.is_some() {
                ctx.PopAxisAlignedClip();
            }
            let ended = ctx.EndDraw(None, None);
            ctx.SetTarget(None);
            drawn.and(ended)
        }
    }

    /// Gibt die Bildpuffer frei, damit das Spiel ihre Größe ändern kann. Beim nächsten Zeichnen neu geholt.
    pub fn release(&mut self) {
        unsafe {
            self.painter.ctx.SetTarget(None);
            self.cache = None;
            self.cached.clear();
            self.frames.clear();
            self.ctx11.ClearState();
            self.ctx11.Flush();
        }
    }
}

/// Fläche, die ein Befehl höchstens bemalt. `None`: unbekannt.
fn bounds(d: &Draw) -> Option<Rect> {
    // Kantenglättung und Umrisse reichen etwas über das Rechteck hinaus.
    let grow = |r: &Rect, by: f32| Rect { x: r.x - by, y: r.y - by, w: r.w + 2.0 * by, h: r.h + 2.0 * by };
    match d {
        Draw::Box { rect, .. } | Draw::Icon { rect, .. } => Some(grow(rect, 2.0)),
        Draw::Outline { rect, width, .. } => Some(grow(rect, width + 2.0)),
        // Text darf etwas über sein Feld hinausragen.
        Draw::Text { rect, size, .. } => Some(grow(rect, size / 2.0 + 2.0)),
        Draw::Line { from, to, width, .. } => {
            let (x, y) = (from.0.min(to.0), from.1.min(to.1));
            let r = Rect { x, y, w: (from.0 - to.0).abs(), h: (from.1 - to.1).abs() };
            Some(grow(&r, width + 2.0))
        }
        Draw::Game { .. } | Draw::Invert(_) => None,
        // Wird vor dem Zeichnen in Linien umgerechnet; übrig gebliebene zeichnen nichts.
        Draw::World { .. } | Draw::Camera { .. } => Some(Rect { x: 0.0, y: 0.0, w: 0.0, h: 0.0 }),
    }
}

/// Bereich, der neu gemalt werden muss. `None`: nichts, `Some(None)`: alles.
fn dirty(old: &[Draw], new: &[Draw]) -> Option<Option<Rect>> {
    if old.len() != new.len() {
        return Some(None);
    }
    let mut area: Option<Rect> = None;
    for (a, b) in old.iter().zip(new) {
        if a == b {
            continue;
        }
        let (Some(ra), Some(rb)) = (bounds(a), bounds(b)) else { return Some(None) };
        for r in [ra, rb] {
            area = Some(match area {
                None => r,
                Some(u) => {
                    let (x, y) = (u.x.min(r.x), u.y.min(r.y));
                    Rect { x, y, w: (u.x + u.w).max(r.x + r.w) - x, h: (u.y + u.h).max(r.y + r.h) - y }
                }
            });
        }
    }
    area.map(Some)
}

/// Was sich vorbereiten lässt, und die Abschnitte, die das Bild darunter umkehren.
fn split(items: &[Draw]) -> (Vec<Draw>, Vec<Draw>) {
    let (mut kept, mut live, mut inside) = (vec![], vec![], false);
    for d in items {
        match d {
            Draw::Invert(on) => {
                inside = *on;
                live.push(d.clone());
            }
            _ if inside => live.push(d.clone()),
            _ => kept.push(d.clone()),
        }
    }
    (kept, live)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nur_der_geaenderte_bereich() {
        let b = |x: f32| Draw::Box { rect: Rect { x, y: 0.0, w: 10.0, h: 10.0 }, radius: 0.0, color: [1.0; 4] };
        let old = [b(0.0), b(100.0)];
        assert_eq!(dirty(&old, &old), None);
        let area = dirty(&old, &[b(0.0), b(120.0)]).unwrap().unwrap();
        assert!(area.x <= 98.0 && area.x + area.w >= 132.0 && area.x > 10.0);
        // Andere Anzahl oder Text des Spiels: alles.
        assert_eq!(dirty(&old, &[b(0.0)]), Some(None));
        let game = Draw::Game { x: 0.0, y: 0.0, unit: 1.0, color: [1.0; 4], text: "a".into() };
        assert_eq!(
            dirty(
                &[b(0.0), game.clone()],
                &[b(0.0), Draw::Game { x: 0.0, y: 0.0, unit: 1.0, color: [1.0; 4], text: "b".into() }]
            ),
            Some(None)
        );
    }

    #[test]
    fn umkehren_bleibt_im_bild() {
        let b = |x: f32| Draw::Box { rect: Rect { x, y: 0.0, w: 1.0, h: 1.0 }, radius: 0.0, color: [1.0; 4] };
        let items = [b(1.0), Draw::Invert(true), b(2.0), Draw::Invert(false), b(3.0)];
        let (kept, live) = split(&items);
        assert_eq!(kept, [b(1.0), b(3.0)]);
        assert_eq!(live, [Draw::Invert(true), b(2.0), Draw::Invert(false)]);
    }
}
