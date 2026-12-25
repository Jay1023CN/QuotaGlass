//! Text through GDI, drawn four times too large and averaged down, so strokes come out smooth instead of
//! snapped to the pixel grid. GDI is already part of every Windows program; DirectWrite would load far more.

use crate::paint::{Font, Mask, Run, Type};
use crate::system::wide;
use std::collections::HashMap;
use std::ptr::null_mut;
use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::*;

const FINER: usize = 4;

pub struct Fonts {
    dc: HDC,
    fonts: HashMap<(Font, i32), HFONT>,
}

impl Default for Fonts {
    fn default() -> Self {
        Self { dc: unsafe { CreateCompatibleDC(null_mut()) }, fonts: HashMap::new() }
    }
}

impl Drop for Fonts {
    fn drop(&mut self) {
        unsafe {
            DeleteDC(self.dc);
            for font in self.fonts.values() {
                DeleteObject(*font);
            }
        }
    }
}

impl Fonts {
    fn font(&mut self, font: Font, height: i32) -> HFONT {
        let dc = self.dc;
        *self.fonts.entry((font, height)).or_insert_with(|| {
            let (names, weight): (&[&str], i32) = match font {
                Font::Text => (&["Microsoft YaHei UI", "Microsoft YaHei", "Segoe UI"], 400),
                Font::Strong => (&["Microsoft YaHei UI", "Microsoft YaHei", "Segoe UI"], 700),
                Font::Number => (&["Segoe UI Variable Display Semib", "Segoe UI Semibold", "Segoe UI"], 600),
            };
            let make = |name: &str| unsafe {
                CreateFontW(
                    -height, 0, 0, 0, weight, 0, 0, 0, DEFAULT_CHARSET as u32, OUT_TT_PRECIS as u32,
                    CLIP_DEFAULT_PRECIS as u32, ANTIALIASED_QUALITY as u32, 0, wide(name).as_ptr(),
                )
            };
            for name in &names[..names.len() - 1] {
                // GDI quietly swaps in another face when one is missing, so ask which it chose.
                let font = make(name);
                let mut face = [0u16; 64];
                let length = unsafe {
                    SelectObject(dc, font);
                    GetTextFaceW(dc, face.len() as i32, face.as_mut_ptr())
                };
                if String::from_utf16_lossy(&face[..length.max(1) as usize - 1]).eq_ignore_ascii_case(name) {
                    return font;
                }
                unsafe {
                    SelectObject(dc, GetStockObject(SYSTEM_FONT));
                    DeleteObject(font);
                }
            }
            make(names[names.len() - 1])
        })
    }

    /// How far one piece and the room behind it reach, and where in it each letter starts if they do not simply follow each other.
    fn measure(&mut self, run: &Run, handle: HFONT, height: f64) -> Piece {
        let letters: Vec<u16> = run.text.encode_utf16().collect();
        let mut size = SIZE::default();
        let mut metrics = TEXTMETRICW::default();
        unsafe {
            SelectObject(self.dc, handle);
            GetTextExtentPoint32W(self.dc, letters.as_ptr(), letters.len() as i32, &mut size);
            GetTextMetricsW(self.dc, &mut metrics);
        }
        let mut starts = Vec::new();
        if run.font == Font::Number {
            // Segoe's numbers are all equally wide, and GDI cannot ask for its others.
            let most = (0.05 * height).round() as i32;
            size.cx = 0;
            for letter in &letters {
                let mut wide = ABC::default();
                if unsafe { GetCharABCWidthsW(self.dc, *letter as u32, *letter as u32, &mut wide) } == 0 {
                    unsafe { GetTextExtentPoint32W(self.dc, letter, 1, &mut size) };
                    size.cx = letters.len() as i32 * size.cx;
                    starts.clear();
                    break;
                }
                let before = wide.abcA.min(most);
                starts.push(size.cx + before - wide.abcA);
                size.cx += before + wide.abcB as i32 + wide.abcC.min(most);
            }
        }
        Piece { letters, handle, starts, width: size.cx, up: metrics.tmAscent, down: metrics.tmDescent }
    }

