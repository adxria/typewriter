//! The sound of a single program. Windows hands over a copy before it mixes the
//! sound of all programs, so nothing else can be heard in it.

use std::{
    ffi::c_void,
    mem::ManuallyDrop,
    ptr, slice,
    sync::mpsc::{Receiver, Sender, channel},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result};
use windows::{
    Win32::{
        Foundation::{S_OK, WAIT_OBJECT_0},
        Media::Audio::{
            AUDCLNT_BUFFERFLAGS_SILENT, AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_LOOPBACK,
            AUDIOCLIENT_ACTIVATION_PARAMS, AUDIOCLIENT_ACTIVATION_PARAMS_0,
            AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK, AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS,
            ActivateAudioInterfaceAsync, IActivateAudioInterfaceAsyncOperation,
            IActivateAudioInterfaceCompletionHandler,
            IActivateAudioInterfaceCompletionHandler_Impl, IAudioCaptureClient, IAudioClient,
            PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK, WAVE_FORMAT_PCM, WAVEFORMATEX,
        },
        System::{
            Com::{
                BLOB, COINIT_MULTITHREADED, CoInitializeEx,
                StructuredStorage::{
                    PROPVARIANT, PROPVARIANT_0, PROPVARIANT_0_0, PROPVARIANT_0_0_0,
                },
            },
            Performance::{QueryPerformanceCounter, QueryPerformanceFrequency},
            Threading::{
                CreateEventW, GetCurrentThread, OpenProcess, PROCESS_SYNCHRONIZE,
                SetThreadPriority, THREAD_PRIORITY_TIME_CRITICAL, WaitForMultipleObjects,
            },
            Variant::VT_BLOB,
        },
    },
    core::{Interface, Owned, Ref, implement},
};

use crate::soundtrack::{Frame, Packet, RATE};

/// Windows has something new every 10 milliseconds, even if it is silence. Without
/// it, there is no sound anymore, for example because the headphones are gone.
const TIMEOUT_MS: u32 = 2000;

const FRAME_SIZE: u32 = size_of::<Frame>() as u32;

/// Listens to the program with this number until it is closed or nobody receives
/// its sound anymore. Silence counts as sound.
pub fn listen(process: u32) -> Receiver<Result<Packet>> {
    let (sender, packets) = channel();
    thread::spawn(move || {
        unsafe {
            // Windows throws away what waits for more than 30 milliseconds, also
            // while the game keeps the processor busy.
            let _ = SetThreadPriority(GetCurrentThread(), THREAD_PRIORITY_TIME_CRITICAL);
        }
        prepare_thread();
        if let Err(error) = capture(process, &sender) {
            let _ = sender.send(Err(error));
        }
    });
    packets
}

/// Windows needs this for its sound and media features. They get stuck when the last
/// thread that has called this is gone, so the recorder calls it too.
pub fn prepare_thread() {
    // This only fails if the thread was prepared in another way, which works too.
    let _ = unsafe { CoInitializeEx(None::<*const c_void>, COINIT_MULTITHREADED) };
}

fn capture(process: u32, sender: &Sender<Result<Packet>>) -> Result<()> {
    let format = WAVEFORMATEX {
        wFormatTag: WAVE_FORMAT_PCM as u16,
        nChannels: 2,
        nSamplesPerSec: RATE,
        nAvgBytesPerSec: RATE * FRAME_SIZE,
        nBlockAlign: FRAME_SIZE as u16,
        wBitsPerSample: 16,
        cbSize: 0,
    };
    unsafe {
        let program = Owned::new(OpenProcess(PROCESS_SYNCHRONIZE, false, process)?);
        let is_new = Owned::new(CreateEventW(None, false, false, None)?);
        let client = client_of(process).context("Windows cannot record a single program")?;
        client.Initialize(
            AUDCLNT_SHAREMODE_SHARED,
            AUDCLNT_STREAMFLAGS_LOOPBACK | AUDCLNT_STREAMFLAGS_EVENTCALLBACK,
            0,
            0,
            &format,
            None,
        )?;
        client.SetEventHandle(*is_new)?;
        let source: IAudioCaptureClient = client.GetService()?;
        client.Start()?;
        // The first one counts if both are ready. That is important, because Windows
        // goes on with silence after the program was closed.
        let ready = [*program, *is_new];
        while WaitForMultipleObjects(&ready, false, TIMEOUT_MS).0 == WAIT_OBJECT_0.0 + 1 {
            while source.GetNextPacketSize()? > 0 {
                if sender.send(Ok(next(&source)?)).is_err() {
                    return Ok(());
                }
            }
        }
        Ok(())
    }
}

