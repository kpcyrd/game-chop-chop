pub mod assets;
pub mod config;
pub mod engine;
pub mod render;

use self::engine::FlappyEngine;
use crate::games::{Button, GameId, GameMeta};
use crate::random::Random;
use core::fmt::Debug;
use embedded_graphics::{draw_target::DrawTarget, pixelcolor::BinaryColor};
use rand_core::RngCore;

/// Catalog metadata registered in `crate::games::GAMES` for the boot-time Launcher.
pub const META: GameMeta = GameMeta {
    id: GameId::FlappyNerd,
    title: "FLAPPY NERD",
    subtitle: "2027 EDITION",
};

/// Top-level Flappy Nerd scene initialized in-place inside `SCENE_STORAGE` (`.bss`).
/// Wraps the `< 512 B` zero-allocation `FlappyEngine` and `64x128` monochrome renderer.
pub struct FlappyNerdGame {
    engine: FlappyEngine,
}

impl FlappyNerdGame {
    /// Initializes `FlappyNerdGame` directly at `ptr` in `.bss` with zero stack-copy overhead.
    ///
    /// # Safety
    /// `ptr` must be valid for writes of `size_of::<FlappyNerdGame>()` bytes, properly aligned,
    /// and exclusively owned.
    pub unsafe fn init_at_ptr<R: RngCore>(ptr: *mut Self, _random: &mut Random<R>) {
        unsafe {
            core::ptr::write_bytes(ptr, 0, 1);
            (*ptr).engine.init_title();
        }
    }

    /// Frame pacing: `1` slice (`5 ms` -> `~33.3 FPS`) during `Playing` and `Dying`,
    /// `10` slices (`50 ms`) while idling on `Title` or `GameOver`.
    #[inline]
    pub const fn frame_sleep_slices(&self) -> u8 {
        self.engine.frame_sleep_slices()
    }

    /// Forwards 5-way directional + center edges into the active screen (`Title`, `Playing`, `GameOver`).
    #[inline]
    pub fn on_button(&mut self, button: Button) {
        self.engine.on_button(button);
    }

    /// Advances fixed-timestep `Q8.8` physics, twists, particles, or idle Title entropy stirring.
    #[inline]
    pub fn tick<R: RngCore>(&mut self, random: &mut Random<R>) {
        self.engine.tick(random);
    }

    /// Rasterizes the active Flappy Nerd frame (with Light/Dark inversion & screen shake) into `display`.
    #[inline]
    pub fn render<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        render::render(&self.engine, display);
    }
}
