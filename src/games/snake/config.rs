#![allow(dead_code)]

use crate::display::{SCREEN_HEIGHT, SCREEN_WIDTH};

// ============================================================================
// Portrait Screen & Playfield Geometry (64x128 Rotate270 SH1106)
// ============================================================================

/// Physical width in pixels of the rotated portrait framebuffer (`x in 0..64`).
pub const SCREEN_W: u8 = 64;

/// Physical height in pixels of the rotated portrait framebuffer (`y in 0..128`).
pub const SCREEN_H: u8 = 128;

/// Log2 of `SCREEN_W` (`2^6 = 64`), enabling `(y << 6) | x` bitfield indexing
/// without software multiplication on Cortex-M0+.
pub const ROW_SHIFT: u8 = 6;

/// Top Y coordinate of the 10-pixel-tall HUD bar (`y in 0..10`).
/// Fits `FONT_5X8` score text cleanly above the fatal top border wall.
pub const HUD_TOP_Y: u8 = 0;

/// Height in pixels reserved at the top of the portrait screen for HUD text.
pub const HUD_HEIGHT: u8 = 10;

/// Left fatal border wall X coordinate (`1 px` thick).
pub const WALL_LEFT_X: u8 = 0;

/// Right fatal border wall X coordinate (`1 px` thick).
pub const WALL_RIGHT_X: u8 = SCREEN_W - 1; // 63

/// Top fatal border wall Y coordinate (`1 px` thick, immediately below the HUD).
pub const WALL_TOP_Y: u8 = HUD_HEIGHT; // 10

/// Bottom fatal border wall Y coordinate (`1 px` thick).
pub const WALL_BOTTOM_Y: u8 = SCREEN_H - 1; // 127

/// Minimum playable interior X coordinate (`1..=62`).
pub const PLAY_MIN_X: u8 = WALL_LEFT_X + 1; // 1

/// Maximum playable interior X coordinate (`1..=62`).
pub const PLAY_MAX_X: u8 = WALL_RIGHT_X - 1; // 62

/// Minimum playable interior Y coordinate (`11..=126`).
pub const PLAY_MIN_Y: u8 = WALL_TOP_Y + 1; // 11

/// Maximum playable interior Y coordinate (`11..=126`).
pub const PLAY_MAX_Y: u8 = WALL_BOTTOM_Y - 1; // 126

/// Playable interior width in `1x1` pixels (`62 px`).
pub const PLAY_WIDTH: u16 = (PLAY_MAX_X - PLAY_MIN_X + 1) as u16;

/// Playable interior height in `1x1` pixels (`116 px`).
pub const PLAY_HEIGHT: u16 = (PLAY_MAX_Y - PLAY_MIN_Y + 1) as u16;

/// Total count of playable `1x1` interior pixels (`62 * 116 = 7,192` cells).
pub const PLAYABLE_CELLS: u16 = PLAY_WIDTH * PLAY_HEIGHT;

/// Default horizontal spawn coordinate for the snake's head (centered in `1..=62`).
pub const SPAWN_HEAD_X: u8 = PLAY_MIN_X + ((PLAY_WIDTH as u8) / 2) - 1; // 31

/// Default vertical spawn coordinate for the snake's head (centered in `11..=126`).
pub const SPAWN_HEAD_Y: u8 = PLAY_MIN_Y + ((PLAY_HEIGHT as u8) / 2) - 1; // 68

// ============================================================================
// Static Zero-Allocation Buffer Constants
// ============================================================================

/// Power-of-two capacity (`2^13 = 8,192`) for the snake body ring buffer.
/// Exceeds `PLAYABLE_CELLS` (`7,192`) so a snake filling 100% of the board never overflows.
pub const RING_CAPACITY: usize = 8192;

/// Bitwise wrap mask (`0x1FFF`) replacing `% 8192` division with a 1-cycle `AND` on Cortex-M0+.
pub const RING_MASK: u16 = (RING_CAPACITY - 1) as u16;

