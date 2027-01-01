use super::config::{
    BOARD_SIZE, BoardLanes, ConfirmAction, Difficulty, EXIT_COL, EXIT_ROW, MAX_VEHICLES, StateKey,
    TARGET_VEHICLE, ToolbarAction, UNDO_CAPACITY, UNDO_MASK, UndoEntry, VehicleSpec,
};
use super::solver::GeneratedPuzzle;
use crate::games::Button;

/// Focus target when navigating in [`Interaction::Selecting`] mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Focus {
    /// Cursor rests on cell `(row, col)` (`0..6, 0..6`) of the `6x6` playfield.
    /// If a vehicle covers `(row, col)`, the entire vehicle is highlighted for grabbing.
    Grid { row: u8, col: u8 },
    /// Cursor rests on one of the 4 buttons in the `2x2` toolbar below the playfield.
    Toolbar(ToolbarAction),
}

/// Two-mode 5-way switch interaction model during active gameplay.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Interaction {
    /// D-pad moves selection across vehicles (with span-skipping) and the 2x2 toolbar;
    /// `Center` grabs a vehicle or triggers the focused toolbar button.
    Selecting,
    /// A vehicle is grabbed; D-pad slides it along its constrained axis (`1` move on drop
    /// regardless of distance slid) and `Center` releases it back to `Selecting`.
    Moving {
        vehicle_idx: u8,
        grab_start_pos: u8,
    },
}

/// Post-solve action choices presented on the Victory modal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WonChoice {
    /// Immediately generate the next puzzle in the current difficulty mode (keeps streak).
    Next,
    /// Return to the `EASY / MEDIUM / HARD / EXTREME` mode selector.
    Mode,
}

/// Modal dialogue layered over the `6x6` playfield.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Overlay {
    /// Active board interaction with no modal open.
    None,
    /// `NO / YES` confirmation guard for `Reset`, `Skip`, or `Mode`.
    /// Defaults to `confirm_yes = false` (`NO`) so accidental double-taps never lose progress.
    Confirm {
        action: ConfirmAction,
        confirm_yes: bool,
    },
    /// Puzzle solved summary (`PERFECT!` when `moves <= par`, else `SOLVED!`).
    Won { choice: WonChoice },
}

/// High-level transition request returned from [`RushHourEngine::on_button`] to `RushHourGame`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EngineAction {
    /// Stay on the active `Playing` screen.
    None,
    /// Transition to `Screen::Generating` for a fresh puzzle in the current difficulty.
    GenerateNext,
    /// Transition back to `Screen::ModeSelect`.
    ChangeMode,
}

/// Zero-allocation playable Rush Hour engine (`< 400 bytes` static footprint).
///
/// Tracks current vehicle positions in a native 32-bit [`StateKey`], enforces single-axis
/// collision-free sliding via 8-bit [`BoardLanes`], bounds undo history to a `128`-entry
/// circular buffer (`256 bytes`, zero OOM), and maintains session `streak` vs `PAR`.
pub struct RushHourEngine {
    specs: [VehicleSpec; MAX_VEHICLES],
    count: u8,
    difficulty: Difficulty,
    par: u8,
    initial_state: StateKey,
    state: StateKey,
    moves: u16,
    streak: u16,
    /// Fixed `128`-slot (`256 B`) circular undo buffer indexed with `& UNDO_MASK` (`& 127`).
    /// Oldest entries wrap smoothly past 128 moves with zero heap allocation and zero OOM risk.
    undo_ring: [UndoEntry; UNDO_CAPACITY],
    undo_write: u8,
    undo_len: u8,
    focus: Focus,
    interaction: Interaction,
    overlay: Overlay,
    /// Remembers the last board column (`0..6`) when dropping into the 2x2 toolbar so pressing
    /// `Up` returns smoothly to the same horizontal region of row 5.
    last_grid_col: u8,
    /// Frame counter used for subtle 1-bpp cursor/arrow animations (`& 0x0F` masks only).
    ticks: u16,
}

