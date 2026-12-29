pub mod config;
pub mod engine;
pub mod render;

use self::config::{Dir, SnakeConfig};
use self::engine::{GameStatus, SnakeEngine};
use crate::games::{Button, GameId, GameMeta};
use crate::random::Random;
use core::fmt::Debug;
use embedded_graphics::{draw_target::DrawTarget, pixelcolor::BinaryColor};
use rand_core::RngCore;

/// Catalog metadata registered in `crate::games::GAMES` for the boot-time Launcher.
pub const META: GameMeta = GameMeta {
    id: GameId::Snake,
    title: "SNAKE",
    subtitle: "1X1 PIXEL RUN",
};

/// Top-level Snake scene implementing the firmware's modular game conventions.
/// Holds the `~17.1 KB` zero-allocation `SnakeEngine` directly inside `SCENE_STORAGE` (`.bss`).
pub struct SnakeGame {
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
            (&raw mut (*ptr).restart_requested).write(false);
            SnakeEngine::init_at_ptr(&raw mut (*ptr).engine, config, random);
        }
    }

    /// Routes 5-way directional edges into the engine's 2-slot turn FIFO.
    /// Pressing `Button::Center` toggles live `logic_render_us` HUD telemetry while playing,
    /// or triggers an instant in-place restart when `GameOver` or `Won` is displayed.
    pub fn on_button(&mut self, button: Button) {
        match button {
            Button::Up => self.engine.queue_dir(Dir::Up),
            Button::Down => self.engine.queue_dir(Dir::Down),
            Button::Left => self.engine.queue_dir(Dir::Left),
            Button::Right => self.engine.queue_dir(Dir::Right),
            Button::Center => {
                if self.engine.status() == GameStatus::Playing {
                    self.engine.toggle_debug_hud();
                } else {
                    self.restart_requested = true;
                }
            }
        }
    }

    /// Executes pending quick-restarts or advances one outer frame of `Q8.8` `1-px` sub-steps.
    pub fn tick<R: RngCore>(&mut self, random: &mut Random<R>) {
        if self.restart_requested {
            self.restart_requested = false;
            self.engine.reset_in_place(random);
            return;
        }
        let _ = self.engine.tick(random);
    }

    /// Rasterizes the HUD, walls, food, snake body, and end-of-run modal into `display`.
    pub fn render<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        let logic_render_us = crate::frame_telemetry().logic_render_us;
        render::render(&self.engine, logic_render_us, display);
    }
}
