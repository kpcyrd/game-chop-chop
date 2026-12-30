use super::config::{
    BOARD_SIZE, BoardLanes, Difficulty, EXIT_COL, EXIT_ROW, MAX_VEHICLES, StateKey,
    TARGET_VEHICLE, VehicleSpec,
};
use crate::random::Random;
use rand_core::RngCore;

/// Maximum states stored in a single BFS pass (`2^13 = 8,192` -> `64 KB` queue).
pub const BFS_MAX_STATES: usize = 8192;

/// Open-addressed hash table capacity (`2^14 = 16,384` `u16` slots -> `32 KB`, `<= 50%` load).
/// Slot value `0` means empty; non-zero value `v` references `queue[(v - 1) as usize]`.
pub const HASH_CAPACITY: usize = 16384;

/// Bitwise wrap mask (`0x3FFF`) replacing `% 16384` on Cortex-M0+.
const HASH_MASK: usize = HASH_CAPACITY - 1;

/// Number of 1-vehicle hill-climbing mutations attempted per restart before reseeding.
const HILL_CLIMB_STEPS: u8 = 14;

/// Number of random placement tries when adding or replacing a single vehicle.
const PLACE_ATTEMPTS: u8 = 24;

/// Number of distinct solved structural archetypes stored in `.rodata` XIP flash (`0 B` SRAM).
const ARCHETYPE_COUNT: usize = 16;

// Compile-time SRAM & power-of-two invariants for the 96 KB `.bss` workspace.
static_assertions::const_assert!(BFS_MAX_STATES.is_power_of_two());
static_assertions::const_assert!(HASH_CAPACITY.is_power_of_two());
static_assertions::const_assert!(HASH_CAPACITY >= BFS_MAX_STATES * 2);
static_assertions::const_assert!(BFS_MAX_STATES < (u16::MAX as usize));

// ============================================================================
// 16 Distinct Flash-Resident Solved Archetypes (`.rodata`, 0 Bytes SRAM)
// ============================================================================

/// Compact `(is_horizontal, len, fixed_line, solved_pos)` descriptor compiled into `.rodata`.
type VDef = (bool, u8, u8, u8);

struct Archetype {
    count: u8,
    vehicles: [VDef; MAX_VEHICLES],
}

const NONE_V: VDef = (true, 2, 0, 0);

/// Helper macro packing a variable-length solved layout into a fixed `Archetype` in `.rodata`.
macro_rules! archetype {
    ($count:expr, [ $( ($h:expr, $len:expr, $line:expr, $pos:expr) ),+ $(,)? ]) => {{
        let slice: &[VDef] = &[ $( ($h, $len, $line, $pos) ),+ ];
        let mut vehicles = [NONE_V; MAX_VEHICLES];
        let mut i = 0;
        while i < slice.len() {
            vehicles[i] = slice[i];
            i += 1;
        }
        Archetype {
            count: $count,
            vehicles,
        }
    }};
}

