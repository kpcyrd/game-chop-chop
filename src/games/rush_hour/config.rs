#![allow(dead_code)]

use crate::display::{SCREEN_HEIGHT, SCREEN_WIDTH};

// ============================================================================
// Portrait Screen, 6x6 Grid & Toolbar Geometry (64x128 Rotate270 SH1106)
// ============================================================================

/// Physical width in pixels of the rotated portrait framebuffer (`x in 0..64`).
pub const SCREEN_W: i32 = 64;

/// Physical height in pixels of the rotated portrait framebuffer (`y in 0..128`).
pub const SCREEN_H: i32 = 128;

/// Classic Rush Hour grid dimension (`6 x 6` cells).
pub const BOARD_SIZE: u8 = 6;

/// Pixel size of one square board cell (`10 x 10 px` -> `60 x 60 px` grid).
pub const CELL_PX: i32 = 10;

/// Top-left pixel X of the `60 x 60` playable grid (leaves `2 px` left/right frame).
pub const BOARD_X: i32 = 2;

/// Top-left pixel Y of the `60 x 60` playable grid (below the `20 px` 2-row HUD).
pub const BOARD_Y: i32 = 22;

/// Total width and height in pixels of the interior `6 x 6` grid (`60 px`).
pub const BOARD_PX: i32 = (BOARD_SIZE as i32) * CELL_PX;

/// Fixed row index (`0`-based) of the Target Car and the right-side exit gate.
pub const EXIT_ROW: u8 = 2;

/// Target Car's winning leftmost column (`col = 4` for a `len = 2` car occupies cols `4..=5`).
pub const EXIT_COL: u8 = 4;

/// Vehicle index reserved exclusively for the Target Car (`len = 2`, horizontal on `EXIT_ROW`).
pub const TARGET_VEHICLE: usize = 0;

/// Maximum vehicles representable in a single 48-bit `StateKey` (`16 * 3 bits = 48 bits`).
pub const MAX_VEHICLES: usize = 16;

// ============================================================================
// Zero-OOM Undo Ring Buffer Constants
// ============================================================================

/// Power-of-two capacity (`128` moves = `256 bytes`) for the static undo ring buffer.
/// Oldest entries wrap and overwrite in O(1) via `& UNDO_MASK`, eliminating OOM risk
/// even on arbitrarily long puzzle sessions.
pub const UNDO_CAPACITY: usize = 128;

/// Bitwise wrap mask (`0x7F`) replacing `% 128` on Cortex-M0+.
pub const UNDO_MASK: u8 = (UNDO_CAPACITY - 1) as u8;

/// Single reversible move recorded when a grabbed vehicle is dropped at a new position.
/// Executing an undo pops the newest entry, restores `prev_pos`, and increments `moves` by `1`.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UndoEntry {
    pub vehicle_idx: u8,
    pub prev_pos: u8,
}

// ============================================================================
// Difficulty Modes & Toolbar / Confirmation Actions
// ============================================================================

/// Selectable procedural difficulty bands verified by exact Multi-Source Reverse-BFS PAR.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Difficulty {
    Easy,
    Medium,
    Hard,
    Extreme,
}

impl Difficulty {
    /// Pre-selected default difficulty on the Mode Selector screen.
    pub const DEFAULT: Self = Self::Medium;

    /// Ordered catalog rendered vertically on the Mode Selector screen.
    pub const ALL: [Self; 4] = [Self::Easy, Self::Medium, Self::Hard, Self::Extreme];

    /// Full label displayed on the Mode Selector cards.
    #[inline]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Easy => "EASY",
            Self::Medium => "MEDIUM",
            Self::Hard => "HARD",
            Self::Extreme => "EXTREME",
        }
    }

    /// Compact 3-letter HUD tag (`y = 0..8`).
    #[inline]
    pub const fn short_label(self) -> &'static str {
        match self {
            Self::Easy => "ESY",
            Self::Medium => "MED",
            Self::Hard => "HRD",
            Self::Extreme => "EXT",
        }
    }

    /// Subtitle displayed on the Mode Selector card showing the guaranteed optimal PAR band.
    #[inline]
    pub const fn par_label(self) -> &'static str {
        match self {
            Self::Easy => "3-6 MOVES",
            Self::Medium => "7-11 MOVES",
            Self::Hard => "12-17 MOVES",
            Self::Extreme => "18+ MOVES",
        }
    }

    /// Inclusive `(min_par, max_par)` optimal move count enforced by the BFS generator.
    #[inline]
    pub const fn par_range(self) -> (u8, u8) {
        match self {
            Self::Easy => (3, 6),
            Self::Medium => (7, 11),
            Self::Hard => (12, 17),
            Self::Extreme => (18, u8::MAX),
        }
    }

    /// Target `(min_vehicles, max_vehicles)` placed during procedural layout generation
    /// (inclusive of the Target Car at index `0`).
    #[inline]
    pub const fn vehicle_count_range(self) -> (u8, u8) {
        match self {
            Self::Easy => (6, 9),
            Self::Medium => (8, 11),
            Self::Hard => (10, 13),
            Self::Extreme => (11, 14),
        }
    }

    /// Moves selection up one mode with wrap-around.
    #[inline]
    pub const fn prev(self) -> Self {
        match self {
            Self::Easy => Self::Extreme,
            Self::Medium => Self::Easy,
            Self::Hard => Self::Medium,
            Self::Extreme => Self::Hard,
        }
    }

    /// Moves selection down one mode with wrap-around.
    #[inline]
    pub const fn next(self) -> Self {
        match self {
            Self::Easy => Self::Medium,
            Self::Medium => Self::Hard,
            Self::Hard => Self::Extreme,
            Self::Extreme => Self::Easy,
        }
    }
}

