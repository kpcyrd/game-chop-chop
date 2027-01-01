use super::config::{
    CEILING_Y, COLLECTIBLE_BONUS, COLLECTIBLE_H, COLLECTIBLE_W, CollectibleKind,
    DRIFT_AMPLITUDE_PX, DRIFT_SPEED_Q8_8, DRIFT_UNLOCK_SCORE, FLAP_ANIM_FRAMES, FLOOR_Y,
    GAP_MARGIN_BOTTOM, GAP_MARGIN_TOP, GLASS_CEILING_BONUS, GLASS_CEILING_UNLOCK_SCORE,
    GLASS_SHARD_COUNT, HITBOX_H, HITBOX_OFFSET_X, HITBOX_OFFSET_Y, HITBOX_W, HITSTOP_FRAMES,
    MAX_FALL_SPEED_Q8_8, PARTICLE_POOL_LEN, PILLAR_CAP_W, PILLAR_POOL_LEN, PILLAR_SPACING_X,
    PILLAR_W, PLAYER_SPAWN_Y, PLAYER_X_NORMAL, PLAYING_SLEEP_SLICES, Q8_8_SHIFT, SCREEN_W,
    SHAKE_FRAMES, SHAKE_OFFSETS, SKY_MAX_Y, SKY_MIN_Y, SNARKY_QUIPS, SecretMode, THEME_FLIP_STEP,
    TOAST_FRAMES, VIBE_EMOTES, VIBE_FRAMES,
};
use crate::games::{Button, DEFAULT_FRAME_SLEEP_SLICES};
use crate::random::Random;
use rand_core::RngCore;

/// Static capacity for simultaneously visible `8 x 8` Nerd Collectibles.
pub const COLLECTIBLE_POOL_LEN: usize = 2;

/// Canonical X spawn coordinate for the first obstacle at the start of a run (`~1.5 s` lead-in).
const FIRST_PILLAR_SPAWN_X: i32 = SCREEN_W + 14; // 78 px

/// Lifecycle state of the Flappy Nerd scene.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Title Screen accepting 2-step D-pad secret combos and `Center` to launch.
    Title,
    /// Active `~33.3 FPS` flight (`1` sleep slice = `5 ms`).
    Playing,
    /// Impact juice sequence: `HITSTOP_FRAMES` freeze (`~120 ms`) followed by `SHAKE_FRAMES` (`±2 px`).
    Dying,
    /// Post-run modal displaying snarky 2027 feminist quip, score, best, rank, and `RETRY` / `TITLE`.
    GameOver,
}

/// Action highlighted on the Game Over modal (`RETRY` pre-selected for 1-click replay).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GameOverChoice {
    Retry,
    Title,
}

/// Server-rack (`style == 0`) or book-stack (`style == 1`) obstacle pair in canonical coordinates.
#[derive(Clone, Copy, Debug)]
pub struct Pillar {
    pub active: bool,
    /// Left edge of the `8 px` core shaft in signed `Q8.8` sub-pixels (`i32` prevents `>127 px` wrap).
    pub x_q8_8: i32,
    /// Anchor top Y of the vertical gap opening before drift oscillation.
    pub base_gap_y: i16,
    /// Current vertical drift offset in `Q8.8` (`±4 px` range once `score >= 15`).
    pub drift_offset_q8_8: i16,
    /// Vertical drift velocity in `Q8.8` (`0` when stationary, `±64` when drifting).
    pub drift_vel_q8_8: i16,
    /// `true` once the player has cleared the pillar and earned `+1` point.
    pub passed: bool,
    /// `true` when an intact 1-px dashed "Glass Ceiling" spans this gap (`+2` pts on shatter).
    pub glass_ceiling: bool,
    /// Visual detail variant (`0` = server rack blades, `1` = stacked tech books).
    pub style: u8,
}

impl Pillar {
    pub const INACTIVE: Self = Self {
        active: false,
        x_q8_8: 0,
        base_gap_y: 44,
        drift_offset_q8_8: 0,
        drift_vel_q8_8: 0,
        passed: false,
        glass_ceiling: false,
        style: 0,
    };

    /// Current integer X coordinate of the `8 px` shaft in canonical left-to-right space.
    #[inline(always)]
    pub const fn x_px(&self) -> i32 {
        self.x_q8_8 >> Q8_8_SHIFT
    }

    /// Current integer top Y coordinate of the vertical gap opening (including drift).
    #[inline(always)]
    pub const fn gap_top_px(&self) -> i32 {
        (self.base_gap_y as i32) + ((self.drift_offset_q8_8 as i32) >> Q8_8_SHIFT)
    }
}

