//! Scanners the way Windows offers them, through Windows Image Acquisition (WIA) 2.0.

use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicBool, Ordering::Relaxed};
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use windows::Win32::Devices::ImageAcquisition::{
    ALL_PAGES, CENTERED, DUP, DUPLEX, FRONT_ONLY, IWiaDevMgr, IWiaDevMgr2, IWiaItem2, IWiaPropertyStorage,
    IWiaTransfer, IWiaTransferCallback, IWiaTransferCallback_Impl, WIA_CATEGORY_FEEDER, WIA_CATEGORY_FLATBED,
    WIA_DATA_COLOR, WIA_DATA_GRAYSCALE, WIA_DATA_THRESHOLD, WIA_DEVINFO_ENUM_LOCAL, WIA_DIP_DEV_ID,
    WIA_DIP_DEV_NAME, WIA_DIP_DEV_TYPE, WIA_DPS_DOCUMENT_HANDLING_CAPABILITIES, WIA_DPS_HORIZONTAL_BED_SIZE,
    WIA_ERROR_BUSY, WIA_ERROR_COVER_OPEN, WIA_ERROR_DEVICE_COMMUNICATION, WIA_ERROR_DEVICE_LOCKED,
    WIA_ERROR_INCORRECT_HARDWARE_SETTING, WIA_ERROR_LAMP_OFF, WIA_ERROR_MULTI_FEED, WIA_ERROR_OFFLINE,
    WIA_ERROR_PAPER_EMPTY, WIA_ERROR_PAPER_JAM, WIA_ERROR_PAPER_PROBLEM, WIA_ERROR_USER_INTERVENTION,
    WIA_ERROR_WARMING_UP, WIA_IPA_DATATYPE, WIA_IPA_FORMAT, WIA_IPA_TYMED, WIA_IPS_DOCUMENT_HANDLING_SELECT,
    WIA_IPS_MAX_HORIZONTAL_SIZE, WIA_IPS_MAX_VERTICAL_SIZE, WIA_IPS_PAGES, WIA_IPS_SHEET_FEEDER_REGISTRATION,
    WIA_IPS_XEXTENT, WIA_IPS_XPOS, WIA_IPS_XRES, WIA_IPS_YEXTENT, WIA_IPS_YPOS, WIA_IPS_YRES,
    WIA_LIST_VALUES, WIA_PROP_LIST, WIA_PROP_RANGE, WIA_RANGE_MAX, WIA_RANGE_MIN, WIA_S_NO_DEVICE_AVAILABLE,
    WIA_TRANSFER_MSG_END_OF_STREAM, WiaDevMgr, WiaDevMgr2, WiaImgFmt_BMP, WiaTransferParams,
};
use windows::Win32::Foundation::{E_FAIL, E_INVALIDARG, S_FALSE};
use windows::Win32::System::Com::StructuredStorage::{
    InitPropVariantFromCLSID, PROPSPEC, PROPSPEC_0, PROPVARIANT, PRSPEC_PROPID, PropVariantToInt32,
    PropVariantToInt32VectorAlloc,
};
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree,
    CoUninitialize, IStream, STREAM_SEEK_END, STREAM_SEEK_SET, TYMED_FILE,
};
use windows::Win32::UI::Shell::SHCreateMemStream;
use windows::core::{BSTR, Error, HRESULT, Interface, Result, implement};

use super::{
    Abilities, ColorMode, Deliver, MOST_DOTS_PER_INCH, PaperSource, Picture, ScanError, Scanner, Scanners,
    Settings, Tray,
};

