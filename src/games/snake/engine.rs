#![allow(dead_code)]

use super::config::{
    BITFIELD_WORDS, Dir, GridPos, MAX_SUBSTEPS_PER_TICK, PLAY_MAX_X, PLAY_MAX_Y, PLAY_MIN_X,
    PLAY_MIN_Y, PLAY_WIDTH, PLAYABLE_CELLS, Q8_8_FRAC_MASK, RING_CAPACITY, RING_MASK,
    SPAWN_HEAD_X, SPAWN_HEAD_Y, SnakeConfig, WallMode,
};
use crate::random::Random;
use rand_core::RngCore;

/// Playable interior bitmask for columns `x = 1..=31` inside the low `u32` word of a 64-px row.
/// Bit `0` (`x = 0`, left fatal border wall) is masked out.
const ROW_PLAYABLE_LO_MASK: u32 = 0xFFFF_FFFE;

/// Playable interior bitmask for columns `x = 32..=62` inside the high `u32` word of a 64-px row.
/// Bit `31` (`x = 63`, right fatal border wall) is masked out.
const ROW_PLAYABLE_HI_MASK: u32 = 0x7FFF_FFFF;

/// Number of fast multiply-shift random coordinate draws attempted before falling back
/// to the deterministic `O(232 words)` free-cell bitfield scan.
const FAST_FOOD_TRIES: u8 = 4;

// Compile-time check that the two 32-bit row masks cover exactly `PLAY_WIDTH` (62) columns.
static_assertions::const_assert_eq!(
    (ROW_PLAYABLE_LO_MASK.count_ones() + ROW_PLAYABLE_HI_MASK.count_ones()) as u16,
    PLAY_WIDTH
);

/// Specific cause of death recorded on `GameStatus::GameOver` for HUD/overlay diagnostics.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum DeathReason {
    /// Snake head attempted to step onto `x == 0`, `x == 63`, `y == 10`, or `y == 127`.
    Wall,
    /// Snake head attempted to step onto an active body pixel (excluding a retiring tail pixel).
    SelfCollision,
}

/// High-level lifecycle state of a Snake run.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameStatus {
    /// Active run processing `1-px` atomic micro-steps each frame tick.
    Playing,
    /// Every playable `1x1` cell (`7,192` pixels) is occupied by the snake.
    Won,
    /// Run ended at the exact pixel pre-impact; waiting for Center button retry or hardware reset.
    GameOver(DeathReason),
}

/// Pure, HAL-independent `1x1`-pixel Snake state machine (~17.1 KB static footprint).
///
/// Designed for zero-allocation in-place mutation inside `SCENE_STORAGE` (`.bss`) so
/// entering or restarting Snake never creates multi-kilobyte temporaries on the Cortex-M0+ stack.
pub struct SnakeEngine {
    /// Circular buffer of active snake coordinates ordered from `tail_idx` to `head_idx`.
    /// Power-of-two capacity (`8,192`) enables 1-cycle `& RING_MASK` index wrapping.
    segments: [GridPos; RING_CAPACITY],
    /// `64 x 128 = 8,192`-bit occupancy bitmap (`1,024` bytes) mirroring active body pixels
    /// for `O(1)` self-collision tests and word-parallel food spawning.
    occupied: [u32; BITFIELD_WORDS],
    /// Active gameplay rules (speed, growth, wall mode, food footprint).
    config: SnakeConfig,
    /// Current dynamic speed in `Q8.8` pixels/tick (starts at `config.speed_q8_8`).
    current_speed_q8_8: u16,
    /// Fractional `Q8.8` sub-pixel accumulator preserved across frame ticks (`0..=255`).
    phase_q8_8: u16,
    /// Current 0-based index into `config.sleep_curve` (`0` = `SPD:1`).
    speed_tier: u8,
    /// Countdown of food pickups remaining before `speed_tier` advances (zero division).
    foods_until_speedup: u8,
    /// Ring buffer index (`0..8192`) of the current snake head segment.
    head_idx: u16,
    /// Number of active body pixels currently stored in `segments` (`0..=7192`).
    len: u16,
    /// Remaining pixels of lazy tail growth queued from recent food pickups.
    pending_growth: u16,
    /// Direction of the most recently executed `1-px` micro-step.
    dir: Dir,
    /// Non-overwriting 2-slot turn FIFO consumed at most 1 entry per `1-px` micro-step.
    turn_queue: [Option<Dir>; 2],
    /// Current center coordinate of the active food item.
    food: GridPos,
    /// Total food items consumed in the current run.
    score: u32,
    /// Current lifecycle status (`Playing`, `Won`, or `GameOver`).
    status: GameStatus,
    /// Count of outer frame ticks processed in the current run.
    ticks: u32,
    /// Number of `1-px` micro-steps executed during the most recent `tick()` call.
    last_substeps: u8,
}