/// 16 structurally distinct solved traffic topologies (`vehicle 0` at `(EXIT_ROW, EXIT_COL)`).
/// Never emitted verbatim: when Stage 2 seeds from an unseen archetype, it scrambles multiple
/// vehicles (sliding, removing, inserting, and permuting indices) and continues hill-climbing
/// before selecting a random state in the target PAR band so consecutive runs never feel alike.
const ARCHETYPES: [Archetype; ARCHETYPE_COUNT] = [
    // 0: Grandmaster Curtain (left/right vertical trucks + bottom truck bolt)
    archetype!(13, [
        (true, 2, 2, 4), (false, 3, 0, 0), (true, 2, 0, 1), (false, 2, 3, 0),
        (false, 2, 4, 0), (true, 2, 1, 1), (false, 2, 2, 2), (false, 3, 5, 3),
        (true, 2, 3, 0), (true, 2, 3, 3), (false, 2, 1, 4), (true, 2, 4, 2),
        (true, 3, 5, 2),
    ]),
    // 1: All-Car Domino Pinwheel (0 trucks, 13 agile 2-car dominoes)
    archetype!(13, [
        (true, 2, 2, 4), (true, 2, 0, 0), (false, 2, 2, 0), (true, 2, 0, 3),
        (false, 2, 5, 0), (false, 2, 0, 1), (true, 2, 1, 3), (false, 2, 3, 3),
        (false, 2, 4, 3), (true, 2, 3, 1), (false, 2, 0, 4), (true, 2, 4, 1),
        (true, 2, 5, 2),
    ]),
    // 2: Four-Truck Freight Yard (4 heavy 3-cell trucks + 8 nimble shuttles)
    archetype!(12, [
        (true, 2, 2, 4), (true, 3, 0, 0), (false, 2, 3, 0), (false, 2, 4, 0),
        (true, 2, 1, 1), (false, 3, 0, 2), (false, 3, 2, 3), (false, 3, 5, 3),
        (true, 2, 3, 3), (false, 2, 1, 3), (true, 2, 4, 3), (true, 2, 5, 0),
    ]),
    // 3: Reverse-Park Cul-De-Sac (left-column drops requiring hero back-up staging)
    archetype!(12, [
        (true, 2, 2, 4), (false, 2, 0, 0), (false, 2, 1, 0), (true, 3, 0, 2),
        (false, 2, 5, 0), (true, 2, 1, 2), (false, 2, 4, 3), (false, 3, 3, 3),
        (true, 2, 3, 0), (false, 2, 2, 3), (true, 2, 4, 0), (true, 2, 5, 4),
    ]),
    // 4: Twin Left Towers (stacked col-4/5 double gates + twin left vertical trucks)
    archetype!(13, [
        (true, 2, 2, 4), (false, 3, 0, 0), (false, 3, 1, 3), (true, 2, 0, 2),
        (false, 2, 4, 0), (false, 2, 5, 0), (true, 2, 1, 1), (false, 2, 3, 1),
        (true, 2, 3, 2), (false, 2, 4, 3), (true, 2, 4, 2), (false, 2, 5, 3),
        (true, 3, 5, 2),
    ]),
    // 5: Central Elevator Shaft (opposing vertical trucks in cols 2 & 3)
    archetype!(12, [
        (true, 2, 2, 4), (true, 2, 0, 0), (false, 3, 2, 0), (true, 2, 0, 4),
        (false, 2, 0, 1), (false, 3, 3, 3), (true, 2, 1, 3), (false, 2, 5, 3),
        (true, 2, 3, 0), (false, 2, 4, 3), (true, 2, 4, 1), (true, 2, 5, 0),
    ]),
    // 6: Attic & Basement Sandwich (top & bottom horizontal trucks framing vertical pins)
    archetype!(13, [
        (true, 2, 2, 4), (true, 3, 0, 1), (false, 2, 4, 0), (false, 2, 5, 0),
        (false, 2, 0, 0), (true, 2, 1, 1), (false, 2, 3, 1), (false, 2, 1, 2),
        (true, 2, 3, 2), (false, 2, 4, 3), (false, 2, 0, 3), (true, 2, 4, 1),
        (true, 3, 5, 1),
    ]),
    // 7: Right-Flank Bastion (dense cols 3..5 fortress + left staging pocket)
    archetype!(12, [
        (true, 2, 2, 4), (true, 2, 0, 2), (false, 2, 4, 0), (false, 2, 5, 0),
        (false, 2, 1, 0), (true, 2, 1, 2), (false, 3, 0, 2), (false, 2, 2, 3),
        (false, 2, 3, 3), (true, 2, 3, 4), (true, 2, 4, 4), (true, 3, 5, 2),
    ]),
    // 8: Checkerboard Weave (alternating H2/V2 lattice anchored by a single center truck)
    archetype!(13, [
        (true, 2, 2, 4), (false, 2, 0, 0), (true, 2, 0, 1), (false, 2, 3, 0),
        (true, 2, 0, 4), (false, 2, 1, 1), (true, 2, 1, 4), (false, 3, 2, 3),
        (true, 2, 3, 0), (false, 2, 4, 3), (false, 2, 5, 4), (true, 2, 4, 0),
        (true, 2, 5, 3),
    ]),
    // 9: Seven-Stage Combination Lock (three staggered vertical trucks in cols 1, 2, 4)
    archetype!(12, [
        (true, 2, 2, 4), (false, 3, 1, 0), (true, 2, 0, 2), (false, 2, 5, 0),
        (false, 3, 2, 3), (true, 2, 1, 3), (false, 3, 4, 3), (false, 2, 0, 0),
        (false, 2, 3, 2), (false, 2, 5, 3), (true, 2, 5, 0), (true, 2, 4, 0),
    ]),
    // 10: Clockwise Carousel (4-quadrant rotational shuttle around row 2)
    archetype!(12, [
        (true, 2, 2, 4), (true, 2, 0, 0), (true, 2, 0, 2), (false, 2, 4, 0),
        (false, 2, 5, 0), (false, 2, 0, 2), (true, 2, 1, 1), (false, 2, 3, 1),
        (true, 2, 3, 1), (false, 3, 5, 3), (false, 2, 2, 4), (true, 2, 5, 3),
    ]),
    // 11: Horizontal Louvers (8 horizontal sliders gated by 4 vertical shuttles)
    archetype!(12, [
        (true, 2, 2, 4), (true, 2, 0, 1), (true, 2, 0, 3), (false, 2, 0, 0),
        (true, 2, 1, 2), (false, 2, 5, 0), (false, 3, 1, 2), (false, 3, 4, 3),
        (true, 2, 3, 2), (true, 2, 4, 2), (true, 2, 5, 0), (true, 2, 5, 2),
    ]),
    // 12: Upper Comb & Dual Bottom Trucks (5 top vertical teeth opposing 2 bottom H3 trucks)
    archetype!(12, [
        (true, 2, 2, 4), (false, 2, 0, 0), (false, 2, 2, 0), (false, 2, 3, 0),
        (false, 2, 4, 0), (false, 2, 5, 0), (false, 2, 1, 1), (true, 2, 3, 0),
        (true, 2, 3, 2), (false, 2, 5, 3), (true, 3, 4, 1), (true, 3, 5, 2),
    ]),
    // 13: Asymmetric Diagonal Cascade (top H3 bridge + cols 1 & 4 lower trucks)
    archetype!(12, [
        (true, 2, 2, 4), (true, 3, 0, 2), (false, 2, 0, 0), (true, 2, 1, 1),
        (false, 2, 3, 1), (false, 2, 5, 0), (false, 3, 1, 3), (true, 2, 3, 2),
        (false, 3, 4, 3), (true, 2, 4, 2), (false, 2, 5, 3), (true, 2, 5, 2),
    ]),
    // 14: Split Courtyard (8 outer-wall pillars bridged across central horizontal lanes)
    archetype!(13, [
        (true, 2, 2, 4), (false, 2, 0, 0), (false, 2, 1, 0), (true, 2, 0, 2),
        (false, 2, 4, 0), (false, 2, 5, 0), (true, 2, 1, 2), (false, 2, 0, 3),
        (false, 2, 1, 3), (true, 2, 4, 2), (false, 2, 4, 3), (false, 2, 5, 3),
        (true, 3, 5, 1),
    ]),
    // 15: Triple Horizontal Freight (three H3 trucks stacked across rows 0, 3, 5)
    archetype!(11, [
        (true, 2, 2, 4), (true, 3, 0, 1), (false, 2, 4, 0), (false, 2, 5, 0),
        (false, 3, 0, 1), (true, 2, 1, 1), (true, 3, 3, 1), (false, 2, 4, 3),
        (false, 2, 5, 4), (true, 2, 4, 0), (true, 3, 5, 1),
    ]),
];

/// Compile-time validator proving all 16 flash archetypes have legal bounds, valid Target Car
/// exit placement, no horizontal cars sharing `EXIT_ROW`, and zero overlapping grid cells.
const fn validate_all_archetypes() -> bool {
    let mut a = 0;
    while a < ARCHETYPE_COUNT {
        let arch = &ARCHETYPES[a];
        let count = arch.count as usize;
        if count < 6 || count > MAX_VEHICLES {
            return false;
        }

        let (h0, len0, line0, pos0) = arch.vehicles[TARGET_VEHICLE];
        if !h0 || len0 != 2 || line0 != EXIT_ROW || pos0 != EXIT_COL {
            return false;
        }

        let mut lanes = BoardLanes::EMPTY;
        let mut i = 0;
        while i < count {
            let (is_h, len, line, pos) = arch.vehicles[i];
            if (len != 2 && len != 3) || line >= BOARD_SIZE || pos + len > BOARD_SIZE {
                return false;
            }
            if i > 0 && is_h && line == EXIT_ROW {
                return false;
            }
            let spec = VehicleSpec::new(is_h, len, line);
            if lanes.overlaps(spec, pos) {
                return false;
            }
            lanes.insert(spec, pos);
            i += 1;
        }
        a += 1;
    }
    true
}

static_assertions::const_assert!(validate_all_archetypes());

/// Materializes an archetype from `.rodata` into `(specs, count, solved_seed)`.
fn unpack_archetype(idx: usize) -> ([VehicleSpec; MAX_VEHICLES], u8, StateKey) {
    let arch = &ARCHETYPES[idx & (ARCHETYPE_COUNT - 1)];
    let mut specs = [VehicleSpec::new(true, 2, 0); MAX_VEHICLES];
    let mut seed = StateKey::ZERO;
    let count = arch.count as usize;
    for i in 0..count {
        let (is_h, len, line, pos) = arch.vehicles[i];
        specs[i] = VehicleSpec::new(is_h, len, line);
        seed = seed.with_pos(i, pos);
    }
    (specs, arch.count, seed)
}

