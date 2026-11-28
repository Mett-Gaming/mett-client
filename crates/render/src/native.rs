//! Zeichnet in die Bildpuffer einer fremden D3D12-Swapchain, unmittelbar bevor das Bild gezeigt wird.
use crate::{Painter, target_properties};
use hud::Draw;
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
                self.fill_cache(&kept)?;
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

    fn fill_cache(&mut self, items: &[Draw]) -> Result<()> {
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
            ctx.Clear(Some(&D2D1_COLOR_F::default()));
            let drawn = self.painter.items(items);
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
            self.frames.clear();
            self.ctx11.ClearState();
            self.ctx11.Flush();
        }
    }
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
    use hud::Rect;

    #[test]
    fn umkehren_bleibt_im_bild() {
        let b = |x: f32| Draw::Box { rect: Rect { x, y: 0.0, w: 1.0, h: 1.0 }, radius: 0.0, color: [1.0; 4] };
        let items = [b(1.0), Draw::Invert(true), b(2.0), Draw::Invert(false), b(3.0)];
        let (kept, live) = split(&items);
        assert_eq!(kept, [b(1.0), b(3.0)]);
        assert_eq!(live, [Draw::Invert(true), b(2.0), Draw::Invert(false)]);
    }
}