// Compile-time SRAM guard: verify `SnakeEngine` fits cleanly within an 18 KB budget.
static_assertions::const_assert!(core::mem::size_of::<SnakeEngine>() <= 18 * 1024);

impl SnakeEngine {
    /// Creates an inert, zeroed `SnakeEngine` suitable for `const` `.bss` placement.
    /// Call [`Self::init_in_place`] when transitioning into Snake so initialization writes
    /// directly into `.bss` memory without copying `17.1 KB` across the call stack.
    pub const fn empty() -> Self {
        Self {
            segments: [GridPos::new(0, 0); RING_CAPACITY],
            occupied: [0u32; BITFIELD_WORDS],
            config: SnakeConfig::DEFAULT,
            current_speed_q8_8: SnakeConfig::DEFAULT.speed_q8_8,
            phase_q8_8: 0,
            speed_tier: 0,
            foods_until_speedup: SnakeConfig::DEFAULT.foods_per_speedup,
            head_idx: 0,
            len: 0,
            pending_growth: 0,
            dir: Dir::Right,
            turn_queue: [None, None],
            food: GridPos::new(SPAWN_HEAD_X, SPAWN_HEAD_Y),
            score: 0,
            status: GameStatus::Playing,
            ticks: 0,
            last_substeps: 0,
        }
    }

    /// Initializes a `SnakeEngine` directly at `ptr` in `.bss` without allocating a `17.1 KB`
    /// temporary on the Cortex-M0+ call stack.
    ///
    /// # Safety
    /// `ptr` must be valid for writes of `size_of::<SnakeEngine>()` bytes, properly aligned,
    /// and exclusively owned for the duration of this call.
    pub unsafe fn init_at_ptr<R: RngCore>(
        ptr: *mut Self,
        config: SnakeConfig,
        random: &mut Random<R>,
    ) {
        unsafe {
            // Zero the struct directly in `.bss` (`memset`), initializing all `16 KB` of
            // `GridPos` (`u8, u8`) ring slots and `1 KB` of `u32` occupancy words in place.
            core::ptr::write_bytes(ptr, 0, 1);

            // Explicitly initialize every scalar, struct, and enum field via raw field
            // projection before forming `&mut Self`, avoiding any enum layout assumptions.
            (&raw mut (*ptr).config).write(config);
            (&raw mut (*ptr).current_speed_q8_8).write(config.speed_q8_8);
            (&raw mut (*ptr).phase_q8_8).write(0);
            (&raw mut (*ptr).speed_tier).write(0);
            (&raw mut (*ptr).foods_until_speedup).write(config.foods_per_speedup);
            (&raw mut (*ptr).head_idx).write(0);
            (&raw mut (*ptr).len).write(0);
            (&raw mut (*ptr).pending_growth).write(0);
            (&raw mut (*ptr).dir).write(Dir::Right);
            (&raw mut (*ptr).turn_queue).write([None, None]);
            (&raw mut (*ptr).food).write(GridPos::new(SPAWN_HEAD_X, SPAWN_HEAD_Y));
            (&raw mut (*ptr).score).write(0);
            (&raw mut (*ptr).status).write(GameStatus::Playing);
            (&raw mut (*ptr).ticks).write(0);
            (&raw mut (*ptr).last_substeps).write(0);

            (*ptr).init_in_place(config, random);
        }
    }

