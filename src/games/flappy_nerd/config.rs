#![allow(dead_code)]

use crate::display::{SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::games::Button;

// ============================================================================
// Portrait Screen & Playfield Geometry (64x128 Rotate270 SH1106)
// ============================================================================

/// Physical width in pixels of the rotated portrait framebuffer (`x in 0..64`).
pub const SCREEN_W: i32 = 64;

/// Physical height in pixels of the rotated portrait framebuffer (`y in 0..128`).
pub const SCREEN_H: i32 = 128;

/// Top HUD bar height (`y = 0..10`) hosting score and 0.8 s collectible status toasts.
pub const HUD_HEIGHT: i32 = 10;

/// 1-px solid ceiling rail separating the top HUD from playable airspace.
pub const CEILING_Y: i32 = HUD_HEIGHT; // 10

/// Highest playable sky pixel coordinate (`y = 11`).
pub const SKY_MIN_Y: i32 = CEILING_Y + 1; // 11

/// Top Y of the 4-px scrolling floor/cable rail (`y = 124..128`).
pub const FLOOR_Y: i32 = SCREEN_H - 4; // 124

/// Lowest playable sky pixel coordinate (`y = 123`).
pub const SKY_MAX_Y: i32 = FLOOR_Y - 1; // 123

// ============================================================================
// Cat-Ear Character Sprite & Forgiving Core Hitbox
// ============================================================================

/// Visual dimensions of the 1-bpp cat-ear character sprite (`12 x 12 px`).
pub const PLAYER_W: i32 = 12;
pub const PLAYER_H: i32 = 12;

/// Anchored horizontal X position in standard left-to-right flight (`46 px` forward runway).
pub const PLAYER_X_NORMAL: i32 = 6;

/// Anchored horizontal X position in `MIRROR MODE` (`LEFT, RIGHT` secret combo).
pub const PLAYER_X_MIRROR: i32 = SCREEN_W - PLAYER_W - PLAYER_X_NORMAL; // 46

/// Vertical spawn Y coordinate at the start of a run.
pub const PLAYER_SPAWN_Y: i32 = 58;

/// Fair inset collision AABB (`8 x 8 px`) inside the `12 x 12 px` visual sprite so the
/// pointy cat ears and cheeky asymmetrical hair swoop never cause unfair deaths.
pub const HITBOX_OFFSET_X: i32 = 2;
pub const HITBOX_OFFSET_Y: i32 = 3;
pub const HITBOX_W: i32 = 8;
pub const HITBOX_H: i32 = 8;

// ============================================================================
// Server-Rack Pillars, Gaps, Drift & Bezel Telegraph
// ============================================================================

/// Core shaft width of server-rack / book-stack obstacles (`8 px`).
pub const PILLAR_W: i32 = 8;

/// Flared flange cap width (`10 px`, overhanging `1 px` on each side of the `8 px` shaft).
pub const PILLAR_CAP_W: i32 = 10;
pub const PILLAR_CAP_H: i32 = 3;

/// Center-to-center horizontal pitch between consecutive pillars (`44 px` -> `36 px` open corridor).
pub const PILLAR_SPACING_X: i32 = 44;

/// Static pillar ring capacity covering the `64 px` viewport plus off-screen spawn lookahead.
pub const PILLAR_POOL_LEN: usize = 3;

/// Vertical opening height in standard & Senior Dev modes (`34 px`).
pub const GAP_H_NORMAL: i32 = 34;

/// Wider vertical opening height in `TEA & ZEN MODE` (`39 px`).
pub const GAP_H_ZEN: i32 = 39;

/// Minimum top/bottom pillar stub heights (`14 px`) keeping gap bounds fair across the sky.
pub const GAP_MARGIN_TOP: i32 = 14;
pub const GAP_MARGIN_BOTTOM: i32 = 14;

/// Off-screen distance (`1..=14 px` past the entry bezel) within which the `2-px` gap telegraph ticks show.
pub const TELEGRAPH_LOOKAHEAD_PX: i32 = 14;

/// Score threshold unlocking shatterable 1-px dashed "Glass Ceilings" (`+2` bonus points).
pub const GLASS_CEILING_UNLOCK_SCORE: u16 = 10;
pub const GLASS_CEILING_BONUS: u16 = 2;
pub const GLASS_SHARD_COUNT: usize = 6;

/// Score threshold unlocking slowly drifting pillar gaps (`±4 px` vertical oscillation).
pub const DRIFT_UNLOCK_SCORE: u16 = 15;
pub const DRIFT_AMPLITUDE_PX: i32 = 4;
pub const DRIFT_SPEED_Q8_8: i16 = 64; // 0.25 px/frame

// ============================================================================
// High-Rate Frame Pacing & Q8.8 Fixed-Point Physics (No FPU / No Division)
// ============================================================================

/// Active flight sleep slices (`1 * 5 ms` + `~25 ms` 400 kHz I2C flush = `~30 ms` / `~33.3 FPS`).
pub const PLAYING_SLEEP_SLICES: u8 = 1;

/// Fixed-point shift (`2^8 = 256` sub-pixels per screen pixel).
pub const Q8_8_SHIFT: i32 = 8;
pub const Q8_8_ONE: i16 = 1 << Q8_8_SHIFT;

/// Standard arcade gravity (`58 / 256 ≈ 0.226 px/frame²`) and snappy upward flap impulse.
pub const GRAVITY_NORMAL_Q8_8: i16 = 58;
pub const FLAP_IMPULSE_NORMAL_Q8_8: i16 = -590;

/// `TEA & ZEN MODE` gentler gravity (`46 / 256 ≈ 0.180 px/frame²`) and floatier flap impulse.
pub const GRAVITY_ZEN_Q8_8: i16 = 46;
pub const FLAP_IMPULSE_ZEN_Q8_8: i16 = -520;

/// Terminal downward velocity cap (`3.50 px/frame`).
pub const MAX_FALL_SPEED_Q8_8: i16 = 896;

/// Horizontal scroll speeds (`1.125 px/frame` normal; `1.461 px/frame` = `1.3x` Senior Dev).
pub const SCROLL_SPEED_NORMAL_Q8_8: i16 = 288;
pub const SCROLL_SPEED_SENIOR_Q8_8: i16 = 374;

/// Static particle ring capacity (shared by flap dust, glass ceiling shards, and item sparkles).
pub const PARTICLE_POOL_LEN: usize = 16;

/// Frame durations at `~30 ms/frame` (`~33.3 FPS`).
pub const FLAP_ANIM_FRAMES: u8 = 5;
pub const HITSTOP_FRAMES: u8 = 4; // ~120 ms collision freeze
pub const SHAKE_FRAMES: u8 = 4; // 4 frames of ±2 px screen shake
pub const TOAST_FRAMES: u8 = 27; // ~0.81 s HUD status toast
pub const VIBE_FRAMES: u8 = 18; // ~0.54 s floating "meow" / "<3" emote

/// Deterministic `±2 px` screen-shake trajectory executed after hitstop expires.
pub const SHAKE_OFFSETS: [(i8, i8); SHAKE_FRAMES as usize] = [(-2, 1), (2, -2), (-2, -1), (2, 2)];

/// Score interval triggering Light Mode <-> Dark Mode display inversion.
pub const THEME_FLIP_STEP: u16 = 10;

// ============================================================================
// Secret Title-Screen Modes, Collectibles & Vibe Emotes
// ============================================================================

/// Secret run modifiers unlocked via 2-step D-pad combos on the Title Screen.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SecretMode {
    #[default]
    Normal,
    /// `UP, UP`: Permanent Dark Mode + `1.3x` scroll speed.
    SeniorDev,
    /// `LEFT, RIGHT`: Mirrored layout (player on right, obstacles scroll left-to-right).
    Mirror,
    /// `DOWN, DOWN`: Wider `39 px` gaps + gentler gravity.
    TeaAndZen,
}

