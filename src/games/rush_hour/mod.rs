pub mod config;
pub mod engine;
pub mod intro;
pub mod render;
pub mod solver;

use self::config::Difficulty;
use self::engine::{EngineAction, RushHourEngine};
use self::intro::Intro;
use self::solver::{PuzzleGenerator, SolverWorkspace};
use crate::games::{Button, DEFAULT_FRAME_SLEEP_SLICES, GameId, GameMeta};
use crate::random::Random;
use core::fmt::Debug;
use embedded_graphics::{draw_target::DrawTarget, pixelcolor::BinaryColor};
use rand_core::RngCore;

/// Catalog metadata registered in `crate::games::GAMES` for the boot-time Launcher.
pub const META: GameMeta = GameMeta {
    id: GameId::RushHour,
    title: "RUSH HOUR",
    subtitle: "SLIDE PUZZLE",
};

/// Number of exact native-32-bit BFS candidate evaluations executed per cooperative frame.
/// At ~2–3 ms per 32-bit BFS evaluation on the 125 MHz Cortex-M0+, `10` evaluations (~25 ms)
/// balances the ~25 ms 400 kHz I2C OLED flush for ~180+ boards/sec and smooth progress bars.
const GEN_BATCH_EVALS: u8 = 10;

/// Active screen state (`Intro -> ModeSelect -> Generating -> Playing`).
#[derive(Clone, Copy, PartialEq, Eq)]
enum Screen {
    Intro,
    ModeSelect,
    Generating,
    Playing,
}

/// Top-level Rush Hour scene holding the `96 KB` `.bss` BFS solver workspace and playable engine.
pub struct RushHourGame {
    intro: Intro,
    screen: Screen,
    selected_mode: Difficulty,
    has_loaded_once: bool,
    start_generation: bool,
    workspace: SolverWorkspace,
    generator: PuzzleGenerator,
    engine: RushHourEngine,
}

impl RushHourGame {
    /// Initializes `RushHourGame` directly at `ptr` inside `SCENE_STORAGE` (`.bss`),
    /// zeroing the `96 KB` `SolverWorkspace` in place via `write_bytes` so zero multi-KB
    /// temporaries are ever placed on the Cortex-M0+ call stack.
    ///
    /// # Safety
    /// `ptr` must be valid for writes of `size_of::<RushHourGame>()` bytes, properly aligned,
    /// and exclusively owned.
    pub unsafe fn init_at_ptr<R: RngCore>(ptr: *mut Self, _random: &mut Random<R>) {
        unsafe {
            core::ptr::write_bytes(ptr, 0, 1);
            (&raw mut (*ptr).intro).write(Intro::new());
            (&raw mut (*ptr).screen).write(Screen::Intro);
            (&raw mut (*ptr).selected_mode).write(Difficulty::DEFAULT);
            (&raw mut (*ptr).has_loaded_once).write(false);
            (&raw mut (*ptr).start_generation).write(false);
            (&raw mut (*ptr).generator).write(PuzzleGenerator::idle());
            (&raw mut (*ptr).engine).write(RushHourEngine::empty());
        }
    }

    /// Drops frame sleep to `0` slices while `Generating` so BFS batches run at maximum
    /// throughput between OLED progress refreshes; restores `50 ms` on all menu/gameplay screens.
    #[inline]
    pub fn frame_sleep_slices(&self) -> u8 {
        match self.screen {
            Screen::Generating => 0,
            Screen::Intro | Screen::ModeSelect | Screen::Playing => DEFAULT_FRAME_SLEEP_SLICES,
        }
    }

    /// Routes 5-way directional edges into Intro, Mode Selector (`Medium` default), or Playing.
    pub fn on_button(&mut self, button: Button) {
        match self.screen {
            Screen::Intro => match button {
                Button::Down => self.intro.button_down(),
                Button::Right => self.intro.button_right(),
                Button::Center => self.intro.button_center(),
                Button::Up | Button::Left => {}
            },
            Screen::ModeSelect => match button {
                Button::Up => self.selected_mode = self.selected_mode.prev(),
                Button::Down => self.selected_mode = self.selected_mode.next(),
                Button::Center => {
                    if self.has_loaded_once && self.selected_mode != self.engine.difficulty() {
                        self.engine.reset_streak();
                    }
                    self.start_generation = true;
                    self.screen = Screen::Generating;
                }
                Button::Left | Button::Right => {}
            },
            Screen::Generating => {
                // Ignore buttons while BFS generation is actively running.
            }
            Screen::Playing => match self.engine.on_button(button) {
                EngineAction::None => {}
                EngineAction::GenerateNext => {
                    self.start_generation = true;
                    self.screen = Screen::Generating;
                }
                EngineAction::ChangeMode => {
                    self.screen = Screen::ModeSelect;
                }
            },
        }
    }

    /// Advances the active screen and runs cooperative BFS batches during `Generating`.
    pub fn tick<R: RngCore>(&mut self, random: &mut Random<R>) {
        random.absorb();

        match self.screen {
            Screen::Intro => {
                if self.intro.start {
                    self.screen = Screen::ModeSelect;
                    self.selected_mode = Difficulty::DEFAULT;
                }
            }
            Screen::ModeSelect => {}
            Screen::Generating => {
                if self.start_generation {
                    self.start_generation = false;
                    self.generator.start(self.selected_mode, random);
                }
                if let Some(puzzle) =
                    self.generator
                        .step_batch(&mut self.workspace, random, GEN_BATCH_EVALS)
                {
                    self.engine.load_puzzle(&puzzle);
                    self.has_loaded_once = true;
                    self.screen = Screen::Playing;
                }
            }
            Screen::Playing => {
                self.engine.tick();
            }
        }
    }

    /// Rasterizes the active Rush Hour screen into the `64 x 128` SH1106 framebuffer.
    pub fn render<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        match self.screen {
            Screen::Intro => self.intro.render(display),
            Screen::ModeSelect => render::render_mode_select(self.selected_mode, display),
            Screen::Generating => render::render_generating(&self.generator, display),
            Screen::Playing => render::render_playing(&self.engine, display),
        }
    }
}
