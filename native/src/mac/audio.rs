//! What the Mac plays, tapped where it is mixed.

use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_foundation::{NSArray, NSDictionary, NSNumber, NSString};
use std::ffi::c_void;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

#[repr(C)]
struct AudioAddress {
    selector: u32,
    scope: u32,
    element: u32,
}

#[repr(C)]
#[derive(Default)]
struct StreamFormat {
    sample_rate: f64,
    format_id: u32,
    format_flags: u32,
    bytes_per_packet: u32,
    frames_per_packet: u32,
    bytes_per_frame: u32,
    channels_per_frame: u32,
    bits_per_channel: u32,
    reserved: u32,
}

#[repr(C)]
struct AudioBuffer {
    channels: u32,
    byte_size: u32,
    data: *mut c_void,
}

#[repr(C)]
struct AudioBufferList {
    count: u32,
    buffers: [AudioBuffer; 1],
}

type IoProc = extern "C" fn(u32, *const c_void, *const AudioBufferList, *const c_void, *mut AudioBufferList, *const c_void, *mut c_void) -> i32;

#[link(name = "CoreAudio", kind = "framework")]
unsafe extern "C" {
    fn AudioHardwareCreateProcessTap(description: *const AnyObject, tap: *mut u32) -> i32;
    fn AudioHardwareDestroyProcessTap(tap: u32) -> i32;
    fn AudioHardwareCreateAggregateDevice(description: *const AnyObject, device: *mut u32) -> i32;
    fn AudioHardwareDestroyAggregateDevice(device: u32) -> i32;
    fn AudioObjectGetPropertyData(object: u32, address: *const AudioAddress, qualifier_size: u32, qualifier: *const c_void, size: *mut u32, data: *mut c_void) -> i32;
    fn AudioDeviceCreateIOProcID(device: u32, io: IoProc, client: *mut c_void, id: *mut *mut c_void) -> i32;
    fn AudioDeviceDestroyIOProcID(device: u32, id: *mut c_void) -> i32;
    fn AudioDeviceStart(device: u32, id: *mut c_void) -> i32;
    fn AudioDeviceStop(device: u32, id: *mut c_void) -> i32;
}

const fn four_cc(code: &[u8; 4]) -> u32 {
    u32::from_be_bytes(*code)
}

/// What is called with the sound, and room to mix it down to one channel in.
struct Hearer {
    heard: Box<dyn FnMut(&[f32]) + Send>,
    mono: Vec<f32>,
}

/// The tap, and the device it is heard through: nothing is heard, nor shown as heard,
/// till that is started.
struct Tap {
    tap: u32,
    device: u32,
}

/// One made ahead, or kept from the last time: making it takes longer than starting it,
/// and a song's beginning would be missed.
static READY: Mutex<Option<Tap>> = Mutex::new(None);
/// Samples of silence handed on before the sound (some two seconds). The tempo is looked
/// for anew every 131072 samples, counted from the first: begun right with the music, it
/// is found seconds later than after this much silence.
const LEAD_IN: usize = 91_200;
/// Whether one is to be kept ready.
static KEEP: AtomicBool = AtomicBool::new(false);
/// How many are being listened through, or yet to be let go of: kept, after.
static IN_USE: AtomicU32 = AtomicU32::new(0);

/// Whether one is to be kept ready from now on.
pub fn keep_ready(on: bool) {
    KEEP.store(on, Ordering::Relaxed);
    if !on {
        drop(READY.lock().unwrap().take());
    }
}

/// Makes one, if one is to be kept ready and none is, nor about to be. On a thread of its own: the first
/// time, macOS asks the user, and may wait for the answer.
pub fn make_ready() {
    if KEEP.load(Ordering::Relaxed) && IN_USE.load(Ordering::Relaxed) == 0 && READY.lock().unwrap().is_none() {
        std::thread::spawn(|| Tap::new().map(keep));
    }
}