// Compile-time SRAM guard: keep `RushHourEngine` strictly <= 512 bytes.
static_assertions::const_assert!(core::mem::size_of::<RushHourEngine>() <= 512);

impl RushHourEngine {
    /// Creates a zeroed, inert engine ready for `.bss` placement.
    pub const fn empty() -> Self {
        Self {
            specs: [VehicleSpec::new(true, 2, 0); MAX_VEHICLES],
            count: 0,
            difficulty: Difficulty::DEFAULT,
            par: 0,
            initial_state: StateKey::ZERO,
            state: StateKey::ZERO,
            moves: 0,
            streak: 0,
            undo_ring: [UndoEntry {
                vehicle_idx: 0,
                prev_pos: 0,
            }; UNDO_CAPACITY],
            undo_write: 0,
            undo_len: 0,
            focus: Focus::Grid {
                row: EXIT_ROW,
                col: 1,
            },
            interaction: Interaction::Selecting,
            overlay: Overlay::None,
            last_grid_col: 1,
            ticks: 0,
        }
    }

    /// Loads a freshly generated BFS-verified puzzle while preserving the current session `streak`.
    pub fn load_puzzle(&mut self, puzzle: &GeneratedPuzzle) {
        self.specs = puzzle.specs;
        self.count = puzzle.count;
        self.difficulty = puzzle.difficulty;
        self.par = puzzle.par;
        self.initial_state = puzzle.start_state;
        self.state = puzzle.start_state;
        self.moves = 0;
        self.undo_write = 0;
        self.undo_len = 0;
        self.interaction = Interaction::Selecting;
        self.overlay = Overlay::None;
        self.ticks = 0;

        // Place initial cursor directly on the nose of the Target Car (`vehicle 0`)
        // so the hero block is immediately highlighted and ready to inspect or grab.
        let hero_nose_col = (puzzle.start_state.get_pos(TARGET_VEHICLE) + 1).min(BOARD_SIZE - 1);
        self.focus = Focus::Grid {
            row: EXIT_ROW,
            col: hero_nose_col,
        };
        self.last_grid_col = hero_nose_col;
    }

    /// Clears the solved streak (called when switching to a different difficulty mode).
    #[inline]
    pub fn reset_streak(&mut self) {
        self.streak = 0;
    }

    /// Advances the frame animation counter (`50 ms` tick cadence during gameplay).
    #[inline]
    pub fn tick(&mut self) {
        self.ticks = self.ticks.wrapping_add(1);
    }

    /// Processes a single debounced 5-way switch press across overlays, `Selecting`, or `Moving`.
    pub fn on_button(&mut self, button: Button) -> EngineAction {
        match self.overlay {
            Overlay::Confirm {
                action,
                confirm_yes,
            } => return self.handle_confirm_input(button, action, confirm_yes),
            Overlay::Won { choice } => return self.handle_won_input(button, choice),
            Overlay::None => {}
        }

        match self.interaction {
            Interaction::Selecting => {
                self.handle_selecting_input(button);
                EngineAction::None
            }
            Interaction::Moving {
                vehicle_idx,
                grab_start_pos,
            } => {
                self.handle_moving_input(button, vehicle_idx, grab_start_pos);
                EngineAction::None
            }
        }
    }

    // ========================================================================
    // Modal Overlay Input Handlers (`Confirm` & `Won`)
    // ========================================================================