/// Number of 32-bit words in the full-screen occupancy bitfield (`8,192 bits / 32 = 256` words = `1 KB`).
pub const BITFIELD_WORDS: usize = ((SCREEN_W as usize) * (SCREEN_H as usize)) / 32;

// ============================================================================
// Q8.8 Fixed-Point Speed Constants (No FPU Required)
// ============================================================================

/// `1.0` pixel per frame tick in unsigned `Q8.8` fixed-point representation (`256`).
pub const Q8_8_ONE: u16 = 1 << 8;

/// Fractional mask (`0x00FF`) used to retain sub-pixel phase across ticks.
pub const Q8_8_FRAC_MASK: u16 = 0x00FF;

/// Hard upper bound on atomic `1-px` micro-steps executed in a single frame tick
/// so custom future configs can never starve frame rendering.
pub const MAX_SUBSTEPS_PER_TICK: u8 = 16;

/// Default perceptual `5 ms` sleep-slice curve stored in XIP flash (`.rodata`, zero SRAM).
/// Because the blocking `400 kHz` I2C flush adds a fixed `~25 ms` floor per frame, dropping
/// `10 ms` early (`8 -> 6 -> 4`) and `5 ms` late (`3 -> 2 -> 1 -> 0`) produces even
/// `~13–22%` speed jumps across `SPD:1` (`~15.4 px/s`) through `SPD:7` (`~40 px/s` ceiling).
pub const DEFAULT_SLEEP_CURVE: [u8; 7] = [8, 6, 4, 3, 2, 1, 0];

// ============================================================================
// Core Coordinate, Direction, and Rule Types
// ============================================================================

/// Packed 2-byte `1x1` pixel coordinate on the `64x128` portrait grid.
/// Kept strictly 2 bytes (`[GridPos; 8192]` = `16,384 B`) with zero struct padding.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GridPos {
    pub x: u8,
    pub y: u8,
}

impl GridPos {
    /// Creates a new `1x1` grid coordinate.
    #[inline(always)]
    pub const fn new(x: u8, y: u8) -> Self {
        Self { x, y }
    }

    /// Returns `true` if this coordinate lies on or outside the fatal perimeter walls.
    #[inline(always)]
    pub const fn is_wall(self) -> bool {
        self.x <= WALL_LEFT_X
            || self.x >= WALL_RIGHT_X
            || self.y <= WALL_TOP_Y
            || self.y >= WALL_BOTTOM_Y
    }

    /// Returns `true` if this coordinate lies strictly inside the playable `62x116` interior.
    #[inline(always)]
    pub const fn is_playable(self) -> bool {
        self.x >= PLAY_MIN_X
            && self.x <= PLAY_MAX_X
            && self.y >= PLAY_MIN_Y
            && self.y <= PLAY_MAX_Y
    }

    /// Maps `(x, y)` in `0..64 x 0..128` to `(word_index, bit_mask)` inside `[u32; 256]`.
    /// Uses shifts and masks exclusively—zero multiplication or division instructions.
    #[inline(always)]
    pub const fn bit_slot(self) -> (usize, u32) {
        let linear = ((self.y as usize) << ROW_SHIFT) | (self.x as usize);
        let word = linear >> 5;
        let mask = 1u32 << (linear & 31);
        (word, mask)
    }
}