// ============================================================================
// Generated Puzzle Output & Fast Inner-Loop PRNG
// ============================================================================

/// Immutable generated Rush Hour puzzle returned by [`PuzzleGenerator`] once exact `PAR`
/// is verified by Multi-Source Reverse-BFS (or forward BFS verification on truncated passes).
#[derive(Clone, Copy, Debug)]
pub struct GeneratedPuzzle {
    pub difficulty: Difficulty,
    pub specs: [VehicleSpec; MAX_VEHICLES],
    pub count: u8,
    pub start_state: StateKey,
    pub par: u8,
    pub evals_used: u16,
}

impl GeneratedPuzzle {
    /// Inert placeholder puzzle used only before the first generation starts.
    pub const fn empty() -> Self {
        Self {
            difficulty: Difficulty::DEFAULT,
            specs: [VehicleSpec::new(true, 2, 0); MAX_VEHICLES],
            count: 0,
            start_state: StateKey::ZERO,
            par: 0,
            evals_used: 0,
        }
    }

    /// Emergency flash-backed verified 6-move puzzle so generation can mathematically never
    /// fail or panic even under degenerate PRNG sequences.
    pub const fn emergency_fallback(difficulty: Difficulty, evals_used: u16) -> Self {
        let mut specs = [VehicleSpec::new(true, 2, 0); MAX_VEHICLES];
        specs[0] = VehicleSpec::new(true, 2, EXIT_ROW);
        specs[1] = VehicleSpec::new(false, 3, 2);
        specs[2] = VehicleSpec::new(true, 2, 3);
        specs[3] = VehicleSpec::new(false, 2, 3);
        specs[4] = VehicleSpec::new(true, 2, 4);
        specs[5] = VehicleSpec::new(false, 3, 5);
        specs[6] = VehicleSpec::new(true, 2, 0);

        let state = StateKey::ZERO
            .with_pos(0, 0)
            .with_pos(1, 0)
            .with_pos(2, 1)
            .with_pos(3, 2)
            .with_pos(4, 3)
            .with_pos(5, 1)
            .with_pos(6, 4);

        Self {
            difficulty,
            specs,
            count: 7,
            start_state: state,
            par: 6,
            evals_used,
        }
    }
}

/// Fast 32-bit xorshift PRNG for inner-loop layout mutations, re-stirred with Ascon/ROSC
/// hardware entropy on every cooperative frame batch.
#[derive(Clone, Copy)]
struct FastRng {
    state: u32,
}

impl FastRng {
    #[inline(always)]
    const fn new(seed: u32) -> Self {
        Self {
            state: if seed == 0 { 0xA5A5_5A5A } else { seed },
        }
    }

    #[inline(always)]
    fn stir(&mut self, entropy: u64) {
        let mixed = (entropy as u32) ^ ((entropy >> 32) as u32);
        self.state ^= mixed;
        if self.state == 0 {
            self.state = 0x6D2B_79F5;
        }
    }

    #[inline(always)]
    fn next_u32(&mut self) -> u32 {
        let mut x = self.state;
        x ^= x << 13;
        x ^= x >> 17;
        x ^= x << 5;
        self.state = x;
        x
    }

    /// Maps 16 bits of PRNG output into `0..bound` via single-cycle `MULS` + `LSRS`
    /// (strictly zero software division on Cortex-M0+).
    #[inline(always)]
    fn range(&mut self, bound: u32) -> u32 {
        if bound <= 1 {
            return 0;
        }
        let r16 = self.next_u32() & 0xFFFF;
        (r16 * bound) >> 16
    }
}

/// Summary returned by a single two-pass Multi-Source Reverse-BFS evaluation.
struct EvalOutcome {
    max_par: u8,
    chosen_state: StateKey,
    chosen_par: u8,
    matched_band: bool,
    exact: bool,
}

/// `96 KB` zero-allocation `.bss` workspace hosting the BFS queue and open-addressed hash table.
///
/// Must NEVER be constructed by value on the Cortex-M0+ stack; always zero directly inside
/// `SCENE_STORAGE` via `core::ptr::write_bytes` inside `RushHourGame::init_at_ptr`.
pub struct SolverWorkspace {
    queue: [StateKey; BFS_MAX_STATES],
    table: [u16; HASH_CAPACITY],
}

static_assertions::const_assert_eq!(core::mem::size_of::<SolverWorkspace>(), 96 * 1024);
static_assertions::const_assert!(!core::mem::needs_drop::<SolverWorkspace>());

