#![no_std]
#![no_main]

mod display;
mod games;
mod launcher;
mod random;
mod timer;

use crate::games::{ActiveScene, Button};
use crate::random::Random;
use core::cell::UnsafeCell;
use core::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use defmt_rtt as _;
use eh0::timer::CountDown;
use embedded_hal::digital::InputPin;
use fugit::{ExtU32, RateExtU32};
use panic_halt as _;
use waveshare_rp2040_zero::entry;
use waveshare_rp2040_zero::{
    Pins, XOSC_CRYSTAL_FREQ,
    hal::{
        Sio,
        clocks::{Clock, init_clocks_and_plls},
        i2c::I2C,
        pac,
        rosc::RingOscillator,
        timer::Timer,
        watchdog::Watchdog,
    },
};

/// Number of sub-frame GPIO polling intervals per 50 ms frame delay.
const POLL_SLICES_PER_FRAME: u8 = 10;

/// Duration of each sub-frame polling slice in milliseconds (10 * 5 ms = 50 ms).
/// Enforces a >= 5 ms minimum gap between consecutive pin reads for bounce immunity.
const POLL_SLICE_MS: u32 = 5;

/// Static `.bss` container for `ActiveScene` so large game states (such as Snake's
/// 16 KB ring buffer + 1 KB occupancy bitset) never allocate or copy on the stack.
struct SceneStorage(UnsafeCell<ActiveScene>);

// SAFETY: `SCENE_STORAGE` is exclusively owned by the Core 0 super-loop via the
// one-time `take_scene()` guard below. Core 1 remains parked in bootrom sleep and
// no interrupt handler touches `SCENE_STORAGE`.
unsafe impl Sync for SceneStorage {}

static SCENE_STORAGE: SceneStorage = SceneStorage(UnsafeCell::new(ActiveScene::new()));
static SCENE_TAKEN: AtomicBool = AtomicBool::new(false);

/// Claims the single `'static` mutable reference to the `.bss`-resident `ActiveScene`.
/// Uses `UnsafeCell` rather than `static mut` to stay compliant with Rust 2024 rules.
fn take_scene() -> &'static mut ActiveScene {
    if SCENE_TAKEN.load(Ordering::Relaxed) {
        panic!("ActiveScene already taken");
    }
    SCENE_TAKEN.store(true, Ordering::Relaxed);
    // SAFETY: Single-core thread-mode initialization guarded by `SCENE_TAKEN`.
    unsafe { &mut *SCENE_STORAGE.0.get() }
}

/// Lock-free per-frame timing telemetry measured from the RP2040 1 MHz hardware timer.
/// Stored via ARMv6-M native 32-bit atomic loads/stores so scenes or an on-screen
/// debug HUD can inspect real hardware timings with zero heap or signature coupling.
#[allow(dead_code)]
#[derive(Clone, Copy, Debug, Default)]
pub struct FrameTelemetry {
    /// Wrapping frame counter since boot.
    pub frame: u32,
    /// Elapsed microseconds spent in `scene.tick()` + `display.clear()` + `scene.render()`.
    pub logic_render_us: u32,
    /// Elapsed microseconds spent pushing the 1 KB framebuffer over 400 kHz I2C.
    pub flush_us: u32,
    /// High-water mark of `logic_render_us` observed since boot.
    pub max_logic_render_us: u32,
}

static TELEMETRY_FRAME: AtomicU32 = AtomicU32::new(0);
static TELEMETRY_LOGIC_RENDER_US: AtomicU32 = AtomicU32::new(0);
static TELEMETRY_FLUSH_US: AtomicU32 = AtomicU32::new(0);
static TELEMETRY_MAX_LOGIC_RENDER_US: AtomicU32 = AtomicU32::new(0);

/// Records the latest frame's CPU and I2C bus durations in microseconds.
#[inline]
fn record_telemetry(frame: u32, logic_render_us: u32, flush_us: u32, max_logic_render_us: u32) {
    TELEMETRY_FRAME.store(frame, Ordering::Relaxed);
    TELEMETRY_LOGIC_RENDER_US.store(logic_render_us, Ordering::Relaxed);
    TELEMETRY_FLUSH_US.store(flush_us, Ordering::Relaxed);
    TELEMETRY_MAX_LOGIC_RENDER_US.store(max_logic_render_us, Ordering::Relaxed);
}

/// Returns a snapshot of the most recent frame timing metrics for optional HUD display.
#[allow(dead_code)]
#[inline]
pub fn frame_telemetry() -> FrameTelemetry {
    FrameTelemetry {
        frame: TELEMETRY_FRAME.load(Ordering::Relaxed),
        logic_render_us: TELEMETRY_LOGIC_RENDER_US.load(Ordering::Relaxed),
        flush_us: TELEMETRY_FLUSH_US.load(Ordering::Relaxed),
        max_logic_render_us: TELEMETRY_MAX_LOGIC_RENDER_US.load(Ordering::Relaxed),
    }
}

/// Edge transition emitted by a debounced digital button probe.
pub enum Action {
    Pressed,
    Released,
}

/// Stateful falling/rising edge detector for an active-low pull-up switch.
#[derive(Default)]
pub struct Input {
    on: bool,
}

impl Input {
    fn probe<F>(&mut self, f: F) -> Option<Action>
    where
        F: FnOnce() -> bool,
    {
        if f() {
            if !self.on {
                self.on = true;
                return Some(Action::Pressed);
            }
        } else if self.on {
            self.on = false;
            return Some(Action::Released);
        }
        None
    }
}