impl SecretMode {
    /// Matches a completed 2-button D-pad sequence on the Title Screen.
    #[inline]
    pub const fn from_combo(first: Button, second: Button) -> Option<Self> {
        match (first, second) {
            (Button::Up, Button::Up) => Some(Self::SeniorDev),
            (Button::Left, Button::Right) => Some(Self::Mirror),
            (Button::Down, Button::Down) => Some(Self::TeaAndZen),
            _ => None,
        }
    }

    /// Badge title shown on the Title Screen when active.
    #[inline]
    pub const fn badge_label(self) -> &'static str {
        match self {
            Self::Normal => "2027 EDITION",
            Self::SeniorDev => "SENIOR DEV",
            Self::Mirror => "MIRROR MODE",
            Self::TeaAndZen => "TEA & ZEN",
        }
    }

    /// Short modifier summary displayed beneath an active secret mode badge.
    #[inline]
    pub const fn perk_label(self) -> &'static str {
        match self {
            Self::Normal => "D-PAD: SECRETS",
            Self::SeniorDev => "DARK + 1.3X SPD",
            Self::Mirror => "FLIPPED RUNWAY",
            Self::TeaAndZen => "CHILL GRAVITY",
        }
    }

    #[inline]
    pub const fn scroll_speed_q8_8(self) -> i16 {
        match self {
            Self::SeniorDev => SCROLL_SPEED_SENIOR_Q8_8,
            Self::Normal | Self::Mirror | Self::TeaAndZen => SCROLL_SPEED_NORMAL_Q8_8,
        }
    }

    #[inline]
    pub const fn gravity_q8_8(self) -> i16 {
        match self {
            Self::TeaAndZen => GRAVITY_ZEN_Q8_8,
            Self::Normal | Self::SeniorDev | Self::Mirror => GRAVITY_NORMAL_Q8_8,
        }
    }

    #[inline]
    pub const fn flap_impulse_q8_8(self) -> i16 {
        match self {
            Self::TeaAndZen => FLAP_IMPULSE_ZEN_Q8_8,
            Self::Normal | Self::SeniorDev | Self::Mirror => FLAP_IMPULSE_NORMAL_Q8_8,
        }
    }

    #[inline]
    pub const fn gap_height(self) -> i32 {
        match self {
            Self::TeaAndZen => GAP_H_ZEN,
            Self::Normal | Self::SeniorDev | Self::Mirror => GAP_H_NORMAL,
        }
    }

    #[inline]
    pub const fn locks_dark_mode(self) -> bool {
        matches!(self, Self::SeniorDev)
    }

    #[inline]
    pub const fn is_mirrored(self) -> bool {
        matches!(self, Self::Mirror)
    }
}