    /// Initializes a fresh run directly in-place using `config` and hardware entropy from `random`.
    /// Only touches the `1 KB` occupancy bitmap and the active `initial_length` ring slots.
    pub fn init_in_place<R: RngCore>(&mut self, config: SnakeConfig, random: &mut Random<R>) {
        debug_assert!(config.is_valid());
        self.reset_with_config(config, random);
    }

    /// Restarts the game in-place using the current `SnakeConfig`.
    pub fn reset_in_place<R: RngCore>(&mut self, random: &mut Random<R>) {
        let config = self.config;
        self.reset_with_config(config, random);
    }

    /// Shared in-place reset routine writing only active initial segments and clearing `occupied`.
    fn reset_with_config<R: RngCore>(&mut self, config: SnakeConfig, random: &mut Random<R>) {
        self.occupied.fill(0);
        self.config = config;
        self.current_speed_q8_8 = config.speed_q8_8;
        self.phase_q8_8 = 0;
        self.speed_tier = 0;
        self.foods_until_speedup = config.foods_per_speedup;
        self.pending_growth = 0;
        self.dir = Dir::Right;
        self.turn_queue = [None, None];
        self.score = 0;
        self.status = GameStatus::Playing;
        self.ticks = 0;
        self.last_substeps = 0;

        // Clamp initial length defensively so horizontal spawn `[tail_x..=SPAWN_HEAD_X]`
        // always stays strictly inside `[PLAY_MIN_X..=SPAWN_HEAD_X]`.
        let max_spawn_len = (SPAWN_HEAD_X - PLAY_MIN_X + 1) as u16;
        let init_len = config.initial_length.clamp(2, max_spawn_len);
        let tail_x = SPAWN_HEAD_X - (init_len as u8) + 1;

        for i in 0..init_len {
            let pos = GridPos::new(tail_x + (i as u8), SPAWN_HEAD_Y);
            self.segments[i as usize] = pos;
            self.set_occupied(pos);
        }

        self.len = init_len;
        self.head_idx = init_len - 1;

        if !self.spawn_food(random) {
            self.status = GameStatus::Won;
        }
    }

    /// Custom deterministic initializer for unit tests to place arbitrary body layouts and food
    /// without depending on PRNG state.
    pub(crate) fn init_custom(
        &mut self,
        config: SnakeConfig,
        body_tail_to_head: &[GridPos],
        dir: Dir,
        food: GridPos,
    ) {
        assert!(
            !body_tail_to_head.is_empty() && body_tail_to_head.len() <= PLAYABLE_CELLS as usize
        );

        self.occupied.fill(0);
        self.config = config;
        self.current_speed_q8_8 = config.speed_q8_8;
        self.phase_q8_8 = 0;
        self.speed_tier = 0;
        self.foods_until_speedup = config.foods_per_speedup;
        self.pending_growth = 0;
        self.dir = dir;
        self.turn_queue = [None, None];
        self.score = 0;
        self.status = GameStatus::Playing;
        self.ticks = 0;
        self.last_substeps = 0;

        for (idx, &pos) in body_tail_to_head.iter().enumerate() {
            debug_assert!(pos.is_playable());
            self.segments[idx] = pos;
            self.set_occupied(pos);
        }

        self.len = body_tail_to_head.len() as u16;
        self.head_idx = self.len - 1;
        self.food = food;
    }

    /// Overrides the active food coordinate for deterministic test scenarios.
    #[inline]
    pub(crate) fn set_food(&mut self, food: GridPos) {
        self.food = food;
    }

