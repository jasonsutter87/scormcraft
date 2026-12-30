//! Recording on a Mac.

use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use block2::{DynBlock, RcBlock};
use dispatch2::DispatchQueue;
use image::{codecs::png::PngEncoder, ExtendedColorType, ImageEncoder};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, ProtocolObject};
use objc2::{define_class, msg_send, AnyThread, DefinedClass};
use objc2_core_foundation::{CFRetained, CGPoint, CGRect, CGSize};
use objc2_core_graphics::{
    CGDisplayBounds, CGEvent, CGEventSource, CGEventSourceStateID, CGEventType, CGPreflightScreenCaptureAccess, CGRequestScreenCaptureAccess, CGWindowListCopyWindowInfo, CGWindowListOption,
};
use objc2_core_media::{CMSampleBuffer, CMTime};
use objc2_core_video::{
    kCVPixelFormatType_32BGRA, CVPixelBuffer, CVPixelBufferGetBaseAddress, CVPixelBufferGetBytesPerRow, CVPixelBufferGetHeight, CVPixelBufferGetWidth, CVPixelBufferLockBaseAddress,
    CVPixelBufferLockFlags, CVPixelBufferUnlockBaseAddress,
};
use objc2_foundation::{NSArray, NSDictionary, NSError, NSNumber, NSObject, NSObjectProtocol, NSString};
use objc2_screen_capture_kit::{
    SCContentFilter, SCFrameStatus, SCShareableContent, SCStream, SCStreamConfiguration, SCStreamDelegate, SCStreamFrameInfoStatus, SCStreamOutput, SCStreamOutputType, SCWindow,
};

use crate::{Click, Shot, Source, Target, MAX_CLICKS};

const ANSWER_LIMIT: Duration = Duration::from_secs(20);
/// Longest side of a picture, in pixels.
const LONGEST: f64 = 1920.0;
const PER_SECOND: i32 = 15;
const LOOK_EVERY: Duration = Duration::from_millis(10);
/// A picture this new may already show what the click did.
const TOO_NEW: Duration = Duration::from_millis(25);
/// A second click this soon, and this near in points, makes a double click.
const DOUBLE: Duration = Duration::from_millis(500);
const NEAR: f64 = 6.0;
/// How soon after a click in the Dock a program is in front.
const BACK: Duration = Duration::from_millis(900);
/// Ordinary windows. Menus, panels and the Dock are in other layers.
const APP_LAYER: isize = 0;
const SMALLEST_WINDOW: f64 = 80.0;

pub fn allowed() -> bool {
    CGPreflightScreenCaptureAccess()
}

pub fn ask() -> bool {
    CGRequestScreenCaptureAccess()
}

/// An Apple object that may be used from any thread, or by one at a time.
struct Shared<T>(T);
// Safety: only made of ScreenCaptureKit's objects and pixel buffers, which
// Apple lets any thread use, and of which this file changes none.
unsafe impl<T> Send for Shared<T> {}
unsafe impl<T> Sync for Shared<T> {}

struct Frame {
    at: Instant,
    picture: Shared<CFRetained<CVPixelBuffer>>,
}

/// The two newest pictures, the newest last.
#[derive(Default)]
struct Frames(Mutex<[Option<Frame>; 2]>);

impl Frames {
    fn add(&self, picture: CFRetained<CVPixelBuffer>) {
        let mut held = self.0.lock().unwrap();
        held[0] = held[1].take();
        held[1] = Some(Frame { at: Instant::now(), picture: Shared(picture) });
    }

    /// The newest from before `at`, else the oldest there is.
    fn before(&self, at: Instant) -> Option<Shared<CFRetained<CVPixelBuffer>>> {
        let held = self.0.lock().unwrap();
        let one = held.iter().rev().flatten().find(|f| f.at <= at).or(held.iter().flatten().next())?;
        Some(Shared(one.picture.0.clone()))
    }
}

struct State {
    frames: Arc<Frames>,
    ended: Arc<AtomicBool>,
}