impl SolverWorkspace {
    /// Evaluates a solved seed layout (`specs[0..count]`, `seed_solved.is_solved() == true`)
    /// using native 32-bit Two-Pass Multi-Source Reverse-BFS.
    fn evaluate_layout(
        &mut self,
        specs: &[VehicleSpec; MAX_VEHICLES],
        count: usize,
        seed_solved: StateKey,
        min_par: u8,
        max_par: u8,
        rng: &mut FastRng,
    ) -> EvalOutcome {
        // Reject sprawling, under-constrained state graphs early when searching Hard/Extreme.
        let abort_sprawling = min_par >= 12;

        // --- Pass 1: Reachable component discovery ---
        self.table.fill(0);
        let root = seed_solved.with_depth(0);
        self.queue[0] = root;
        let (r_lo, r_hi) = root.key_pair();
        self.insert_known_absent(r_lo, r_hi, 0);

        let (p1_len, p1_truncated, p1_sprawling) = self.run_bfs(specs, count, 1, abort_sprawling);
        if p1_sprawling {
            return EvalOutcome {
                max_par: 0,
                chosen_state: seed_solved,
                chosen_par: 0,
                matched_band: false,
                exact: false,
            };
        }

        // Compact all reachable goal states in-place to `queue[0..goal_count]` at depth 0.
        let mut goal_count = 0usize;
        for i in 0..p1_len {
            let s = self.queue[i];
            if s.is_solved() {
                self.queue[goal_count] = s.with_depth(0);
                goal_count += 1;
            }
        }

        if goal_count == 0 {
            return EvalOutcome {
                max_par: 0,
                chosen_state: seed_solved,
                chosen_par: 0,
                matched_band: false,
                exact: false,
            };
        }

        // --- Pass 2: Multi-Source Reverse-BFS from ALL reachable goal states ---
        self.table.fill(0);
        for i in 0..goal_count {
            let (k_lo, k_hi) = self.queue[i].key_pair();
            self.insert_known_absent(k_lo, k_hi, i);
        }

        let (p2_len, p2_truncated, _) = self.run_bfs(specs, count, goal_count, false);

        // Scan discovered non-goal states (`target.col <= 2`) for a diverse match inside
        // `[min_par, max_par]` using uniform power-of-two sampling across matching states.
        let mut max_depth = 0u8;
        let mut deepest_state = seed_solved;
        let mut band_state: Option<StateKey> = None;
        let mut band_par = 0u8;
        let mut band_hits = 0u32;

        for i in goal_count..p2_len {
            let s = self.queue[i];
            if s.get_pos(TARGET_VEHICLE) > 2 {
                continue;
            }
            let d = s.depth();
            if d > max_depth {
                max_depth = d;
                deepest_state = s;
            }
            if d >= min_par && d <= max_par {
                band_hits = band_hits.wrapping_add(1);
                // Sample across ALL states in the target band (including varied starting columns
                // and blocker positions) rather than always picking one extreme endpoint.
                let replace = if band_state.is_none() {
                    true
                } else if band_hits <= 4 {
                    (rng.next_u32() & 1) == 0
                } else if band_hits <= 32 {
                    (rng.next_u32() & 7) == 0
                } else {
                    (rng.next_u32() & 31) == 0
                };
                if replace {
                    band_state = Some(s);
                    band_par = d;
                }
            }
        }

        let (cand_state, cand_par, in_band) = match band_state {
            Some(s) => (s, band_par, true),
            None => (deepest_state, max_depth, false),
        };

        // If neither BFS pass hit the 8,192-state ceiling, Pass 2 depths are 100% exact.
        if !p1_truncated && !p2_truncated {
            return EvalOutcome {
                max_par: max_depth,
                chosen_state: cand_state,
                chosen_par: cand_par,
                matched_band: in_band,
                exact: max_depth > 0,
            };
        }

        // When a large component truncated Pass 1 or Pass 2, run a single-source forward BFS
        // from `cand_state` to prove its exact optimal `PAR` before accepting it.
        if in_band || cand_par >= min_par {
            if let Some(true_par) = self.verify_exact_par(specs, count, cand_state) {
                let matched = true_par >= min_par && true_par <= max_par;
                return EvalOutcome {
                    max_par: true_par,
                    chosen_state: cand_state,
                    chosen_par: true_par,
                    matched_band: matched,
                    exact: true,
                };
            }
        }

        EvalOutcome {
            max_par: 0,
            chosen_state: seed_solved,
            chosen_par: 0,
            matched_band: false,
            exact: false,
        }
    }

    /// Runs an unweighted single-source forward BFS starting at `start` and returns `Some(par)`
    /// on the very first solved state reached before `BFS_MAX_STATES` overflows.
    pub fn verify_exact_par(
        &mut self,
        specs: &[VehicleSpec; MAX_VEHICLES],
        count: usize,
        start: StateKey,
    ) -> Option<u8> {
        if start.is_solved() {
            return Some(0);
        }

        self.table.fill(0);
        let root = start.with_depth(0);
        self.queue[0] = root;
        let (r_lo, r_hi) = root.key_pair();
        self.insert_known_absent(r_lo, r_hi, 0);

        let mut q_head = 0usize;
        let mut q_tail = 1usize;

        while q_head < q_tail {
            let cur = self.queue[q_head];
            q_head += 1;

            let next_depth = cur.depth().saturating_add(1);
            let depth_bits = (next_depth as u32) << StateKey::DEPTH_SHIFT;
            let (cur_lo, cur_hi) = cur.key_pair();
            let lanes = BoardLanes::from_state(specs, count, cur);

            for i in 0..count {
                let spec = specs[i];
                let pos = cur.get_pos(i);
                let line_bits = if spec.is_horizontal {
                    lanes.rows[spec.fixed_line as usize]
                } else {
                    lanes.cols[spec.fixed_line as usize]
                };

                if i < 8 {
                    let shift = (i + (i << 1)) as u32;
                    let base_lo = cur_lo & !(0x7u32 << shift);

                    // Slide negative (left / up)
                    let mut p = pos;
                    while p > 0 {
                        p -= 1;
                        if (line_bits & (1u8 << p)) != 0 {
                            break;
                        }
                        let cand_lo = base_lo | ((p as u32) << shift);
                        if !self.try_enqueue(cand_lo, cur_hi, depth_bits, &mut q_tail) {
                            return None;
                        }
                    }

                    // Slide positive (right / down)
                    let max_p = spec.max_pos();
                    let mut p = pos;
                    while p < max_p {
                        p += 1;
                        if (line_bits & (1u8 << (p + spec.len - 1))) != 0 {
                            break;
                        }
                        if i == TARGET_VEHICLE && p == EXIT_COL {
                            return Some(next_depth);
                        }
                        let cand_lo = base_lo | ((p as u32) << shift);
                        if !self.try_enqueue(cand_lo, cur_hi, depth_bits, &mut q_tail) {
                            return None;
                        }
                    }
                } else {
                    let j = i - 8;
                    let shift = (j + (j << 1)) as u32;
                    let base_hi = cur_hi & !(0x7u32 << shift);

                    // Slide negative (left / up)
                    let mut p = pos;
                    while p > 0 {
                        p -= 1;
                        if (line_bits & (1u8 << p)) != 0 {
                            break;
                        }
                        let cand_hi = base_hi | ((p as u32) << shift);
                        if !self.try_enqueue(cur_lo, cand_hi, depth_bits, &mut q_tail) {
                            return None;
                        }
                    }

                    // Slide positive (right / down)
                    let max_p = spec.max_pos();
                    let mut p = pos;
                    while p < max_p {
                        p += 1;
                        if (line_bits & (1u8 << (p + spec.len - 1))) != 0 {
                            break;
                        }
                        let cand_hi = base_hi | ((p as u32) << shift);
                        if !self.try_enqueue(cur_lo, cand_hi, depth_bits, &mut q_tail) {
                            return None;
                        }
                    }
                }
            }
        }

        None
    }

