//! Text through GDI, drawn four times too large and averaged down, so strokes come out smooth instead of
//! snapped to the pixel grid. GDI is already part of every Windows program; DirectWrite would load far more.

use crate::paint::{Font, Mask, Type};
use crate::system::wide;
use std::collections::HashMap;
use std::ptr::null_mut;
use std::rc::Rc;
use windows_sys::Win32::Foundation::SIZE;
use windows_sys::Win32::Graphics::Gdi::*;

const FINER: usize = 4;

pub struct Fonts {
    dc: HDC,
    fonts: HashMap<(Font, i32), HFONT>,
    masks: HashMap<(String, Font, i32), Rc<Mask>>,
}

impl Default for Fonts {
    fn default() -> Self {
        Self { dc: unsafe { CreateCompatibleDC(null_mut()) }, fonts: HashMap::new(), masks: HashMap::new() }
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
                Font::Symbol => (&["Segoe UI Symbol"], 400),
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

    fn draw(&mut self, text: &str, font: Font, height: i32) -> Mask {
        let handle = self.font(font, height);
        let letters: Vec<u16> = text.encode_utf16().collect();
        let count = letters.len() as i32;
        unsafe {
            SelectObject(self.dc, handle);
            let mut size = SIZE::default();
            GetTextExtentPoint32W(self.dc, letters.as_ptr(), count, &mut size);
            let (width, height) = ((size.cx as usize).div_ceil(FINER), (size.cy as usize).div_ceil(FINER));
            if width == 0 || height == 0 {
                return Mask { width: 0, height: 0, data: Vec::new() };
            }
            let Some(picture) = Picture::new(width * FINER, height * FINER) else {
                return Mask { width: 0, height: 0, data: Vec::new() };
            };
            let old = SelectObject(self.dc, picture.bitmap);
            SetBkMode(self.dc, TRANSPARENT as i32);
            SetTextColor(self.dc, 0x00FF_FFFF);
            TextOutW(self.dc, 0, 0, letters.as_ptr(), count);
            GdiFlush();
            SelectObject(self.dc, old);
            let fine = picture.pixels();
            let mut data = vec![0u8; width * height];
            for (i, out) in data.iter_mut().enumerate() {
                let (x, y) = (i % width * FINER, i / width * FINER);
                let sum: u32 = (0..FINER * FINER).map(|k| fine[(y + k / FINER) * width * FINER + x + k % FINER][1] as u32).sum();
                *out = (sum / (FINER * FINER) as u32) as u8;
            }
            Mask { width, height, data }
        }
    }
}

impl Type for Fonts {
    fn mask(&mut self, text: &str, font: Font, pixels: f64) -> Rc<Mask> {
        let height = (pixels * FINER as f64).round() as i32;
        let key = (text.to_owned(), font, height);
        if let Some(mask) = self.masks.get(&key) {
            return mask.clone();
        }
        let mask = Rc::new(self.draw(text, font, height));
        self.masks.insert(key, mask.clone());
        mask
    }
}

/// A 32-bit bitmap whose pixels can be reached directly, top row first.
pub struct Picture {
    pub bitmap: HBITMAP,
    bits: *mut [u8; 4],
    count: usize,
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
        (!bitmap.is_null() && !bits.is_null()).then(|| Self { bitmap, bits: bits.cast(), count: width * height })
    }

    pub fn pixels(&self) -> &[[u8; 4]] {
        unsafe { std::slice::from_raw_parts(self.bits, self.count) }
    }

    pub fn pixels_mut(&mut self) -> &mut [[u8; 4]] {
        unsafe { std::slice::from_raw_parts_mut(self.bits, self.count) }
    }
}

impl Drop for Picture {
    fn drop(&mut self) {
        unsafe { DeleteObject(self.bitmap) };
    }
}