/// Keeps this one, if one is to be kept and none is.
fn keep(tap: Tap) {
    let mut ready = READY.lock().unwrap();
    if KEEP.load(Ordering::Relaxed) && ready.is_none() {
        *ready = Some(tap);
    }
}

/// What the Mac plays, all of it mixed to one channel, handed to `heard` as
/// it comes, on an audio thread, until dropped. Needs macOS 14.2 and the
/// user's leave to record the system's audio (asked the first time; without
/// it, only silence comes).
pub struct SystemAudio {
    tap: Option<Tap>,
    io: *mut c_void,
    heard: *mut Hearer,
    /// Samples a second.
    pub rate: f64,
}

// SAFETY: the devices may be stopped and destroyed from any thread.
unsafe impl Send for SystemAudio {}

impl SystemAudio {
    pub fn start(heard: Box<dyn FnMut(&[f32]) + Send>) -> Result<SystemAudio, String> {
        extern "C" fn received(
            _: u32,
            _: *const c_void,
            input: *const AudioBufferList,
            _: *const c_void,
            _: *mut AudioBufferList,
            _: *const c_void,
            client: *mut c_void,
        ) -> i32 {
            // SAFETY: the list and its buffers are the system's for this
            // call; the callback is ours until the device is stopped.
            unsafe {
                let Hearer { heard, mono } = &mut *(client as *mut Hearer);
                let list = &*input;
                let buffers = std::slice::from_raw_parts(list.buffers.as_ptr(), list.count as usize);
                let Some(first) = buffers.first() else { return 0 };
                if first.data.is_null() {
                    return 0;
                }
                let frames = first.byte_size as usize / 4;
                let a = std::slice::from_raw_parts(first.data as *const f32, frames);
                mono.clear();
                match (buffers.get(1), first.channels) {
                    (Some(second), _) if !second.data.is_null() => {
                        let b = std::slice::from_raw_parts(second.data as *const f32, frames);
                        mono.extend(a.iter().zip(b).map(|(x, y)| (x + y) / 2.0));
                    }
                    (_, 2) => mono.extend(a.chunks(2).map(|c| (c[0] + c.get(1).copied().unwrap_or(0.0)) / 2.0)),
                    _ => mono.extend_from_slice(a),
                }
                heard(mono);
            }
            0
        }
        // The one kept may be of no use any more: then, one made anew.
        let kept = READY.lock().unwrap().take();
        let heard = Box::into_raw(Box::new(Hearer { heard, mono: Vec::new() }));
        // SAFETY: nothing started has it yet.
        unsafe { ((*heard).heard)(&vec![0.0; LEAD_IN]) };
        let begin = |tap: Tap| tap.start(received, heard.cast()).map(|io| (tap, io));
        let begun = match kept.map(begin) {
            Some(Ok(begun)) => Ok(begun),
            _ => Tap::new().and_then(begin),
        };
        match begun {
            Ok((tap, io)) => {
                IN_USE.fetch_add(1, Ordering::Relaxed);
                Ok(SystemAudio { rate: tap.rate(), tap: Some(tap), io, heard })
            }
            Err(e) => {
                // SAFETY: made above, and nothing started has it.
                drop(unsafe { Box::from_raw(heard) });
                Err(e)
            }
        }
    }
}

