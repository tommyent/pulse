//! Frames of an H.264 film from Media Foundation. Its two libraries are looked up here and not linked: Windows N has
//! neither until its media pack is installed, and Pulse must start there all the same.

use crate::scenes::film::{Frame, Source, from_rgb32};
use eframe::egui::ColorImage;
use std::{ffi::c_void, os::windows::ffi::OsStrExt, path::Path, ptr};
use windows::Win32::Media::MediaFoundation::{
    IMFAttributes, IMFMediaType, IMFSample, IMFSourceReader, MF_MT_DEFAULT_STRIDE, MF_MT_FRAME_SIZE, MF_MT_MAJOR_TYPE,
    MF_MT_SUBTYPE, MF_PD_DURATION, MF_SOURCE_READER_ALL_STREAMS, MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING,
    MF_SOURCE_READER_FIRST_VIDEO_STREAM, MF_SOURCE_READER_MEDIASOURCE, MF_SOURCE_READERF_ENDOFSTREAM,
    MF_SOURCE_READERF_ERROR, MF_VERSION, MFMediaType_Video, MFSTARTUP_LITE, MFVideoFormat_RGB32,
};
use windows::Win32::System::Com::StructuredStorage::PROPVARIANT;
use windows::Win32::System::Com::{COINIT_MULTITHREADED, CoInitializeEx};
use windows::core::{GUID, HRESULT, Interface};

#[link(name = "kernel32")]
unsafe extern "system" {
    fn LoadLibraryExW(name: *const u16, file: *mut c_void, flags: u32) -> *mut c_void;
    fn GetProcAddress(module: *mut c_void, name: *const u8) -> *mut c_void;
}

const VIDEO: u32 = MF_SOURCE_READER_FIRST_VIDEO_STREAM.0 as u32;
/// Media Foundation counts in tenths of a microsecond.
const TICKS: f64 = 1e7;

/// A function of one of Windows' own libraries; both strings end in a zero.
fn find(library: &str, name: &str) -> Option<*mut c_void> {
    debug_assert!(library.ends_with('\0') && name.ends_with('\0'));
    let library: Vec<u16> = library.encode_utf16().collect();
    // LOAD_LIBRARY_SEARCH_SYSTEM32: never a file of the same name beside the app
    let module = unsafe { LoadLibraryExW(library.as_ptr(), ptr::null_mut(), 0x800) };
    if module.is_null() {
        return None;
    }
    let found = unsafe { GetProcAddress(module, name.as_ptr()) };
    (!found.is_null()).then_some(found)
}

type Startup = unsafe extern "system" fn(u32, u32) -> HRESULT;
type CreateAttributes = unsafe extern "system" fn(*mut *mut c_void, u32) -> HRESULT;
type CreateMediaType = unsafe extern "system" fn(*mut *mut c_void) -> HRESULT;
type CreateReader = unsafe extern "system" fn(*const u16, *mut c_void, *mut *mut c_void) -> HRESULT;

/// Made, used and dropped on one thread.
pub struct Reader {
    reader: IMFSourceReader,
    duration: f64,
    size: [usize; 2],
    /// Bytes from one row to the next. Not the buffer's length over the height: a buffer can end in rows of padding.
    stride: usize,
    /// The picture's last row comes first.
    upturned: bool,
}