    /// Expands `self.queue[0..initial_tail]` using native 32-bit state keys and 8-bit lane masks,
    /// terminating immediately the instant `q_tail` reaches `BFS_MAX_STATES` (no wasted tail spin).
    /// Returns `(final_queue_len, truncated, aborted_sprawling)`.
    fn run_bfs(
        &mut self,
        specs: &[VehicleSpec; MAX_VEHICLES],
        count: usize,
        initial_tail: usize,
        abort_sprawling: bool,
    ) -> (usize, bool, bool) {
        let mut q_head = 0usize;
        let mut q_tail = initial_tail;

        while q_head < q_tail {
            let cur = self.queue[q_head];
            q_head += 1;

            let cur_depth = cur.depth();
            // Wide-open low-blocker boards hit >4,096 states by depth <= 6; abort immediately
            // when hunting Hard/Extreme so zero time is wasted on trivial sprawling graphs.
            if abort_sprawling && q_tail >= 4096 && cur_depth <= 6 {
                return (q_tail, true, true);
            }

            let next_depth = cur_depth.saturating_add(1);
            let depth_bits = (next_depth as u32) << StateKey::DEPTH_SHIFT;
            let (cur_lo, cur_hi) = cur.key_pair();
            let lanes = BoardLanes::from_state(specs, count, cur);

            for i in 0..count {
                let spec = specs[i];
                let pos = cur.get_pos(i);
                let line_bits = if spec.is_horizontal {
                    lanes.rows[spec.fixed_line as usize]
                } else {
                    lanes.cols[spec.fixed_line as usize]
                };

                if i < 8 {
                    let shift = (i + (i << 1)) as u32;
                    let base_lo = cur_lo & !(0x7u32 << shift);

                    let mut p = pos;
                    while p > 0 {
                        p -= 1;
                        if (line_bits & (1u8 << p)) != 0 {
                            break;
                        }
                        let cand_lo = base_lo | ((p as u32) << shift);
                        if !self.try_enqueue(cand_lo, cur_hi, depth_bits, &mut q_tail) {
                            return (q_tail, true, false);
                        }
                    }

                    let max_p = spec.max_pos();
                    let mut p = pos;
                    while p < max_p {
                        p += 1;
                        if (line_bits & (1u8 << (p + spec.len - 1))) != 0 {
                            break;
                        }
                        let cand_lo = base_lo | ((p as u32) << shift);
                        if !self.try_enqueue(cand_lo, cur_hi, depth_bits, &mut q_tail) {
                            return (q_tail, true, false);
                        }
                    }
                } else {
                    let j = i - 8;
                    let shift = (j + (j << 1)) as u32;
                    let base_hi = cur_hi & !(0x7u32 << shift);

                    let mut p = pos;
                    while p > 0 {
                        p -= 1;
                        if (line_bits & (1u8 << p)) != 0 {
                            break;
                        }
                        let cand_hi = base_hi | ((p as u32) << shift);
                        if !self.try_enqueue(cur_lo, cand_hi, depth_bits, &mut q_tail) {
                            return (q_tail, true, false);
                        }
                    }

                    let max_p = spec.max_pos();
                    let mut p = pos;
                    while p < max_p {
                        p += 1;
                        if (line_bits & (1u8 << (p + spec.len - 1))) != 0 {
                            break;
                        }
                        let cand_hi = base_hi | ((p as u32) << shift);
                        if !self.try_enqueue(cur_lo, cand_hi, depth_bits, &mut q_tail) {
                            return (q_tail, true, false);
                        }
                    }
                }
            }
        }

        (q_tail, false, false)
    }

    /// Inserts `(cand_lo | depth_bits, cand_hi)` if not yet visited.
    /// Returns `false` immediately when `cand` is unseen and `queue` is full (`8,192` states).
    #[inline(always)]
    fn try_enqueue(&mut self, cand_lo: u32, cand_hi: u32, depth_bits: u32, q_tail: &mut usize) -> bool {
        let mut slot = hash_key_pair(cand_lo, cand_hi);
        loop {
            let entry = self.table[slot];
            if entry == 0 {
                if *q_tail >= BFS_MAX_STATES {
                    return false;
                }
                let idx = *q_tail;
                self.queue[idx] = StateKey {
                    lo: cand_lo | depth_bits,
                    hi: cand_hi,
                };
                self.table[slot] = (idx + 1) as u16;
                *q_tail = idx + 1;
                return true;
            }
            let existing = self.queue[(entry - 1) as usize];
            if ((existing.lo ^ cand_lo) & StateKey::POS24_MASK) == 0 && existing.hi == cand_hi {
                return true;
            }
            slot = (slot + 1) & HASH_MASK;
        }
    }

    /// Fast insertion for initial seed/goal states.
    #[inline(always)]
    fn insert_known_absent(&mut self, key_lo: u32, key_hi: u32, queue_idx: usize) {
        let mut slot = hash_key_pair(key_lo, key_hi);
        while self.table[slot] != 0 {
            let existing = self.queue[(self.table[slot] - 1) as usize];
            if ((existing.lo ^ key_lo) & StateKey::POS24_MASK) == 0 && existing.hi == key_hi {
                return;
            }
            slot = (slot + 1) & HASH_MASK;
        }
        self.table[slot] = (queue_idx + 1) as u16;
    }
}

/// Cooperative, frame-sliced procedural Rush Hour generator combining:
/// - **Stage 1:** Pure from-scratch structured gatekeeper procedural generation + hill-climbing.
/// - **Stage 2 (`Hard` & `Extreme`):** Session-tracked non-repeating flash archetypes (`16` distinct
///   motifs) subjected to heavy multi-vehicle structural scrambling + post-hit evolutionary mutation
///   so consecutive runs never look or play alike while finishing within ~0.5–3 seconds.
pub struct PuzzleGenerator {
    difficulty: Difficulty,
    active: bool,
    rng: FastRng,
    evals_done: u16,
    max_evals: u16,
    max_evals_shift: u8,
    pure_scratch_budget: u16,

    /// Bitmask of flash archetypes (`0..16`) already consumed in this play session;
    /// preserved across `start(...)` calls and cleared only once all 16 have been used.
    used_archetypes_mask: u16,

    // Current hill-climbing anchor layout (always a valid solved seed).
    cur_specs: [VehicleSpec; MAX_VEHICLES],
    cur_count: u8,
    cur_seed: StateKey,
    cur_max_par: u8,
    hill_steps_left: u8,
    cur_from_archetype: bool,
    evolve_remaining: u8,
    evolved_hit: Option<GeneratedPuzzle>,

    // Best verified puzzle discovered so far (bounded-time fallback).
    best_fallback: GeneratedPuzzle,
    has_fallback: bool,
}

impl PuzzleGenerator {
    /// Creates an idle generator ready for `start(...)`.
    pub const fn idle() -> Self {
        Self {
            difficulty: Difficulty::DEFAULT,
            active: false,
            rng: FastRng::new(0x1234_5678),
            evals_done: 0,
            max_evals: 64,
            max_evals_shift: 6,
            pure_scratch_budget: 64,
            used_archetypes_mask: 0,
            cur_specs: [VehicleSpec::new(true, 2, 0); MAX_VEHICLES],
            cur_count: 0,
            cur_seed: StateKey::ZERO,
            cur_max_par: 0,
            hill_steps_left: 0,
            cur_from_archetype: false,
            evolve_remaining: 0,
            evolved_hit: None,
            best_fallback: GeneratedPuzzle::empty(),
            has_fallback: false,
        }
    }