/// Active `8 x 8 px` Nerd Collectible (`Coffee`, `Tea`, `Book`, or `Laptop`).
#[derive(Clone, Copy, Debug)]
pub struct Collectible {
    pub active: bool,
    pub kind: CollectibleKind,
    pub x_q8_8: i32,
    pub y_px: i16,
}

impl Collectible {
    pub const INACTIVE: Self = Self {
        active: false,
        kind: CollectibleKind::Coffee,
        x_q8_8: 0,
        y_px: 60,
    };

    #[inline(always)]
    pub const fn x_px(&self) -> i32 {
        self.x_q8_8 >> Q8_8_SHIFT
    }
}

/// Lightweight `1 x 1` (or `2 x 1` shard) particle shared across flap dust, glass ceiling
/// shards, and collectible pickup sparkles.
#[derive(Clone, Copy, Debug)]
pub struct Particle {
    pub ttl: u8,
    pub x_q8_8: i32,
    pub y_q8_8: i32,
    pub vx_q8_8: i16,
    pub vy_q8_8: i16,
    /// `true` renders a `2 x 1` horizontal glass splinter; `false` renders a crisp `1 x 1` pixel.
    pub is_shard: bool,
}

impl Particle {
    pub const INACTIVE: Self = Self {
        ttl: 0,
        x_q8_8: 0,
        y_q8_8: 0,
        vx_q8_8: 0,
        vy_q8_8: 0,
        is_shard: false,
    };

    #[inline(always)]
    pub const fn x_px(&self) -> i32 {
        self.x_q8_8 >> Q8_8_SHIFT
    }

    #[inline(always)]
    pub const fn y_px(&self) -> i32 {
        self.y_q8_8 >> Q8_8_SHIFT
    }
}

/// Zero-allocation fixed-timestep Flappy Nerd simulation (`< 512 bytes` static `.bss` footprint).
pub struct FlappyEngine {
    phase: Phase,
    secret_mode: SecretMode,
    pending_combo_btn: Option<Button>,

    // Latched sub-frame button intents consumed deterministically inside `tick(random)`.
    start_queued: bool,
    flap_queued: bool,
    vibe_queued: bool,

    // Score, career rank persistence & zero-division 10-point Light/Dark theme tracking.
    score: u16,
    high_score: u16,
    is_new_best: bool,
    next_theme_flip: u16,
    light_mode: bool,

    // Frame counters & floor scroll phase.
    ticks: u16,
    floor_scroll_q8_8: i32,

    // Player Q8.8 vertical kinematics (canonical X is fixed at `PLAYER_X_NORMAL`).
    player_y_q8_8: i32,
    player_vy_q8_8: i32,
    flap_anim_timer: u8,

    // Collision juice timers (`Dying` phase).
    hitstop_timer: u8,
    shake_timer: u8,

    // Top HUD 0.8 s collectible status toast (`CAFFEINATED`, `COZY`, `RTFM!`, `SHIPPED!`).
    toast_timer: u8,
    toast_kind: CollectibleKind,

    // Floating `Right`-button cat-ear vibe emote (`"meow"`, `"<3"`, `":3"`, `"purr"`).
    vibe_timer: u8,
    vibe_emote_idx: u8,
    vibe_y_q8_8: i32,

    // Fixed-capacity entity & particle pools (zero heap).
    pillars: [Pillar; PILLAR_POOL_LEN],
    collectibles: [Collectible; COLLECTIBLE_POOL_LEN],
    pillars_until_item: u8,
    particles: [Particle; PARTICLE_POOL_LEN],
    particle_cursor: u8,

    // Game Over modal state.
    quip_idx: u8,
    gameover_choice: GameOverChoice,
}

// Compile-time SRAM guard: keep `FlappyEngine` compact (`<= 512 bytes`).
static_assertions::const_assert!(core::mem::size_of::<FlappyEngine>() <= 512);