    /// Enqueues a requested cardinal turn into the 2-slot FIFO.
    ///
    /// Each incoming direction is validated against the *effective* direction it will follow
    /// (`turn_queue[1]`, else `turn_queue[0]`, else `self.dir`), rejecting duplicate presses
    /// and 180-degree reversals so rapid perpendicular double-taps (`Right -> Up -> Left`)
    /// execute cleanly across two consecutive `1-px` micro-steps.
    pub fn queue_dir(&mut self, requested: Dir) {
        if self.status != GameStatus::Playing {
            return;
        }

        let reference = if let Some(second) = self.turn_queue[1] {
            second
        } else if let Some(first) = self.turn_queue[0] {
            first
        } else {
            self.dir
        };

        if requested == reference || requested.is_opposite(reference) {
            return;
        }

        if self.turn_queue[0].is_none() {
            self.turn_queue[0] = Some(requested);
        } else if self.turn_queue[1].is_none() {
            self.turn_queue[1] = Some(requested);
        }
    }

    /// Advances the simulation by one outer frame tick, executing `N` atomic `1-px` micro-steps
    /// according to the `Q8.8` fixed-point speed accumulator.
    ///
    /// Returns the number of micro-steps actually executed before completion or impact.
    pub fn tick<R: RngCore>(&mut self, random: &mut Random<R>) -> u8 {
        if self.status != GameStatus::Playing || self.len == 0 {
            self.last_substeps = 0;
            return 0;
        }

        self.ticks = self.ticks.wrapping_add(1);

        let accum = self.phase_q8_8.saturating_add(self.current_speed_q8_8);
        let raw_steps = (accum >> 8) as u8;
        self.phase_q8_8 = accum & Q8_8_FRAC_MASK;

        let target_steps = raw_steps.min(MAX_SUBSTEPS_PER_TICK);
        let mut executed: u8 = 0;

        for _ in 0..target_steps {
            if self.status != GameStatus::Playing {
                break;
            }
            executed += 1;
            self.step_one_pixel(random);
        }

        self.last_substeps = executed;
        executed
    }

    /// Executes a single atomic `1-px` movement step with exact wall, tail-chase, self-occupancy,
    /// and food pickup checks. Leaves `segments` and `occupied` completely unmodified if the
    /// candidate pixel causes a fatal impact.
    fn step_one_pixel<R: RngCore>(&mut self, random: &mut Random<R>) {
        // 1. Consume at most one buffered turn for this 1-px micro-step.
        if let Some(next_dir) = self.pop_turn() {
            if !next_dir.is_opposite(self.dir) {
                self.dir = next_dir;
            }
        }

        // 2. Compute candidate head pixel and evaluate perimeter walls.
        let head = self.head_pos();
        let next_pos = match self.config.wall_mode {
            WallMode::Fatal => {
                let candidate = self.dir.step_raw(head);
                if candidate.is_wall() {
                    self.status = GameStatus::GameOver(DeathReason::Wall);
                    return;
                }
                candidate
            }
            WallMode::Wrap => self.dir.step_wrapping(head),
        };

        // 3. Determine whether the current tail pixel will vacate its cell on this step.
        //    When `pending_growth == 0`, stepping directly onto the retiring tail pixel is legal.
        let retiring_tail = if self.pending_growth == 0 {
            Some(self.tail_pos())
        } else {
            None
        };

        // 4. O(1) self-collision check BEFORE mutating ring indices or occupancy bits,
        //    preserving the exact pre-impact body silhouette on `GameOver`.
        if self.is_occupied(next_pos) && Some(next_pos) != retiring_tail {
            self.status = GameStatus::GameOver(DeathReason::SelfCollision);
            return;
        }

        // 5. Commit tail retirement or lazy growth.
        if let Some(tail_pos) = retiring_tail {
            self.clear_occupied(tail_pos);
        } else {
            self.pending_growth -= 1;
            self.len += 1;
        }

        // 6. Commit new head coordinate in O(1) using bitwise ring wrap (`& 8191`).
        self.head_idx = (self.head_idx + 1) & RING_MASK;
        self.segments[self.head_idx as usize] = next_pos;
        self.set_occupied(next_pos);

        // 7. Check board-full victory condition.
        if self.len >= PLAYABLE_CELLS {
            self.status = GameStatus::Won;
            return;
        }

        // 8. Check food pickup on this exact 1-px micro-step.
        if self.hits_food(next_pos) {
            self.score = self.score.saturating_add(1);
            self.pending_growth = self
                .pending_growth
                .saturating_add(self.config.growth_per_food);

            // Apply optional per-food Q8.8 speed ramp (`0` in v1).
            if self.config.speed_ramp_q8_8 > 0 {
                self.current_speed_q8_8 = self
                    .current_speed_q8_8
                    .saturating_add(self.config.speed_ramp_q8_8)
                    .min(self.config.max_speed_q8_8);
            }

            // Apply Option A variable frame-sleep ramp (zero division on Cortex-M0+).
            // Apply Option A perceptual lookup-table ramp (zero division on Cortex-M0+).
            let max_tier = self.config.sleep_curve.len().saturating_sub(1);
            if self.config.foods_per_speedup > 0 && (self.speed_tier as usize) < max_tier {
                self.foods_until_speedup = self.foods_until_speedup.saturating_sub(1);
                if self.foods_until_speedup == 0 {
                    self.speed_tier = self.speed_tier.saturating_add(1);
                    self.foods_until_speedup = self.config.foods_per_speedup;
                }
            }

            if !self.spawn_food(random) {
                self.status = GameStatus::Won;
            }
        }
    }