unsafe fn next(source: &IAudioCaptureClient) -> Result<Packet> {
    let mut data = ptr::null_mut();
    let mut count = 0;
    let mut flags = 0;
    let mut time = 0;
    unsafe {
        source.GetBuffer(&mut data, &mut count, &mut flags, None, Some(&mut time))?;
        let frames = if flags & AUDCLNT_BUFFERFLAGS_SILENT.0 as u32 != 0 {
            vec![Frame::default(); count as usize]
        } else {
            slice::from_raw_parts(data.cast::<Frame>(), count as usize).to_vec()
        };
        source.ReleaseBuffer(count)?;
        Ok(Packet {
            time: instant_of(time),
            frames,
        })
    }
}

/// Windows tells this when it is ready.
#[implement(IActivateAudioInterfaceCompletionHandler)]
struct Ready(Sender<()>);

impl IActivateAudioInterfaceCompletionHandler_Impl for Ready_Impl {
    fn ActivateCompleted(
        &self,
        _: Ref<IActivateAudioInterfaceAsyncOperation>,
    ) -> windows::core::Result<()> {
        let _ = self.0.send(());
        Ok(())
    }
}

fn client_of(process: u32) -> Result<IAudioClient> {
    let mut wish = AUDIOCLIENT_ACTIVATION_PARAMS {
        ActivationType: AUDIOCLIENT_ACTIVATION_TYPE_PROCESS_LOOPBACK,
        Anonymous: AUDIOCLIENT_ACTIVATION_PARAMS_0 {
            ProcessLoopbackParams: AUDIOCLIENT_PROCESS_LOOPBACK_PARAMS {
                TargetProcessId: process,
                ProcessLoopbackMode: PROCESS_LOOPBACK_MODE_INCLUDE_TARGET_PROCESS_TREE,
            },
        },
    };
    // Dropping this would free `wish`, which Windows has not allocated.
    let wish = ManuallyDrop::new(PROPVARIANT {
        Anonymous: PROPVARIANT_0 {
            Anonymous: ManuallyDrop::new(PROPVARIANT_0_0 {
                vt: VT_BLOB,
                Anonymous: PROPVARIANT_0_0_0 {
                    blob: BLOB {
                        cbSize: size_of_val(&wish) as u32,
                        pBlobData: (&raw mut wish).cast(),
                    },
                },
                ..Default::default()
            }),
        },
    });
    let (sender, ready) = channel();
    let handler: IActivateAudioInterfaceCompletionHandler = Ready(sender).into();
    unsafe {
        let operation = ActivateAudioInterfaceAsync(
            VIRTUAL_AUDIO_DEVICE_PROCESS_LOOPBACK,
            &IAudioClient::IID,
            Some(&*wish),
            &handler,
        )?;
        ready.recv()?;
        let mut result = S_OK;
        let mut client = None;
        operation.GetActivateResult(&mut result, &mut client)?;
        result.ok()?;
        Ok(client.context("there is no sound")?.cast()?)
    }
}

/// Converts the time of a packet, which is in units of 100 ns.
fn instant_of(time: u64) -> Instant {
    let mut count = 0;
    let mut frequency = 0;
    let now = Instant::now();
    unsafe {
        let _ = QueryPerformanceCounter(&mut count);
        let _ = QueryPerformanceFrequency(&mut frequency);
    }
    let count = i128::from(count) * 10_000_000 / i128::from(frequency.max(1));
    let age = u64::try_from(count - i128::from(time)).unwrap_or(0);
    now.checked_sub(Duration::from_nanos(age.saturating_mul(100)))
        .unwrap_or(now)
}