impl FlappyEngine {
    /// Initializes a clean Title Screen session in-place (preserving `high_score = 0` on boot).
    pub fn init_title(&mut self) {
        self.phase = Phase::Title;
        self.secret_mode = SecretMode::Normal;
        self.pending_combo_btn = None;
        self.start_queued = false;
        self.flap_queued = false;
        self.vibe_queued = false;
        self.score = 0;
        self.high_score = 0;
        self.is_new_best = false;
        self.next_theme_flip = THEME_FLIP_STEP;
        self.light_mode = false;
        self.ticks = 0;
        self.floor_scroll_q8_8 = 0;
        self.player_y_q8_8 = PLAYER_SPAWN_Y << Q8_8_SHIFT;
        self.player_vy_q8_8 = 0;
        self.flap_anim_timer = 0;
        self.hitstop_timer = 0;
        self.shake_timer = 0;
        self.toast_timer = 0;
        self.toast_kind = CollectibleKind::Coffee;
        self.vibe_timer = 0;
        self.vibe_emote_idx = 0;
        self.vibe_y_q8_8 = 0;
        self.pillars = [Pillar::INACTIVE; PILLAR_POOL_LEN];
        self.collectibles = [Collectible::INACTIVE; COLLECTIBLE_POOL_LEN];
        self.pillars_until_item = 3;
        self.particles = [Particle::INACTIVE; PARTICLE_POOL_LEN];
        self.particle_cursor = 0;
        self.quip_idx = 0;
        self.gameover_choice = GameOverChoice::Retry;
    }

    /// Requests `1` sleep slice (`5 ms` -> `~30 ms` / `~33.3 FPS`) during active flight and
    /// collision shake, and `10` slices (`50 ms`) while idling on `Title` or `GameOver`.
    #[inline]
    pub const fn frame_sleep_slices(&self) -> u8 {
        match self.phase {
            Phase::Playing | Phase::Dying => PLAYING_SLEEP_SLICES,
            Phase::Title | Phase::GameOver => DEFAULT_FRAME_SLEEP_SLICES,
        }
    }

    /// Handles debounced 5-way button edges captured during sub-frame GPIO polling.
    pub fn on_button(&mut self, button: Button) {
        match self.phase {
            Phase::Title => match button {
                Button::Center => {
                    self.pending_combo_btn = None;
                    self.start_queued = true;
                }
                dpad => self.push_title_combo(dpad),
            },
            Phase::Playing => match button {
                Button::Center | Button::Up => {
                    self.flap_queued = true;
                }
                Button::Right => {
                    self.vibe_queued = true;
                }
                Button::Down | Button::Left => {}
            },
            Phase::Dying => {
                // Ignore inputs during the ~240 ms hitstop + screen-shake impact sequence
                // so frantic mid-crash flaps never accidentally dismiss the Game Over card!
            }
            Phase::GameOver => match button {
                Button::Up | Button::Down | Button::Left | Button::Right => {
                    self.gameover_choice = match self.gameover_choice {
                        GameOverChoice::Retry => GameOverChoice::Title,
                        GameOverChoice::Title => GameOverChoice::Retry,
                    };
                }
                Button::Center => match self.gameover_choice {
                    GameOverChoice::Retry => {
                        self.start_queued = true;
                    }
                    GameOverChoice::Title => {
                        self.phase = Phase::Title;
                        self.pending_combo_btn = None;
                        self.light_mode = false;
                    }
                },
            },
        }
    }

    /// Evaluates 2-step D-pad combos on the Title Screen (`UP,UP`, `LEFT,RIGHT`, `DOWN,DOWN`).
    fn push_title_combo(&mut self, dpad: Button) {
        if let Some(prev) = self.pending_combo_btn {
            if let Some(unlocked) = SecretMode::from_combo(prev, dpad) {
                self.secret_mode = if self.secret_mode == unlocked {
                    SecretMode::Normal
                } else {
                    unlocked
                };
                self.pending_combo_btn = None;
            } else {
                self.secret_mode = SecretMode::Normal;
                self.pending_combo_btn = Some(dpad);
            }
        } else {
            self.pending_combo_btn = Some(dpad);
        }
    }

    /// Advances one fixed-timestep simulation frame.
    pub fn tick<R: RngCore>(&mut self, random: &mut Random<R>) {
        random.absorb();
        self.ticks = self.ticks.wrapping_add(1);

        if self.start_queued {
            self.start_queued = false;
            self.start_run(random);
            return;
        }

        match self.phase {
            Phase::Title | Phase::GameOver => {}
            Phase::Playing => self.tick_playing(random),
            Phase::Dying => self.tick_dying(),
        }
    }

    // ========================================================================
    // Run Initialization & Active Flight Simulation
    // ========================================================================