impl Tap {
    fn new() -> Result<Tap, String> {
        let class = objc2::runtime::AnyClass::get(c"CATapDescription").ok_or("system audio needs macOS 14.2")?;
        // SAFETY: Core Audio's own calls, each checked; what is made is torn
        // down in reverse on failure, or on drop.
        unsafe {
            let none = NSArray::<NSNumber>::new();
            let description: *mut AnyObject = msg_send![class, alloc];
            let description: *mut AnyObject = msg_send![description, initStereoGlobalTapButExcludeProcesses: &*none];
            if description.is_null() {
                return Err("no tap description".into());
            }
            let description: Retained<AnyObject> = Retained::from_raw(description).ok_or("no tap description")?;
            let _: () = msg_send![&*description, setPrivate: true];
            let uuid: *mut AnyObject = msg_send![&*description, UUID];
            let uuid: *mut NSString = msg_send![uuid, UUIDString];
            let uuid = Retained::retain(uuid).ok_or("no tap id")?;
            let mut tap = 0;
            let status = AudioHardwareCreateProcessTap(&*description, &mut tap);
            if status != 0 {
                return Err(format!("tap: {status}"));
            }
            let sub = NSDictionary::from_slices(&[&*NSString::from_str("uid")], &[&*uuid as &AnyObject]);
            let taps = NSArray::from_slice(&[&*sub]);
            let keys = ["name", "uid", "private", "taps", "tapautostart"].map(NSString::from_str);
            let name = NSString::from_str("MonaPet listening");
            // A name of its own each time: one start may still be waiting on the
            // user's leave as the next is made.
            static MADE: AtomicU32 = AtomicU32::new(0);
            let made = MADE.fetch_add(1, Ordering::Relaxed);
            let uid = NSString::from_str(&format!("io.dollpal.monapet.listen.{}.{made}", std::process::id()));
            let yes = NSNumber::new_bool(true);
            let values: [&AnyObject; 5] = [&name, &uid, &yes, &taps, &yes];
            let key_refs: Vec<&NSString> = keys.iter().map(|k| &**k).collect();
            let device_description = NSDictionary::from_slices(&key_refs, &values);
            let mut device = 0;
            let status = AudioHardwareCreateAggregateDevice(Retained::as_ptr(&device_description) as *const AnyObject, &mut device);
            if status != 0 {
                AudioHardwareDestroyProcessTap(tap);
                return Err(format!("aggregate device: {status}"));
            }
            Ok(Tap { tap, device })
        }
    }

    /// Samples a second.
    fn rate(&self) -> f64 {
        let mut format = StreamFormat::default();
        let mut size = size_of::<StreamFormat>() as u32;
        let address = AudioAddress { selector: four_cc(b"tfmt"), scope: four_cc(b"glob"), element: 0 };
        // SAFETY: there is room for the format asked for.
        unsafe { AudioObjectGetPropertyData(self.tap, &address, 0, std::ptr::null(), &mut size, (&raw mut format).cast()) };
        if format.sample_rate > 0.0 { format.sample_rate } else { 48000.0 }
    }

    fn start(&self, received: IoProc, client: *mut c_void) -> Result<*mut c_void, String> {
        let mut io = std::ptr::null_mut();
        // SAFETY: the client is there till the device is stopped; not started, it is
        // not called.
        unsafe {
            let mut status = AudioDeviceCreateIOProcID(self.device, received, client, &mut io);
            if status == 0 {
                status = AudioDeviceStart(self.device, io);
                if status != 0 {
                    AudioDeviceDestroyIOProcID(self.device, io);
                }
            }
            if status == 0 { Ok(io) } else { Err(format!("start: {status}")) }
        }
    }
}

impl Drop for Tap {
    fn drop(&mut self) {
        // SAFETY: both are its own, and stopped.
        unsafe {
            AudioHardwareDestroyAggregateDevice(self.device);
            AudioHardwareDestroyProcessTap(self.tap);
        }
    }
}

impl Drop for SystemAudio {
    fn drop(&mut self) {
        // SAFETY: stopping waits for a callback under way; after it nothing
        // calls `heard` again.
        unsafe {
            if let Some(tap) = &self.tap {
                AudioDeviceStop(tap.device, self.io);
                AudioDeviceDestroyIOProcID(tap.device, self.io);
            }
            drop(Box::from_raw(self.heard));
        }
        // Kept for the next time.
        if let Some(tap) = self.tap.take() {
            keep(tap);
        }
        IN_USE.fetch_sub(1, Ordering::Relaxed);
        // Not kept, and wanted again meanwhile.
        make_ready();
    }
}
