pub mod config;
pub mod engine;
pub mod intro;
pub mod render;

use self::config::{Dir, SnakeConfig};
use self::engine::{GameStatus, SnakeEngine};
use self::intro::Intro;
use crate::games::{Button, DEFAULT_FRAME_SLEEP_SLICES, GameId, GameMeta};
use crate::random::Random;
use core::fmt::Debug;
use embedded_graphics::{draw_target::DrawTarget, pixelcolor::BinaryColor};
use rand_core::RngCore;

/// Catalog metadata registered in `crate::games::GAMES` for the boot-time Launcher.
pub const META: GameMeta = GameMeta {
    id: GameId::Snake,
    title: "SNAKE",
    subtitle: "FANGTASTIC",
};

/// Top-level Snake scene implementing the firmware's modular game conventions.
/// Holds the `~17.1 KB` zero-allocation `SnakeEngine` directly inside `SCENE_STORAGE` (`.bss`)
/// alongside the Chop-Chop-style `Intro` screen without copying state across the stack.
pub struct SnakeGame {
    intro: Intro,
    in_intro: bool,
    engine: SnakeEngine,
    /// Latches a Center-button press on the `GameOver` / `Won` modal during sub-frame GPIO
    /// polling so `tick()` can re-seed food placement with `&mut Random<R>` on the next frame.
    restart_requested: bool,
}

impl SnakeGame {
    /// Initializes `SnakeGame` with `SnakeConfig::DEFAULT` directly at `ptr` in `.bss`,
    /// avoiding any `17.1 KB` temporary on the Cortex-M0+ stack when launching from the menu.
    ///
    /// # Safety
    /// `ptr` must be valid for writes of `size_of::<SnakeGame>()` bytes, properly aligned,
    /// and exclusively owned.
    pub unsafe fn init_at_ptr<R: RngCore>(ptr: *mut Self, random: &mut Random<R>) {
        unsafe {
            Self::init_at_ptr_with_config(ptr, SnakeConfig::DEFAULT, random);
        }
    }

    /// Initializes `SnakeGame` with a custom `SnakeConfig` directly at `ptr` in `.bss`
    /// (ready for future difficulty, speed-ramp, or `FoodEffect` selector options).
    ///
    /// # Safety
    /// `ptr` must be valid for writes of `size_of::<SnakeGame>()` bytes, properly aligned,
    /// and exclusively owned.
    pub unsafe fn init_at_ptr_with_config<R: RngCore>(
        ptr: *mut Self,
        config: SnakeConfig,
        random: &mut Random<R>,
    ) {
        unsafe {
            (&raw mut (*ptr).intro).write(Intro::new());
            (&raw mut (*ptr).in_intro).write(true);
            (&raw mut (*ptr).restart_requested).write(false);
            SnakeEngine::init_at_ptr(&raw mut (*ptr).engine, config, random);
        }
    }

    /// Returns the number of `5 ms` frame-sleep slices desired for the current state:
    /// standard `10` slices (`50 ms`) on `Intro` / `GameOver`, ramping `8 -> 0` while playing.
    #[inline]
    pub fn frame_sleep_slices(&self) -> u8 {
        if self.in_intro {
            DEFAULT_FRAME_SLEEP_SLICES
        } else {
            self.engine.sleep_slices()
        }
    }

    /// Routes 5-way directional edges into `Intro` (matching Chop-Chop's Down/Right/Center
    /// start convention) or into the engine's 2-slot turn FIFO during gameplay.
    pub fn on_button(&mut self, button: Button) {
        if self.in_intro {
            match button {
                Button::Down => self.intro.button_down(),
                Button::Right => self.intro.button_right(),
                Button::Center => self.intro.button_center(),
                Button::Up | Button::Left => {}
            }
            return;
        }

        match button {
            Button::Up => self.engine.queue_dir(Dir::Up),
            Button::Down => self.engine.queue_dir(Dir::Down),
            Button::Left => self.engine.queue_dir(Dir::Left),
            Button::Right => self.engine.queue_dir(Dir::Right),
            Button::Center => {
                if self.engine.status() != GameStatus::Playing {
                    self.restart_requested = true;
                }
            }
        }
    }

    /// Advances either the Intro entropy stirrer, a quick-restart, or one `1-px` game frame.
    pub fn tick<R: RngCore>(&mut self, random: &mut Random<R>) {
        if self.in_intro {
            random.absorb();
            if self.intro.start {
                self.in_intro = false;
                self.engine.reset_in_place(random);
            }
            return;
        }

        if self.restart_requested {
            self.restart_requested = false;
            self.engine.reset_in_place(random);
            return;
        }
        let _ = self.engine.tick(random);
    }

    /// Rasterizes either the Snake Intro screen or the active playfield/modal into `display`.
    pub fn render<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        if self.in_intro {
            self.intro.render(display);
        } else {
            render::render(&self.engine, display);
        }
    }
}