/// Cardinal movement direction for `1-px` atomic micro-steps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    /// Returns `true` if `other` is a direct 180-degree reversal of `self`.
    #[inline(always)]
    pub const fn is_opposite(self, other: Self) -> bool {
        matches!(
            (self, other),
            (Self::Up, Self::Down)
                | (Self::Down, Self::Up)
                | (Self::Left, Self::Right)
                | (Self::Right, Self::Left)
        )
    }

    /// Steps `pos` by exactly `1` pixel in this direction using saturating `u8` arithmetic.
    /// Callers check `WallMode` boundaries against the returned coordinate.
    #[inline(always)]
    pub const fn step_raw(self, pos: GridPos) -> GridPos {
        match self {
            Self::Up => GridPos::new(pos.x, pos.y.saturating_sub(1)),
            Self::Down => GridPos::new(pos.x, pos.y.saturating_add(1)),
            Self::Left => GridPos::new(pos.x.saturating_sub(1), pos.y),
            Self::Right => GridPos::new(pos.x.saturating_add(1), pos.y),
        }
    }

    /// Steps `pos` by `1` pixel and wraps across the playable interior edges (`1..=62`, `11..=126`).
    /// Provided for future `WallMode::Wrap` variants without altering the micro-step loop.
    #[inline(always)]
    pub const fn step_wrapping(self, pos: GridPos) -> GridPos {
        match self {
            Self::Up => {
                let ny = if pos.y <= PLAY_MIN_Y {
                    PLAY_MAX_Y
                } else {
                    pos.y - 1
                };
                GridPos::new(pos.x, ny)
            }
            Self::Down => {
                let ny = if pos.y >= PLAY_MAX_Y {
                    PLAY_MIN_Y
                } else {
                    pos.y + 1
                };
                GridPos::new(pos.x, ny)
            }
            Self::Left => {
                let nx = if pos.x <= PLAY_MIN_X {
                    PLAY_MAX_X
                } else {
                    pos.x - 1
                };
                GridPos::new(nx, pos.y)
            }
            Self::Right => {
                let nx = if pos.x >= PLAY_MAX_X {
                    PLAY_MIN_X
                } else {
                    pos.x + 1
                };
                GridPos::new(nx, pos.y)
            }
        }
    }
}

/// Perimeter collision policy.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WallMode {
    /// Touching `x == 0`, `x == 63`, `y == 10`, or `y == 127` ends the game immediately.
    Fatal,
    /// Crossing an interior edge wraps to the opposite edge (reserved for future modes).
    Wrap,
}

/// Visual presentation mode for the food target on the 1-bpp monochrome SH1106 OLED.
/// All animated variants use a 16-frame power-of-two cycle (`ticks & 0x0F`, ~1.18 s period)
/// so frame phase checks execute with a 1-cycle bitwise `AND` and zero software division.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FoodEffect {
    /// Always illuminated (`16/16` frames ON). Default for v1 maximum `1x1` tracking clarity.
    Steady,
    /// High-duty-cycle wink (`14/16` frames ON, `2/16` frames OFF = ~148 ms wink) that catches
    /// peripheral vision without hiding the `1x1` alignment coordinate long enough to miss turns.
    SubtleBlink,
    /// Keeps the `1x1` center pixel steady-on `16/16` frames while briefly pulsing a 1-px
    /// cardinal cross halo for `3/16` frames (~220 ms beacon; clipped against walls and body).
    Pulse,
}

/// Compile-time and runtime configurable parameters for Snake gameplay.
/// Designed so speed scaling, wall wrapping, or larger food targets can be toggled
/// later without changing `engine.rs` data structures.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SnakeConfig {
    /// Initial movement speed in `Q8.8` pixels per tick (`256` = `1.0 px/tick`, parity-free).
    pub speed_q8_8: u16,
    /// Incremental `Q8.8` speed added per food eaten (`0` = keep strict `1 px/frame`).
    pub speed_ramp_q8_8: u16,
    /// Maximum `Q8.8` speed ceiling when `speed_ramp_q8_8 > 0`.
    pub max_speed_q8_8: u16,
    /// Ordered lookup table of `5 ms` frame-sleep slices from `SPD:1` to max speed.
    /// Lives in `.rodata` flash; pass a 1-element slice (e.g. `&[8]`) for constant pace.
    pub sleep_curve: &'static [u8],
    /// Number of food pickups required to advance one tier in `sleep_curve` (`0` = stay at `SPD:1`).
    pub foods_per_speedup: u8,
    /// Starting contiguous pixel length of the snake (`8 px` horizontal body for v1).
    pub initial_length: u16,
    /// Number of pixels lazily appended via `pending_growth` per food pickup (`4 px` for v1).
    pub growth_per_food: u16,
    /// Half-extent of the food target (`0` = strict `1x1` single pixel; `1` = `3x3` cross).
    pub food_extent: u8,
    /// Monochrome visual effect applied when drawing the food target (`Steady` for v1).
    pub food_effect: FoodEffect,
    /// Border collision behavior (`WallMode::Fatal` for v1).
    pub wall_mode: WallMode,
    /// Minimum 1-based HUD speed level (`SPD:<n>`) at which magnetic food intake activates
    /// (`0` disables the magnet; default `4` enables it for `SPD:4..=7`, >= ~25 px/s).
    pub magnet_min_speed_level: u8,
    /// Additional Manhattan pickup radius in pixels when the magnet is active (`1` = 1-px
    /// cardinal lane forgiveness; zero FPU/division via `abs_diff`).
    pub magnet_radius: u8,
}