/// `8 x 8 px` Nerd Collectibles spawning every 3–4 obstacles (`+2` bonus pts + HUD toast).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CollectibleKind {
    Coffee,
    Tea,
    Book,
    Laptop,
}

pub const COLLECTIBLE_W: i32 = 8;
pub const COLLECTIBLE_H: i32 = 8;
pub const COLLECTIBLE_BONUS: u16 = 2;

impl CollectibleKind {
    pub const ALL: [Self; 4] = [Self::Coffee, Self::Tea, Self::Book, Self::Laptop];

    #[inline]
    pub const fn from_index(idx: u8) -> Self {
        Self::ALL[(idx & 3) as usize]
    }

    /// 1-word status toast displayed in the top HUD for `0.8 s` on pickup.
    #[inline]
    pub const fn toast_word(self) -> &'static str {
        match self {
            Self::Coffee => "CAFFEINATED",
            Self::Tea => "COZY",
            Self::Book => "RTFM!",
            Self::Laptop => "SHIPPED!",
        }
    }
}

/// Useless-but-cute floating emotes triggered by pressing `Right` during flight.
pub const VIBE_EMOTES: [&str; 4] = ["meow", "<3", ":3", "purr"];

// ============================================================================
// High Score Tech-Career Ranks & Snarky Feminist Game Over Quips
// ============================================================================

/// Maps a session high score to its 2027 engineering career rank (`<= 12` chars).
#[inline]
pub const fn rank_for_score(score: u16) -> &'static str {
    match score {
        0..=4 => "INTERN",
        5..=9 => "JUNIOR DEV",
        10..=14 => "MID-LEVEL",
        15..=24 => "SENIOR DEV",
        25..=34 => "STAFF ENG",
        35..=49 => "PRINCIPAL",
        50..=69 => "GRACE HOPPER",
        _ => "ADA LOVELACE",
    }
}

/// Pre-wrapped 2-line snarky Game Over message (`<= 13` chars per line = `<= 52 px` in `FONT_4X6`).
#[derive(Clone, Copy, Debug)]
pub struct SnarkyQuip {
    pub line1: &'static str,
    pub line2: &'static str,
}

/// Dry, sarcastic 2027 tech-feminist Game Over lines stored in `.rodata` XIP flash (`0 B` SRAM).
pub const SNARKY_QUIPS: [SnarkyQuip; 12] = [
    SnarkyQuip {
        line1: "WELL,",
        line2: "ACTUALLY...",
    },
    SnarkyQuip {
        line1: "GLASS",
        line2: "CEILING: 1",
    },
    SnarkyQuip {
        line1: "MERGE",
        line2: "CONFLICT!",
    },
    SnarkyQuip {
        line1: "404: PATIENCE",
        line2: "LOST",
    },
    SnarkyQuip {
        line1: "OUT OF",
        line2: "OAT MILK",
    },
    SnarkyQuip {
        line1: "FIXED IN",
        line2: "PROD? NO.",
    },
    SnarkyQuip {
        line1: "EMOTIONAL",
        line2: "LABOR MAX",
    },
    SnarkyQuip {
        line1: "NOT A BUG,",
        line2: "A FEATURE",
    },
    SnarkyQuip {
        line1: "TOO SMART",
        line2: "FOR THIS",
    },
    SnarkyQuip {
        line1: "PATRIARCHY",
        line2: "WINS :(",
    },
    SnarkyQuip {
        line1: "PER MY LAST",
        line2: "COMMIT...",
    },
    SnarkyQuip {
        line1: "MANSPLAINED",
        line2: "BY GRAVITY",
    },
];

/// Compile-time check ensuring every quip line fits cleanly inside a `56 px` Game Over modal
/// (`13 chars * 4 px = 52 px` max in `FONT_4X6`).
const fn all_quips_fit_modal() -> bool {
    let mut i = 0;
    while i < SNARKY_QUIPS.len() {
        if SNARKY_QUIPS[i].line1.len() > 13 || SNARKY_QUIPS[i].line2.len() > 13 {
            return false;
        }
        i += 1;
    }
    true
}

static_assertions::const_assert_eq!(SCREEN_W, SCREEN_WIDTH);
static_assertions::const_assert_eq!(SCREEN_H, SCREEN_HEIGHT);
static_assertions::const_assert!(HITBOX_OFFSET_X + HITBOX_W <= PLAYER_W);
static_assertions::const_assert!(HITBOX_OFFSET_Y + HITBOX_H <= PLAYER_H);
static_assertions::const_assert!(all_quips_fit_modal());