/// What a device type says when it is a scanner.
const SCANNER_TYPE: u32 = 1;
/// The number of `WIA_DPS_VERTICAL_BED_SIZE`, right after the horizontal one.
const VERTICAL_BED_SIZE: u32 = WIA_DPS_HORIZONTAL_BED_SIZE + 1;
/// For scanners that don't say how large they are: a little more than Letter and A4.
const USUAL_BED: (u32, u32) = (8500, 11700);
/// Resolutions to offer when a scanner can do anything in between.
const USUAL_RESOLUTIONS: [u32; 7] = [75, 100, 150, 200, 300, 400, 600];
/// A network scanner that is asked too soon after its last page answers "service unavailable".
const SERVICE_UNAVAILABLE: HRESULT = HRESULT(0x8019_01F7_u32 as i32);
/// Scanners can be busy, or missing from the list of Windows, for a moment.
const TRIES: u32 = 5;
const BETWEEN_TRIES: Duration = Duration::from_millis(800);
/// No PC has more scanners than this, and no scanner more parts.
const MOST_ITEMS: usize = 100;

pub struct WindowsScanners;

impl Scanners for WindowsScanners {
    fn list(&self) -> std::result::Result<Vec<Scanner>, ScanError> {
        let _com = Com::start()?;
        Ok(scanners()?)
    }

    fn abilities(&self, scanner: &Scanner) -> std::result::Result<Abilities, ScanError> {
        let _com = Com::start()?;
        Ok(patiently(&AtomicBool::new(false), || abilities(&open(scanner)?))?)
    }