    /// Resets flight entities in-place for a fresh run in `self.secret_mode`, preserving `high_score`.
    fn start_run<R: RngCore>(&mut self, random: &mut Random<R>) {
        self.phase = Phase::Playing;
        self.flap_queued = false;
        self.vibe_queued = false;
        self.score = 0;
        self.is_new_best = false;
        self.next_theme_flip = THEME_FLIP_STEP;
        self.light_mode = false;
        self.floor_scroll_q8_8 = 0;

        // Spawn centered in the sky with an immediate gentle launch hop so the player never
        // plummets before getting their thumb back onto `Center`/`Up`.
        self.player_y_q8_8 = PLAYER_SPAWN_Y << Q8_8_SHIFT;
        self.player_vy_q8_8 = ((self.secret_mode.flap_impulse_q8_8() as i32) * 3) >> 2;
        self.flap_anim_timer = FLAP_ANIM_FRAMES;

        self.hitstop_timer = 0;
        self.shake_timer = 0;
        self.toast_timer = 0;
        self.vibe_timer = 0;

        self.collectibles = [Collectible::INACTIVE; COLLECTIBLE_POOL_LEN];
        self.particles = [Particle::INACTIVE; PARTICLE_POOL_LEN];
        self.particle_cursor = 0;
        self.pillars_until_item = 3 + ((random.squeeze() as u8) & 1); // 3 or 4 obstacles

        // Seed all 3 pillars spaced evenly starting off-screen at `FIRST_PILLAR_SPAWN_X`.
        for idx in 0..PILLAR_POOL_LEN {
            let spawn_x = FIRST_PILLAR_SPAWN_X + (idx as i32) * PILLAR_SPACING_X;
            self.pillars[idx] = Pillar::INACTIVE;
            self.configure_pillar(idx, spawn_x << Q8_8_SHIFT, random);
        }
    }