/// Selectable buttons in the 2x2 toolbar beneath the `6 x 6` playfield.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ToolbarAction {
    /// Pops one entry from the 128-slot ring buffer (immediate; counts as +1 move if non-empty).
    Undo,
    /// Restores the initial board layout (opens confirmation dialogue).
    Reset,
    /// Skips to a freshly generated puzzle in the same mode (opens confirmation dialogue).
    Skip,
    /// Returns to the `EASY / MEDIUM / HARD / EXTREME` selector (opens confirmation dialogue).
    Mode,
}

/// Destructive or run-altering toolbar actions guarded by a `NO / YES` confirmation dialogue.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ConfirmAction {
    Reset,
    Skip,
    Mode,
}

impl ConfirmAction {
    #[inline]
    pub const fn title(self) -> &'static str {
        match self {
            Self::Reset => "RESET LVL?",
            Self::Skip => "SKIP LVL?",
            Self::Mode => "CHG MODE?",
        }
    }
}

// ============================================================================
// Immutable Vehicle Geometry, 64-Bit Packed State & Occupancy Bitboard
// ============================================================================

/// Immutable geometry of a single car (`len = 2`) or truck (`len = 3`) in a puzzle.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct VehicleSpec {
    /// `true` = slides horizontally along `row = fixed_line`;
    /// `false` = slides vertically along `col = fixed_line`.
    pub is_horizontal: bool,
    /// Vehicle length in grid cells (`2` for cars, `3` for trucks).
    pub len: u8,
    /// Fixed row (`0..6`) when horizontal, or fixed column (`0..6`) when vertical.
    pub fixed_line: u8,
}

impl VehicleSpec {
    #[inline(always)]
    pub const fn new(is_horizontal: bool, len: u8, fixed_line: u8) -> Self {
        Self {
            is_horizontal,
            len,
            fixed_line,
        }
    }

    /// Maximum legal leading-edge coordinate along this vehicle's axis (`4` for car, `3` for truck).
    #[inline(always)]
    pub const fn max_pos(self) -> u8 {
        BOARD_SIZE - self.len
    }

    /// Returns `(row, col)` of the `offset`-th segment (`0..self.len`) at coordinate `pos`.
    #[inline(always)]
    pub const fn cell_at(self, pos: u8, offset: u8) -> (u8, u8) {
        if self.is_horizontal {
            (self.fixed_line, pos + offset)
        } else {
            (pos + offset, self.fixed_line)
        }
    }
}

/// Native 32-bit pair (`8 bytes`) encoding up to 16 vehicle positions (`3 bits` each) plus
/// BFS depth (`u8`) without any 64-bit software shift calls (`__aeabi_llsl`/`__aeabi_llsr`)
/// on the ARMv6-M Cortex-M0+:
/// - `lo` bits `0..24`: vehicles `0..8` (`8 * 3 bits`), bits `24..32`: BFS `depth: u8`
/// - `hi` bits `0..24`: vehicles `8..16` (`8 * 3 bits`)
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct StateKey {
    pub lo: u32,
    pub hi: u32,
}

impl StateKey {
    /// 24-bit position mask isolating 8 vehicle coordinates inside `lo` or `hi`.
    pub const POS24_MASK: u32 = 0x00FF_FFFF;

    /// Bit offset of the embedded `u8` BFS depth field inside `lo`.
    pub const DEPTH_SHIFT: u32 = 24;

    /// Empty zeroed state key.
    pub const ZERO: Self = Self { lo: 0, hi: 0 };

    /// Extracts the `0..=4` coordinate of vehicle `idx` (`0..16`) using single-cycle 32-bit shifts.
    #[inline(always)]
    pub const fn get_pos(self, idx: usize) -> u8 {
        if idx < 8 {
            let shift = (idx + (idx << 1)) as u32;
            ((self.lo >> shift) & 0x7) as u8
        } else {
            let j = idx - 8;
            let shift = (j + (j << 1)) as u32;
            ((self.hi >> shift) & 0x7) as u8
        }
    }

