//! Program icons as straight-alpha RGBA, read from the file the program
//! names in `DisplayIcon` (an .exe, .dll or .ico).

use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAP, BITMAPINFO, BITMAPINFOHEADER, DIB_RGB_COLORS, DeleteObject, GetDC, GetDIBits, GetObjectW, HBITMAP,
    ReleaseDC,
};
use windows::Win32::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES;
use windows::Win32::UI::Shell::{SHFILEINFOW, SHGFI_ICON, SHGFI_LARGEICON, SHGetFileInfoW};
use windows::Win32::UI::WindowsAndMessaging::{DestroyIcon, GetIconInfo, HICON, ICONINFO, PrivateExtractIconsW};
use windows::core::PCWSTR;

use crate::wide;

pub struct IconImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

/// The icon at `index` in `path`, `size` pixels square; falls back to the
/// shell's icon for the file type.
pub fn extract(path: &str, index: i32, size: i32) -> Option<IconImage> {
    if path.is_empty() || !std::path::Path::new(path).exists() {
        return None;
    }
    let lower = path.to_lowercase();
    if lower.ends_with(".png") || lower.ends_with(".jpg") || lower.ends_with(".jpeg") {
        return decode(path, size as u32);
    }
    let w = wide(path);
    if w.len() <= 260 {
        let mut name = [0u16; 260];
        name[..w.len()].copy_from_slice(&w);
        let mut icon = [HICON::default()];
        let n = unsafe { PrivateExtractIconsW(&name, index, size, size, Some(&mut icon), None, 0) };
        if n > 0 && n != u32::MAX && !icon[0].is_invalid() {
            let img = unsafe { icon_rgba(icon[0]) };
            unsafe {
                let _ = DestroyIcon(icon[0]);
            }
            if img.is_some() {
                return img;
            }
        }
    }
    let mut info = SHFILEINFOW::default();
    let ok = unsafe {
        SHGetFileInfoW(PCWSTR(w.as_ptr()), FILE_FLAGS_AND_ATTRIBUTES(0), Some(&mut info), size_of::<SHFILEINFOW>() as u32, SHGFI_ICON | SHGFI_LARGEICON)
    };
    if ok == 0 || info.hIcon.is_invalid() {
        return None;
    }
    let img = unsafe { icon_rgba(info.hIcon) };
    unsafe {
        let _ = DestroyIcon(info.hIcon);
    }
    img
}

unsafe fn icon_rgba(icon: HICON) -> Option<IconImage> {
    unsafe {
        let mut ii = ICONINFO::default();
        GetIconInfo(icon, &mut ii).ok()?;
        let img = read_bitmaps(ii.hbmColor, ii.hbmMask);
        if !ii.hbmColor.is_invalid() {
            let _ = DeleteObject(ii.hbmColor.into());
        }
        if !ii.hbmMask.is_invalid() {
            let _ = DeleteObject(ii.hbmMask.into());
        }
        img
    }
}

unsafe fn read_bitmaps(color: HBITMAP, mask: HBITMAP) -> Option<IconImage> {
    unsafe {
        if color.is_invalid() {
            return None;
        }
        let mut bm = BITMAP::default();
        if GetObjectW(color.into(), size_of::<BITMAP>() as i32, Some((&mut bm as *mut BITMAP).cast())) == 0 {
            return None;
        }
        let (w, h) = (bm.bmWidth, bm.bmHeight);
        if w <= 0 || h <= 0 || w > 256 || h > 256 {
            return None;
        }
        let header = BITMAPINFOHEADER {
            biSize: size_of::<BITMAPINFOHEADER>() as u32,
            biWidth: w,
            biHeight: -h,
            biPlanes: 1,
            biBitCount: 32,
            biCompression: BI_RGB.0,
            ..Default::default()
        };
        let hdc = GetDC(None);
        let read = |bmp: HBITMAP| -> Option<Vec<u8>> {
            let mut px = vec![0u8; (w * h * 4) as usize];
            let mut bmi = BITMAPINFO { bmiHeader: header, ..Default::default() };
            let lines = GetDIBits(hdc, bmp, 0, h as u32, Some(px.as_mut_ptr().cast()), &mut bmi, DIB_RGB_COLORS);
            (lines == h).then_some(px)
        };
        let mut px = read(color);
        if let Some(px) = px.as_mut()
            && px.chunks_exact(4).all(|p| p[3] == 0)
        {
            // An old icon without alpha: opacity comes from the AND mask.
            let m = if mask.is_invalid() { None } else { read(mask) };
            for (i, p) in px.chunks_exact_mut(4).enumerate() {
                p[3] = match &m {
                    Some(m) if m[i * 4] != 0 => 0,
                    _ => 255,
                };
            }
        }
        ReleaseDC(None, hdc);
        let mut px = px?;
        for p in px.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        Some(IconImage { width: w as u32, height: h as u32, rgba: px })
    }
}

/// A PNG or JPEG (Store app logos) decoded and scaled by Windows Imaging
/// Component to `size` pixels square, as straight RGBA.
pub fn decode(path: &str, size: u32) -> Option<IconImage> {
    use windows::Win32::Foundation::GENERIC_READ;
    use windows::Win32::Graphics::Imaging::{
        CLSID_WICImagingFactory, GUID_WICPixelFormat32bppBGRA, IWICImagingFactory, WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant,
        WICBitmapPaletteTypeCustom, WICDecodeMetadataCacheOnDemand,
    };
    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER).ok()?;
        let w = wide(path);
        let decoder = factory.CreateDecoderFromFilename(PCWSTR(w.as_ptr()), None, GENERIC_READ, WICDecodeMetadataCacheOnDemand).ok()?;
        let frame = decoder.GetFrame(0).ok()?;
        // Scale first, then ask for plain BGRA (the layout every WIC codec
        // converts to) and swap to RGBA here: a scaler may hand back its own
        // layout whatever the converter before it produced.
        let scaler = factory.CreateBitmapScaler().ok()?;
        scaler.Initialize(&frame, size, size, WICBitmapInterpolationModeFant).ok()?;
        let conv = factory.CreateFormatConverter().ok()?;
        conv.Initialize(&scaler, &GUID_WICPixelFormat32bppBGRA, WICBitmapDitherTypeNone, None, 0.0, WICBitmapPaletteTypeCustom).ok()?;
        let mut rgba = vec![0u8; (size * size * 4) as usize];
        conv.CopyPixels(std::ptr::null(), size * 4, &mut rgba).ok()?;
        for p in rgba.chunks_exact_mut(4) {
            p.swap(0, 2);
        }
        Some(IconImage { width: size, height: size, rgba })
    }
}