    /// Simulates one `~30 ms` frame of Flappy Nerd flight, twists, particles, and collisions.
    fn tick_playing<R: RngCore>(&mut self, random: &mut Random<R>) {
        let scroll_q8_8 = self.secret_mode.scroll_speed_q8_8() as i32;
        let gap_h = self.secret_mode.gap_height();

        // 1. Process queued flap impulse + 2 tiny kickback pixel particles.
        if self.flap_queued {
            self.flap_queued = false;
            self.player_vy_q8_8 = self.secret_mode.flap_impulse_q8_8() as i32;
            self.flap_anim_timer = FLAP_ANIM_FRAMES;
            self.spawn_flap_particles(random);
        } else {
            self.flap_anim_timer = self.flap_anim_timer.saturating_sub(1);
        }

        // 2. Process queued `Right`-button cat-ear vibe emote (`"meow"`, `"<3"`, `":3"`, `"purr"`).
        if self.vibe_queued {
            self.vibe_queued = false;
            self.vibe_timer = VIBE_FRAMES;
            let step = 1 + ((random.squeeze() as u8) & 1);
            self.vibe_emote_idx = (self.vibe_emote_idx.wrapping_add(step)) & 3;
            self.vibe_y_q8_8 = self.player_y_q8_8 - (6 << Q8_8_SHIFT);
        } else if self.vibe_timer > 0 {
            self.vibe_timer -= 1;
            self.vibe_y_q8_8 -= 96; // Float gently upward at ~0.375 px/frame
        }

        if self.toast_timer > 0 {
            self.toast_timer -= 1;
        }

        // 3. Integrate Q8.8 vertical gravity & clamp terminal velocity.
        let gravity = self.secret_mode.gravity_q8_8() as i32;
        self.player_vy_q8_8 = (self.player_vy_q8_8 + gravity).min(MAX_FALL_SPEED_Q8_8 as i32);
        self.player_y_q8_8 += self.player_vy_q8_8;

        // 4. Scroll floor pattern, pillars, drifting gaps, collectibles, and particles.
        self.floor_scroll_q8_8 = (self.floor_scroll_q8_8 + scroll_q8_8) & ((4 << Q8_8_SHIFT) - 1);
        self.tick_particles();

        // Find rightmost active pillar X before scrolling so recycled pillars keep exact 44-px pitch.
        let mut rightmost_x_q8_8 = SCREEN_W << Q8_8_SHIFT;
        for p in &self.pillars {
            if p.active && p.x_q8_8 > rightmost_x_q8_8 {
                rightmost_x_q8_8 = p.x_q8_8;
            }
        }
        rightmost_x_q8_8 -= scroll_q8_8;

        let drift_limit_q8_8 = (DRIFT_AMPLITUDE_PX as i16) << Q8_8_SHIFT;

        for idx in 0..PILLAR_POOL_LEN {
            if !self.pillars[idx].active {
                continue;
            }
            self.pillars[idx].x_q8_8 -= scroll_q8_8;

            // Oscillate drifting pillar gaps smoothly within `±4 px` (`score >= 15`).
            let dv = self.pillars[idx].drift_vel_q8_8;
            if dv != 0 {
                let next_off = self.pillars[idx].drift_offset_q8_8.saturating_add(dv);
                if next_off >= drift_limit_q8_8 {
                    self.pillars[idx].drift_offset_q8_8 = drift_limit_q8_8;
                    self.pillars[idx].drift_vel_q8_8 = -dv.abs();
                } else if next_off <= -drift_limit_q8_8 {
                    self.pillars[idx].drift_offset_q8_8 = -drift_limit_q8_8;
                    self.pillars[idx].drift_vel_q8_8 = dv.abs();
                } else {
                    self.pillars[idx].drift_offset_q8_8 = next_off;
                }
            }

            // Recycle pillars once their `10 px` cap clears off-screen (`x < -12`).
            if self.pillars[idx].x_px() < -(PILLAR_CAP_W + 2) {
                let new_x_q8_8 = rightmost_x_q8_8 + (PILLAR_SPACING_X << Q8_8_SHIFT);
                rightmost_x_q8_8 = new_x_q8_8;
                self.configure_pillar(idx, new_x_q8_8, random);
            }
        }

        for item in &mut self.collectibles {
            if item.active {
                item.x_q8_8 -= scroll_q8_8;
                if item.x_px() < -(COLLECTIBLE_W + 2) {
                    item.active = false;
                }
            }
        }

        // 5. Evaluate forgiving `8 x 8` core hitbox against ceiling, floor, pillars & twists.
        let player_y = self.player_y_px();
        let hb_left = PLAYER_X_NORMAL + HITBOX_OFFSET_X;
        let hb_right = hb_left + HITBOX_W;
        let hb_top = player_y + HITBOX_OFFSET_Y;
        let hb_bottom = hb_top + HITBOX_H;

        // Ceiling (`y <= 10`) or Floor (`y >= 124`) fatal impact.
        if hb_top <= CEILING_Y || hb_bottom >= FLOOR_Y {
            // Clamp visual sprite cleanly against the boundary rail at exact point of impact.
            if hb_top <= CEILING_Y {
                self.player_y_q8_8 = (SKY_MIN_Y - HITBOX_OFFSET_Y) << Q8_8_SHIFT;
            } else {
                self.player_y_q8_8 = (FLOOR_Y - HITBOX_OFFSET_Y - HITBOX_H) << Q8_8_SHIFT;
            }
            self.trigger_crash(random);
            return;
        }

        for idx in 0..PILLAR_POOL_LEN {
            if !self.pillars[idx].active {
                continue;
            }
            let px = self.pillars[idx].x_px();
            let gap_top = self.pillars[idx].gap_top_px();
            let gap_bottom = gap_top + gap_h;

            // Fair `8 px` core shaft AABB check (cosmetic `1 px` cap flanges don't cheap-shot).
            if hb_right > px && hb_left < px + PILLAR_W {
                if hb_top < gap_top || hb_bottom > gap_bottom {
                    self.trigger_crash(random);
                    return;
                }
            }

            // Shatterable 1-px dashed "Glass Ceiling" centered in the gap (`px + 4`).
            let glass_x = px + (PILLAR_W / 2);
            if self.pillars[idx].glass_ceiling && hb_right >= glass_x && hb_left <= glass_x {
                self.pillars[idx].glass_ceiling = false;
                self.add_score(GLASS_CEILING_BONUS);
                self.spawn_glass_shards(glass_x, gap_top, gap_h, random);
            }

            // Award `+1` point when the pillar shaft passes behind the player's core center.
            if !self.pillars[idx].passed && px + PILLAR_W <= hb_left + (HITBOX_W / 2) {
                self.pillars[idx].passed = true;
                self.add_score(1);
            }
        }

        // 6. Evaluate `8 x 8` Nerd Collectibles (generous `+1 px` pickup margin around hitbox).
        let pick_left = hb_left - 1;
        let pick_right = hb_right + 1;
        let pick_top = hb_top - 2;
        let pick_bottom = hb_bottom + 1;

        for idx in 0..COLLECTIBLE_POOL_LEN {
            if !self.collectibles[idx].active {
                continue;
            }
            let ix = self.collectibles[idx].x_px();
            let iy = self.collectibles[idx].y_px as i32;

            if pick_right > ix
                && pick_left < ix + COLLECTIBLE_W
                && pick_bottom > iy
                && pick_top < iy + COLLECTIBLE_H
            {
                let kind = self.collectibles[idx].kind;
                self.collectibles[idx].active = false;
                self.toast_kind = kind;
                self.toast_timer = TOAST_FRAMES;
                self.add_score(COLLECTIBLE_BONUS);
                self.spawn_sparkle_burst(ix + (COLLECTIBLE_W / 2), iy + (COLLECTIBLE_H / 2));
            }
        }
    }