    /// Starts a fresh procedural generation session for `difficulty` while preserving
    /// `used_archetypes_mask` so consecutive `Hard`/`Extreme` puzzles never repeat motifs.
    pub fn start<R: RngCore>(&mut self, difficulty: Difficulty, random: &mut Random<R>) {
        self.difficulty = difficulty;
        self.active = true;
        self.rng.stir(random.squeeze());
        self.evals_done = 0;

        // Power-of-two evaluation ceilings enable shift-only progress bar rendering:
        // - Easy/Medium run 100% pure from-scratch procedural generation.
        // - Hard/Extreme try pure from-scratch structured seeding first (`40` / `64` evals),
        //   then evolve unseen flash archetypes with heavy structural mutations.
        let (max_evals, shift, scratch_budget) = match difficulty {
            Difficulty::Easy => (32u16, 5u8, 32u16),
            Difficulty::Medium => (64u16, 6u8, 64u16),
            Difficulty::Hard => (128u16, 7u8, 44u16),
            Difficulty::Extreme => (256u16, 8u8, 64u16),
        };
        self.max_evals = max_evals;
        self.max_evals_shift = shift;
        self.pure_scratch_budget = scratch_budget;

        self.cur_count = 0;
        self.cur_max_par = 0;
        self.hill_steps_left = 0;
        self.cur_from_archetype = false;
        self.evolve_remaining = 0;
        self.evolved_hit = None;
        self.has_fallback = false;
        self.best_fallback = GeneratedPuzzle::empty();
    }

    /// Picks a random unused archetype (`0..16`), resetting the session mask only after all 16
    /// distinct archetypes have been played.
    fn next_unseen_archetype(&mut self) -> usize {
        if self.used_archetypes_mask == 0xFFFF {
            self.used_archetypes_mask = 0;
        }
        let available = !self.used_archetypes_mask;
        let free_count = available.count_ones();
        let choice = self.rng.range(free_count);

        let mut bits = available;
        let mut skip = choice;
        while skip > 0 {
            bits &= bits - 1;
            skip -= 1;
        }
        let idx = bits.trailing_zeros() as usize;
        self.used_archetypes_mask |= 1u16 << idx;
        idx
    }

    /// Executes up to `batch_evals` candidate BFS evaluations inside `workspace`.
    pub fn step_batch<R: RngCore>(
        &mut self,
        workspace: &mut SolverWorkspace,
        random: &mut Random<R>,
        batch_evals: u8,
    ) -> Option<GeneratedPuzzle> {
        if !self.active {
            return None;
        }

        self.rng.stir(random.squeeze());

        let (min_par, max_par) = self.difficulty.par_range();
        let (min_v, max_v) = self.difficulty.vehicle_count_range();

        for _ in 0..batch_evals {
            if self.evals_done >= self.max_evals {
                self.active = false;
                if let Some(mut hit) = self.evolved_hit.take() {
                    hit.evals_used = self.evals_done;
                    return Some(hit);
                }
                return Some(if self.has_fallback {
                    let mut p = self.best_fallback;
                    p.evals_used = self.evals_done;
                    p
                } else {
                    GeneratedPuzzle::emergency_fallback(self.difficulty, self.evals_done)
                });
            }

            // Finish post-hit evolution window for archetype-derived boards so the emitted
            // puzzle incorporates extra structural mutations beyond the first band match.
            if self.evolved_hit.is_some() && self.evolve_remaining == 0 {
                self.active = false;
                let mut hit = self.evolved_hit.take().unwrap();
                hit.evals_used = self.evals_done;
                return Some(hit);
            }

            let need_new_seed = self.cur_count == 0
                || (self.hill_steps_left == 0 && self.evolved_hit.is_none());

            let (cand_specs, cand_count, cand_seed, is_fresh_seed) = if need_new_seed {
                if self.evals_done < self.pure_scratch_budget {
                    self.cur_from_archetype = false;
                    let (s, c, k) = generate_structured_solved_layout(min_v, max_v, &mut self.rng);
                    (s, c, k, true)
                } else {
                    self.cur_from_archetype = true;
                    let arch_idx = self.next_unseen_archetype();
                    let (base_s, base_c, base_k) = unpack_archetype(arch_idx);
                    let (s, c, k) = scramble_archetype_seed(
                        &base_s,
                        base_c,
                        base_k,
                        min_v,
                        max_v,
                        &mut self.rng,
                    );
                    (s, c, k, true)
                }
            } else {
                if self.evolve_remaining > 0 {
                    self.evolve_remaining -= 1;
                } else {
                    self.hill_steps_left = self.hill_steps_left.saturating_sub(1);
                }
                let (s, c, k) = mutate_solved_layout(
                    &self.cur_specs,
                    self.cur_count,
                    self.cur_seed,
                    min_v,
                    max_v,
                    &mut self.rng,
                );
                (s, c, k, false)
            };

            self.evals_done = self.evals_done.saturating_add(1);

            let outcome = workspace.evaluate_layout(
                &cand_specs,
                cand_count as usize,
                cand_seed,
                min_par,
                max_par,
                &mut self.rng,
            );

            if outcome.exact && outcome.matched_band {
                let puzzle = GeneratedPuzzle {
                    difficulty: self.difficulty,
                    specs: cand_specs,
                    count: cand_count,
                    start_state: outcome.chosen_state,
                    par: outcome.chosen_par,
                    evals_used: self.evals_done,
                };

                if !self.cur_from_archetype {
                    // 100% pure from-scratch hit: emit immediately!
                    self.active = false;
                    return Some(puzzle);
                }

                // Archetype-derived hit: keep mutating for 8 extra evolutionary evaluations,
                // adopting any further mutated board that still satisfies `[min_par, max_par]`
                // so the board diverges even further from the base motif.
                self.cur_specs = cand_specs;
                self.cur_count = cand_count;
                self.cur_seed = cand_seed;
                self.cur_max_par = outcome.max_par;
                if self.evolved_hit.is_none() {
                    self.evolve_remaining = 8;
                }
                self.evolved_hit = Some(puzzle);
                continue;
            }

            // Track best exact fallback in case budget expires.
            if outcome.exact && outcome.chosen_par > 0 {
                let better_fallback = if !self.has_fallback {
                    true
                } else {
                    score_closeness(outcome.chosen_par, min_par, max_par)
                        < score_closeness(self.best_fallback.par, min_par, max_par)
                };
                if better_fallback {
                    self.best_fallback = GeneratedPuzzle {
                        difficulty: self.difficulty,
                        specs: cand_specs,
                        count: cand_count,
                        start_state: outcome.chosen_state,
                        par: outcome.chosen_par,
                        evals_used: self.evals_done,
                    };
                    self.has_fallback = true;
                }
            }

            // Hill-climb acceptance (kept separate from `evolved_hit` once a band hit exists).
            if self.evolved_hit.is_none() {
                if is_fresh_seed {
                    self.cur_specs = cand_specs;
                    self.cur_count = cand_count;
                    self.cur_seed = cand_seed;
                    self.cur_max_par = outcome.max_par;
                    self.hill_steps_left = if self.cur_from_archetype || outcome.max_par >= 5 {
                        HILL_CLIMB_STEPS
                    } else {
                        4
                    };
                } else if outcome.max_par > self.cur_max_par
                    || (outcome.max_par == self.cur_max_par
                        && outcome.max_par >= 6
                        && (self.rng.next_u32() & 1) == 0)
                {
                    self.cur_specs = cand_specs;
                    self.cur_count = cand_count;
                    self.cur_seed = cand_seed;
                    self.cur_max_par = outcome.max_par;
                }
            }
        }

        None
    }