    fn handle_confirm_input(
        &mut self,
        button: Button,
        action: ConfirmAction,
        confirm_yes: bool,
    ) -> EngineAction {
        match button {
            Button::Left => {
                self.overlay = Overlay::Confirm {
                    action,
                    confirm_yes: false,
                };
                EngineAction::None
            }
            Button::Right => {
                self.overlay = Overlay::Confirm {
                    action,
                    confirm_yes: true,
                };
                EngineAction::None
            }
            Button::Up | Button::Down => {
                self.overlay = Overlay::Confirm {
                    action,
                    confirm_yes: !confirm_yes,
                };
                EngineAction::None
            }
            Button::Center => {
                self.overlay = Overlay::None;
                if !confirm_yes {
                    return EngineAction::None;
                }
                match action {
                    ConfirmAction::Reset => {
                        self.reset_current_level();
                        EngineAction::None
                    }
                    ConfirmAction::Skip => {
                        // Skipping an unsolved puzzle resets the active win streak.
                        self.streak = 0;
                        EngineAction::GenerateNext
                    }
                    ConfirmAction::Mode => {
                        // Abandoning an unsolved puzzle to change modes resets the streak.
                        self.streak = 0;
                        EngineAction::ChangeMode
                    }
                }
            }
        }
    }

    fn handle_won_input(&mut self, button: Button, choice: WonChoice) -> EngineAction {
        match button {
            Button::Up | Button::Down | Button::Left | Button::Right => {
                let toggled = match choice {
                    WonChoice::Next => WonChoice::Mode,
                    WonChoice::Mode => WonChoice::Next,
                };
                self.overlay = Overlay::Won { choice: toggled };
                EngineAction::None
            }
            Button::Center => {
                self.overlay = Overlay::None;
                match choice {
                    WonChoice::Next => EngineAction::GenerateNext,
                    WonChoice::Mode => EngineAction::ChangeMode,
                }
            }
        }
    }

    // ========================================================================
    // Selecting Mode (Grid Vehicle-Span Skipping + 2x2 Toolbar)
    // ========================================================================

    fn handle_selecting_input(&mut self, button: Button) {
        match self.focus {
            Focus::Grid { row, col } => self.handle_grid_select(button, row, col),
            Focus::Toolbar(action) => self.handle_toolbar_select(button, action),
        }
    }

    fn handle_grid_select(&mut self, button: Button, row: u8, col: u8) {
        let cur_vehicle = self.vehicle_at_cell(row, col);

        match button {
            Button::Left => {
                let next_col = match cur_vehicle {
                    Some(idx) if self.specs[idx].is_horizontal => {
                        let start_col = self.state.get_pos(idx);
                        start_col.saturating_sub(1)
                    }
                    _ => col.saturating_sub(1),
                };
                self.focus = Focus::Grid {
                    row,
                    col: next_col,
                };
                self.last_grid_col = next_col;
            }
            Button::Right => {
                let next_col = match cur_vehicle {
                    Some(idx) if self.specs[idx].is_horizontal => {
                        let end_col = self.state.get_pos(idx) + self.specs[idx].len - 1;
                        (end_col + 1).min(BOARD_SIZE - 1)
                    }
                    _ => (col + 1).min(BOARD_SIZE - 1),
                };
                self.focus = Focus::Grid {
                    row,
                    col: next_col,
                };
                self.last_grid_col = next_col;
            }
            Button::Up => {
                let next_row = match cur_vehicle {
                    Some(idx) if !self.specs[idx].is_horizontal => {
                        let start_row = self.state.get_pos(idx);
                        start_row.saturating_sub(1)
                    }
                    _ => row.saturating_sub(1),
                };
                self.focus = Focus::Grid {
                    row: next_row,
                    col,
                };
            }
            Button::Down => {
                let candidate_row = match cur_vehicle {
                    Some(idx) if !self.specs[idx].is_horizontal => {
                        self.state.get_pos(idx) + self.specs[idx].len
                    }
                    _ => row + 1,
                };

                if candidate_row < BOARD_SIZE {
                    self.focus = Focus::Grid {
                        row: candidate_row,
                        col,
                    };
                } else {
                    // Step cleanly off the bottom edge of the 6x6 board into the 2x2 toolbar.
                    self.last_grid_col = col;
                    let tool = if col < 3 {
                        ToolbarAction::Undo
                    } else {
                        ToolbarAction::Reset
                    };
                    self.focus = Focus::Toolbar(tool);
                }
            }
            Button::Center => {
                if let Some(idx) = cur_vehicle {
                    let grab_start_pos = self.state.get_pos(idx);
                    self.interaction = Interaction::Moving {
                        vehicle_idx: idx as u8,
                        grab_start_pos,
                    };
                }
            }
        }
    }

