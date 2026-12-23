//! The user's own picture behind the break. Windows reads the file, so every kind of picture
//! that it knows works.
use super::wide;
use crate::break_screen::blur::Image;
use std::{
    fs, io,
    path::{Path, PathBuf},
};
use windows::{
    core::{Interface, Result, PCWSTR},
    Win32::{
        Foundation::GENERIC_READ,
        Graphics::Imaging::*,
        System::Com::{StructuredStorage::*, *},
    },
};

/// The longest side that is kept, so a huge photo does not cost more than a small one.
const LONGEST: u32 = 1920;

/// The middle of the picture, in the shape of the monitor.
pub fn load(file: &str, width: u32, height: u32) -> Option<Image> {
    if file.is_empty() || width == 0 || height == 0 {
        return None;
    }
    let shrink = (LONGEST as f32 / width.max(height) as f32).min(1.0);
    let side = |v: u32| ((v as f32 * shrink) as u32).max(1);
    read(Path::new(file), side(width), side(height)).ok()
}

fn read(file: &Path, width: u32, height: u32) -> Result<Image> {
    // SAFETY: plain COM calls on this thread, and `pixels` is as large as the call is told.
    unsafe {
        let factory = factory()?;
        let source = upright(&factory, file)?;
        let (mut w, mut h) = (0, 0);
        source.GetSize(&mut w, &mut h)?;
        let (w, h) = covering((w, h), (width, height));
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&source, w, h, WICBitmapInterpolationModeFant)?;
        let colors = factory.CreateFormatConverter()?;
        colors.Initialize(
            &scaler,
            &GUID_WICPixelFormat32bppBGR,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let part = WICRect {
            X: ((w - width) / 2) as i32,
            Y: ((h - height) / 2) as i32,
            Width: width as i32,
            Height: height as i32,
        };
        let mut bytes = vec![0u8; width as usize * height as usize * 4];
        colors.CopyPixels(&part, width * 4, &mut bytes)?;
        let (pixels, _) = bytes.as_chunks::<4>();
        let pixels = pixels.iter().map(|b| u32::from_le_bytes([b[0], b[1], b[2], 0])).collect();
        Ok(Image { width, height, pixels })
    }
}

/// The smallest size of the same shape that covers `area`.
fn covering((w, h): (u32, u32), area: (u32, u32)) -> (u32, u32) {
    let grow = (area.0 as f64 / w.max(1) as f64).max(area.1 as f64 / h.max(1) as f64);
    let side = |v: u32, least: u32| ((v as f64 * grow).round() as u32).max(least);
    (side(w, area.0), side(h, area.1))
}

unsafe fn factory() -> Result<IWICImagingFactory> {
    unsafe {
        // Already done when called from a window, which does no harm.
        let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
        CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)
    }
}

/// The first picture in the file, turned the way the camera was held.
unsafe fn upright(factory: &IWICImagingFactory, file: &Path) -> Result<IWICBitmapSource> {
    unsafe {
        let name = wide(&file.to_string_lossy());
        let (name, whole) = (PCWSTR(name.as_ptr()), WICDecodeMetadataCacheOnDemand);
        let decoder = factory.CreateDecoderFromFilename(name, None, GENERIC_READ, whole)?;
        let frame = decoder.GetFrame(0)?;
        let turn = match orientation(&frame) {
            3 => WICBitmapTransformRotate180,
            6 => WICBitmapTransformRotate90,
            8 => WICBitmapTransformRotate270,
            _ => return frame.cast(),
        };
        // Turning reads the picture out of order, which is very slow without a copy in memory.
        let copy = factory.CreateBitmapFromSource(&frame, WICBitmapCacheOnLoad)?;
        let rotator = factory.CreateBitmapFlipRotator()?;
        rotator.Initialize(&copy, turn)?;
        rotator.cast()
    }
}

unsafe fn orientation(frame: &IWICBitmapFrameDecode) -> u32 {
    unsafe {
        let mut value = PROPVARIANT::default();
        let name = wide("/app1/ifd/{ushort=274}");
        let found = frame
            .GetMetadataQueryReader()
            .and_then(|r| r.GetMetadataByName(PCWSTR(name.as_ptr()), &mut value));
        found.ok().and_then(|()| u32::try_from(&value).ok()).unwrap_or(1)
    }
}

/// Keeps a smaller copy next to the settings, so breaks stay light and the original may move.
/// Call `forget_others` once the settings use it.
pub fn keep(file: &Path, settings: &Path) -> io::Result<PathBuf> {
    let folder = settings.with_file_name("picture");
    let stem = file.file_stem().unwrap_or("picture".as_ref()).to_string_lossy();
    let copy = folder.join(format!("{stem}.jpg"));
    let new = folder.join("new.tmp");
    fs::create_dir_all(&folder)?;
    // SAFETY: plain COM calls on this thread.
    let written = unsafe { shrink(file, &new) };
    if let Err(e) = written {
        let _ = fs::remove_file(&new);
        return Err(io::Error::other(e.message()));
    }
    fs::rename(&new, &copy)?;
    Ok(copy)
}