/// Aggregates the 5-way directional switch GPIO pins and their edge detectors
/// so sub-frame polling slices can scan all inputs cleanly.
struct Buttons<D, R, U, L, C> {
    down_pin: D,
    right_pin: R,
    up_pin: U,
    left_pin: L,
    center_pin: C,
    down: Input,
    right: Input,
    up: Input,
    left: Input,
    center: Input,
}

impl<D, R, U, L, C> Buttons<D, R, U, L, C>
where
    D: InputPin,
    R: InputPin,
    U: InputPin,
    L: InputPin,
    C: InputPin,
{
    fn new(down_pin: D, right_pin: R, up_pin: U, left_pin: L, center_pin: C) -> Self {
        Self {
            down_pin,
            right_pin,
            up_pin,
            left_pin,
            center_pin,
            down: Input::default(),
            right: Input::default(),
            up: Input::default(),
            left: Input::default(),
            center: Input::default(),
        }
    }

    /// Probes all 5 active-low switches once and forwards newly pressed edges to `scene`.
    #[inline]
    fn poll(&mut self, scene: &mut ActiveScene) {
        if let Some(Action::Pressed) = self.down.probe(|| self.down_pin.is_low().unwrap_or(false)) {
            scene.on_button(Button::Down);
        }
        if let Some(Action::Pressed) =
            self.right.probe(|| self.right_pin.is_low().unwrap_or(false))
        {
            scene.on_button(Button::Right);
        }
        if let Some(Action::Pressed) = self.up.probe(|| self.up_pin.is_low().unwrap_or(false)) {
            scene.on_button(Button::Up);
        }
        if let Some(Action::Pressed) = self.left.probe(|| self.left_pin.is_low().unwrap_or(false)) {
            scene.on_button(Button::Left);
        }
        if let Some(Action::Pressed) =
            self.center.probe(|| self.center_pin.is_low().unwrap_or(false))
        {
            scene.on_button(Button::Center);
        }
    }
}

#[entry]
fn main() -> ! {
    let mut pac = pac::Peripherals::take().unwrap();

    // Configure system clocks, PLLs, 1 MHz hardware timer, and ROSC entropy source.
    let mut watchdog = Watchdog::new(pac.WATCHDOG);
    let clocks = init_clocks_and_plls(
        XOSC_CRYSTAL_FREQ,
        pac.XOSC,
        pac.CLOCKS,
        pac.PLL_SYS,
        pac.PLL_USB,
        &mut pac.RESETS,
        &mut watchdog,
    )
    .ok()
    .unwrap();

    let timer = Timer::new(pac.TIMER, &mut pac.RESETS, &clocks);
    let mut delay = timer.count_down();
    let rosc = RingOscillator::new(pac.ROSC).initialize();

    // Configure single-cycle IO bank pins.
    let sio = Sio::new(pac.SIO);
    let pins = Pins::new(
        pac.IO_BANK0,
        pac.PADS_BANK0,
        sio.gpio_bank0,
        &mut pac.RESETS,
    );

    // Configure SH1106 64x128 (Rotate270) OLED over 400 kHz I2C1.
    let i2c = I2C::i2c1(
        pac.I2C1,
        pins.gp26.into_pull_type().into_function(), // sda
        pins.gp27.into_pull_type().into_function(), // scl
        400.kHz(),
        &mut pac.RESETS,
        clocks.peripheral_clock.freq(),
    );
    let mut display = display::init(i2c);

    // Bundle the 5-way active-low input pins into a single polling unit.
    let mut buttons = Buttons::new(
        pins.gp0.into_pull_up_input(), // down
        pins.gp1.into_pull_up_input(), // right
        pins.gp3.into_pull_up_input(), // up
        pins.gp7.into_pull_up_input(), // left
        pins.gp8.into_pull_up_input(), // center
    );

    // Claim `.bss`-backed scene union without stack-allocating large game buffers.
    let scene = take_scene();
    let mut random = Random::new(rosc);

    let mut frame_counter: u32 = 0;
    let mut max_logic_render_us: u32 = 0;

    loop {
        // 1. Measure CPU time spent updating game state and rasterizing the framebuffer.
        let t0 = timer.get_counter().ticks();
        scene.tick(&mut random);
        display.clear();
        scene.render(&mut display);
        let t1 = timer.get_counter().ticks();

        // 2. Measure blocking I2C1 transfer time (~23 ms for 1,024 bytes at 400 kHz).
        display.flush().unwrap();
        let t2 = timer.get_counter().ticks();

        let logic_render_us = t1.wrapping_sub(t0) as u32;
        let flush_us = t2.wrapping_sub(t1) as u32;
        if logic_render_us > max_logic_render_us {
            max_logic_render_us = logic_render_us;
        }
        frame_counter = frame_counter.wrapping_add(1);
        record_telemetry(frame_counter, logic_render_us, flush_us, max_logic_render_us);

        // 3. Poll immediately after the ~23 ms I2C flush so presses started mid-transfer
        //    are captured right away while preserving >= 5 ms separation from prior polls.
        buttons.poll(scene);

        // 4. Wait 50 ms across 10 x 5 ms slices, scanning GPIO edges at 200 Hz.
        for _ in 0..POLL_SLICES_PER_FRAME {
            delay.start(POLL_SLICE_MS.millis());
            let _ = nb::block!(delay.wait());
            buttons.poll(scene);
        }
    }
}