    fn handle_toolbar_select(&mut self, button: Button, action: ToolbarAction) {
        match button {
            Button::Left | Button::Right => {
                let swapped = match action {
                    ToolbarAction::Undo => ToolbarAction::Reset,
                    ToolbarAction::Reset => ToolbarAction::Undo,
                    ToolbarAction::Skip => ToolbarAction::Mode,
                    ToolbarAction::Mode => ToolbarAction::Skip,
                };
                self.focus = Focus::Toolbar(swapped);
            }
            Button::Down => {
                let lower = match action {
                    ToolbarAction::Undo | ToolbarAction::Skip => ToolbarAction::Skip,
                    ToolbarAction::Reset | ToolbarAction::Mode => ToolbarAction::Mode,
                };
                self.focus = Focus::Toolbar(lower);
            }
            Button::Up => match action {
                ToolbarAction::Skip => self.focus = Focus::Toolbar(ToolbarAction::Undo),
                ToolbarAction::Mode => self.focus = Focus::Toolbar(ToolbarAction::Reset),
                ToolbarAction::Undo => {
                    let col = if self.last_grid_col < 3 {
                        self.last_grid_col
                    } else {
                        1
                    };
                    self.focus = Focus::Grid {
                        row: BOARD_SIZE - 1,
                        col,
                    };
                }
                ToolbarAction::Reset => {
                    let col = if self.last_grid_col >= 3 {
                        self.last_grid_col
                    } else {
                        4
                    };
                    self.focus = Focus::Grid {
                        row: BOARD_SIZE - 1,
                        col,
                    };
                }
            },
            Button::Center => match action {
                ToolbarAction::Undo => {
                    let _ = self.try_undo();
                }
                ToolbarAction::Reset => {
                    self.overlay = Overlay::Confirm {
                        action: ConfirmAction::Reset,
                        confirm_yes: false,
                    };
                }
                ToolbarAction::Skip => {
                    self.overlay = Overlay::Confirm {
                        action: ConfirmAction::Skip,
                        confirm_yes: false,
                    };
                }
                ToolbarAction::Mode => {
                    self.overlay = Overlay::Confirm {
                        action: ConfirmAction::Mode,
                        confirm_yes: false,
                    };
                }
            },
        }
    }

    // ========================================================================
    // Moving Mode (Single-Axis Sliding, PAR Move Commit & Win Detection)
    // ========================================================================

    fn handle_moving_input(&mut self, button: Button, vehicle_idx: u8, grab_start_pos: u8) {
        let idx = vehicle_idx as usize;
        let spec = self.specs[idx];

        match button {
            Button::Left if spec.is_horizontal => self.try_slide_grabbed(idx, grab_start_pos, -1),
            Button::Right if spec.is_horizontal => self.try_slide_grabbed(idx, grab_start_pos, 1),
            Button::Up if !spec.is_horizontal => self.try_slide_grabbed(idx, grab_start_pos, -1),
            Button::Down if !spec.is_horizontal => self.try_slide_grabbed(idx, grab_start_pos, 1),
            Button::Center => {
                // Dropping a block after sliding >= 1 cell along its axis commits 1 move.
                let final_pos = self.state.get_pos(idx);
                if final_pos != grab_start_pos {
                    self.push_undo(UndoEntry {
                        vehicle_idx,
                        prev_pos: grab_start_pos,
                    });
                    self.moves = self.moves.saturating_add(1);
                }
                self.interaction = Interaction::Selecting;
            }
            // Perpendicular D-pad inputs are intentionally ignored while a block is grabbed.
            _ => {}
        }
    }

