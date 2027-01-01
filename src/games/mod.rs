pub mod chop_chop;
pub mod flappy_nerd;
pub mod rush_hour;
pub mod snake;

use crate::launcher::Launcher;
use crate::random::Random;
use core::fmt::Debug;
use core::mem::ManuallyDrop;
use embedded_graphics::{draw_target::DrawTarget, pixelcolor::BinaryColor};
use rand_core::RngCore;

/// Unified 5-way directional + center button events forwarded from `main.rs`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    Up,
    Down,
    Left,
    Right,
    Center,
}

/// Unique identifier for each compiled game module.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameId {
    ChopChop,
    Snake,
    RushHour,
    FlappyNerd,
}

/// Static descriptor displayed on the boot-time portrait Launcher cards.
#[derive(Clone, Copy, Debug)]
pub struct GameMeta {
    pub id: GameId,
    pub title: &'static str,
    pub subtitle: &'static str,
}

/// Static game catalog read by the boot-time Launcher.
/// To register a new game:
/// 1. Create `src/games/<name>/mod.rs` exposing `META`, `on_button`, `tick`, `render`.
/// 2. Add a variant to `GameId`, `SceneTag`, and `ScenePayload`, then append `<name>::META` here.
pub const GAMES: &[GameMeta] = &[
    chop_chop::META,
    snake::META,
    rush_hour::META,
    flappy_nerd::META,
];

/// Default `5 ms` frame-sleep slice count (`10 * 5 ms = 50 ms`) shared by Launcher and Chop-Chop.
pub const DEFAULT_FRAME_SLEEP_SLICES: u8 = 10;

/// Discriminant tag tracking which variant inside `ScenePayload` is currently initialized.
#[derive(Clone, Copy, PartialEq, Eq)]
enum SceneTag {
    Launcher,
    ChopChop,
    Snake,
    RushHour,
    FlappyNerd,
}

/// `.bss`-resident union sharing SRAM across mutually exclusive scenes so total memory
/// scales to the single largest active game rather than the sum of all games, while
/// allowing raw-pointer in-place initialization with zero multi-KB stack copies.
union ScenePayload {
    launcher: ManuallyDrop<Launcher>,
    chop_chop: ManuallyDrop<chop_chop::ChopChop>,
    snake: ManuallyDrop<snake::SnakeGame>,
    rush_hour: ManuallyDrop<rush_hour::RushHourGame>,
    flappy_nerd: ManuallyDrop<flappy_nerd::FlappyNerdGame>,
}

/// Top-level state machine owning the active screen in `.bss` (`SCENE_STORAGE`).
pub struct ActiveScene {
    tag: SceneTag,
    payload: ScenePayload,
}

// Compile-time SRAM guard: cap the mutually exclusive scene union at 112 KB of the
// RP2040's 264 KB SRAM (reserving headroom for Rush Hour's 96 KB zero-alloc BFS solver
// while leaving >145 KB free for stack, framebuffer, and peripherals).
static_assertions::const_assert!(core::mem::size_of::<ActiveScene>() <= 112 * 1024);

// Compile-time proof that no scene variant requires Drop glue on scene transitions.
static_assertions::const_assert!(!core::mem::needs_drop::<Launcher>());
static_assertions::const_assert!(!core::mem::needs_drop::<chop_chop::ChopChop>());
static_assertions::const_assert!(!core::mem::needs_drop::<snake::SnakeGame>());
static_assertions::const_assert!(!core::mem::needs_drop::<rush_hour::RushHourGame>());
static_assertions::const_assert!(!core::mem::needs_drop::<flappy_nerd::FlappyNerdGame>());

impl ActiveScene {
    /// Creates the boot-time scene starting in `Launcher` inside static `.bss` memory.
    pub const fn new() -> Self {
        Self {
            tag: SceneTag::Launcher,
            payload: ScenePayload {
                launcher: ManuallyDrop::new(Launcher::new()),
            },
        }
    }