define_class!(
    #[unsafe(super(NSObject))]
    #[name = "SCORMCraftCapture"]
    #[ivars = State]
    struct Receiver;

    unsafe impl NSObjectProtocol for Receiver {}
    unsafe impl SCStreamOutput for Receiver {
        #[unsafe(method(stream:didOutputSampleBuffer:ofType:))]
        fn output(&self, _stream: &SCStream, sample: &CMSampleBuffer, _kind: SCStreamOutputType) {
            if is_whole(sample) {
                if let Some(picture) = unsafe { sample.image_buffer() } {
                    self.ivars().frames.add(picture);
                }
            }
        }
    }
    unsafe impl SCStreamDelegate for Receiver {
        #[unsafe(method(stream:didStopWithError:))]
        fn stopped(&self, _stream: &SCStream, _error: &NSError) {
            self.ivars().ended.store(true, Ordering::Relaxed);
        }
    }
);

/// Not one that says "nothing changed".
fn is_whole(sample: &CMSampleBuffer) -> bool {
    let Some(info) = (unsafe { sample.sample_attachments_array(false) }) else { return false };
    // Safety: a CFArray of CFDictionary is the same thing as an NSArray of NSDictionary.
    let info = unsafe { &*(&*info as *const _ as *const NSArray<NSDictionary<NSString, AnyObject>>) };
    info.firstObject()
        .and_then(|i| i.objectForKey(unsafe { SCStreamFrameInfoStatus }))
        .and_then(|s| s.downcast::<NSNumber>().ok())
        .is_some_and(|s| s.integerValue() == SCFrameStatus::Complete.0)
}

/// Start something that answers later, and wait for the answer.
fn wait<T>(begin: impl FnOnce(Sender<T>)) -> Result<T, String> {
    let (send, receive) = mpsc::channel();
    begin(send);
    receive.recv_timeout(ANSWER_LIMIT).map_err(|_| "macOS didn't answer in time.".into())
}

fn wait_done(begin: impl FnOnce(&DynBlock<dyn Fn(*mut NSError)>)) -> Result<(), String> {
    wait(|send| {
        begin(&RcBlock::new(move |error: *mut NSError| {
            let _ = send.send(said(error));
        }))
    })?
}

fn said(error: *mut NSError) -> Result<(), String> {
    // Safety: macOS gives a valid error or none.
    match unsafe { error.as_ref() } {
        Some(e) => Err(e.localizedDescription().to_string()),
        None => Ok(()),
    }
}

fn content() -> Result<Retained<SCShareableContent>, String> {
    if !allowed() {
        return Err("SCORMCraft may not record the screen yet.".into());
    }
    let got = wait(|send| {
        let found = RcBlock::new(move |content: *mut SCShareableContent, error: *mut NSError| {
            // Safety: macOS gives a valid object, which is kept, or none.
            let content = said(error).and_then(|_| unsafe { Retained::retain(content) }.ok_or_else(|| "macOS has nothing to record.".into()));
            let _ = send.send(content.map(Shared));
        });
        unsafe { SCShareableContent::getShareableContentExcludingDesktopWindows_onScreenWindowsOnly_completionHandler(true, true, &found) }
    })?;
    got.map(|c| c.0)
}

fn is_ours(w: &SCWindow) -> bool {
    unsafe { w.owningApplication() }.is_some_and(|a| unsafe { a.processID() } as u32 == std::process::id())
}

pub fn sources() -> Result<Vec<Source>, String> {
    let c = content()?;
    let mut out: Vec<Source> = unsafe { c.displays() }.iter().map(|d| Source { target: Target::Screen(unsafe { d.displayID() }), program: String::new(), title: String::new() }).collect();
    for w in unsafe { c.windows() }.iter() {
        let (size, layer) = unsafe { (w.frame().size, w.windowLayer()) };
        if layer != APP_LAYER || size.width.min(size.height) < SMALLEST_WINDOW || is_ours(&w) {
            continue;
        }
        let Some(program) = (unsafe { w.owningApplication() }).map(|a| unsafe { a.applicationName() }.to_string()).filter(|n| !n.is_empty()) else { continue };
        let title = unsafe { w.title() }.map(|t| t.to_string()).unwrap_or_default();
        out.push(Source { target: Target::Window(unsafe { w.windowID() }), program, title });
    }
    Ok(out)
}