    #[inline]
    pub const fn difficulty(&self) -> Difficulty {
        self.difficulty
    }

    #[inline]
    pub const fn evals_done(&self) -> u16 {
        self.evals_done
    }

    #[inline]
    pub const fn best_par_so_far(&self) -> u8 {
        if let Some(hit) = &self.evolved_hit {
            hit.par
        } else if self.has_fallback {
            self.best_fallback.par
        } else {
            self.cur_max_par
        }
    }

    /// Computes filled pixel width inside a `bar_width`-pixel progress bar using only
    /// bit-shifts (zero software division on Cortex-M0+).
    #[inline]
    pub const fn progress_pixels(&self, bar_width: u32) -> u32 {
        let filled = ((self.evals_done as u32) * bar_width) >> self.max_evals_shift;
        if filled > bar_width {
            bar_width
        } else {
            filled
        }
    }
}

/// Computes distance of `par` from `[min_par, max_par]` (`0` if inside band).
#[inline(always)]
const fn score_closeness(par: u8, min_par: u8, max_par: u8) -> u8 {
    if par < min_par {
        min_par - par
    } else if par > max_par {
        par - max_par
    } else {
        0
    }
}

/// Single-cycle 32-bit `MULS` hash mapping `(key_lo, key_hi)` into `0..HASH_CAPACITY`.
#[inline(always)]
const fn hash_key_pair(key_lo: u32, key_hi: u32) -> usize {
    let mut h = key_lo.wrapping_mul(0x9E37_79B9) ^ key_hi.wrapping_mul(0x85EB_CA6B);
    h ^= h >> 16;
    h = h.wrapping_mul(0xC2B2_AE35);
    h ^= h >> 13;
    (h as usize) & HASH_MASK
}

/// Constructive blank-slate solved layout generator:
/// Places `vehicle 0` at `EXIT_COL`, seeds `2..=3` vertical gatekeepers in `cols 2..=5`
/// ready to drop across `EXIT_ROW` once `vehicle 0` retreats left (keeping `row 2` cols `1..=3`
/// initially passable), then populates horizontal cross-bolts and secondary pins.
fn generate_structured_solved_layout(
    min_vehicles: u8,
    max_vehicles: u8,
    rng: &mut FastRng,
) -> ([VehicleSpec; MAX_VEHICLES], u8, StateKey) {
    let mut specs = [VehicleSpec::new(true, 2, 0); MAX_VEHICLES];
    specs[TARGET_VEHICLE] = VehicleSpec::new(true, 2, EXIT_ROW);

    let mut seed = StateKey::ZERO.with_pos(TARGET_VEHICLE, EXIT_COL);
    let mut lanes = BoardLanes::EMPTY;
    lanes.insert(specs[TARGET_VEHICLE], EXIT_COL);

    let span = (max_vehicles - min_vehicles + 1) as u32;
    let target_count = min_vehicles + (rng.range(span) as u8);
    let mut count = 1u8;
    let mut trucks = 0u8;

    // 1. Seed 2..=3 vertical gatekeepers in cols 2..=5 parked just above (`pos = 0`) or
    //    below (`pos = 3..=4`) `EXIT_ROW = 2` so `row 2` stays open to retreat in Reverse-BFS!
    let gate_goal = 2 + ((rng.next_u32() & 1) as u8);
    for _ in 0..8 {
        if count >= gate_goal + 1 || count >= target_count {
            break;
        }
        let col = 2 + (rng.range(4) as u8); // cols 2, 3, 4, 5
        let go_below = (rng.next_u32() & 1) != 0;
        let (len, pos) = if go_below {
            let use_truck = trucks < 3 && (rng.next_u32() & 3) == 0;
            if use_truck {
                (3u8, 3u8) // rows 3, 4, 5
            } else {
                (2u8, 3 + ((rng.next_u32() & 1) as u8)) // rows 3..=4 or 4..=5
            }
        } else {
            (2u8, 0u8) // rows 0..=1
        };
        let spec = VehicleSpec::new(false, len, col);
        if !lanes.overlaps(spec, pos) {
            if len == 3 {
                trucks += 1;
            }
            let idx = count as usize;
            specs[idx] = spec;
            seed = seed.with_pos(idx, pos);
            lanes.insert(spec, pos);
            count += 1;
        }
    }

    // 2. Fill remaining vehicles with mixed horizontal cross-bolts and vertical pins.
    while count < target_count {
        if let Some((spec, pos)) = try_place_random_vehicle(&lanes, trucks, rng) {
            if spec.len == 3 {
                trucks += 1;
            }
            let idx = count as usize;
            specs[idx] = spec;
            seed = seed.with_pos(idx, pos);
            lanes.insert(spec, pos);
            count += 1;
        } else {
            break;
        }
    }

    (specs, count, seed)
}

