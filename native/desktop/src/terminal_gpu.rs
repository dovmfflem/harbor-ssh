//! Hardware-only Direct2D renderer for terminal panes. GDI owns the fallback
//! and printing paths. Coordinates match the terminal's existing pixel grid.

use std::{mem::ManuallyDrop, ptr};

use windows::{
    core::{w, Result},
    Win32::{
        Foundation::{E_FAIL, HWND},
        Graphics::{
            Direct2D::{Common::*, *},
            DirectWrite::*,
            Dxgi::Common::DXGI_FORMAT_B8G8R8A8_UNORM,
            Gdi::HDC as WriteDc,
        },
    },
};
use windows_numerics::Vector2;
use windows_sys::Win32::{
    Foundation::{COLORREF, RECT},
    Graphics::Gdi::{CreateCompatibleDC, DeleteDC, GetTextMetricsW, SelectObject, TEXTMETRICW},
};

use crate::{terminal_frame::Painter, PaintedGrid, WindowState};

#[derive(Default)]
pub(super) enum Backend {
    #[default]
    Pending,
    Active(Box<Frame>),
    Unavailable,
}

impl Backend {
    pub(super) fn status(&self) -> &'static str {
        match self {
            Self::Pending => "가속 확인 대기 중",
            Self::Active(_) => "Direct2D GPU 가속 사용 중",
            Self::Unavailable => "가속을 사용할 수 없어 GDI 사용 중",
        }
    }

    /// Release hidden panes' surfaces without retrying failed devices on each tab switch.
    pub(super) fn release(&mut self) {
        if matches!(self, Self::Active(_)) {
            *self = Self::Pending;
        }
    }

    pub(super) fn invalidate(&mut self) {
        if let Self::Active(frame) = self {
            frame.revision = None;
        }
    }

    pub(super) unsafe fn present(
        &mut self,
        pane: &WindowState,
        bounds: RECT,
        revision: u64,
    ) -> bool {
        if bounds.right <= 0 || bounds.bottom <= 0 {
            return false;
        }
        if matches!(self, Self::Pending) {
            *self = match Frame::new(pane, pixels(bounds)) {
                Ok(frame) => Self::Active(Box::new(frame)),
                Err(_) => Self::Unavailable,
            };
        }
        if let Self::Active(frame) = self {
            if frame.paint(pane, bounds, revision).is_ok() {
                return true;
            }
            // Resize and EndDraw can fail after successful initialization, e.g. on device loss.
            // Drop the target before the caller paints the same update with GDI.
            *self = Self::Unavailable;
        }
        false
    }
}

fn pixels(rect: RECT) -> D2D_SIZE_U {
    D2D_SIZE_U {
        width: rect.right as u32,
        height: rect.bottom as u32,
    }
}

pub(super) struct Frame {
    painter: DirectPainter,
    painted: PaintedGrid,
    revision: Option<u64>,
}

impl Frame {
    unsafe fn new(pane: &WindowState, size: D2D_SIZE_U) -> Result<Self> {
        let factory: ID2D1Factory = D2D1CreateFactory(D2D1_FACTORY_TYPE_SINGLE_THREADED, None)?;
        let target = factory.CreateHwndRenderTarget(
            &D2D1_RENDER_TARGET_PROPERTIES {
                r#type: D2D1_RENDER_TARGET_TYPE_HARDWARE,
                pixelFormat: D2D1_PIXEL_FORMAT {
                    format: DXGI_FORMAT_B8G8R8A8_UNORM,
                    alphaMode: D2D1_ALPHA_MODE_IGNORE,
                },
                dpiX: 96.0,
                dpiY: 96.0,
                ..Default::default()
            },
            &D2D1_HWND_RENDER_TARGET_PROPERTIES {
                hwnd: HWND(pane.hwnd),
                pixelSize: size,
                presentOptions: D2D1_PRESENT_OPTIONS_RETAIN_CONTENTS,
            },
        )?;
        target.SetTextAntialiasMode(D2D1_TEXT_ANTIALIAS_MODE_CLEARTYPE);
        let brush = target.CreateSolidColorBrush(&rgba(0), None)?;
        let write: IDWriteFactory = DWriteCreateFactory(DWRITE_FACTORY_TYPE_SHARED)?;
        let font_size = crate::services_preferences::settings(|value| value.font_size) as f32;
        let (face, baseline) = ascii_face(&write, pane)?;
        let codepoints: [u32; 128] = std::array::from_fn(|i| i as u32);
        let mut ascii_glyphs = [0; 128];
        face.GetGlyphIndices(codepoints.as_ptr(), 128, ascii_glyphs.as_mut_ptr())?;

        let mut formats = Vec::with_capacity(4);
        for (bold, italic) in [(false, false), (true, false), (false, true), (true, true)] {
            let format = write.CreateTextFormat(
                w!("Consolas"),
                None::<&IDWriteFontCollection>,
                if bold {
                    DWRITE_FONT_WEIGHT_BOLD
                } else {
                    DWRITE_FONT_WEIGHT_NORMAL
                },
                if italic {
                    DWRITE_FONT_STYLE_ITALIC
                } else {
                    DWRITE_FONT_STYLE_NORMAL
                },
                DWRITE_FONT_STRETCH_NORMAL,
                font_size,
                w!(""),
            )?;
            format.SetWordWrapping(DWRITE_WORD_WRAPPING_NO_WRAP)?;
            formats.push(format);
        }
        Ok(Self {
            painter: DirectPainter {
                target,
                brush,
                color: 0,
                face,
                baseline,
                font_size,
                formats,
                ascii_glyphs,
                glyphs: Vec::new(),
                advances: Vec::new(),
                text: Vec::new(),
            },
            painted: PaintedGrid::default(),
            revision: None,
        })
    }