    /// Advances the two-stage impact juice sequence (`120 ms` hitstop -> 4-frame `±2 px` shake).
    fn tick_dying(&mut self) {
        if self.hitstop_timer > 0 {
            // Stage 1: Freeze everything completely on the exact frame of collision (~120 ms).
            self.hitstop_timer -= 1;
            return;
        }

        // Stage 2: Let impact shards twitch during the 4-frame ±2 px camera shake.
        self.tick_particles();

        if self.shake_timer > 0 {
            self.shake_timer -= 1;
            if self.shake_timer == 0 {
                self.phase = Phase::GameOver;
            }
        } else {
            self.phase = Phase::GameOver;
        }
    }

    /// Enters `Phase::Dying`, updates session `high_score`, and selects a random snarky quip.
    fn trigger_crash<R: RngCore>(&mut self, random: &mut Random<R>) {
        self.phase = Phase::Dying;
        self.hitstop_timer = HITSTOP_FRAMES;
        self.shake_timer = SHAKE_FRAMES;
        self.vibe_timer = 0;
        self.gameover_choice = GameOverChoice::Retry;

        if self.score > self.high_score {
            self.high_score = self.score;
            self.is_new_best = true;
        }

        // Multiply-shift uniform selection in `0..SNARKY_QUIPS.len()` (zero software division).
        let r16 = (random.squeeze() as u32) & 0xFFFF;
        self.quip_idx = ((r16 * (SNARKY_QUIPS.len() as u32)) >> 16) as u8;
    }

    /// Adds `points` to `self.score` and flips Light/Dark Mode across every 10-point threshold
    /// (unless `SecretMode::SeniorDev` locks permanent Dark Mode) with zero division.
    fn add_score(&mut self, points: u16) {
        self.score = self.score.saturating_add(points);
        if self.score > self.high_score {
            self.high_score = self.score;
            self.is_new_best = true;
        }

        while self.score >= self.next_theme_flip {
            self.next_theme_flip = self.next_theme_flip.saturating_add(THEME_FLIP_STEP);
            if !self.secret_mode.locks_dark_mode() {
                self.light_mode = !self.light_mode;
            }
        }
    }

    // ========================================================================
    // Procedural Obstacle, Twist & Particle Spawners (Zero Division)
    // ========================================================================

    /// Configures `pillars[idx]` at `x_q8_8` with fair gap bounds, optional glass ceiling
    /// (`score >= 10`), optional vertical drift (`score >= 15`), and periodic collectibles.
    fn configure_pillar<R: RngCore>(&mut self, idx: usize, x_q8_8: i32, random: &mut Random<R>) {
        let entropy = random.squeeze();
        let gap_h = self.secret_mode.gap_height();
        let min_gap_y = SKY_MIN_Y + GAP_MARGIN_TOP;
        let max_gap_y = FLOOR_Y - GAP_MARGIN_BOTTOM - gap_h;
        let span = (max_gap_y - min_gap_y + 1).max(1) as u32;

        let r16 = (entropy as u32) & 0xFFFF;
        let base_gap_y = (min_gap_y + (((r16 * span) >> 16) as i32)) as i16;

        let has_glass =
            self.score >= GLASS_CEILING_UNLOCK_SCORE && ((entropy >> 16) & 0x3) != 0; // ~75% chance or ~50%
        let glass_ceiling = has_glass && ((entropy >> 18) & 1) == 0; // ~37.5% of gaps at score >= 10

        let drift_vel_q8_8 = if self.score >= DRIFT_UNLOCK_SCORE && ((entropy >> 20) & 1) != 0 {
            if ((entropy >> 21) & 1) != 0 {
                DRIFT_SPEED_Q8_8
            } else {
                -DRIFT_SPEED_Q8_8
            }
        } else {
            0
        };

        let style = ((entropy >> 24) & 1) as u8;

        self.pillars[idx] = Pillar {
            active: true,
            x_q8_8,
            base_gap_y,
            drift_offset_q8_8: 0,
            drift_vel_q8_8,
            passed: false,
            glass_ceiling,
            style,
        };

        // Every 3–4 obstacles, spawn an `8 x 8` Nerd Collectible (`Coffee`, `Tea`, `Book`, `Laptop`).
        self.pillars_until_item = self.pillars_until_item.saturating_sub(1);
        if self.pillars_until_item == 0 {
            let item_rng = random.squeeze();
            self.pillars_until_item = 3 + ((item_rng as u8) & 1);
            self.spawn_collectible_near_pillar(x_q8_8, base_gap_y as i32, gap_h, glass_ceiling, item_rng);
        }
    }