impl SnakeConfig {
    /// Classic v1 configuration:
    /// - Strict `1.0 px/frame` (`Q8.8 = 256`, zero frame-parity skipping)
    /// - Nonlinear sleep-slice lookup table (`8 -> 6 -> 4 -> 3 -> 2 -> 1 -> 0`),
    ///   stepping up every 2 food pickups (`SPD:1` -> `SPD:7` at score `12+`)
    /// - `8 px` starting body, `+4 px` growth per `1x1` steady-on food, fatal walls
    /// - 1-px magnetic food intake kicking in at `SPD:4+`
    pub const DEFAULT: Self = Self {
        speed_q8_8: Q8_8_ONE,
        speed_ramp_q8_8: 0,
        max_speed_q8_8: Q8_8_ONE,
        sleep_curve: &DEFAULT_SLEEP_CURVE,
        foods_per_speedup: 2,
        initial_length: 8,
        growth_per_food: 4,
        food_extent: 0,
        food_effect: FoodEffect::Steady,
        wall_mode: WallMode::Fatal,
        magnet_min_speed_level: 4,
        magnet_radius: 1,
    };

    /// Constructs a constant-speed configuration from whole pixels per tick (`1..=MAX_SUBSTEPS_PER_TICK`).
    pub const fn from_pixels_per_tick(pixels_per_tick: u8) -> Self {
        let speed = (pixels_per_tick as u16) * Q8_8_ONE;
        Self {
            speed_q8_8: speed,
            max_speed_q8_8: speed,
            ..Self::DEFAULT
        }
    }

    /// Overrides the base `Q8.8` speed (raising `max_speed_q8_8` if needed).
    pub const fn with_speed_q8_8(mut self, speed_q8_8: u16) -> Self {
        self.speed_q8_8 = speed_q8_8;
        if self.max_speed_q8_8 < speed_q8_8 {
            self.max_speed_q8_8 = speed_q8_8;
        }
        self
    }

    /// Configures progressive per-food `Q8.8` acceleration up to `max_speed_q8_8`.
    pub const fn with_speed_ramp_q8_8(mut self, ramp_q8_8: u16, max_speed_q8_8: u16) -> Self {
        self.speed_ramp_q8_8 = ramp_q8_8;
        self.max_speed_q8_8 = max_speed_q8_8;
        self
    }

    /// Configures Option A variable frame-sleep slicing (`initial_slices` -> `min_slices`,
    /// stepping down by `1` slice = `5 ms` every `foods_per_speedup` pickups).
    /// Configures Option A variable frame-sleep slicing via a flash-resident lookup table,
    /// advancing one tier every `foods_per_speedup` pickups (`0` locks pace at tier 0).
    pub const fn with_sleep_curve(
        mut self,
        sleep_curve: &'static [u8],
        foods_per_speedup: u8,
    ) -> Self {
        self.sleep_curve = sleep_curve;
        self.foods_per_speedup = foods_per_speedup;
        self
    }

