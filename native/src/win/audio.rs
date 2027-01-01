//! What the computer plays, taken off the sound device it goes to.

use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};
use windows::Win32::Media::Audio::{
    AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED, AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM, AUDCLNT_STREAMFLAGS_LOOPBACK, AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY, IAudioCaptureClient,
    IAudioClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX, eConsole, eRender,
};
use windows::Win32::System::Com::{CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize};

type Heard = Box<dyn FnMut(&[f32]) + Send>;

/// What the computer plays, all of it mixed to one channel, handed to `heard`
/// as it comes, until dropped. No leave is needed for it.
pub struct SystemAudio {
    /// Samples a second.
    pub rate: f64,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

const AUDIO_RATE: u32 = 48_000;
const AUDIO_EVERY: Duration = Duration::from_millis(10);
/// Nothing come for this long, nothing is playing: Windows then hands over
/// nothing at all, and silence is put in its place.
const SILENT_AFTER: Duration = Duration::from_millis(60);
/// How often it is looked for then, well within the room there is for it.
const AUDIO_EVERY_QUIET: Duration = Duration::from_millis(50);
/// Not looked for in this long, the computer slept meanwhile: the hours of it are no
/// silence to be heard, and the device is asked for afresh.
const SLEPT: Duration = Duration::from_secs(2);
/// How often to see whether the sound now goes to another device, and, with
/// none to be had, how long to wait before trying again.
const DEVICE_EVERY: Duration = Duration::from_secs(1);

impl SystemAudio {
    pub fn start(mut heard: Heard) -> Result<SystemAudio, String> {
        let stop = Arc::new(AtomicBool::new(false));
        let stopped = stop.clone();
        let thread = std::thread::Builder::new()
            .name("audio".into())
            .spawn(move || {
                // SAFETY: COM for this thread alone, let go of as it ends.
                unsafe {
                    let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
                    while !stopped.load(Ordering::Relaxed) {
                        // The device gone, or another one used now: afresh.
                        if listen(&mut heard, &stopped).is_err() {
                            let until = Instant::now() + DEVICE_EVERY;
                            while Instant::now() < until && !stopped.load(Ordering::Relaxed) {
                                std::thread::sleep(AUDIO_EVERY);
                                heard(&[0.0; (AUDIO_RATE / 100) as usize]);
                            }
                        }
                    }
                    CoUninitialize();
                }
            })
            .map_err(|e| e.to_string())?;
        Ok(SystemAudio { rate: f64::from(AUDIO_RATE), stop, thread: Some(thread) })
    }
}

impl Drop for SystemAudio {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

/// The device sound goes to by default, and its id.
unsafe fn sound_device(devices: &IMMDeviceEnumerator) -> windows::core::Result<(IMMDevice, Vec<u16>)> {
    // SAFETY: the id is copied, then freed as it is to be.
    unsafe {
        let device = devices.GetDefaultAudioEndpoint(eRender, eConsole)?;
        let id = device.GetId()?;
        let copy = id.as_wide().to_vec();
        CoTaskMemFree(Some(id.0 as *const _));
        Ok((device, copy))
    }
}

/// Listens to the default device, until told to stop or another is used.
unsafe fn listen(heard: &mut Heard, stop: &AtomicBool) -> windows::core::Result<()> {
    // SAFETY: Core Audio's own calls, each checked; each packet is read before
    // it is given back.
    unsafe {
        let devices: IMMDeviceEnumerator = CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL)?;
        let (device, id) = sound_device(&devices)?;
        let client: IAudioClient = device.Activate(CLSCTX_ALL, None)?;
        // `WAVE_FORMAT_IEEE_FLOAT`, in stereo: Windows converts to it.
        let format = WAVEFORMATEX { wFormatTag: 3, nChannels: 2, nSamplesPerSec: AUDIO_RATE, nAvgBytesPerSec: AUDIO_RATE * 8, nBlockAlign: 8, wBitsPerSample: 32, cbSize: 0 };
        let how = AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_AUTOCONVERTPCM | AUDCLNT_STREAMFLAGS_SRC_DEFAULT_QUALITY;
        // Room for 200 ms, in units of 100 ns.
        client.Initialize(AUDCLNT_SHAREMODE_SHARED, how, 2_000_000, 0, &format, None)?;
        let capture: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        let mut mono = Vec::new();
        let (mut came, mut looked) = (Instant::now(), Instant::now());
        let mut quiet = false;
        while !stop.load(Ordering::Relaxed) {
            std::thread::sleep(if quiet { AUDIO_EVERY_QUIET } else { AUDIO_EVERY });
            while capture.GetNextPacketSize()? > 0 {
                let (mut data, mut frames, mut flags) = (std::ptr::null_mut(), 0, 0);
                capture.GetBuffer(&mut data, &mut frames, &mut flags, None, None)?;
                mono.clear();
                if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 || data.is_null() {
                    mono.resize(frames as usize, 0.0);
                } else {
                    let both = std::slice::from_raw_parts(data as *const f32, frames as usize * 2);
                    mono.extend(both.chunks_exact(2).map(|c| (c[0] + c[1]) / 2.0));
                }
                capture.ReleaseBuffer(frames)?;
                heard(&mono);
                came = Instant::now();
                quiet = false;
            }
            let since = came.elapsed();
            if since > SLEPT {
                break;
            }
            if since > SILENT_AFTER {
                mono.clear();
                mono.resize((since.as_secs_f64() * f64::from(AUDIO_RATE)) as usize, 0.0);
                came = Instant::now();
                quiet = true;
                heard(&mono);
            }
            if looked.elapsed() > DEVICE_EVERY {
                looked = Instant::now();
                if sound_device(&devices)?.1 != id {
                    break;
                }
            }
        }
        let _ = client.Stop();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::Mutex;

    #[test]
    #[ignore = "listens to the live sound"]
    fn hears_silence_or_sound_all_along() {
        let count = Arc::new(Mutex::new((0, 0.0f32)));
        let counting = count.clone();
        let audio = SystemAudio::start(Box::new(move |mono| {
            let mut count = counting.lock().unwrap();
            count.0 += mono.len();
            count.1 = mono.iter().fold(count.1, |most, x| most.max(x.abs()));
        }));
        std::thread::sleep(Duration::from_secs(3));
        drop(audio);
        let (samples, loudest) = *count.lock().unwrap();
        println!("{samples} samples, loudest {loudest}");
        assert!((120_000..160_000).contains(&samples));
    }
}