    /// Pops one turn from the front of the 2-slot FIFO, shifting slot 1 into slot 0.
    #[inline]
    fn pop_turn(&mut self) -> Option<Dir> {
        let first = self.turn_queue[0];
        self.turn_queue[0] = self.turn_queue[1];
        self.turn_queue[1] = None;
        first
    }

    /// Returns `true` if `pos` touches the active food target (`1x1` pixel when `food_extent == 0`,
    /// expanded by `magnet_radius` in Manhattan distance once `speed_level() >= magnet_min_speed_level`).
    #[inline]
    fn hits_food(&self, pos: GridPos) -> bool {
        let magnet = if self.is_magnet_active() {
            self.config.magnet_radius
        } else {
            0
        };
        let radius = self.config.food_extent.saturating_add(magnet);
        if radius == 0 {
            pos == self.food
        } else {
            let dx = pos.x.abs_diff(self.food.x);
            let dy = pos.y.abs_diff(self.food.y);
            dx.saturating_add(dy) <= radius
        }
    }

    /// Verifies that placing food centered at `center` stays inside playable bounds
    /// and does not overlap any occupied snake pixel.
    #[inline]
    fn can_place_food(&self, center: GridPos) -> bool {
        if !center.is_playable() || self.is_occupied(center) {
            return false;
        }
        if self.config.food_extent == 1 {
            let up = GridPos::new(center.x, center.y - 1);
            let down = GridPos::new(center.x, center.y + 1);
            let left = GridPos::new(center.x - 1, center.y);
            let right = GridPos::new(center.x + 1, center.y);
            up.is_playable()
                && down.is_playable()
                && left.is_playable()
                && right.is_playable()
                && !self.is_occupied(up)
                && !self.is_occupied(down)
                && !self.is_occupied(left)
                && !self.is_occupied(right)
        } else {
            true
        }
    }