    fn scan(
        &self,
        scanner: &Scanner,
        settings: Settings,
        stop: &Arc<AtomicBool>,
        deliver: Deliver,
    ) -> std::result::Result<(), ScanError> {
        let _com = Com::start()?;
        let is_feeder = settings.source != PaperSource::Glass;
        let catch = Arc::new(Mutex::new(Catch {
            stream: None,
            dots_per_inch: settings.dots_per_inch,
            deliver,
            pages: 0,
            problem: None,
            is_feeder,
        }));
        let result = patiently(stop, || {
            // What an earlier try left behind is not a whole page.
            lock(&catch).stream = None;
            let root = open(scanner)?;
            let tray = tray(&root, is_feeder)?.ok_or(Error::from_hresult(E_INVALIDARG))?;
            let properties = Properties::of(&tray)?;
            let dots_per_inch = prepare(&Properties::of(&root)?, &properties, settings)?;
            lock(&catch).dots_per_inch = dots_per_inch;
            let callback: IWiaTransferCallback = Catcher { catch: catch.clone(), stop: stop.clone() }.into();
            // SAFETY: a plain call. The callback owns all it needs.
            let result = unsafe { tray.cast::<IWiaTransfer>()?.Download(0, &callback) };
            // Asking again would scan the first pages twice.
            let started = lock(&catch).pages > 0;
            if started { Ok(result) } else { result.map(Ok) }
        });
        let mut catch = lock(&catch);
        if !stop.load(Relaxed) && matches!(result, Ok(Ok(()))) {
            // Some drivers never say that the last page is complete.
            catch.finish_page();
        }
        if let Some(problem) = catch.problem.take() {
            return Err(problem);
        }
        match result.and_then(|result| result) {
            _ if stop.load(Relaxed) => Ok(()),
            Ok(()) if catch.pages > 0 => Ok(()),
            Ok(()) => Err(if is_feeder { ScanError::NoPaper } else { ScanError::NoPage }),
            // This is how a feeder says that it is done.
            Err(error) if is_feeder && catch.pages > 0 && error.code() == WIA_ERROR_PAPER_EMPTY => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

impl From<Error> for ScanError {
    fn from(error: Error) -> Self {
        match error.code() {
            WIA_ERROR_OFFLINE | WIA_ERROR_DEVICE_COMMUNICATION | WIA_S_NO_DEVICE_AVAILABLE => Self::Offline,
            code if is_busy(code) => Self::Busy,
            WIA_ERROR_PAPER_EMPTY => Self::NoPaper,
            WIA_ERROR_PAPER_JAM | WIA_ERROR_PAPER_PROBLEM => Self::PaperJam,
            WIA_ERROR_MULTI_FEED => Self::SeveralSheets,
            WIA_ERROR_COVER_OPEN => Self::CoverOpen,
            WIA_ERROR_USER_INTERVENTION | WIA_ERROR_LAMP_OFF => Self::NeedsAttention,
            WIA_ERROR_INCORRECT_HARDWARE_SETTING | E_INVALIDARG => Self::NotPossible,
            code => {
                let message = error.message();
                let code = format!("0x{:08X}", code.0);
                Self::Other(if message.is_empty() { code } else { format!("{message} ({code})") })
            }
        }
    }
}

fn is_busy(code: HRESULT) -> bool {
    [WIA_ERROR_BUSY, WIA_ERROR_WARMING_UP, WIA_ERROR_DEVICE_LOCKED, SERVICE_UNAVAILABLE].contains(&code)
}

/// Tries again for a while when the scanner is busy or not there yet.
fn patiently<T>(stop: &AtomicBool, mut attempt: impl FnMut() -> Result<T>) -> Result<T> {
    let may_pass = |error: &Error| is_busy(error.code()) || error.code() == WIA_S_NO_DEVICE_AVAILABLE;
    for _ in 1..TRIES {
        match attempt() {
            Err(error) if may_pass(&error) && !stop.load(Relaxed) => {
                thread::sleep(BETWEEN_TRIES);
                if stop.load(Relaxed) {
                    return Err(error);
                }
            }
            result => return result,
        }
    }
    attempt()
}

/// Lets this thread talk to Windows' scanner service for as long as it exists.
struct Com;

impl Com {
    fn start() -> Result<Self> {
        // SAFETY: undone in `drop`, on the same thread, because nothing passes this on.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).ok()? };
        Ok(Self)
    }
}

impl Drop for Com {
    fn drop(&mut self) {
        // SAFETY: only exists after `CoInitializeEx` worked.
        unsafe { CoUninitialize() };
    }
}

fn manager() -> Result<IWiaDevMgr2> {
    // SAFETY: a plain call.
    unsafe { CoCreateInstance(&WiaDevMgr2, None, CLSCTX_LOCAL_SERVER) }
}

fn scanners() -> Result<Vec<Scanner>> {
    // The newer manager leaves out network scanners that don't answer. With this one they are listed, and the
    // user gets to know what is wrong.
    // SAFETY: a plain call.
    let manager: IWiaDevMgr = unsafe { CoCreateInstance(&WiaDevMgr, None, CLSCTX_LOCAL_SERVER)? };
    // Only those that are connected.
    // SAFETY: a plain call.
    let devices = unsafe { manager.EnumDeviceInfo(WIA_DEVINFO_ENUM_LOCAL as i32)? };
    let mut found = Vec::new();
    for _ in 0..MOST_ITEMS {
        let (mut device, mut count) = (None, 0);
        // SAFETY: there is room for the one item that is asked for.
        unsafe { devices.Next(1, &mut device, &mut count)? };
        let Some(device) = device.map(Properties) else {
            break;
        };
        // Cameras are listed too.
        let is_scanner = device.number(WIA_DIP_DEV_TYPE).is_some_and(is_scanner_type);
        if let (true, Some(id), Some(name)) =
            (is_scanner, device.text(WIA_DIP_DEV_ID), device.text(WIA_DIP_DEV_NAME))
        {
            found.push(Scanner { id, name });
        }
    }
    Ok(found)
}

/// The type should be in the upper half, but Windows' own driver for network scanners puts it in the lower.
fn is_scanner_type(kind: i32) -> bool {
    let kind = kind.cast_unsigned();
    kind >> 16 == SCANNER_TYPE || kind & 0xFFFF == SCANNER_TYPE
}

fn open(scanner: &Scanner) -> Result<IWiaItem2> {
    // SAFETY: a plain call.
    unsafe { manager()?.CreateDevice(0, &BSTR::from(&scanner.id)) }
}

/// The feeder, or else the glass. If nothing says that it is the glass, the first part that is not a feeder
/// counts as it.
fn tray(root: &IWiaItem2, feeder: bool) -> Result<Option<IWiaItem2>> {
    // SAFETY: a plain call.
    let items = unsafe { root.EnumChildItems(None)? };
    let mut maybe_glass = None;
    for _ in 0..MOST_ITEMS {
        let (mut item, mut count) = (None, 0);
        // SAFETY: there is room for the one item that is asked for.
        unsafe { items.Next(1, &mut item, &mut count)? };
        let Some(item) = item else {
            break;
        };
        // SAFETY: a plain call.
        let kind = unsafe { item.GetItemCategory() }.ok();
        if kind == Some(if feeder { WIA_CATEGORY_FEEDER } else { WIA_CATEGORY_FLATBED }) {
            return Ok(Some(item));
        }
        if !feeder && kind != Some(WIA_CATEGORY_FEEDER) {
            maybe_glass.get_or_insert(item);
        }
    }
    Ok(maybe_glass)
}

fn abilities(root: &IWiaItem2) -> Result<Abilities> {
    let device = Properties::of(root)?;
    let mut trays = Vec::new();
    if let Some(glass) = tray(root, false)? {
        trays.push(describe(&device, &Properties::of(&glass)?, PaperSource::Glass));
    }
    if let Some(feeder) = tray(root, true)? {
        let one_side = describe(&device, &Properties::of(&feeder)?, PaperSource::Feeder);
        let handling = device.number(WIA_DPS_DOCUMENT_HANDLING_CAPABILITIES).unwrap_or(0);
        let both_sides = (handling.cast_unsigned() & DUP != 0)
            .then(|| Tray { source: PaperSource::FeederBothSides, ..one_side.clone() });
        trays.push(one_side);
        trays.extend(both_sides);
    }
    if trays.is_empty() { Err(Error::from_hresult(E_INVALIDARG)) } else { Ok(Abilities { trays }) }
}

fn describe(device: &Properties, tray: &Properties, source: PaperSource) -> Tray {
    let colors = match tray.allowed(WIA_IPA_DATATYPE) {
        Allowed::These(kinds) => {
            let modes = [ColorMode::Color, ColorMode::Gray, ColorMode::BlackAndWhite];
            modes.into_iter().filter(|mode| kinds.contains(&data_type(*mode))).collect()
        }
        Allowed::Between(..) | Allowed::Unknown => Vec::new(),
    };
    let resolutions = match tray.allowed(WIA_IPS_XRES) {
        Allowed::These(dots) => {
            let mut dots: Vec<u32> = dots.into_iter().filter_map(|dots| dots.try_into().ok()).collect();
            dots.retain(|dots| (1..=MOST_DOTS_PER_INCH).contains(dots));
            dots.sort_unstable();
            dots
        }
        Allowed::Between(least, most) => {
            let possible = |dots: &u32| (least..=most).contains(&dots.cast_signed());
            USUAL_RESOLUTIONS.into_iter().filter(possible).collect()
        }
        Allowed::Unknown => Vec::new(),
    };
    let current = tray.number(WIA_IPS_XRES).and_then(|dots| dots.try_into().ok()).unwrap_or(300);
    Tray {
        source,
        // Pages are converted when they arrive, so any mode works even if the scanner knows just one.
        colors: if colors.is_empty() {
            vec![ColorMode::Color, ColorMode::Gray, ColorMode::BlackAndWhite]
        } else {
            colors
        },
        resolutions: if resolutions.is_empty() { vec![current] } else { resolutions },
        largest: largest(device, tray),
    }
}

/// The largest paper, in thousandths of an inch.
fn largest(device: &Properties, tray: &Properties) -> (u32, u32) {
    let size = |properties: &Properties, width, height| {
        let side =
            |id| properties.number(id).and_then(|side| u32::try_from(side).ok()).filter(|side| *side > 0);
        side(width).zip(side(height))
    };
    size(tray, WIA_IPS_MAX_HORIZONTAL_SIZE, WIA_IPS_MAX_VERTICAL_SIZE)
        .or_else(|| size(device, WIA_DPS_HORIZONTAL_BED_SIZE, VERTICAL_BED_SIZE))
        .unwrap_or(USUAL_BED)
}

fn data_type(mode: ColorMode) -> i32 {
    let kind = match mode {
        ColorMode::Color => WIA_DATA_COLOR,
        ColorMode::Gray => WIA_DATA_GRAYSCALE,
        ColorMode::BlackAndWhite => WIA_DATA_THRESHOLD,
    };
    kind.cast_signed()
}

/// Tells the scanner how to scan. Returns the dots per inch it will really use.
///
/// Drivers refuse to change what they can't, so only what would give a wrong result counts as an error.
fn prepare(device: &Properties, tray: &Properties, settings: Settings) -> Result<u32> {
    if settings.source != PaperSource::Glass {
        let both_sides = settings.source == PaperSource::FeederBothSides;
        let select = if both_sides { DUPLEX } else { FRONT_ONLY };
        let selected = tray.set(WIA_IPS_DOCUMENT_HANDLING_SELECT, select.cast_signed());
        if both_sides {
            selected?;
        }
        let _ = tray.set(WIA_IPS_PAGES, ALL_PAGES.cast_signed());
    }
    let _ = tray.set(WIA_IPA_TYMED, TYMED_FILE.0);
    tray.use_bmp()?;
    let _ = tray.set(WIA_IPA_DATATYPE, data_type(settings.color));

    // The area is measured in dots, so the resolution goes first.
    let wanted = settings.dots_per_inch.cast_signed();
    let _ = tray.set(WIA_IPS_XRES, wanted);
    let _ = tray.set(WIA_IPS_YRES, wanted);
    let (across, down) = (tray.number(WIA_IPS_XRES), tray.number(WIA_IPS_YRES));
    if across != down {
        // The page would come out stretched.
        return Err(Error::from_hresult(E_INVALIDARG));
    }
    let used = across.and_then(|dots| u32::try_from(dots).ok()).filter(|dots| *dots > 0);
    let used = used.unwrap_or(settings.dots_per_inch);

    let largest = largest(device, tray);
    let size = settings.size.within(largest);
    let dots = |thousandths: u32| (u64::from(thousandths) * u64::from(used) / 1000) as i32;
    let is_centered = settings.source != PaperSource::Glass
        && tray.number(WIA_IPS_SHEET_FEEDER_REGISTRATION) == Some(CENTERED.cast_signed());
    let left = if is_centered { dots((largest.0 - size.0) / 2) } else { 0 };
    for (id, value) in [
        // From the corner, any size is possible.
        (WIA_IPS_XPOS, 0),
        (WIA_IPS_YPOS, 0),
        (WIA_IPS_XEXTENT, dots(size.0)),
        (WIA_IPS_YEXTENT, dots(size.1)),
        (WIA_IPS_XPOS, left),
    ] {
        let value = match tray.allowed(id) {
            Allowed::Between(least, most) if least <= most => value.clamp(least, most),
            _ => value,
        };
        // If this fails the page is larger than asked for, which loses nothing.
        let _ = tray.set(id, value);
    }
    Ok(used)
}

enum Allowed {
    These(Vec<i32>),
    /// The least and the most.
    Between(i32, i32),
    Unknown,
}

/// What a scanner, or a part of one, says about itself.
struct Properties(IWiaPropertyStorage);

impl Properties {
    fn of(item: &IWiaItem2) -> Result<Self> {
        item.cast().map(Self)
    }

    fn read(&self, id: u32) -> Option<PROPVARIANT> {
        let mut value = PROPVARIANT::default();
        // SAFETY: one name goes in and there is room for its one value.
        unsafe { self.0.ReadMultiple(1, &named(id), &mut value).ok()? };
        (!value.is_empty()).then_some(value)
    }

    fn number(&self, id: u32) -> Option<i32> {
        let value = self.read(id)?;
        // SAFETY: the value is complete.
        unsafe { PropVariantToInt32(&value) }.ok()
    }

    fn text(&self, id: u32) -> Option<String> {
        self.read(id).map(|value| value.to_string()).filter(|text| !text.is_empty())
    }

    fn set(&self, id: u32, value: i32) -> Result<()> {
        self.write(id, &value.into())
    }

    /// Every scanner can send this, and nothing is lost in it.
    fn use_bmp(&self) -> Result<()> {
        // SAFETY: the format is a constant.
        let format = unsafe { InitPropVariantFromCLSID(&WiaImgFmt_BMP)? };
        self.write(WIA_IPA_FORMAT, &format)
    }

    fn write(&self, id: u32, value: &PROPVARIANT) -> Result<()> {
        // SAFETY: one name goes in, with its one value.
        unsafe { self.0.WriteMultiple(1, &named(id), value, 2) }
    }

    fn allowed(&self, id: u32) -> Allowed {
        let (mut flags, mut value) = (0, PROPVARIANT::default());
        // SAFETY: one name goes in and there is room for its flags and its one value.
        let result = unsafe { self.0.GetPropertyAttributes(1, &named(id), &mut flags, &mut value) };
        let numbers = if result.is_ok() { numbers(&value) } else { Vec::new() };
        let at = |place: u32| numbers.get(place as usize).copied();
        if flags & WIA_PROP_LIST != 0 {
            return Allowed::These(numbers.into_iter().skip(WIA_LIST_VALUES as usize).collect());
        }
        match (at(WIA_RANGE_MIN), at(WIA_RANGE_MAX)) {
            (Some(least), Some(most)) if flags & WIA_PROP_RANGE != 0 => Allowed::Between(least, most),
            _ => Allowed::Unknown,
        }
    }
}

fn named(id: u32) -> PROPSPEC {
    PROPSPEC { ulKind: PRSPEC_PROPID, Anonymous: PROPSPEC_0 { propid: id } }
}

fn numbers(value: &PROPVARIANT) -> Vec<i32> {
    let (mut first, mut count) = (std::ptr::null_mut(), 0);
    // SAFETY: Windows gives `count` numbers that are ours to free, and they are copied before that.
    unsafe {
        if PropVariantToInt32VectorAlloc(value, &mut first, &mut count).is_err() || first.is_null() {
            return Vec::new();
        }
        let numbers = std::slice::from_raw_parts(first, count as usize).to_vec();
        CoTaskMemFree(Some(first.cast_const().cast()));
        numbers
    }
}

/// What has come in so far.
struct Catch {
    /// The page the scanner is writing.
    stream: Option<Stream>,
    dots_per_inch: u32,
    deliver: Deliver,
    pages: usize,
    /// Why pages could not be taken in.
    problem: Option<ScanError>,
    is_feeder: bool,
}

struct Stream(IStream);

// SAFETY: streams in memory can be used from any thread, and every thread that gets here is in the same
// apartment, because `Com` only starts the multithreaded one.
unsafe impl Send for Stream {}

impl Catch {
    fn finish_page(&mut self) {
        let Some(stream) = self.stream.take() else {
            return;
        };
        let bmp = match contents(&stream.0) {
            // Feeders ask for a stream before they notice that there is no more paper.
            Ok(bmp) if bmp.is_empty() => return,
            Ok(bmp) => bmp,
            Err(error) => return self.problem = Some(error.into()),
        };
        let picture = Picture { bmp, dots_per_inch: self.dots_per_inch };
        // A panic must not reach the scanner service.
        match catch_unwind(AssertUnwindSafe(|| (self.deliver)(picture))) {
            Ok(Ok(())) => self.pages += 1,
            Ok(Err(problem)) => self.problem = Some(problem),
            Err(_) => self.problem = Some(ScanError::Unreadable),
        }
    }

    /// Where the scanner can write its next page.
    fn next_stream(&mut self) -> Result<IStream> {
        // SAFETY: a plain call.
        let stream = unsafe { SHCreateMemStream(None) }.ok_or(Error::from_hresult(E_FAIL))?;
        self.stream = Some(Stream(stream.clone()));
        Ok(stream)
    }
}

fn contents(stream: &IStream) -> Result<Vec<u8>> {
    let mut length = 0;
    // SAFETY: `length` outlives the call.
    unsafe {
        stream.Seek(0, STREAM_SEEK_END, Some(&mut length))?;
        stream.Seek(0, STREAM_SEEK_SET, None)?;
    }
    let mut data = vec![0; usize::try_from(length).map_err(|_| Error::from_hresult(E_FAIL))?];
    let mut filled = 0;
    while filled < data.len() {
        let rest = &mut data[filled..];
        let room = u32::try_from(rest.len()).unwrap_or(u32::MAX);
        let mut read = 0;
        // SAFETY: `rest` has at least that much room.
        unsafe { stream.Read(rest.as_mut_ptr().cast(), room, Some(&mut read)).ok()? };
        if read == 0 {
            return Err(Error::from_hresult(E_FAIL));
        }
        filled += read as usize;
    }
    Ok(data)
}

/// Windows calls this while it scans, on threads of its own.
#[implement(IWiaTransferCallback)]
struct Catcher {
    catch: Arc<Mutex<Catch>>,
    stop: Arc<AtomicBool>,
}

impl Catcher {
    /// Whether to go on with the scan, either halfway through a page or after one.
    ///
    /// A sheet in the feeder can't be scanned again without putting it back, so that page is still finished.
    fn go_on(&self, catch: &mut Catch, is_between_pages: bool) -> Result<()> {
        let is_stopped = self.stop.load(Relaxed) && (is_between_pages || !catch.is_feeder);
        if !is_stopped && catch.problem.is_none() {
            return Ok(());
        }
        // Some scanners still call this page complete after they are told to stop.
        catch.stream = None;
        // This answer ends the scan in an orderly way. After an error, some scanners stay busy.
        Err(Error::from_hresult(S_FALSE))
    }
}

impl IWiaTransferCallback_Impl for Catcher_Impl {
    fn TransferCallback(&self, _: i32, message: *const WiaTransferParams) -> Result<()> {
        let mut catch = lock(&self.catch);
        // SAFETY: Windows gives a message that is there until this returns, or none.
        let message = unsafe { message.as_ref() }.map(|message| message.lMessage.cast_unsigned());
        let is_complete = message == Some(WIA_TRANSFER_MSG_END_OF_STREAM);
        if is_complete {
            catch.finish_page();
        }
        self.go_on(&mut catch, is_complete)
    }

    fn GetNextStream(&self, _: i32, _: &BSTR, _: &BSTR) -> Result<IStream> {
        let mut catch = lock(&self.catch);
        // Some drivers never say that a page is complete.
        catch.finish_page();
        self.go_on(&mut catch, true)?;
        catch.next_stream()
    }
}

fn lock(catch: &Mutex<Catch>) -> MutexGuard<'_, Catch> {
    catch.lock().unwrap_or_else(PoisonError::into_inner)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write(stream: &IStream, data: &[u8]) {
        // SAFETY: the data is there until the call returns.
        unsafe { stream.Write(data.as_ptr().cast(), data.len() as u32, None).ok().unwrap() };
    }

    fn catch_into(pages: &Arc<Mutex<Vec<Vec<u8>>>>) -> Catch {
        let pages = pages.clone();
        let deliver: Deliver = Box::new(move |picture| {
            pages.lock().unwrap().push(picture.bmp);
            Ok(())
        });
        Catch { stream: None, dots_per_inch: 300, deliver, pages: 0, problem: None, is_feeder: true }
    }

    #[test]
    fn every_page_that_was_written_is_delivered_once() {
        let pages = Arc::default();
        let catch = Arc::new(Mutex::new(catch_into(&pages)));
        let callback: IWiaTransferCallback =
            Catcher { catch: catch.clone(), stop: Arc::new(AtomicBool::new(false)) }.into();
        let complete = WiaTransferParams {
            lMessage: WIA_TRANSFER_MSG_END_OF_STREAM.cast_signed(),
            ..Default::default()
        };
        let name = BSTR::new();

        // SAFETY: plain calls, with a message that outlives them.
        unsafe {
            write(&callback.GetNextStream(0, &name, &name).unwrap(), b"one");
            callback.TransferCallback(0, &complete).unwrap();
            // Some drivers never say that this one is complete.
            write(&callback.GetNextStream(0, &name, &name).unwrap(), b"two");
            // The feeder asks for another stream, and only then notices that it is empty.
            callback.GetNextStream(0, &name, &name).unwrap();
            callback.TransferCallback(0, &complete).unwrap();
        }

        assert_eq!(*pages.lock().unwrap(), [b"one", b"two"]);
        assert_eq!(lock(&catch).pages, 2);
        assert!(lock(&catch).problem.is_none());
    }

    #[test]
    fn a_panic_becomes_a_problem() {
        let mut catch = catch_into(&Arc::default());
        catch.deliver = Box::new(|_| panic!("on purpose"));

        write(&catch.next_stream().unwrap(), b"one");
        catch.finish_page();

        assert!(matches!(catch.problem, Some(ScanError::Unreadable)));
        assert_eq!(catch.pages, 0);
    }

    /// Stops a scan halfway through its first page, after which the scanner calls that page complete.
    fn stop_halfway(is_feeder: bool) -> Vec<Vec<u8>> {
        let pages = Arc::default();
        let catch = Arc::new(Mutex::new(Catch { is_feeder, ..catch_into(&pages) }));
        let stop = Arc::new(AtomicBool::new(false));
        let callback: IWiaTransferCallback = Catcher { catch, stop: stop.clone() }.into();
        let complete = WiaTransferParams {
            lMessage: WIA_TRANSFER_MSG_END_OF_STREAM.cast_signed(),
            ..Default::default()
        };
        let name = BSTR::new();
        // SAFETY: plain calls, with a message that outlives them.
        unsafe {
            let stream = callback.GetNextStream(0, &name, &name).unwrap();
            write(&stream, b"half");
            stop.store(true, Relaxed);
            let _ = callback.TransferCallback(0, &WiaTransferParams::default());
            write(&stream, b" whole");
            let _ = callback.TransferCallback(0, &complete);
            assert!(callback.GetNextStream(0, &name, &name).is_err(), "there is no next page");
        }
        std::mem::take(&mut *pages.lock().unwrap())
    }

    #[test]
    fn stopping_lets_the_feeder_finish_its_page() {
        assert_eq!(stop_halfway(true), [b"half whole"]);
    }

    #[test]
    fn stopping_on_the_glass_leaves_no_half_page() {
        assert!(stop_halfway(false).is_empty());
    }

    #[test]
    fn nothing_is_tried_again_after_stopping() {
        let (stop, mut attempts) = (AtomicBool::new(false), 0);

        let result: Result<()> = thread::scope(|scope| {
            scope.spawn(|| {
                thread::sleep(BETWEEN_TRIES / 4);
                stop.store(true, Relaxed);
            });
            patiently(&stop, || {
                attempts += 1;
                Err(Error::from_hresult(WIA_ERROR_BUSY))
            })
        });

        assert!(result.is_err());
        assert_eq!(attempts, 1);
    }

    #[test]
    fn network_scanners_count_as_scanners() {
        assert!(is_scanner_type(0x0001_0000));
        assert!(is_scanner_type(-65535), "0xFFFF0001, from Windows' own driver");
        assert!(!is_scanner_type(0x0002_0000), "a camera");
    }

    #[test]
    fn a_busy_scanner_is_asked_again_but_a_jammed_one_is_not() {
        let mut attempts = 0;
        let busy_once = patiently(&AtomicBool::new(false), || {
            attempts += 1;
            if attempts == 1 { Err(Error::from_hresult(WIA_ERROR_BUSY)) } else { Ok(()) }
        });
        assert!(busy_once.is_ok());

        let mut attempts = 0;
        let jammed: Result<()> = patiently(&AtomicBool::new(false), || {
            attempts += 1;
            Err(Error::from_hresult(WIA_ERROR_PAPER_JAM))
        });
        assert!(matches!(ScanError::from(jammed.unwrap_err()), ScanError::PaperJam));
        assert_eq!(attempts, 1);
    }
}