    /// Places an `8 x 8` Nerd Collectible either centered in the preceding corridor or
    /// riskily hugging the upper/lower edge of the new pillar's gap (avoiding overlap with
    /// any active Glass Ceiling).
    fn spawn_collectible_near_pillar(
        &mut self,
        pillar_x_q8_8: i32,
        gap_top: i32,
        gap_h: i32,
        pillar_has_glass: bool,
        entropy: u64,
    ) {
        let slot = if !self.collectibles[0].active {
            0
        } else if !self.collectibles[1].active {
            1
        } else if self.collectibles[0].x_q8_8 <= self.collectibles[1].x_q8_8 {
            0
        } else {
            1
        };

        let kind = CollectibleKind::from_index((entropy >> 4) as u8);
        let place_risky_gap = !pillar_has_glass && ((entropy >> 8) & 1) != 0;

        let (item_x_q8_8, item_y) = if place_risky_gap {
            // Risky placement just inside the top or bottom lip of the pillar gap!
            let hug_top = ((entropy >> 9) & 1) != 0;
            let y = if hug_top {
                gap_top + 2
            } else {
                gap_top + gap_h - COLLECTIBLE_H - 2
            };
            (pillar_x_q8_8, y)
        } else {
            // Corridor placement centered horizontally between the previous pillar and this one.
            let corridor_offset = (PILLAR_SPACING_X / 2) + (COLLECTIBLE_W / 2) - (PILLAR_W / 2);
            let x_q8 = pillar_x_q8_8 - (corridor_offset << Q8_8_SHIFT);
            let jitter = (((entropy >> 10) & 0xF) as i32) - 8; // -8..+7 px
            let raw_y = gap_top + ((gap_h - COLLECTIBLE_H) / 2) + jitter;
            let clamped_y = raw_y.clamp(SKY_MIN_Y + 4, SKY_MAX_Y - COLLECTIBLE_H - 3);
            (x_q8, clamped_y)
        };

        self.collectibles[slot] = Collectible {
            active: true,
            kind,
            x_q8_8: item_x_q8_8,
            y_px: item_y as i16,
        };
    }

    /// Pushes a particle into the fixed 16-slot ring buffer in `O(1)` (`& 15`).
    #[inline]
    fn push_particle(&mut self, p: Particle) {
        let slot = (self.particle_cursor as usize) & (PARTICLE_POOL_LEN - 1);
        self.particles[slot] = p;
        self.particle_cursor = self.particle_cursor.wrapping_add(1);
    }

    /// Emits `2` tiny `1 x 1` flap dust pixels downward-back from the character on each flap press.
    fn spawn_flap_particles<R: RngCore>(&mut self, random: &mut Random<R>) {
        let jitter = (random.squeeze() & 0x3) as i32;
        let base_x = (PLAYER_X_NORMAL + 2) << Q8_8_SHIFT;
        let base_y = self.player_y_q8_8 + (( HITBOX_OFFSET_Y + HITBOX_H ) << Q8_8_SHIFT);

        self.push_particle(Particle {
            ttl: 7,
            x_q8_8: base_x,
            y_q8_8: base_y,
            vx_q8_8: -320,
            vy_q8_8: (140 + (jitter << 5)) as i16,
            is_shard: false,
        });
        self.push_particle(Particle {
            ttl: 6,
            x_q8_8: base_x + (2 << Q8_8_SHIFT),
            y_q8_8: base_y - (2 << Q8_8_SHIFT),
            vx_q8_8: -410,
            vy_q8_8: (240 + (jitter << 4)) as i16,
            is_shard: false,
        });
    }

    /// Shatters a 1-px "Glass Ceiling" into `6` flying pixel shards bursting forward & outward.
    fn spawn_glass_shards<R: RngCore>(
        &mut self,
        glass_x: i32,
        gap_top: i32,
        gap_h: i32,
        random: &mut Random<R>,
    ) {
        let bits = random.squeeze();
        let step_y = (gap_h / (GLASS_SHARD_COUNT as i32)).max(4);
        let vx_table: [i16; GLASS_SHARD_COUNT] = [340, 520, 260, 580, 310, 460];
        let vy_table: [i16; GLASS_SHARD_COUNT] = [-420, -240, -90, 110, 260, 410];

        for i in 0..GLASS_SHARD_COUNT {
            let sy = gap_top + 2 + (i as i32) * step_y;
            let jx = (((bits >> (i * 4)) & 0x3) as i16) << 4;
            self.push_particle(Particle {
                ttl: 11,
                x_q8_8: glass_x << Q8_8_SHIFT,
                y_q8_8: sy << Q8_8_SHIFT,
                vx_q8_8: vx_table[i] + jx,
                vy_q8_8: vy_table[i],
                is_shard: (i & 1) == 0,
            });
        }
    }