    fn fine(&mut self, line: &[Run], pixels: f64) -> Mask {
        let nothing = Mask { width: 0, height: 0, data: Vec::new(), base: 0 };
        let height = pixels * FINER as f64;
        let mut pieces = Vec::new();
        for run in line {
            let handle = self.font(run.font, (height * run.size).round() as i32);
            pieces.push(self.measure(run, handle, height * run.size));
        }
        let after = |run: &Run| (run.after * height).round() as i32;
        let across: i32 = pieces.iter().zip(line).map(|(p, run)| p.width + after(run)).sum();
        // The letters stand on the edge of a pixel, or they would blur.
        let base = pieces.iter().map(|p| p.up).max().unwrap_or(0).max(0) as usize;
        let base = base.div_ceil(FINER);
        let below = pieces.iter().map(|p| p.down).max().unwrap_or(0).max(0) as usize;
        let (width, height) = ((across.max(0) as usize).div_ceil(FINER), base + below.div_ceil(FINER));
        if width == 0 || height == 0 {
            return nothing;
        }
        let Some(picture) = Picture::new(width * FINER, height * FINER) else { return nothing };
        let mut data = vec![0u8; width * height];
        unsafe {
            let old = SelectObject(self.dc, picture.bitmap);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextAlign(self.dc, TA_BASELINE);
            let (mut x, y) = (0, (base * FINER) as i32);
            for (piece, run) in pieces.iter().zip(line) {
                SelectObject(self.dc, piece.handle);
                SetTextColor(self.dc, (run.alpha * 255.0).round() as u32 * 0x01_0101);
                if piece.starts.is_empty() {
                    TextOutW(self.dc, x, y, piece.letters.as_ptr(), piece.letters.len() as i32);
                }
                for (letter, start) in piece.letters.iter().zip(&piece.starts) {
                    TextOutW(self.dc, x + start, y, letter, 1);
                }
                x += piece.width + after(run);
            }
            GdiFlush();
            SelectObject(self.dc, old);
        }
        let fine = picture.pixels();
        for (i, out) in data.iter_mut().enumerate() {
            let (x, y) = (i % width * FINER, i / width * FINER);
            let sum: u32 = (0..FINER * FINER).map(|k| fine[(y + k / FINER) * width * FINER + x + k % FINER][1] as u32).sum();
            *out = (sum / (FINER * FINER) as u32) as u8;
        }
        Mask { width, height, data, base }
    }
}

/// One piece of a line, measured in fine pixels.
struct Piece {
    letters: Vec<u16>,
    handle: HFONT,
    starts: Vec<i32>,
    width: i32,
    up: i32,
    down: i32,
}

impl Type for Fonts {
    fn draw(&mut self, line: &[Run], pixels: f64) -> Mask {
        self.fine(line, pixels)
    }

    fn forget(&mut self) {
        *self = Self::default();
    }
}

/// A 32-bit bitmap whose pixels can be reached directly, top row first.
pub struct Picture {
    pub bitmap: HBITMAP,
    bits: *mut [u8; 4],
    pub width: usize,
    pub height: usize,
}

impl Picture {
    pub fn new(width: usize, height: usize) -> Option<Self> {
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..Default::default()
            },
            ..Default::default()
        };
        let mut bits = null_mut();
        let bitmap = unsafe { CreateDIBSection(null_mut(), &info, DIB_RGB_COLORS, &mut bits, null_mut(), 0) };
        (!bitmap.is_null() && !bits.is_null()).then(|| Self { bitmap, bits: bits.cast(), width, height })
    }

    pub fn pixels(&self) -> &[[u8; 4]] {
        unsafe { std::slice::from_raw_parts(self.bits, self.width * self.height) }
    }

    pub fn pixels_mut(&mut self) -> &mut [[u8; 4]] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.width * self.height) }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.bitmap) };
    }
}