    fn try_slide_grabbed(&mut self, idx: usize, grab_start_pos: u8, delta: i8) {
        let spec = self.specs[idx];
        let cur_pos = self.state.get_pos(idx);

        let next_pos = if delta < 0 {
            if cur_pos == 0 {
                return;
            }
            cur_pos - 1
        } else {
            if cur_pos >= spec.max_pos() {
                return;
            }
            cur_pos + 1
        };

        let other_lanes = self.lanes_excluding(idx);
        if other_lanes.overlaps(spec, next_pos) {
            return;
        }

        self.state = self.state.with_pos(idx, next_pos);

        // Keep the grid cursor anchored to the moved vehicle so releasing `Center` leaves
        // focus directly on the vehicle's new position.
        let (focus_row, focus_col) = if spec.is_horizontal {
            let c = if idx == TARGET_VEHICLE || delta > 0 {
                next_pos + spec.len - 1
            } else {
                next_pos
            };
            (spec.fixed_line, c)
        } else {
            let r = if delta > 0 {
                next_pos + spec.len - 1
            } else {
                next_pos
            };
            (r, spec.fixed_line)
        };
        self.focus = Focus::Grid {
            row: focus_row,
            col: focus_col,
        };
        self.last_grid_col = focus_col;

        // Instant victory when the Target Car reaches the right-side exit gate (`col == 4`).
        if idx == TARGET_VEHICLE && next_pos == EXIT_COL {
            if next_pos != grab_start_pos {
                self.push_undo(UndoEntry {
                    vehicle_idx: idx as u8,
                    prev_pos: grab_start_pos,
                });
                self.moves = self.moves.saturating_add(1);
            }
            self.streak = self.streak.saturating_add(1);
            self.interaction = Interaction::Selecting;
            self.overlay = Overlay::Won {
                choice: WonChoice::Next,
            };
        }
    }

    // ========================================================================
    // Zero-OOM 128-Slot Circular Undo Ring & Level Reset
    // ========================================================================

    /// Appends a committed move to the 128-slot circular undo buffer in `O(1)` (`& 127`).
    /// If more than 128 moves occur without undo, the oldest entry is overwritten in place.
    #[inline]
    fn push_undo(&mut self, entry: UndoEntry) {
        self.undo_ring[self.undo_write as usize] = entry;
        self.undo_write = (self.undo_write + 1) & UNDO_MASK;
        if (self.undo_len as usize) < UNDO_CAPACITY {
            self.undo_len += 1;
        }
    }

    /// Pops and restores the most recent move if available.
    /// Counts as `+1` move ONLY when an undo entry actually existed and was applied.
    fn try_undo(&mut self) -> bool {
        if self.undo_len == 0 {
            return false;
        }

        let prev_slot = self.undo_write.wrapping_sub(1) & UNDO_MASK;
        let entry = self.undo_ring[prev_slot as usize];
        let idx = entry.vehicle_idx as usize;
        if idx >= (self.count as usize) {
            self.undo_len = 0;
            return false;
        }

        // Defensive collision check before restoring `prev_pos`.
        let other_lanes = self.lanes_excluding(idx);
        if other_lanes.overlaps(self.specs[idx], entry.prev_pos) {
            return false;
        }

        self.undo_write = prev_slot;
        self.undo_len -= 1;
        self.state = self.state.with_pos(idx, entry.prev_pos);
        self.moves = self.moves.saturating_add(1);
        true
    }

    /// Restores the current puzzle's starting positions (`moves = 0`, clears undo history,
    /// preserves session `streak`).
    fn reset_current_level(&mut self) {
        self.state = self.initial_state;
        self.moves = 0;
        self.undo_write = 0;
        self.undo_len = 0;
        self.interaction = Interaction::Selecting;
        let hero_nose_col = (self.initial_state.get_pos(TARGET_VEHICLE) + 1).min(BOARD_SIZE - 1);
        self.focus = Focus::Grid {
            row: EXIT_ROW,
            col: hero_nose_col,
        };
        self.last_grid_col = hero_nose_col;
    }