    /// Transitions into the chosen game directly inside `.bss`.
    fn launch<R: RngCore>(&mut self, id: GameId, random: &mut Random<R>) {
        match id {
            GameId::ChopChop => {
                self.payload.chop_chop = ManuallyDrop::new(chop_chop::ChopChop::new(random));
                self.tag = SceneTag::ChopChop;
            }
            GameId::Snake => {
                // SAFETY: `self.payload` is exclusively owned by `ActiveScene` in `.bss`.
                // `SnakeGame::init_at_ptr` initializes every byte and field in place before
                // `self.tag` switches to `SceneTag::Snake`, avoiding a 17.1 KB stack frame.
                unsafe {
                    let snake_ptr = (&raw mut self.payload.snake).cast::<snake::SnakeGame>();
                    snake::SnakeGame::init_at_ptr(snake_ptr, random);
                }
                self.tag = SceneTag::Snake;
            }
            GameId::RushHour => {
                // SAFETY: `self.payload` is exclusively owned by `ActiveScene` in `.bss`.
                // `RushHourGame::init_at_ptr` initializes every field in place before
                // `self.tag` switches to `SceneTag::RushHour`, avoiding multi-KB stack copies.
                unsafe {
                    let rush_ptr = (&raw mut self.payload.rush_hour).cast::<rush_hour::RushHourGame>();
                    rush_hour::RushHourGame::init_at_ptr(rush_ptr, random);
                }
                self.tag = SceneTag::RushHour;
            }
            GameId::FlappyNerd => {
                // SAFETY: `self.payload` is exclusively owned by `ActiveScene` in `.bss`.
                // `FlappyNerdGame::init_at_ptr` initializes every field in place before
                // `self.tag` switches to `SceneTag::FlappyNerd`.
                unsafe {
                    let flappy_ptr =
                        (&raw mut self.payload.flappy_nerd).cast::<flappy_nerd::FlappyNerdGame>();
                    flappy_nerd::FlappyNerdGame::init_at_ptr(flappy_ptr, random);
                }
                self.tag = SceneTag::FlappyNerd;
            }
        }
    }

    /// Dispatches a debounced button-press edge to the active scene.
    pub fn on_button(&mut self, button: Button) {
        // SAFETY: `self.tag` strictly matches the active initialized `self.payload` variant.
        unsafe {
            match self.tag {
                SceneTag::Launcher => (*self.payload.launcher).on_button(button),
                SceneTag::ChopChop => (*self.payload.chop_chop).on_button(button),
                SceneTag::Snake => (*self.payload.snake).on_button(button),
                SceneTag::RushHour => (*self.payload.rush_hour).on_button(button),
                SceneTag::FlappyNerd => (*self.payload.flappy_nerd).on_button(button),
            }
        }
    }

    /// Advances the active scene by one frame tick and performs any requested game launch.
    pub fn tick<R: RngCore>(&mut self, random: &mut Random<R>) {
        // SAFETY: `self.tag` strictly matches the active initialized `self.payload` variant,
        // and the `Launcher` borrow ends before `self.launch(...)` mutates `self.payload`.
        let chosen = unsafe {
            match self.tag {
                SceneTag::Launcher => {
                    let launcher = &mut *self.payload.launcher;
                    launcher.tick(random);
                    launcher.take_chosen_game()
                }
                SceneTag::ChopChop => {
                    (*self.payload.chop_chop).tick(random);
                    None
                }
                SceneTag::Snake => {
                    (*self.payload.snake).tick(random);
                    None
                }
                SceneTag::RushHour => {
                    (*self.payload.rush_hour).tick(random);
                    None
                }
                SceneTag::FlappyNerd => {
                    (*self.payload.flappy_nerd).tick(random);
                    None
                }
            }
        };

        if let Some(game_id) = chosen {
            self.launch(game_id, random);
        }
    }

    /// Renders the active scene into the `64x128` SH1106 framebuffer.
    pub fn render<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        // SAFETY: `self.tag` strictly matches the active initialized `self.payload` variant.
        unsafe {
            match self.tag {
                SceneTag::Launcher => (*self.payload.launcher).render(display),
                SceneTag::ChopChop => (*self.payload.chop_chop).render(display),
                SceneTag::Snake => (*self.payload.snake).render(display),
                SceneTag::RushHour => (*self.payload.rush_hour).render(display),
                SceneTag::FlappyNerd => (*self.payload.flappy_nerd).render(display),
            }
        }
    }

    /// Returns the number of `5 ms` post-flush polling slices requested by the active scene.
    /// Allows Snake to ramp pace and Rush Hour to drop to 0 slices while generating puzzles.
    #[inline]
    pub fn frame_sleep_slices(&self) -> u8 {
        // SAFETY: `self.tag` strictly matches the active initialized `self.payload` variant.
        unsafe {
            match self.tag {
                SceneTag::Launcher | SceneTag::ChopChop => DEFAULT_FRAME_SLEEP_SLICES,
                SceneTag::Snake => (*self.payload.snake).frame_sleep_slices(),
                SceneTag::RushHour => (*self.payload.rush_hour).frame_sleep_slices(),
                SceneTag::FlappyNerd => (*self.payload.flappy_nerd).frame_sleep_slices(),
            }
        }
    }
}