    /// Places `self.food` on an unoccupied playable coordinate in strictly bounded time
    /// using 32-bit multiply-shift range mapping (zero software division on Cortex-M0+).
    ///
    /// Returns `false` only when all `7,192` playable pixels are occupied (`Won`).
    pub fn spawn_food<R: RngCore>(&mut self, random: &mut Random<R>) -> bool {
        if self.len >= PLAYABLE_CELLS {
            return false;
        }

        let ext = self.config.food_extent.min(1);
        let min_x = PLAY_MIN_X + ext;
        let max_x = PLAY_MAX_X - ext;
        let min_y = PLAY_MIN_Y + ext;
        let max_y = PLAY_MAX_Y - ext;
        let span_x = (max_x - min_x + 1) as u32;
        let span_y = (max_y - min_y + 1) as u32;

        // 1. Fast path: up to 4 candidate draws packed across 2 `u64` squeezes.
        //    Each 16-bit chunk maps into `0..span` via `(r16 * span) >> 16` (1-cycle MULS + LSRS).
        let mut entropy = 0u64;
        for attempt in 0..FAST_FOOD_TRIES {
            if (attempt & 1) == 0 {
                entropy = random.squeeze();
            } else {
                entropy >>= 32;
            }

            let rx = (entropy & 0xFFFF) as u32;
            let ry = ((entropy >> 16) & 0xFFFF) as u32;
            let x = min_x + (((rx * span_x) >> 16) as u8);
            let y = min_y + (((ry * span_y) >> 16) as u8);
            let candidate = GridPos::new(x, y);

            if self.can_place_food(candidate) {
                self.food = candidate;
                return true;
            }
        }

        // 2. Deterministic bounded fallback (`<= 232` u32 words = ~28 us worst-case at 125 MHz):
        //    Pick `target` in `0..free_cells` and scan inverted occupancy words row by row.
        let free_cells = PLAYABLE_CELLS - self.len;
        let r16 = (random.squeeze() & 0xFFFF) as u32;
        let mut target = ((r16 * (free_cells as u32)) >> 16) as u16;

        for y in PLAY_MIN_Y..=PLAY_MAX_Y {
            let word_base = (y as usize) << 1;

            // Columns `x = 1..=31`
            let free_lo = (!self.occupied[word_base]) & ROW_PLAYABLE_LO_MASK;
            let count_lo = free_lo.count_ones() as u16;
            if target < count_lo {
                let x = nth_set_bit(free_lo, target);
                self.food = GridPos::new(x, y);
                return true;
            }
            target -= count_lo;

            // Columns `x = 32..=62`
            let free_hi = (!self.occupied[word_base + 1]) & ROW_PLAYABLE_HI_MASK;
            let count_hi = free_hi.count_ones() as u16;
            if target < count_hi {
                let x = 32 + nth_set_bit(free_hi, target);
                self.food = GridPos::new(x, y);
                return true;
            }
            target -= count_hi;
        }

        false
    }

    // ========================================================================
    // Ring Buffer & Bitfield Helpers (Zero Division / Zero Multiplication)
    // ========================================================================

    /// Computes the ring buffer index of the oldest active segment (the tail).
    #[inline(always)]
    fn tail_idx(&self) -> u16 {
        self.head_idx.wrapping_add(1).wrapping_sub(self.len) & RING_MASK
    }

    /// Returns `true` if `pos` is currently marked as occupied by the snake's body.
    #[inline(always)]
    pub fn is_occupied(&self, pos: GridPos) -> bool {
        let (word, mask) = pos.bit_slot();
        (self.occupied[word] & mask) != 0
    }

    /// Marks `pos` as occupied in the `1 KB` bitfield.
    #[inline(always)]
    fn set_occupied(&mut self, pos: GridPos) {
        let (word, mask) = pos.bit_slot();
        self.occupied[word] |= mask;
    }

    /// Clears `pos` in the `1 KB` bitfield.
    #[inline(always)]
    fn clear_occupied(&mut self, pos: GridPos) {
        let (word, mask) = pos.bit_slot();
        self.occupied[word] &= !mask;
    }

    // ========================================================================
    // Read-Only Accessors for Renderer, HUD Telemetry, and Unit Tests
    // ========================================================================