/// Where a window is now, in points from the top left of the main screen.
/// `None` once it is closed.
fn window_bounds(id: u32) -> Option<CGRect> {
    let found = CGWindowListCopyWindowInfo(CGWindowListOption::OptionIncludingWindow, id)?;
    // Safety: a CFArray of CFDictionary is the same thing as an NSArray of NSDictionary.
    let found = unsafe { &*(&*found as *const _ as *const NSArray<NSDictionary<NSString, AnyObject>>) };
    let bounds = found.firstObject()?.objectForKey(&NSString::from_str("kCGWindowBounds"))?.downcast::<NSDictionary>().ok()?;
    // Safety: macOS documents this one as names and numbers.
    let bounds = unsafe { &*(&*bounds as *const NSDictionary as *const NSDictionary<NSString, AnyObject>) };
    let side = |name: &str| Some(bounds.objectForKey(&NSString::from_str(name))?.downcast::<NSNumber>().ok()?.doubleValue());
    Some(CGRect::new(CGPoint::new(side("X")?, side("Y")?), CGSize::new(side("Width")?, side("Height")?)))
}

fn bounds(target: Target) -> Option<CGRect> {
    match target {
        Target::Screen(id) => Some(CGDisplayBounds(id)),
        Target::Window(id) => window_bounds(id),
    }
}

/// Left and right clicks so far. A count can't miss a quick tap, as asking
/// whether a button is down would.
fn counts() -> [u32; 2] {
    [CGEventType::LeftMouseDown, CGEventType::RightMouseDown].map(|kind| CGEventSource::counter_for_event_type(CGEventSourceStateID::CombinedSessionState, kind))
}

/// `at` in shares of `area`, if it is in it.
fn place(area: CGRect, at: CGPoint) -> Option<(f64, f64)> {
    let (x, y) = ((at.x - area.origin.x) / area.size.width, (at.y - area.origin.y) / area.size.height);
    ((0.0..1.0).contains(&x) && (0.0..1.0).contains(&y)).then_some((x, y))
}

/// The pixels as a PNG. The last byte of each is left out: it says how solid it is.
fn png(picture: &CVPixelBuffer) -> Result<(Vec<u8>, u32, u32), String> {
    let only_read = CVPixelBufferLockFlags::ReadOnly;
    if unsafe { CVPixelBufferLockBaseAddress(picture, only_read) } != 0 {
        return Err("A picture of the screen can't be read.".into());
    }
    let (w, h, row) = (CVPixelBufferGetWidth(picture), CVPixelBufferGetHeight(picture), CVPixelBufferGetBytesPerRow(picture));
    let base = CVPixelBufferGetBaseAddress(picture).cast::<u8>();
    let mut rgb = Vec::with_capacity(w * h * 3);
    if !base.is_null() && row >= w * 4 {
        for y in 0..h {
            // Safety: locked, and `h` rows of `row` bytes, of which `w * 4` are pixels.
            let line = unsafe { std::slice::from_raw_parts(base.add(y * row), w * 4) };
            rgb.extend(line.as_chunks::<4>().0.iter().flat_map(|p| [p[2], p[1], p[0]]));
        }
    }
    unsafe { CVPixelBufferUnlockBaseAddress(picture, only_read) };
    if rgb.is_empty() {
        return Err("A picture of the screen is empty.".into());
    }
    let mut out = Vec::new();
    PngEncoder::new(&mut out).write_image(&rgb, w as u32, h as u32, ExtendedColorType::Rgb8).map_err(|e| e.to_string())?;
    Ok((out, w as u32, h as u32))
}

type Coded = JoinHandle<Result<(Vec<u8>, u32, u32), String>>;

struct Clicked {
    click: Click,
    at: Instant,
    /// In points.
    spot: CGPoint,
    picture: Coded,
}

/// A recording that is going on.
pub struct Recording {
    stream: Shared<Retained<SCStream>>,
    _receiver: Shared<Retained<Receiver>>,
    frames: Arc<Frames>,
    ended: Arc<AtomicBool>,
    clicks: Arc<Mutex<Vec<Clicked>>>,
    /// Watching ends when this is dropped.
    watching: Option<(Sender<()>, JoinHandle<()>)>,
}