    /// Overrides how many pixels the snake grows after eating one food item.
    pub const fn with_growth_per_food(mut self, growth_per_food: u16) -> Self {
        self.growth_per_food = growth_per_food;
        self
    }

    /// Overrides the food target radius (`0` = `1x1` pixel, `1` = `3x3` cross).
    pub const fn with_food_extent(mut self, food_extent: u8) -> Self {
        self.food_extent = food_extent;
        self
    }

    /// Overrides the food visual animation (`Steady`, `SubtleBlink`, or `Pulse`).
    pub const fn with_food_effect(mut self, food_effect: FoodEffect) -> Self {
        self.food_effect = food_effect;
        self
    }

    /// Overrides the border wall behavior (`Fatal` vs `Wrap`).
    pub const fn with_wall_mode(mut self, wall_mode: WallMode) -> Self {
        self.wall_mode = wall_mode;
        self
    }

    /// Configures magnetic food intake (`min_speed_level = 0` or `radius = 0` disables it).
    pub const fn with_magnet(mut self, min_speed_level: u8, radius: u8) -> Self {
        self.magnet_min_speed_level = min_speed_level;
        self.magnet_radius = radius;
        self
    }

    /// Verifies that speed bounds and horizontal spawn clearance inside `PLAY_MIN_X..=SPAWN_HEAD_X`
    /// cannot underflow or stall the micro-step loop.
    pub const fn is_valid(&self) -> bool {
        let max_horizontal_spawn_len = (SPAWN_HEAD_X - PLAY_MIN_X + 1) as u16; // 31 px
        let max_speed_allowed = (MAX_SUBSTEPS_PER_TICK as u16) * Q8_8_ONE;

        self.speed_q8_8 > 0
            && self.speed_q8_8 <= self.max_speed_q8_8
            && self.max_speed_q8_8 <= max_speed_allowed
            && !self.sleep_curve.is_empty()
            && self.initial_length >= 2
            && self.initial_length <= max_horizontal_spawn_len
            && self.growth_per_food >= 1
            && self.food_extent <= 1
            && self.magnet_radius <= 2
    }
}

impl Default for SnakeConfig {
    #[inline]
    fn default() -> Self {
        Self::DEFAULT
    }
}

// ============================================================================
// Compile-Time Hardware & SRAM Invariants
// ============================================================================

// Ensure portrait dimensions stay synchronized with `src/display.rs` (Rotate270).
static_assertions::const_assert_eq!(SCREEN_W as i32, SCREEN_WIDTH);
static_assertions::const_assert_eq!(SCREEN_H as i32, SCREEN_HEIGHT);

// Ensure bit-shift indexing `(y << ROW_SHIFT) | x` matches `SCREEN_W == 64`.
static_assertions::const_assert_eq!(1usize << ROW_SHIFT, SCREEN_W as usize);

// Ensure `GridPos` is strictly 2 bytes so `[GridPos; 8192]` costs 16,384 bytes with 0 padding.
static_assertions::const_assert_eq!(core::mem::size_of::<GridPos>(), 2);
static_assertions::const_assert_eq!(
    core::mem::size_of::<[GridPos; RING_CAPACITY]>(),
    16 * 1024
);

// Ensure power-of-two ring buffer strictly exceeds all playable 1x1 interior coordinates.
static_assertions::const_assert!(RING_CAPACITY.is_power_of_two());
static_assertions::const_assert!(RING_CAPACITY > PLAYABLE_CELLS as usize);

// Ensure bitfield covers all 64 * 128 = 8,192 screen pixels (256 u32 words = 1,024 bytes).
static_assertions::const_assert_eq!(
    BITFIELD_WORDS * 32,
    (SCREEN_W as usize) * (SCREEN_H as usize)
);

// Validate default v1 SnakeConfig rules at compile time.
static_assertions::const_assert!(!DEFAULT_SLEEP_CURVE.is_empty());
static_assertions::const_assert!(SnakeConfig::DEFAULT.is_valid());