impl Reader {
    pub fn open(path: &Path) -> Option<Self> {
        let path: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
        let (platform, readers) = ("mfplat.dll\0", "mfreadwrite.dll\0");
        // SAFETY: the types above are these functions' documented signatures; each hands out one owned reference
        unsafe {
            let startup: Startup = std::mem::transmute(find(platform, "MFStartup\0")?);
            let attributes: CreateAttributes = std::mem::transmute(find(platform, "MFCreateAttributes\0")?);
            let media_type: CreateMediaType = std::mem::transmute(find(platform, "MFCreateMediaType\0")?);
            let reader: CreateReader = std::mem::transmute(find(readers, "MFCreateSourceReaderFromURL\0")?);
            // both stay for the app's life: a film plays a few times a year
            CoInitializeEx(None, COINIT_MULTITHREADED).ok().ok()?;
            startup(MF_VERSION, MFSTARTUP_LITE).ok().ok()?;

            let mut raw = ptr::null_mut();
            attributes(&mut raw, 1).ok().ok()?;
            let options = IMFAttributes::from_raw(raw);
            options.SetUINT32(&MF_SOURCE_READER_ENABLE_VIDEO_PROCESSING, 1).ok()?;
            let mut raw = ptr::null_mut();
            reader(path.as_ptr(), options.as_raw(), &mut raw).ok().ok()?;
            let reader = IMFSourceReader::from_raw(raw);

            // no sound is ever read, so none can play
            reader.SetStreamSelection(MF_SOURCE_READER_ALL_STREAMS.0 as u32, false).ok()?;
            reader.SetStreamSelection(VIDEO, true).ok()?;
            let mut raw = ptr::null_mut();
            media_type(&mut raw).ok().ok()?;
            let wanted = IMFMediaType::from_raw(raw);
            wanted.SetGUID(&MF_MT_MAJOR_TYPE, &MFMediaType_Video).ok()?;
            wanted.SetGUID(&MF_MT_SUBTYPE, &MFVideoFormat_RGB32).ok()?;
            reader.SetCurrentMediaType(VIDEO, None, &wanted).ok()?;

            let given = reader.GetCurrentMediaType(VIDEO).ok()?;
            let size = given.GetUINT64(&MF_MT_FRAME_SIZE).ok()?;
            let stride = given.GetUINT32(&MF_MT_DEFAULT_STRIDE).map_or(0, |stride| stride as i32);
            let length =
                reader.GetPresentationAttribute(MF_SOURCE_READER_MEDIASOURCE.0 as u32, &MF_PD_DURATION).ok()?;
            let duration = u64::try_from(&length).ok()? as f64 / TICKS;
            let size = [(size >> 32) as usize, (size & 0xffff_ffff) as usize];
            let (upturned, stride) =
                (stride < 0, if stride == 0 { size[0] * 4 } else { stride.unsigned_abs() as usize });
            (size[0] > 0 && size[1] > 0).then_some(Self { reader, duration, size, stride, upturned })
        }
    }

    fn picture(&self, sample: &IMFSample) -> Option<ColorImage> {
        let [width, height] = self.size;
        unsafe {
            let buffer = sample.ConvertToContiguousBuffer().ok()?;
            let (mut data, mut length) = (ptr::null_mut(), 0);
            buffer.Lock(&mut data, None, Some(&mut length)).ok()?;
            let image = (!data.is_null())
                .then(|| {
                    let data = std::slice::from_raw_parts(data, length as usize);
                    from_rgb32(data, self.stride, width, height, self.upturned)
                })
                .flatten();
            let _ = buffer.Unlock();
            image
        }
    }
}

impl Source for Reader {
    fn duration(&self) -> f64 {
        self.duration
    }

    fn seek(&mut self, to: f64) -> bool {
        let at = PROPVARIANT::from((to * TICKS) as i64);
        unsafe { self.reader.SetCurrentPosition(&GUID::zeroed(), &at) }.is_ok()
    }

    fn next(&mut self) -> Result<Option<Frame<'_>>, ()> {
        loop {
            let (mut flags, mut at, mut sample) = (0, 0, None);
            let read =
                unsafe { self.reader.ReadSample(VIDEO, 0, None, Some(&mut flags), Some(&mut at), Some(&mut sample)) };
            if read.is_err() || flags & MF_SOURCE_READERF_ERROR.0 as u32 != 0 {
                return Err(());
            }
            if flags & MF_SOURCE_READERF_ENDOFSTREAM.0 as u32 != 0 {
                return Ok(None);
            }
            // a gap in the film has no sample
            let Some(sample) = sample else { continue };
            let blank = ColorImage::filled([1, 1], Default::default());
            return Ok(Some((at as f64 / TICKS, Box::new(move || self.picture(&sample).unwrap_or(blank)))));
        }
    }
}

/// Four quarters, red and green over blue and white, 128 by 72. The decoder works in blocks of 16 rows, so it hands over
/// 80, as it hands over 1088 for a film of 1080: on 2026-12-22 the Christmas film came out in streaks.
#[test]
fn a_film_whose_height_is_no_multiple_of_16_keeps_its_rows() {
    let path = std::env::temp_dir().join(format!("pulse-film-{}.mp4", std::process::id()));
    std::fs::write(&path, include_bytes!("film_test.mp4")).unwrap();
    let mut film = Reader::open(&path).expect("Windows decodes H.264");
    let picture = film.next().unwrap().expect("a frame").1();
    drop(film);
    let _ = std::fs::remove_file(&path);
    assert_eq!(picture.resolution(), [128, 72]);
    for (x, y, wanted) in [(20, 10, [255, 0, 0]), (108, 30, [0, 255, 0]), (20, 60, [0, 0, 255]), (108, 66, [255; 3])] {
        let pixel = picture.pixels()[y * 128 + x].to_array();
        assert!(wanted.iter().zip(pixel).all(|(w, p): (&u8, u8)| w.abs_diff(p) < 40), "{x},{y}: {pixel:?}");
    }
}