    /// Returns a copy of `self` with vehicle `idx` updated to coordinate `pos` (`0..=4`).
    #[inline(always)]
    pub const fn with_pos(mut self, idx: usize, pos: u8) -> Self {
        let p = (pos & 0x7) as u32;
        if idx < 8 {
            let shift = (idx + (idx << 1)) as u32;
            self.lo = (self.lo & !(0x7u32 << shift)) | (p << shift);
        } else {
            let j = idx - 8;
            let shift = (j + (j << 1)) as u32;
            self.hi = (self.hi & !(0x7u32 << shift)) | (p << shift);
        }
        self
    }

    /// Returns the embedded BFS depth (`0..=255`) via a 1-cycle immediate shift.
    #[inline(always)]
    pub const fn depth(self) -> u8 {
        (self.lo >> Self::DEPTH_SHIFT) as u8
    }

    /// Returns a copy of `self` with BFS depth set to `depth`.
    #[inline(always)]
    pub const fn with_depth(mut self, depth: u8) -> Self {
        self.lo = (self.lo & Self::POS24_MASK) | ((depth as u32) << Self::DEPTH_SHIFT);
        self
    }

    /// Returns `(lo_pos_24, hi_pos_24)` stripped of BFS depth for fast hashing and equality.
    #[inline(always)]
    pub const fn key_pair(self) -> (u32, u32) {
        (self.lo & Self::POS24_MASK, self.hi)
    }

    /// Returns `true` when the Target Car (`vehicle 0`) has reached the right-side exit (`col == 4`).
    #[inline(always)]
    pub const fn is_solved(self) -> bool {
        (self.lo & 0x7) == (EXIT_COL as u32)
    }
}

/// Dual 6-byte lane occupancy masks (`rows[0..6]` and `cols[0..6]`, `6 bits` each) enabling
/// identical 8-bit single-cycle slide checks for both horizontal and vertical vehicles with
/// zero 64-bit integer emulation on Cortex-M0+.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct BoardLanes {
    pub rows: [u8; 6],
    pub cols: [u8; 6],
}

impl BoardLanes {
    pub const EMPTY: Self = Self {
        rows: [0; 6],
        cols: [0; 6],
    };

    /// Returns `true` if placing `spec` at `pos` overlaps any already-occupied cell.
    #[inline(always)]
    pub const fn overlaps(&self, spec: VehicleSpec, pos: u8) -> bool {
        let span_mask = ((1u8 << spec.len) - 1) << pos;
        let line_bits = if spec.is_horizontal {
            self.rows[spec.fixed_line as usize]
        } else {
            self.cols[spec.fixed_line as usize]
        };
        (line_bits & span_mask) != 0
    }

    /// Marks the `2` or `3` cells covered by `spec` at `pos` in both `rows` and `cols`.
    #[inline(always)]
    pub const fn insert(&mut self, spec: VehicleSpec, pos: u8) {
        let span_mask = ((1u8 << spec.len) - 1) << pos;
        let fixed_bit = 1u8 << spec.fixed_line;
        if spec.is_horizontal {
            self.rows[spec.fixed_line as usize] |= span_mask;
            self.cols[pos as usize] |= fixed_bit;
            self.cols[(pos + 1) as usize] |= fixed_bit;
            if spec.len == 3 {
                self.cols[(pos + 2) as usize] |= fixed_bit;
            }
        } else {
            self.cols[spec.fixed_line as usize] |= span_mask;
            self.rows[pos as usize] |= fixed_bit;
            self.rows[(pos + 1) as usize] |= fixed_bit;
            if spec.len == 3 {
                self.rows[(pos + 2) as usize] |= fixed_bit;
            }
        }
    }

    /// Builds complete row and column lane masks from `count` active vehicles and `state`.
    #[inline]
    pub const fn from_state(
        specs: &[VehicleSpec; MAX_VEHICLES],
        count: usize,
        state: StateKey,
    ) -> Self {
        let mut lanes = Self::EMPTY;
        let mut i = 0;
        while i < count {
            let pos = state.get_pos(i);
            lanes.insert(specs[i], pos);
            i += 1;
        }
        lanes
    }
}

// ============================================================================
// Compile-Time Geometry & Zero-Allocation Invariants
// ============================================================================

static_assertions::const_assert_eq!(SCREEN_W, SCREEN_WIDTH);
static_assertions::const_assert_eq!(SCREEN_H, SCREEN_HEIGHT);
static_assertions::const_assert!(BOARD_X + BOARD_PX <= SCREEN_W);
static_assertions::const_assert!(BOARD_Y + BOARD_PX <= SCREEN_H);
static_assertions::const_assert_eq!(MAX_VEHICLES, 16);
static_assertions::const_assert!(UNDO_CAPACITY.is_power_of_two());
static_assertions::const_assert_eq!(core::mem::size_of::<UndoEntry>(), 2);
static_assertions::const_assert_eq!(core::mem::size_of::<StateKey>(), 8);
