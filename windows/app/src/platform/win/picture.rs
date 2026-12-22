use pulse_core::themes::glass::Picture;
use windows::Win32::Graphics::Imaging::{
    CLSID_WICImagingFactory, GUID_WICPixelFormat32bppPRGBA, IWICBitmapSource, IWICImagingFactory,
    WICBitmapDitherTypeNone, WICBitmapInterpolationModeFant, WICBitmapPaletteTypeCustom,
    WICDecodeMetadataCacheOnDemand,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{
    CLSCTX_INPROC_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
};
use windows::core::{Interface, Result, w};

/// Any picture Windows can read, upright and opaque, its longer side at most `max_side`. It takes a while: call it off
/// the window thread.
pub fn decode_picture(bytes: &[u8], max_side: u32) -> Option<Picture> {
    let started = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) }.is_ok();
    let picture = decode(bytes, max_side).ok().flatten();
    if started {
        unsafe { CoUninitialize() };
    }
    picture
}

fn decode(bytes: &[u8], max_side: u32) -> Result<Option<Picture>> {
    unsafe {
        let factory: IWICImagingFactory = CoCreateInstance(&CLSID_WICImagingFactory, None, CLSCTX_INPROC_SERVER)?;
        let stream = factory.CreateStream()?;
        stream.InitializeFromMemory(bytes)?;
        let decoder = factory.CreateDecoderFromStream(&stream, std::ptr::null(), WICDecodeMetadataCacheOnDemand)?;
        let frame = decoder.GetFrame(0)?;
        let mut orientation = PROPVARIANT::default();
        // A JPEG's, then any other file's. Most have none.
        let _ = frame.GetMetadataQueryReader().and_then(|reader| {
            reader
                .GetMetadataByName(w!("/app1/ifd/{ushort=274}"), &mut orientation)
                .or_else(|_| reader.GetMetadataByName(w!("/ifd/{ushort=274}"), &mut orientation))
        });
        let orientation = u16::try_from(&orientation).unwrap_or(1);
        let (mut width, mut height) = (0, 0);
        frame.GetSize(&mut width, &mut height)?;
        let mut source: IWICBitmapSource = frame.cast()?;
        let longer = width.max(height);
        if longer > max_side {
            let fit = |side: u32| ((u64::from(side) * u64::from(max_side) / u64::from(longer)) as u32).max(1);
            (width, height) = (fit(width), fit(height));
            let scaler = factory.CreateBitmapScaler()?;
            scaler.Initialize(&source, width, height, WICBitmapInterpolationModeFant)?;
            source = scaler.cast()?;
        }
        // With its alpha multiplied in, a see-through picture lies on black.
        let converter = factory.CreateFormatConverter()?;
        converter.Initialize(
            &source,
            &GUID_WICPixelFormat32bppPRGBA,
            WICBitmapDitherTypeNone,
            None,
            0.0,
            WICBitmapPaletteTypeCustom,
        )?;
        let mut rgba = vec![0; width as usize * height as usize * 4];
        converter.CopyPixels(std::ptr::null(), width * 4, &mut rgba)?;
        for pixel in rgba.as_chunks_mut::<4>().0 {
            pixel[3] = 255;
        }
        Ok(Picture::new(width as usize, height as usize, rgba).map(|p| p.upright(orientation)))
    }
}