    /// Returns the active snake body as up to two contiguous slices `(first, second)`
    /// ordered from tail to head, enabling zero-modulo framebuffer plotting in `render.rs`.
    #[inline]
    pub fn body_slices(&self) -> (&[GridPos], &[GridPos]) {
        if self.len == 0 {
            return (&[], &[]);
        }
        let tail = self.tail_idx() as usize;
        let head = self.head_idx as usize;
        if tail <= head {
            (&self.segments[tail..=head], &[])
        } else {
            (&self.segments[tail..RING_CAPACITY], &self.segments[..=head])
        }
    }

    /// Current head coordinate (caller assumes `len > 0`, returning `(0, 0)` only on `empty()`).
    #[inline]
    pub fn head_pos(&self) -> GridPos {
        if self.len == 0 {
            GridPos::new(0, 0)
        } else {
            self.segments[self.head_idx as usize]
        }
    }

    /// Current tail coordinate (caller assumes `len > 0`, returning `(0, 0)` only on `empty()`).
    #[inline]
    pub fn tail_pos(&self) -> GridPos {
        if self.len == 0 {
            GridPos::new(0, 0)
        } else {
            self.segments[self.tail_idx() as usize]
        }
    }

    #[inline]
    pub const fn status(&self) -> GameStatus {
        self.status
    }

    #[inline]
    pub const fn score(&self) -> u32 {
        self.score
    }

    #[inline]
    pub const fn len(&self) -> u16 {
        self.len
    }

    #[inline]
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    #[inline]
    pub const fn pending_growth(&self) -> u16 {
        self.pending_growth
    }

    #[inline]
    pub const fn dir(&self) -> Dir {
        self.dir
    }

    #[inline]
    pub const fn food(&self) -> GridPos {
        self.food
    }

    #[inline]
    pub const fn config(&self) -> &SnakeConfig {
        &self.config
    }

    #[inline]
    pub const fn current_speed_q8_8(&self) -> u16 {
        self.current_speed_q8_8
    }

    /// Returns the number of `5 ms` sleep slices `main.rs` should wait after flushing this frame.
    /// Indexes `config.sleep_curve` while `Playing`, and drops back to the standard
    /// `50 ms` (`10` slices) idle cadence on `GameOver` / `Won`.
    #[inline]
    pub const fn sleep_slices(&self) -> u8 {
        match self.status {
            GameStatus::Playing => {
                let idx = self.speed_tier as usize;
                if idx < self.config.sleep_curve.len() {
                    self.config.sleep_curve[idx]
                } else {
                    0
                }
            }
            GameStatus::Won | GameStatus::GameOver(_) => crate::games::DEFAULT_FRAME_SLEEP_SLICES,
        }
    }

    /// Returns the 1-based arcade speed level (`1..=config.sleep_curve.len()`) for the HUD.
    #[inline]
    pub const fn speed_level(&self) -> u8 {
        self.speed_tier.saturating_add(1)
    }

    /// Returns `true` when magnetic food intake is active at the current speed tier.
    #[inline(always)]
    pub const fn is_magnet_active(&self) -> bool {
        self.config.magnet_radius > 0
            && self.config.magnet_min_speed_level > 0
            && self.speed_level() >= self.config.magnet_min_speed_level
    }

    #[inline]
    pub const fn ticks(&self) -> u32 {
        self.ticks
    }

    #[inline]
    pub const fn last_substeps(&self) -> u8 {
        self.last_substeps
    }
}

/// Returns the bit index (`0..=31`) of the `n`-th set bit (`0`-indexed) inside `word`.
/// Uses Kernighan's lowest-set-bit clear (`word &= word - 1`) in at most `31` iterations.
#[inline]
fn nth_set_bit(mut word: u32, mut n: u16) -> u8 {
    while n > 0 {
        word &= word - 1;
        n -= 1;
    }
    word.trailing_zeros() as u8
}