/// Deletes the copies of earlier pictures.
pub fn forget_others(copy: &Path) {
    let folder = copy.parent().and_then(|f| fs::read_dir(f).ok());
    for old in folder.into_iter().flatten().flatten().map(|entry| entry.path()) {
        if old != copy && old.extension().is_some_and(|e| e == "jpg") {
            let _ = fs::remove_file(old);
        }
    }
}

unsafe fn shrink(file: &Path, to: &Path) -> Result<()> {
    unsafe {
        let factory = factory()?;
        let source = upright(&factory, file)?;
        let (mut w, mut h) = (0, 0);
        source.GetSize(&mut w, &mut h)?;
        // Wide enough to fill a monitor of another shape without becoming coarse.
        let part = (LONGEST as f64 * 1.34 / w.max(h).max(1) as f64).min(1.0);
        let side = |v: u32| ((v as f64 * part).round() as u32).max(1);
        let scaler = factory.CreateBitmapScaler()?;
        scaler.Initialize(&source, side(w), side(h), WICBitmapInterpolationModeFant)?;
        let colors = factory.CreateFormatConverter()?;
        colors.Initialize(
            &scaler,
            &GUID_WICPixelFormat24bppBGR,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let name = wide(&to.to_string_lossy());
        let stream = factory.CreateStream()?;
        stream.InitializeFromFilename(
            PCWSTR(name.as_ptr()),
            windows::Win32::Foundation::GENERIC_WRITE.0,
        )?;
        let encoder = factory.CreateEncoder(&GUID_ContainerFormatJpeg, std::ptr::null())?;
        encoder.Initialize(&stream, WICBitmapEncoderNoCache)?;
        let mut frame = None;
        encoder.CreateNewFrame(&mut frame, std::ptr::null_mut())?;
        let frame = frame.ok_or_else(windows::core::Error::empty)?;
        frame.Initialize(None)?;
        frame.SetSize(side(w), side(h))?;
        let mut format = GUID_WICPixelFormat24bppBGR;
        frame.SetPixelFormat(&mut format)?;
        frame.WriteSource(&colors, std::ptr::null())?;
        frame.Commit()?;
        encoder.Commit()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings_store::tests::TempDir;

    /// A picture whose left half is red and right half blue.
    fn bmp(w: u32, h: u32) -> Vec<u8> {
        let mut out = b"BM".to_vec();
        for n in [54 + w * h * 4, 0, 54, 40, w, h.wrapping_neg(), 1 | 32 << 16, 0, 0, 0, 0, 0, 0] {
            out.extend(n.to_le_bytes());
        }
        let color = |i: u32| if i % w < w / 2 { 0xFF0000u32 } else { 0x0000FF };
        out.extend((0..w * h).flat_map(|i| color(i).to_le_bytes()));
        out
    }

    #[test]
    fn pictures_cover_without_stretching() {
        assert_eq!(covering((4000, 3000), (1920, 1080)), (1920, 1440));
        assert_eq!(covering((1000, 4000), (1920, 1080)), (1920, 7680));
        assert_eq!(covering((10, 10), (1920, 1080)), (1920, 1920));
    }

    #[test]
    fn a_picture_is_kept_smaller_and_shown_whole() {
        let dir = TempDir::new();
        dir.write("");
        let original = dir.file().with_file_name("My photo.bmp");
        fs::write(&original, bmp(3000, 1500)).unwrap();
        let first = keep(&original, &dir.file()).unwrap();
        assert_eq!(first.file_name().unwrap(), "My photo.jpg");
        let image = load(first.to_str().unwrap(), 3840, 2160).unwrap();
        assert_eq!((image.width, image.height), (1920, 1080));
        let (left, right) = (image.pixels[0], image.pixels[1919]);
        assert!(left >> 16 > 200 && left & 0xFF < 60, "{left:06x}");
        assert!(right & 0xFF > 200 && right >> 16 < 60, "{right:06x}");

        let other = dir.file().with_file_name("other.bmp");
        fs::write(&other, bmp(40, 20)).unwrap();
        let second = keep(&other, &dir.file()).unwrap();
        assert!(first.exists(), "still needed until the settings change");
        forget_others(&second);
        assert!(second.exists());
        assert!(!first.exists() && original.exists());
    }

    #[test]
    fn broken_or_missing_pictures_are_refused() {
        let dir = TempDir::new();
        dir.write("not a picture");
        let file = dir.file();
        assert!(keep(&file, &file).is_err());
        assert!(load(file.to_str().unwrap(), 800, 600).is_none());
        assert!(load("", 800, 600).is_none() && load("gone.jpg", 800, 600).is_none());
    }
}