/// Deeply scrambles an archetype solved seed BEFORE evaluation so two runs from the same
/// archetype family never look or play alike:
/// 1. Slides several movable non-target vehicles to random legal positions in the solved state
///    (shifting open pockets to completely different rows/columns).
/// 2. Removes `1..=2` random non-target vehicles and inserts `1..=3` new random cars/trucks
///    into the newly opened pockets.
/// 3. Randomly shuffles non-target vehicle indices `1..count`.
fn scramble_archetype_seed(
    base_specs: &[VehicleSpec; MAX_VEHICLES],
    base_count: u8,
    base_seed: StateKey,
    min_vehicles: u8,
    max_vehicles: u8,
    rng: &mut FastRng,
) -> ([VehicleSpec; MAX_VEHICLES], u8, StateKey) {
    let mut specs = *base_specs;
    let mut count = base_count;
    let mut seed = base_seed;

    // 1. Jostle non-target vehicles along their axes in the solved state (keeping v0 at EXIT_COL).
    for _ in 0..8 {
        if count <= 1 {
            break;
        }
        let idx = 1 + (rng.range((count - 1) as u32) as usize);
        let spec = specs[idx];
        let cur_pos = seed.get_pos(idx);

        // Build occupancy WITHOUT vehicle `idx` to test legal solved slide targets.
        let mut lanes = BoardLanes::EMPTY;
        for j in 0..(count as usize) {
            if j != idx {
                lanes.insert(specs[j], seed.get_pos(j));
            }
        }
        let dir_pos = (rng.next_u32() & 1) != 0;
        let mut new_pos = cur_pos;
        if dir_pos && new_pos < spec.max_pos() && !lanes.overlaps(spec, new_pos + 1) {
            new_pos += 1;
        } else if !dir_pos && new_pos > 0 && !lanes.overlaps(spec, new_pos - 1) {
            new_pos -= 1;
        }
        seed = seed.with_pos(idx, new_pos);
    }

    // 2. Remove 1..=2 random non-target vehicles.
    let removals = 1 + ((rng.next_u32() & 1) as u8);
    for _ in 0..removals {
        if count > min_vehicles && count > 4 {
            let rem_idx = 1 + (rng.range((count - 1) as u32) as usize);
            remove_vehicle(&mut specs, &mut count, &mut seed, rem_idx);
        }
    }

    // 3. Insert 1..=3 freshly rolled cars/trucks into the shifted open spaces.
    let additions = 1 + (rng.range(3) as u8);
    for _ in 0..additions {
        if count >= max_vehicles || (count as usize) >= MAX_VEHICLES {
            break;
        }
        let lanes = BoardLanes::from_state(&specs, count as usize, seed);
        let trucks = count_trucks(&specs, count as usize);
        if let Some((spec, pos)) = try_place_random_vehicle(&lanes, trucks, rng) {
            let idx = count as usize;
            specs[idx] = spec;
            seed = seed.with_pos(idx, pos);
            count += 1;
        }
    }

    // 4. Fisher-Yates shuffle on non-target indices `1..count` so expansion order & rendering vary.
    let n = count as usize;
    if n > 2 {
        let mut i = n - 1;
        while i > 1 {
            let j = 1 + (rng.range(i as u32) as usize);
            if i != j {
                specs.swap(i, j);
                let pi = seed.get_pos(i);
                let pj = seed.get_pos(j);
                seed = seed.with_pos(i, pj).with_pos(j, pi);
            }
            i -= 1;
        }
    }

    (specs, count, seed)
}

/// Applies a single-vehicle hill-climbing mutation (replace, add, slide-and-replace, or remove).
fn mutate_solved_layout(
    specs: &[VehicleSpec; MAX_VEHICLES],
    count: u8,
    seed: StateKey,
    min_vehicles: u8,
    max_vehicles: u8,
    rng: &mut FastRng,
) -> ([VehicleSpec; MAX_VEHICLES], u8, StateKey) {
    let mut next_specs = *specs;
    let mut next_count = count;
    let mut next_seed = seed;

    let roll = rng.next_u32() & 7;
    let can_add = next_count < max_vehicles && (next_count as usize) < MAX_VEHICLES;
    let can_remove = next_count > min_vehicles && next_count > 3;

    if roll < 2 && can_add {
        let lanes = BoardLanes::from_state(&next_specs, next_count as usize, next_seed);
        let trucks = count_trucks(&next_specs, next_count as usize);
        if let Some((spec, pos)) = try_place_random_vehicle(&lanes, trucks, rng) {
            let idx = next_count as usize;
            next_specs[idx] = spec;
            next_seed = next_seed.with_pos(idx, pos);
            next_count += 1;
        }
    } else if roll == 2 && can_remove {
        let rem_idx = 1 + (rng.range((next_count - 1) as u32) as usize);
        remove_vehicle(&mut next_specs, &mut next_count, &mut next_seed, rem_idx);
    } else if next_count > 1 {
        let rep_idx = 1 + (rng.range((next_count - 1) as u32) as usize);
        remove_vehicle(&mut next_specs, &mut next_count, &mut next_seed, rep_idx);

        let lanes = BoardLanes::from_state(&next_specs, next_count as usize, next_seed);
        let trucks = count_trucks(&next_specs, next_count as usize);
        if let Some((spec, pos)) = try_place_random_vehicle(&lanes, trucks, rng) {
            let idx = next_count as usize;
            next_specs[idx] = spec;
            next_seed = next_seed.with_pos(idx, pos);
            next_count += 1;
        }
    }

    (next_specs, next_count, next_seed)
}

/// Removes non-target vehicle `idx` (`1..count`) by swapping in the last vehicle slot and
/// zeroing the vacated 3-bit slot in `seed`.
fn remove_vehicle(
    specs: &mut [VehicleSpec; MAX_VEHICLES],
    count: &mut u8,
    seed: &mut StateKey,
    idx: usize,
) {
    let last = (*count as usize) - 1;
    if idx != last {
        specs[idx] = specs[last];
        let last_pos = seed.get_pos(last);
        *seed = seed.with_pos(idx, last_pos);
    }
    specs[last] = VehicleSpec::new(true, 2, 0);
    *seed = seed.with_pos(last, 0);
    *count -= 1;
}

/// Counts trucks (`len == 3`) among `specs[0..count]`.
#[inline]
fn count_trucks(specs: &[VehicleSpec; MAX_VEHICLES], count: usize) -> u8 {
    let mut trucks = 0u8;
    for spec in &specs[..count] {
        if spec.len == 3 {
            trucks += 1;
        }
    }
    trucks
}

/// Attempts up to `PLACE_ATTEMPTS` random non-overlapping placements respecting Rush Hour rules
/// (no second horizontal vehicle on `EXIT_ROW`, max 4 trucks per board).
fn try_place_random_vehicle(
    lanes: &BoardLanes,
    existing_trucks: u8,
    rng: &mut FastRng,
) -> Option<(VehicleSpec, u8)> {
    for _ in 0..PLACE_ATTEMPTS {
        let bits = rng.next_u32();
        let is_horizontal = (bits & 1) != 0;
        let len = if existing_trucks < 4 && ((bits >> 1) & 3) == 0 {
            3u8
        } else {
            2u8
        };

        let fixed_line = if is_horizontal {
            let r = rng.range((BOARD_SIZE - 1) as u32) as u8;
            if r >= EXIT_ROW { r + 1 } else { r }
        } else {
            rng.range(BOARD_SIZE as u32) as u8
        };

        let spec = VehicleSpec::new(is_horizontal, len, fixed_line);
        let pos = rng.range((spec.max_pos() + 1) as u32) as u8;

        if !lanes.overlaps(spec, pos) {
            return Some((spec, pos));
        }
    }
    None
}