impl Recording {
    pub fn start(target: Target) -> Result<Self, String> {
        let content = content()?;
        let (windows, displays) = unsafe { (content.windows(), content.displays()) };
        let (filter, size) = match target {
            Target::Window(id) => {
                let w = windows.iter().find(|w| unsafe { w.windowID() } == id).ok_or("That window is gone.")?;
                (unsafe { SCContentFilter::initWithDesktopIndependentWindow(SCContentFilter::alloc(), &w) }, unsafe { w.frame() }.size)
            }
            Target::Screen(id) => {
                let d = displays.iter().find(|d| unsafe { d.displayID() } == id).ok_or("That screen isn't connected any more.")?;
                // SCORMCraft itself isn't in the pictures.
                let ours: Vec<_> = windows.iter().filter(|w| is_ours(w)).collect();
                let ours = NSArray::from_retained_slice(&ours);
                (unsafe { SCContentFilter::initWithDisplay_excludingWindows(SCContentFilter::alloc(), &d, &ours) }, unsafe { d.frame() }.size)
            }
        };
        // Twice the points, as sharp screens have, unless that is too large.
        let scale = (LONGEST / size.width.max(size.height).max(1.0)).min(2.0);
        let config = unsafe { SCStreamConfiguration::new() };
        unsafe {
            config.setWidth(((size.width * scale) as usize).max(2));
            config.setHeight(((size.height * scale) as usize).max(2));
            config.setPixelFormat(kCVPixelFormatType_32BGRA);
            config.setMinimumFrameInterval(CMTime::new(1, PER_SECOND));
            config.setShowsCursor(false);
            config.setQueueDepth(6);
        }
        let (frames, ended) = (Arc::new(Frames::default()), Arc::new(AtomicBool::new(false)));
        let receiver = Receiver::alloc().set_ivars(State { frames: frames.clone(), ended: ended.clone() });
        let receiver: Retained<Receiver> = unsafe { msg_send![super(receiver), init] };
        let stream = unsafe { SCStream::initWithFilter_configuration_delegate(SCStream::alloc(), &filter, &config, Some(ProtocolObject::from_ref(&*receiver))) };
        let queue = DispatchQueue::new("org.scormcraft.capture", None);
        unsafe { stream.addStreamOutput_type_sampleHandlerQueue_error(ProtocolObject::from_ref(&*receiver), SCStreamOutputType::Screen, Some(&queue)) }.map_err(|e| e.localizedDescription().to_string())?;
        let started = wait_done(|done| unsafe { stream.startCaptureWithCompletionHandler(Some(done)) });
        if started.is_err() {
            // It may still start after the wait was given up.
            unsafe { stream.stopCaptureWithCompletionHandler(None) };
        }
        started?;
        let clicks = Arc::new(Mutex::new(Vec::new()));
        let watching = Some(watch(target, frames.clone(), clicks.clone()));
        Ok(Self { stream: Shared(stream), _receiver: Shared(receiver), frames, ended, clicks, watching })
    }

    /// How many clicks there are pictures of so far.
    pub fn clicks(&self) -> usize {
        self.clicks.lock().unwrap().len()
    }

    /// Whether macOS ended it, as when the window was closed.
    pub fn ended(&self) -> bool {
        self.ended.load(Ordering::Relaxed)
    }

    /// The pictures, in order. Waits until they are ready. With `came_back`,
    /// a click just now was the one that brought SCORMCraft back: it is left out.
    pub fn stop(mut self, came_back: bool) -> Result<Vec<Shot>, String> {
        let (now, last) = (Instant::now(), self.frames.before(Instant::now()));
        self.let_go();
        if came_back {
            let mut clicks = self.clicks.lock().unwrap();
            if clicks.last().is_some_and(|c| now.saturating_duration_since(c.at) < BACK) {
                clicks.pop();
            }
        }
        let mut shots = Vec::new();
        for c in std::mem::take(&mut *self.clicks.lock().unwrap()) {
            let (png, width, height) = c.picture.join().map_err(|_| "A picture of the screen can't be made.")??;
            shots.push(Shot { png, width, height, click: Some(c.click) });
        }
        if let Some(p) = last {
            let (png, width, height) = png(&p.0)?;
            shots.push(Shot { png, width, height, click: None });
        }
        Ok(shots)
    }