    // ========================================================================
    // Board Query Accessors for `render.rs`
    // ========================================================================

    /// Builds 8-bit row/column occupancy masks for all active vehicles except `excluded_idx`.
    #[inline]
    fn lanes_excluding(&self, excluded_idx: usize) -> BoardLanes {
        let mut lanes = BoardLanes::EMPTY;
        for i in 0..(self.count as usize) {
            if i != excluded_idx {
                lanes.insert(self.specs[i], self.state.get_pos(i));
            }
        }
        lanes
    }

    /// Builds full 8-bit row/column occupancy masks for all active vehicles.
    #[inline]
    pub fn occupied_lanes(&self) -> BoardLanes {
        BoardLanes::from_state(&self.specs, self.count as usize, self.state)
    }

    /// Returns `Some(vehicle_idx)` if cell `(row, col)` is currently covered by a vehicle.
    pub fn vehicle_at_cell(&self, row: u8, col: u8) -> Option<usize> {
        for i in 0..(self.count as usize) {
            let spec = self.specs[i];
            let pos = self.state.get_pos(i);
            if spec.is_horizontal {
                if row == spec.fixed_line && col >= pos && col < pos + spec.len {
                    return Some(i);
                }
            } else if col == spec.fixed_line && row >= pos && row < pos + spec.len {
                return Some(i);
            }
        }
        None
    }

    /// Returns the currently highlighted vehicle index when in `Selecting` mode on a non-empty cell.
    pub fn selected_vehicle(&self) -> Option<usize> {
        if !matches!(self.interaction, Interaction::Selecting) {
            return None;
        }
        match self.focus {
            Focus::Grid { row, col } => self.vehicle_at_cell(row, col),
            Focus::Toolbar(_) => None,
        }
    }

    /// When a vehicle is grabbed in `Moving` mode, returns `(vehicle_idx, can_slide_neg, can_slide_pos)`
    /// so `render.rs` can display live directional clearance arrows beside the block.
    pub fn grabbed_clearance(&self) -> Option<(usize, bool, bool)> {
        match self.interaction {
            Interaction::Moving { vehicle_idx, .. } => {
                let idx = vehicle_idx as usize;
                let spec = self.specs[idx];
                let pos = self.state.get_pos(idx);
                let others = self.lanes_excluding(idx);
                let can_neg = pos > 0 && !others.overlaps(spec, pos - 1);
                let can_pos = pos < spec.max_pos() && !others.overlaps(spec, pos + 1);
                Some((idx, can_neg, can_pos))
            }
            Interaction::Selecting => None,
        }
    }

    #[inline]
    pub const fn specs(&self) -> &[VehicleSpec; MAX_VEHICLES] {
        &self.specs
    }

    #[inline]
    pub const fn count(&self) -> u8 {
        self.count
    }

    #[inline]
    pub const fn difficulty(&self) -> Difficulty {
        self.difficulty
    }

    #[inline]
    pub const fn par(&self) -> u8 {
        self.par
    }

    #[inline]
    pub const fn state(&self) -> StateKey {
        self.state
    }

    #[inline]
    pub const fn moves(&self) -> u16 {
        self.moves
    }

    #[inline]
    pub const fn streak(&self) -> u16 {
        self.streak
    }

    #[inline]
    pub const fn can_undo(&self) -> bool {
        self.undo_len > 0
    }

    #[inline]
    pub const fn focus(&self) -> Focus {
        self.focus
    }

    #[inline]
    pub const fn interaction(&self) -> Interaction {
        self.interaction
    }

    #[inline]
    pub const fn overlay(&self) -> Overlay {
        self.overlay
    }

    #[inline]
    pub const fn is_perfect_solve(&self) -> bool {
        self.moves <= (self.par as u16)
    }

    #[inline]
    pub const fn ticks(&self) -> u16 {
        self.ticks
    }
}
