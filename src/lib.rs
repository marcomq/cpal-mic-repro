//! Opens the microphone again and again with cpal and compares the frames that arrive with the clock.

use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::time::{Duration, Instant};

use android_activity::{AndroidApp, MainEvent, PollEvent, WindowManagerFlags};
use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
use cpal::{Device, Stream, StreamConfig};
use jni::JavaVM;
use jni::objects::{JObject, JValue};

const RATE: u32 = 48_000;
const ROUNDS: usize = 20;
const SETTLE: Duration = Duration::from_millis(300);
const WINDOW: Duration = Duration::from_millis(1500);
/// Clocks differ by far less, and a callback of 20 ms more or less is 1.3 % of the window.
const ENOUGH: f64 = 0.97;

#[derive(Default)]
struct Counts {
    frames: AtomicU64,
    xruns: AtomicU64,
}

#[unsafe(no_mangle)]
fn android_main(app: AndroidApp) {
    app.set_window_flags(
        WindowManagerFlags::KEEP_SCREEN_ON,
        WindowManagerFlags::empty(),
    );
    let activity = app.clone();
    std::thread::spawn(move || {
        if let Err(e) = wait_for_permission(&activity) {
            println!("FAILED permission: {e}");
        } else if let Err(e) = run() {
            println!("FAILED {e}");
        }
        println!("DONE");
    });
    let mut quit = false;
    while !quit {
        app.poll_events(Some(Duration::from_millis(500)), |event| {
            quit = matches!(event, PollEvent::Main(MainEvent::Destroy));
        });
    }
}

/// Shows the system's question and returns once the microphone is allowed.
fn wait_for_permission(app: &AndroidApp) -> jni::errors::Result<()> {
    // SAFETY: both pointers are valid while the activity exists, which outlives this test.
    let vm = unsafe { JavaVM::from_raw(app.vm_as_ptr().cast()) }?;
    let activity = unsafe { JObject::from_raw(app.activity_as_ptr().cast()) };
    let mut env = vm.attach_current_thread()?;
    let name = env.new_string("android.permission.RECORD_AUDIO")?;
    let names = env.new_object_array(1, "java/lang/String", &name)?;
    let ask = [JValue::Object(&names), JValue::Int(1)];
    env.call_method(
        &activity,
        "requestPermissions",
        "([Ljava/lang/String;I)V",
        &ask,
    )?;
    let granted = [JValue::Object(&name)];
    while env
        .call_method(
            &activity,
            "checkSelfPermission",
            "(Ljava/lang/String;)I",
            &granted,
        )?
        .i()?
        != 0
    {
        std::thread::sleep(Duration::from_millis(300));
    }
    Ok(())
}

fn run() -> Result<(), cpal::Error> {
    let modes: &[bool] = if cfg!(feature = "fix") {
        &[true, false]
    } else {
        &[true]
    };
    // Left open beside all the microphones: the loss is frequent next to an output of this size. It is never closed,
    // as closing a running output can crash in AAudio on Android 11.
    std::mem::forget(silence()?);
    let mut bad = vec![0; modes.len()];
    // The modes take turns, so that a change of the phone's state meets both.
    for round in 1..=ROUNDS {
        for (&fast, bad) in modes.iter().zip(&mut bad) {
            *bad += usize::from(measure(round, fast)? < ENOUGH);
        }
    }
    for (fast, bad) in modes.iter().zip(bad) {
        println!("SUMMARY low_latency={fast}: {bad} of {ROUNDS} streams lose frames");
    }
    Ok(())
}

/// Returns the share of the frames that arrived.
fn measure(round: usize, fast: bool) -> Result<f64, cpal::Error> {
    let counts = Arc::new(Counts::default());
    let stream = microphone(fast, counts.clone())?;
    std::thread::sleep(SETTLE);
    let (start, before) = (Instant::now(), counts.frames.load(Relaxed));
    std::thread::sleep(WINDOW);
    let arrived = counts.frames.load(Relaxed) - before;
    let share = arrived as f64 / (start.elapsed().as_secs_f64() * f64::from(RATE));
    println!(
        "round={round} low_latency={fast} arrived={:.1}% xruns={}{}",
        100.0 * share,
        counts.xruns.load(Relaxed),
        if share < ENOUGH { " LOSS" } else { "" },
    );
    drop(stream);
    Ok(share)
}

fn config(channels: u16) -> StreamConfig {
    StreamConfig {
        channels,
        sample_rate: RATE,
        buffer_size: cpal::BufferSize::Default,
    }
}

fn microphone(fast: bool, counts: Arc<Counts>) -> Result<Stream, cpal::Error> {
    let device = cpal::default_host()
        .default_input_device()
        .expect("no microphone");
    let stream = input_device(device, fast).build_input_stream(
        config(1),
        move |data: &[f32], info| {
            counts.frames.fetch_add(data.len() as u64, Relaxed);
            counts.xruns.fetch_add(u64::from(info.xrun()), Relaxed);
        },
        |e| println!("input: {e}"),
        None,
    )?;
    stream.start()?;
    Ok(stream)
}

#[cfg(feature = "fix")]
fn input_device(device: Device, fast: bool) -> Device {
    match device.into_inner() {
        cpal::platform::DeviceInner::AAudio(d) => {
            cpal::platform::DeviceInner::AAudio(d.low_latency_input(fast)).into()
        }
        #[allow(unreachable_patterns)]
        other => other.into(),
    }
}

#[cfg(not(feature = "fix"))]
fn input_device(device: Device, _fast: bool) -> Device {
    device
}

fn silence() -> Result<Stream, cpal::Error> {
    let device = cpal::default_host()
        .default_output_device()
        .expect("no output");
    let stream = device.build_output_stream(
        StreamConfig {
            buffer_size: cpal::BufferSize::Fixed(192),
            ..config(2)
        },
        |data: &mut [f32], _| data.fill(0.0),
        |e| println!("output: {e}"),
        None,
    )?;
    stream.start()?;
    Ok(stream)
}