    fn let_go(&mut self) {
        if let Some((stop, thread)) = self.watching.take() {
            drop(stop);
            let _ = thread.join();
            // An error only means that macOS already stopped it.
            let _ = wait_done(|done| unsafe { self.stream.0.stopCaptureWithCompletionHandler(Some(done)) });
        }
    }
}

impl Drop for Recording {
    fn drop(&mut self) {
        self.let_go();
    }
}

fn watch(target: Target, frames: Arc<Frames>, clicks: Arc<Mutex<Vec<Clicked>>>) -> (Sender<()>, JoinHandle<()>) {
    let (stop, stopped) = mpsc::channel::<()>();
    let thread = thread::spawn(move || {
        let mut before = counts();
        while stopped.recv_timeout(LOOK_EVERY) == Err(RecvTimeoutError::Timeout) {
            let now = counts();
            let was = std::mem::replace(&mut before, now);
            if now == was {
                continue;
            }
            let (at, spot) = (Instant::now(), CGEvent::location(CGEvent::new(None).as_deref()));
            let Some((x, y)) = bounds(target).and_then(|b| place(b, spot)) else { continue };
            let right = now[1] != was[1];
            let mut all = clicks.lock().unwrap();
            if let Some(last) = all.last_mut() {
                let near = (last.spot.x - spot.x).abs() <= NEAR && (last.spot.y - spot.y).abs() <= NEAR;
                if !right && !last.click.right && near && at - last.at <= DOUBLE {
                    last.click.double = true;
                    continue;
                }
            }
            if all.len() >= MAX_CLICKS {
                continue;
            }
            let Some(picture) = frames.before(at.checked_sub(TOO_NEW).unwrap_or(at)) else { continue };
            let picture = thread::spawn(move || {
                let picture = picture;
                png(&picture.0)
            });
            all.push(Clicked { click: Click { x, y, right, double: false }, at, spot, picture });
        }
    });
    (stop, thread)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_click_is_placed_in_the_picture() {
        let window = CGRect::new(CGPoint::new(-100.0, 50.0), CGSize::new(400.0, 200.0));
        assert_eq!(place(window, CGPoint::new(100.0, 100.0)), Some((0.5, 0.25)));
        assert_eq!(place(window, CGPoint::new(300.0, 100.0)), None);
        assert_eq!(place(window, CGPoint::new(0.0, 49.0)), None);
    }

    #[test]
    fn pixels_become_a_png() {
        use objc2_core_video::CVPixelBufferCreate;
        let mut made = std::ptr::null_mut();
        assert_eq!(unsafe { CVPixelBufferCreate(None, 3, 2, kCVPixelFormatType_32BGRA, None, std::ptr::NonNull::from(&mut made)) }, 0);
        let picture = unsafe { CFRetained::from_raw(std::ptr::NonNull::new(made).unwrap()) };
        unsafe {
            CVPixelBufferLockBaseAddress(&picture, CVPixelBufferLockFlags(0));
            let (base, row) = (CVPixelBufferGetBaseAddress(&picture).cast::<u8>(), CVPixelBufferGetBytesPerRow(&picture));
            for (y, x) in [(0, 0), (0, 1), (0, 2), (1, 0), (1, 1), (1, 2)] {
                std::ptr::copy_nonoverlapping([10u8, 20, 30 + x as u8, 0].as_ptr(), base.add(y * row + x * 4), 4);
            }
            CVPixelBufferUnlockBaseAddress(&picture, CVPixelBufferLockFlags(0));
        }
        let (png, w, h) = png(&picture).unwrap();
        assert_eq!((w, h, &png[1..4]), (3, 2, &b"PNG"[..]));
        let back = image::load_from_memory(&png).unwrap().into_rgb8();
        assert_eq!(back.get_pixel(2, 1).0, [32, 20, 10]);
    }
}