    unsafe fn paint(&mut self, pane: &WindowState, bounds: RECT, revision: u64) -> Result<()> {
        let size = pixels(bounds);
        if self.painter.target.GetPixelSize() != size {
            self.painter.target.Resize(&size)?;
            self.revision = None;
        }
        self.painter.target.BeginDraw();
        if self.revision != Some(revision) {
            if let Some(dirty) =
                pane.changed_rows(&mut self.painted, bounds, self.revision.is_none())
            {
                if dirty.bottom > dirty.top {
                    self.painter
                        .target
                        .PushAxisAlignedClip(&geometry(dirty), D2D1_ANTIALIAS_MODE_ALIASED);
                    pane.draw_cells(&mut self.painter, dirty);
                    self.painter.target.PopAxisAlignedClip();
                }
            }
        }
        self.painter.target.EndDraw(None, None)?;
        self.revision = Some(revision);
        Ok(())
    }
}

unsafe fn ascii_face(
    factory: &IDWriteFactory,
    pane: &WindowState,
) -> Result<(IDWriteFontFace, f32)> {
    let interop = factory.GetGdiInterop()?;
    let dc = CreateCompatibleDC(ptr::null_mut());
    if dc.is_null() {
        return Err(E_FAIL.into());
    }
    let old = SelectObject(dc, pane.fonts.normal());
    let mut metrics = TEXTMETRICW::default();
    let face = if GetTextMetricsW(dc, &mut metrics) != 0 {
        interop.CreateFontFaceFromHdc(WriteDc(dc))
    } else {
        Err(E_FAIL.into())
    };
    SelectObject(dc, old);
    DeleteDC(dc);
    face.map(|face| (face, metrics.tmAscent as f32))
}

struct DirectPainter {
    target: ID2D1HwndRenderTarget,
    brush: ID2D1SolidColorBrush,
    color: COLORREF,
    face: IDWriteFontFace,
    baseline: f32,
    font_size: f32,
    formats: Vec<IDWriteTextFormat>,
    ascii_glyphs: [u16; 128],
    glyphs: Vec<u16>,
    advances: Vec<f32>,
    text: Vec<u16>,
}

impl DirectPainter {
    fn brush(&mut self, color: COLORREF) {
        if color != self.color {
            unsafe {
                self.brush.SetColor(&rgba(color));
            }
            self.color = color;
        }
    }
}

impl Painter for DirectPainter {
    fn fill(&mut self, rect: RECT, color: COLORREF) {
        self.brush(color);
        unsafe {
            self.target.FillRectangle(&geometry(rect), &self.brush);
        }
    }

    fn ascii(&mut self, x: i32, y: i32, advance: i32, text: &[u16], color: COLORREF) {
        self.brush(color);
        self.glyphs.clear();
        self.glyphs
            .extend(text.iter().map(|&ch| self.ascii_glyphs[ch as usize]));
        self.advances.resize(text.len(), advance as f32);
        let mut run = DWRITE_GLYPH_RUN {
            fontFace: ManuallyDrop::new(Some(self.face.clone())),
            fontEmSize: self.font_size,
            glyphCount: text.len() as u32,
            glyphIndices: self.glyphs.as_ptr(),
            glyphAdvances: self.advances.as_ptr(),
            ..Default::default()
        };
        unsafe {
            self.target.DrawGlyphRun(
                Vector2 {
                    X: x as f32,
                    Y: y as f32 + self.baseline,
                },
                &run,
                &self.brush,
                DWRITE_MEASURING_MODE_GDI_CLASSIC,
            );
            ManuallyDrop::drop(&mut run.fontFace);
        }
    }

    fn text(&mut self, rect: RECT, cell: &vt100::Cell, bold: bool, color: COLORREF) {
        self.brush(color);
        self.text.clear();
        self.text.extend(cell.contents().encode_utf16());
        let format = &self.formats[usize::from(bold) + 2 * usize::from(cell.italic())];
        unsafe {
            self.target.DrawText(
                &self.text,
                format,
                &geometry(rect),
                &self.brush,
                D2D1_DRAW_TEXT_OPTIONS_CLIP,
                DWRITE_MEASURING_MODE_GDI_CLASSIC,
            );
        }
        if cell.underline() {
            self.fill(
                RECT {
                    top: rect.bottom - 2,
                    bottom: rect.bottom - 1,
                    ..rect
                },
                color,
            );
        }
    }
}

fn geometry(rect: RECT) -> D2D_RECT_F {
    D2D_RECT_F {
        left: rect.left as f32,
        top: rect.top as f32,
        right: rect.right as f32,
        bottom: rect.bottom as f32,
    }
}

fn rgba(color: COLORREF) -> D2D1_COLOR_F {
    let [r, g, b, _] = color.to_le_bytes();
    D2D1_COLOR_F {
        r: r as f32 / 255.0,
        g: g as f32 / 255.0,
        b: b as f32 / 255.0,
        a: 1.0,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejected_hardware_target_keeps_the_gdi_fallback() {
        unsafe {
            let mut state = WindowState::new(ptr::null_mut(), None);
            let bounds = RECT {
                right: 640,
                bottom: 480,
                ..Default::default()
            };
            let mut backend = Backend::default();
            assert!(!backend.present(&state, bounds, 1));
            assert!(matches!(backend, Backend::Unavailable));

            let window = crate::create_window(None);
            assert!(!window.is_null());
            state.hwnd = window;
            backend.release();
            assert!(!backend.present(&state, bounds, 2));
            windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow(window);
        }
    }
}