    /// Emits a `3`-pixel radial sparkle burst on collecting a Coffee, Tea, Book, or Laptop.
    fn spawn_sparkle_burst(&mut self, cx: i32, cy: i32) {
        let x_q8 = cx << Q8_8_SHIFT;
        let y_q8 = cy << Q8_8_SHIFT;
        let dirs: [(i16, i16); 3] = [(-260, -340), (310, -280), (60, 340)];

        for (vx, vy) in dirs {
            self.push_particle(Particle {
                ttl: 8,
                x_q8_8: x_q8,
                y_q8_8: y_q8,
                vx_q8_8: vx,
                vy_q8_8: vy,
                is_shard: false,
            });
        }
    }

    /// Updates active particle kinematics and applies light gravity to glass ceiling shards.
    fn tick_particles(&mut self) {
        for p in &mut self.particles {
            if p.ttl == 0 {
                continue;
            }
            p.ttl -= 1;
            p.x_q8_8 += p.vx_q8_8 as i32;
            p.y_q8_8 += p.vy_q8_8 as i32;
            if p.is_shard {
                p.vy_q8_8 = p.vy_q8_8.saturating_add(44);
            }
        }
    }

    // ========================================================================
    // Read-Only Accessors for `render.rs`
    // ========================================================================

    #[inline]
    pub const fn phase(&self) -> Phase {
        self.phase
    }

    #[inline]
    pub const fn secret_mode(&self) -> SecretMode {
        self.secret_mode
    }

    #[inline]
    pub const fn score(&self) -> u16 {
        self.score
    }

    #[inline]
    pub const fn high_score(&self) -> u16 {
        self.high_score
    }

    #[inline]
    pub const fn is_new_best(&self) -> bool {
        self.is_new_best
    }

    #[inline]
    pub const fn light_mode(&self) -> bool {
        self.light_mode
    }

    #[inline]
    pub const fn ticks(&self) -> u16 {
        self.ticks
    }

    #[inline]
    pub const fn floor_scroll_px(&self) -> i32 {
        self.floor_scroll_q8_8 >> Q8_8_SHIFT
    }

    #[inline]
    pub const fn player_y_px(&self) -> i32 {
        self.player_y_q8_8 >> Q8_8_SHIFT
    }

    #[inline]
    pub const fn is_flapping(&self) -> bool {
        self.flap_anim_timer > 0
    }

    /// Returns `(dx, dy)` screen-shake pixel offset during the 4-frame post-hitstop shake.
    #[inline]
    pub const fn shake_offset(&self) -> (i32, i32) {
        if matches!(self.phase, Phase::Dying) && self.hitstop_timer == 0 && self.shake_timer > 0 {
            let idx = (SHAKE_FRAMES - self.shake_timer) as usize;
            if idx < SHAKE_OFFSETS.len() {
                let (dx, dy) = SHAKE_OFFSETS[idx];
                return (dx as i32, dy as i32);
            }
        }
        (0, 0)
    }

    /// Active 1-word collectible toast (`Some("CAFFEINATED")`, etc.) during its `0.8 s` window.
    #[inline]
    pub const fn active_toast(&self) -> Option<&'static str> {
        if self.toast_timer > 0 {
            Some(self.toast_kind.toast_word())
        } else {
            None
        }
    }

    /// Active floating cat-ear vibe emote (`Some(("meow", y_px))`) when `Right` was pressed.
    #[inline]
    pub const fn active_vibe(&self) -> Option<(&'static str, i32)> {
        if self.vibe_timer > 0 {
            let emote = VIBE_EMOTES[(self.vibe_emote_idx & 3) as usize];
            Some((emote, self.vibe_y_q8_8 >> Q8_8_SHIFT))
        } else {
            None
        }
    }

    #[inline]
    pub const fn pillars(&self) -> &[Pillar; PILLAR_POOL_LEN] {
        &self.pillars
    }

    #[inline]
    pub const fn collectibles(&self) -> &[Collectible; COLLECTIBLE_POOL_LEN] {
        &self.collectibles
    }

    #[inline]
    pub const fn particles(&self) -> &[Particle; PARTICLE_POOL_LEN] {
        &self.particles
    }

    #[inline]
    pub const fn quip_idx(&self) -> usize {
        self.quip_idx as usize
    }

    #[inline]
    pub const fn gameover_choice(&self) -> GameOverChoice {
        self.gameover_choice
    }
}
