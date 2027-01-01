use super::config::{
    BOARD_PX, BOARD_SIZE, BOARD_X, BOARD_Y, CELL_PX, ConfirmAction, Difficulty, EXIT_ROW,
    SCREEN_H, SCREEN_W, TARGET_VEHICLE, ToolbarAction, VehicleSpec,
};
use super::engine::{Focus, Interaction, Overlay, RushHourEngine, WonChoice};
use super::solver::PuzzleGenerator;
use core::fmt::Debug;
use embedded_graphics::{
    Pixel,
    draw_target::DrawTarget,
    geometry::{Point, Size},
    mono_font::{
        MonoTextStyle,
        ascii::{FONT_4X6, FONT_5X8, FONT_6X10},
    },
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{Line, PrimitiveStyle, Rectangle},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};

/// Mode Selector card geometry (`4` cards visible simultaneously on `64 x 128` portrait OLED).
const MODE_CARD_X: i32 = 2;
const MODE_CARD_W: u32 = (SCREEN_W - 4) as u32; // 60 px
const MODE_CARD_H: u32 = 22;
const MODE_CARD_STEP_Y: i32 = 25;
const MODE_LIST_TOP_Y: i32 = 17;

/// 2x2 Toolbar button geometry beneath the `60 x 60` playfield (`y = 87..113`).
const TOOL_LEFT_X: i32 = 2;
const TOOL_RIGHT_X: i32 = 33;
const TOOL_ROW1_Y: i32 = 87;
const TOOL_ROW2_Y: i32 = 101;
const TOOL_W: u32 = 29;
const TOOL_H: u32 = 12;

/// Confirmation modal geometry (`56 x 48 px`) centered over the playfield.
const CONFIRM_X: i32 = 4;
const CONFIRM_Y: i32 = 34;
const CONFIRM_W: u32 = 56;
const CONFIRM_H: u32 = 48;

/// Victory modal geometry (`56 x 72 px`) centered over the playfield.
const WON_X: i32 = 4;
const WON_Y: i32 = 26;
const WON_W: u32 = 56;
const WON_H: u32 = 72;

// ============================================================================
// Mode Selector & Cooperative BFS Generation Screens
// ============================================================================

/// Renders the `EASY / MEDIUM / HARD / EXTREME` portrait difficulty picker (`Medium` default).
pub fn render_mode_select<D: DrawTarget<Color = BinaryColor>>(
    selected_mode: Difficulty,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let center_x = SCREEN_W / 2;
    let text_5x8 = MonoTextStyle::new(&FONT_5X8, BinaryColor::On);
    let text_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill_on = PrimitiveStyle::with_fill(BinaryColor::On);
    let top_center = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    Text::with_text_style("SELECT MODE", Point::new(center_x, 2), text_5x8, top_center)
        .draw(display)
        .unwrap();

    Line::new(Point::new(2, 13), Point::new(SCREEN_W - 3, 13))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

    for (idx, &mode) in Difficulty::ALL.iter().enumerate() {
        let card_y = MODE_LIST_TOP_Y + (idx as i32) * MODE_CARD_STEP_Y;
        let rect = Rectangle::new(
            Point::new(MODE_CARD_X, card_y),
            Size::new(MODE_CARD_W, MODE_CARD_H),
        );

        let fg = if mode == selected_mode {
            rect.into_styled(fill_on).draw(display).unwrap();
            BinaryColor::Off
        } else {
            rect.into_styled(stroke_on).draw(display).unwrap();
            BinaryColor::On
        };

        let title_style = MonoTextStyle::new(&FONT_6X10, fg);
        Text::with_text_style(
            mode.label(),
            Point::new(center_x, card_y + 2),
            title_style,
            top_center,
        )
        .draw(display)
        .unwrap();

        let sub_style = MonoTextStyle::new(&FONT_4X6, fg);
        Text::with_text_style(
            mode.par_label(),
            Point::new(center_x, card_y + 14),
            sub_style,
            top_center,
        )
        .draw(display)
        .unwrap();
    }

    Text::with_text_style(
        "UP/DN + BTN",
        Point::new(center_x, SCREEN_H - 8),
        text_4x6,
        top_center,
    )
    .draw(display)
    .unwrap();
}

/// Renders the live cooperative BFS puzzle generation progress screen.
pub fn render_generating<D: DrawTarget<Color = BinaryColor>>(
    generator: &PuzzleGenerator,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let center_x = SCREEN_W / 2;
    let text_5x8 = MonoTextStyle::new(&FONT_5X8, BinaryColor::On);
    let text_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill_on = PrimitiveStyle::with_fill(BinaryColor::On);
    let top_center = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    Text::with_text_style(
        generator.difficulty().label(),
        Point::new(center_x, 26),
        text_5x8,
        top_center,
    )
    .draw(display)
    .unwrap();

    Text::with_text_style("GENERATING...", Point::new(center_x, 42), text_4x6, top_center)
        .draw(display)
        .unwrap();

    let bar_x = 6;
    let bar_y = 56;
    let bar_w: u32 = 52;
    let bar_h: u32 = 8;
    Rectangle::new(Point::new(bar_x, bar_y), Size::new(bar_w, bar_h))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

    let fill_w = generator.progress_pixels(bar_w - 2);
    if fill_w > 0 {
        Rectangle::new(Point::new(bar_x + 1, bar_y + 1), Size::new(fill_w, bar_h - 2))
            .into_styled(fill_on)
            .draw(display)
            .unwrap();
    }

    let mut num_buf = itoa::Buffer::new();
    let mut line_buf = [0u8; 16];
    let best_str = push_pair(
        &mut line_buf,
        b"BEST PAR:",
        num_buf.format(generator.best_par_so_far()).as_bytes(),
    );
    Text::with_text_style(best_str, Point::new(center_x, 72), text_4x6, top_center)
        .draw(display)
        .unwrap();

    let mut eval_itoa = itoa::Buffer::new();
    let mut eval_buf = [0u8; 16];
    let eval_str = push_pair(
        &mut eval_buf,
        b"BOARDS:",
        eval_itoa.format(generator.evals_done()).as_bytes(),
    );
    Text::with_text_style(eval_str, Point::new(center_x, 82), text_4x6, top_center)
        .draw(display)
        .unwrap();
}

// ============================================================================
// Active Gameplay Screen (`HUD + 6x6 Grid + Vehicles + Toolbar + Modals`)
// ============================================================================

/// Renders the complete `64 x 128` portrait Rush Hour gameplay view and any active overlay.
pub fn render_playing<D: DrawTarget<Color = BinaryColor>>(
    engine: &RushHourEngine,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    draw_hud(engine, display);
    draw_board_frame_and_dots(engine, display);
    draw_vehicles(engine, display);
    draw_cursor_and_clearance(engine, display);
    draw_toolbar(engine, display);
    draw_footer_hint(engine, display);

    match engine.overlay() {
        Overlay::None => {}
        Overlay::Confirm {
            action,
            confirm_yes,
        } => draw_confirm_modal(action, confirm_yes, display),
        Overlay::Won { choice } => draw_won_modal(engine, choice, display),
    }
}

/// Draws the 2-row top HUD (`y = 0..18`):
/// - Row 1: Mode tag (`ESY`/`MED`/`HRD`/`EXT`) on left + `STR:<streak>` on right
/// - Row 2: `MOV:<moves>` on left + `PAR:<par>` (perfect solution move count) on right
fn draw_hud<D: DrawTarget<Color = BinaryColor>>(engine: &RushHourEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let text_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
    let top_left = TextStyleBuilder::new()
        .alignment(Alignment::Left)
        .baseline(Baseline::Top)
        .build();
    let top_right = TextStyleBuilder::new()
        .alignment(Alignment::Right)
        .baseline(Baseline::Top)
        .build();

    // Row 1 (`y = 1`): Mode + Streak
    Text::with_text_style(
        engine.difficulty().short_label(),
        Point::new(2, 1),
        text_4x6,
        top_left,
    )
    .draw(display)
    .unwrap();

    let mut str_itoa = itoa::Buffer::new();
    let mut str_buf = [0u8; 16];
    let streak_str = push_pair(
        &mut str_buf,
        b"STR:",
        str_itoa.format(engine.streak()).as_bytes(),
    );
    Text::with_text_style(streak_str, Point::new(SCREEN_W - 2, 1), text_4x6, top_right)
        .draw(display)
        .unwrap();

    // Row 2 (`y = 9`): Moves + Perfect PAR
    let mut mov_itoa = itoa::Buffer::new();
    let mut mov_buf = [0u8; 16];
    let moves_str = push_pair(
        &mut mov_buf,
        b"MOV:",
        mov_itoa.format(engine.moves()).as_bytes(),
    );
    Text::with_text_style(moves_str, Point::new(2, 9), text_4x6, top_left)
        .draw(display)
        .unwrap();

    let mut par_itoa = itoa::Buffer::new();
    let mut par_buf = [0u8; 16];
    let par_str = push_pair(
        &mut par_buf,
        b"PAR:",
        par_itoa.format(engine.par()).as_bytes(),
    );
    Text::with_text_style(par_str, Point::new(SCREEN_W - 2, 9), text_4x6, top_right)
        .draw(display)
        .unwrap();

    // Subtle separator rule above the board frame.
    Line::new(Point::new(2, 17), Point::new(SCREEN_W - 3, 17))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(display)
        .unwrap();
}

/// Draws the `62 x 62` outer wall around the `60 x 60` (`6x6` @ `10x10 px`) grid, cuts open the
/// right-side exit gate on `EXIT_ROW` (row 2), and plots center guide dots on unoccupied cells.
fn draw_board_frame_and_dots<D: DrawTarget<Color = BinaryColor>>(
    engine: &RushHourEngine,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill_off = PrimitiveStyle::with_fill(BinaryColor::Off);

    Rectangle::new(
        Point::new(BOARD_X - 1, BOARD_Y - 1),
        Size::new((BOARD_PX + 2) as u32, (BOARD_PX + 2) as u32),
    )
    .into_styled(stroke_on)
    .draw(display)
    .unwrap();

    // Cut open the 10-px exit gate on the right wall (`x = 62`, `y = 42..52`) + exit chevron pip.
    let exit_y = BOARD_Y + (EXIT_ROW as i32) * CELL_PX;
    Rectangle::new(
        Point::new(BOARD_X + BOARD_PX, exit_y),
        Size::new(1, CELL_PX as u32),
    )
    .into_styled(fill_off)
    .draw(display)
    .unwrap();

    // 1-px gate flanges + subtle exit marker at `x = 63` so the exit opening pops visually.
    plot(display, BOARD_X + BOARD_PX + 1, exit_y - 1, BinaryColor::On);
    plot(display, BOARD_X + BOARD_PX + 1, exit_y + CELL_PX, BinaryColor::On);
    plot(display, BOARD_X + BOARD_PX + 1, exit_y + 4, BinaryColor::On);
    plot(display, BOARD_X + BOARD_PX + 1, exit_y + 5, BinaryColor::On);

    // Center guide dot on every unoccupied grid cell for instant 1/2/3-cell gap reading.
    let lanes = engine.occupied_lanes();
    for r in 0..BOARD_SIZE {
        let row_bits = lanes.rows[r as usize];
        for c in 0..BOARD_SIZE {
            if (row_bits & (1u8 << c)) == 0 {
                let cx = BOARD_X + (c as i32) * CELL_PX + 4;
                let cy = BOARD_Y + (r as i32) * CELL_PX + 4;
                plot(display, cx, cy, BinaryColor::On);
            }
        }
    }
}

/// Renders all active vehicles with distinct 1-bpp silhouettes:
/// - **Target Car (`idx == 0`):** Beveled solid white body with a dark `>` exit chevron.
/// - **Cars (`len == 2`):** Beveled outline with an interior windshield/roof bar.
/// - **Trucks (`len == 3`):** Beveled outline with a `1/3` cab divider + cargo bed stripe.
/// - **Grabbed (`Moving` mode):** High-contrast solid fill with dark internal axis arrows.
fn draw_vehicles<D: DrawTarget<Color = BinaryColor>>(engine: &RushHourEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let grabbed_idx = match engine.interaction() {
        Interaction::Moving { vehicle_idx, .. } => Some(vehicle_idx as usize),
        Interaction::Selecting => None,
    };

    let specs = engine.specs();
    let state = engine.state();

    for idx in 0..(engine.count() as usize) {
        let spec = specs[idx];
        let pos = state.get_pos(idx);
        let (x, y, w, h) = vehicle_rect(spec, pos);
        let is_grabbed = grabbed_idx == Some(idx);

        if idx == TARGET_VEHICLE {
            draw_target_car(x, y, w, h, is_grabbed, display);
        } else if is_grabbed {
            draw_grabbed_blocker(x, y, w, h, spec.is_horizontal, display);
        } else if spec.len == 3 {
            draw_truck(x, y, w, h, spec.is_horizontal, display);
        } else {
            draw_car(x, y, w, h, spec.is_horizontal, display);
        }
    }
}

/// Computes the `1-px`-inset pixel bounding box `(x, y, w, h)` for `spec` at `pos`
/// (`18 x 8` for cars, `28 x 8` for trucks, preserving a crisp `2-px` dark gutter).
#[inline]
fn vehicle_rect(spec: VehicleSpec, pos: u8) -> (i32, i32, i32, i32) {
    let (row, col) = spec.cell_at(pos, 0);
    let x = BOARD_X + (col as i32) * CELL_PX + 1;
    let y = BOARD_Y + (row as i32) * CELL_PX + 1;
    let (w, h) = if spec.is_horizontal {
        ((spec.len as i32) * CELL_PX - 2, CELL_PX - 2)
    } else {
        (CELL_PX - 2, (spec.len as i32) * CELL_PX - 2)
    };
    (x, y, w, h)
}

/// Draws the solid `BinaryColor::On` Target Car (`18 x 8 px`) with beveled corners and a dark `>` chevron.
fn draw_target_car<D: DrawTarget<Color = BinaryColor>>(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    is_grabbed: bool,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32))
        .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
        .draw(display)
        .unwrap();
    bevel_corners(x, y, w, h, display);

    // Dark `>` chevron cutout pointing right toward the exit gate.
    let cx = x + w - 6;
    let cy = y + 2;
    plot(display, cx, cy, BinaryColor::Off);
    plot(display, cx + 1, cy + 1, BinaryColor::Off);
    plot(display, cx + 2, cy + 1, BinaryColor::Off);
    plot(display, cx + 2, cy + 2, BinaryColor::Off);
    plot(display, cx + 1, cy + 2, BinaryColor::Off);
    plot(display, cx, cy + 3, BinaryColor::Off);

    // When grabbed in Moving Mode, carve a second tail chevron so grab state is unmistakable.
    if is_grabbed {
        let tx = x + 3;
        plot(display, tx, cy, BinaryColor::Off);
        plot(display, tx + 1, cy + 1, BinaryColor::Off);
        plot(display, tx + 1, cy + 2, BinaryColor::Off);
        plot(display, tx, cy + 3, BinaryColor::Off);
    }
}

/// Draws a standard `len == 2` car (`18 x 8` or `8 x 18 px`) with beveled corners and windshield detail.
fn draw_car<D: DrawTarget<Color = BinaryColor>>(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    is_horizontal: bool,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
    bevel_corners(x, y, w, h, display);

    if is_horizontal {
        // Vertical windshield pillars inside the cabin.
        Line::new(Point::new(x + 5, y + 2), Point::new(x + 5, y + h - 3))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();
        Line::new(Point::new(x + w - 6, y + 2), Point::new(x + w - 6, y + h - 3))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();
    } else {
        // Horizontal windshield pillars inside the cabin.
        Line::new(Point::new(x + 2, y + 5), Point::new(x + w - 3, y + 5))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();
        Line::new(Point::new(x + 2, y + h - 6), Point::new(x + w - 3, y + h - 6))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();
    }
}

/// Draws a `len == 3` truck (`28 x 8` or `8 x 28 px`) with a `1/3` cab wall + cargo bed rib.
fn draw_truck<D: DrawTarget<Color = BinaryColor>>(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    is_horizontal: bool,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
    bevel_corners(x, y, w, h, display);

    if is_horizontal {
        // Cab partition at +8 px + dual cargo bed rails.
        Line::new(Point::new(x + 8, y + 1), Point::new(x + 8, y + h - 2))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();
        Line::new(Point::new(x + 11, y + 3), Point::new(x + w - 4, y + 3))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();
    } else {
        // Cab partition at +8 px + cargo bed spine.
        Line::new(Point::new(x + 1, y + 8), Point::new(x + w - 2, y + 8))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();
        Line::new(Point::new(x + 3, y + 11), Point::new(x + 3, y + h - 4))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();
    }
}

/// Draws a non-target car or truck inverted (`BinaryColor::On` fill) while grabbed in `Moving` mode,
/// carving dark bi-directional axis pips inside the body.
fn draw_grabbed_blocker<D: DrawTarget<Color = BinaryColor>>(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    is_horizontal: bool,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    Rectangle::new(Point::new(x, y), Size::new(w as u32, h as u32))
        .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
        .draw(display)
        .unwrap();
    bevel_corners(x, y, w, h, display);

    if is_horizontal {
        let mid_y = y + 3;
        // Left `<` pip
        plot(display, x + 3, mid_y, BinaryColor::Off);
        plot(display, x + 3, mid_y + 1, BinaryColor::Off);
        plot(display, x + 4, mid_y - 1, BinaryColor::Off);
        plot(display, x + 4, mid_y + 2, BinaryColor::Off);
        // Right `>` pip
        plot(display, x + w - 4, mid_y, BinaryColor::Off);
        plot(display, x + w - 4, mid_y + 1, BinaryColor::Off);
        plot(display, x + w - 5, mid_y - 1, BinaryColor::Off);
        plot(display, x + w - 5, mid_y + 2, BinaryColor::Off);
    } else {
        let mid_x = x + 3;
        // Top `^` pip
        plot(display, mid_x, y + 3, BinaryColor::Off);
        plot(display, mid_x + 1, y + 3, BinaryColor::Off);
        plot(display, mid_x - 1, y + 4, BinaryColor::Off);
        plot(display, mid_x + 2, y + 4, BinaryColor::Off);
        // Bottom `v` pip
        plot(display, mid_x, y + h - 4, BinaryColor::Off);
        plot(display, mid_x + 1, y + h - 4, BinaryColor::Off);
        plot(display, mid_x - 1, y + h - 5, BinaryColor::Off);
        plot(display, mid_x + 2, y + h - 5, BinaryColor::Off);
    }
}

/// Clears the 4 corner pixels of a vehicle bounding box and restores inner corner pixels on
/// outlined vehicles so every block has a rounded, unmistakable arcade silhouette.
#[inline]
fn bevel_corners<D: DrawTarget<Color = BinaryColor>>(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    plot(display, x, y, BinaryColor::Off);
    plot(display, x + w - 1, y, BinaryColor::Off);
    plot(display, x, y + h - 1, BinaryColor::Off);
    plot(display, x + w - 1, y + h - 1, BinaryColor::Off);

    plot(display, x + 1, y + 1, BinaryColor::On);
    plot(display, x + w - 2, y + 1, BinaryColor::On);
    plot(display, x + 1, y + h - 2, BinaryColor::On);
    plot(display, x + w - 2, y + h - 2, BinaryColor::On);
}

/// Draws tactical L-shaped selection corner brackets in `Selecting` mode (which never fuse into
/// neighboring blocks thanks to the `2-px` cell gutter) or live free-lane slide arrows in `Moving` mode.
fn draw_cursor_and_clearance<D: DrawTarget<Color = BinaryColor>>(
    engine: &RushHourEngine,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    if let Some((idx, can_neg, can_pos)) = engine.grabbed_clearance() {
        let spec = engine.specs()[idx];
        let pos = engine.state().get_pos(idx);
        let (x, y, w, h) = vehicle_rect(spec, pos);

        // Frame the grabbed vehicle with outer L-brackets.
        draw_corner_brackets(x - 1, y - 1, w + 2, h + 2, 3, display);

        // Draw animated 3-pixel clearance chevrons in immediately adjacent open cells!
        let nudge = ((engine.ticks() >> 2) & 1) as i32;
        if spec.is_horizontal {
            let cy = y + 3;
            if can_neg {
                let ax = x - 4 - nudge;
                plot(display, ax, cy, BinaryColor::On);
                plot(display, ax, cy + 1, BinaryColor::On);
                plot(display, ax + 1, cy - 1, BinaryColor::On);
                plot(display, ax + 1, cy + 2, BinaryColor::On);
            }
            if can_pos {
                let ax = x + w + 3 + nudge;
                plot(display, ax, cy, BinaryColor::On);
                plot(display, ax, cy + 1, BinaryColor::On);
                plot(display, ax - 1, cy - 1, BinaryColor::On);
                plot(display, ax - 1, cy + 2, BinaryColor::On);
            }
        } else {
            let cx = x + 3;
            if can_neg {
                let ay = y - 4 - nudge;
                plot(display, cx, ay, BinaryColor::On);
                plot(display, cx + 1, ay, BinaryColor::On);
                plot(display, cx - 1, ay + 1, BinaryColor::On);
                plot(display, cx + 2, ay + 1, BinaryColor::On);
            }
            if can_pos {
                let ay = y + h + 3 + nudge;
                plot(display, cx, ay, BinaryColor::On);
                plot(display, cx + 1, ay, BinaryColor::On);
                plot(display, cx - 1, ay - 1, BinaryColor::On);
                plot(display, cx + 2, ay - 1, BinaryColor::On);
            }
        }
        return;
    }

    // `Selecting` mode: highlight either the full covered vehicle or the empty 10x10 cell.
    if let Focus::Grid { row, col } = engine.focus() {
        if let Some(idx) = engine.selected_vehicle() {
            let spec = engine.specs()[idx];
            let pos = engine.state().get_pos(idx);
            let (x, y, w, h) = vehicle_rect(spec, pos);
            draw_corner_brackets(x - 1, y - 1, w + 2, h + 2, 4, display);
        } else {
            let cx = BOARD_X + (col as i32) * CELL_PX + 1;
            let cy = BOARD_Y + (row as i32) * CELL_PX + 1;
            draw_corner_brackets(cx, cy, CELL_PX - 2, CELL_PX - 2, 2, display);
        }
    }
}

/// Draws 4 L-shaped corner brackets of arm length `arm` around `(x, y, w, h)`.
fn draw_corner_brackets<D: DrawTarget<Color = BinaryColor>>(
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    arm: i32,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let x2 = x + w - 1;
    let y2 = y + h - 1;

    // Top-left
    Line::new(Point::new(x, y), Point::new(x + arm, y))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
    Line::new(Point::new(x, y), Point::new(x, y + arm))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

    // Top-right
    Line::new(Point::new(x2 - arm, y), Point::new(x2, y))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
    Line::new(Point::new(x2, y), Point::new(x2, y + arm))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

    // Bottom-left
    Line::new(Point::new(x, y2 - arm), Point::new(x, y2))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
    Line::new(Point::new(x, y2), Point::new(x + arm, y2))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

    // Bottom-right
    Line::new(Point::new(x2 - arm, y2), Point::new(x2, y2))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
    Line::new(Point::new(x2, y2 - arm), Point::new(x2, y2))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
}

/// Draws the 2x2 selectable toolbar (`UNDO`, `RESET`, `SKIP`, `MODE`) below the playfield.
fn draw_toolbar<D: DrawTarget<Color = BinaryColor>>(engine: &RushHourEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let focused_tool = match (engine.interaction(), engine.focus()) {
        (Interaction::Selecting, Focus::Toolbar(action)) => Some(action),
        _ => None,
    };

    let buttons = [
        (ToolbarAction::Undo, "UNDO", TOOL_LEFT_X, TOOL_ROW1_Y),
        (ToolbarAction::Reset, "RESET", TOOL_RIGHT_X, TOOL_ROW1_Y),
        (ToolbarAction::Skip, "SKIP", TOOL_LEFT_X, TOOL_ROW2_Y),
        (ToolbarAction::Mode, "MODE", TOOL_RIGHT_X, TOOL_ROW2_Y),
    ];

    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill_on = PrimitiveStyle::with_fill(BinaryColor::On);
    let top_center = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    for (action, label, bx, by) in buttons {
        let is_focused = focused_tool == Some(action);
        let rect = Rectangle::new(Point::new(bx, by), Size::new(TOOL_W, TOOL_H));

        let fg = if is_focused {
            rect.into_styled(fill_on).draw(display).unwrap();
            BinaryColor::Off
        } else {
            rect.into_styled(stroke_on).draw(display).unwrap();
            // Bevel unselected `UNDO` corners when undo history is empty as a subtle state cue.
            if action == ToolbarAction::Undo && !engine.can_undo() {
                plot(display, bx, by, BinaryColor::Off);
                plot(display, bx + (TOOL_W as i32) - 1, by, BinaryColor::Off);
                plot(display, bx, by + (TOOL_H as i32) - 1, BinaryColor::Off);
                plot(
                    display,
                    bx + (TOOL_W as i32) - 1,
                    by + (TOOL_H as i32) - 1,
                    BinaryColor::Off,
                );
            }
            BinaryColor::On
        };

        let text_style = MonoTextStyle::new(&FONT_4X6, fg);
        Text::with_text_style(
            label,
            Point::new(bx + (TOOL_W as i32) / 2, by + 3),
            text_style,
            top_center,
        )
        .draw(display)
        .unwrap();
    }
}

/// Draws a context-sensitive 1-line control prompt at the bottom of the portrait display (`y = 119`).
fn draw_footer_hint<D: DrawTarget<Color = BinaryColor>>(engine: &RushHourEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let hint = match engine.interaction() {
        Interaction::Moving { vehicle_idx, .. } => {
            if engine.specs()[vehicle_idx as usize].is_horizontal {
                "L/R:MOVE BTN:OK"
            } else {
                "U/D:MOVE BTN:OK"
            }
        }
        Interaction::Selecting => match engine.focus() {
            Focus::Grid { .. } => {
                if engine.selected_vehicle().is_some() {
                    "BTN:GRAB D:SEL"
                } else {
                    "D-PAD:SELECT"
                }
            }
            Focus::Toolbar(ToolbarAction::Undo) => {
                if engine.can_undo() {
                    "BTN:UNDO(+1MV)"
                } else {
                    "NO UNDO LEFT"
                }
            }
            Focus::Toolbar(ToolbarAction::Reset) => "BTN:RESET LVL",
            Focus::Toolbar(ToolbarAction::Skip) => "BTN:SKIP LVL",
            Focus::Toolbar(ToolbarAction::Mode) => "BTN:PICK MODE",
        },
    };

    let text_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
    let top_center = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    Text::with_text_style(hint, Point::new(SCREEN_W / 2, 119), text_4x6, top_center)
        .draw(display)
        .unwrap();
}

// ============================================================================
// Confirmation & Victory Modals
// ============================================================================

/// Renders a high-contrast `NO / YES` confirmation dialogue for `Reset`, `Skip`, and `Mode`.
fn draw_confirm_modal<D: DrawTarget<Color = BinaryColor>>(
    action: ConfirmAction,
    confirm_yes: bool,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill_on = PrimitiveStyle::with_fill(BinaryColor::On);
    let fill_off = PrimitiveStyle::with_fill(BinaryColor::Off);
    let center_x = SCREEN_W / 2;
    let top_center = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    // 1-px cleared dark halo outside the white modal frame.
    Rectangle::new(
        Point::new(CONFIRM_X - 1, CONFIRM_Y - 1),
        Size::new(CONFIRM_W + 2, CONFIRM_H + 2),
    )
    .into_styled(fill_off)
    .draw(display)
    .unwrap();

    Rectangle::new(
        Point::new(CONFIRM_X, CONFIRM_Y),
        Size::new(CONFIRM_W, CONFIRM_H),
    )
    .into_styled(stroke_on)
    .draw(display)
    .unwrap();

    let text_5x8 = MonoTextStyle::new(&FONT_5X8, BinaryColor::On);
    let text_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);

    Text::with_text_style(
        action.title(),
        Point::new(center_x, CONFIRM_Y + 4),
        text_5x8,
        top_center,
    )
    .draw(display)
    .unwrap();

    let subtitle = match action {
        ConfirmAction::Reset => "MOVES -> 0",
        ConfirmAction::Skip | ConfirmAction::Mode => "STREAK -> 0",
    };
    Text::with_text_style(
        subtitle,
        Point::new(center_x, CONFIRM_Y + 16),
        text_4x6,
        top_center,
    )
    .draw(display)
    .unwrap();

    // Side-by-side `NO` / `YES` pills.
    let btn_y = CONFIRM_Y + 29;
    let btn_w: u32 = 21;
    let btn_h: u32 = 13;
    let choices = [(false, "NO", 9i32), (true, "YES", 34i32)];

    for (is_yes, label, bx) in choices {
        let selected = confirm_yes == is_yes;
        let rect = Rectangle::new(Point::new(bx, btn_y), Size::new(btn_w, btn_h));
        let fg = if selected {
            rect.into_styled(fill_on).draw(display).unwrap();
            BinaryColor::Off
        } else {
            rect.into_styled(stroke_on).draw(display).unwrap();
            BinaryColor::On
        };
        let style = MonoTextStyle::new(&FONT_4X6, fg);
        Text::with_text_style(
            label,
            Point::new(bx + (btn_w as i32) / 2, btn_y + 4),
            style,
            top_center,
        )
        .draw(display)
        .unwrap();
    }
}

/// Renders the Victory summary (`PERFECT!` vs `SOLVED!`, `MOV` vs `PAR`, `STREAK`, `NEXT` / `MODE`).
fn draw_won_modal<D: DrawTarget<Color = BinaryColor>>(
    engine: &RushHourEngine,
    choice: WonChoice,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill_on = PrimitiveStyle::with_fill(BinaryColor::On);
    let fill_off = PrimitiveStyle::with_fill(BinaryColor::Off);
    let center_x = SCREEN_W / 2;
    let top_center = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    Rectangle::new(
        Point::new(WON_X - 1, WON_Y - 1),
        Size::new(WON_W + 2, WON_H + 2),
    )
    .into_styled(fill_off)
    .draw(display)
    .unwrap();

    Rectangle::new(Point::new(WON_X, WON_Y), Size::new(WON_W, WON_H))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

    let text_5x8 = MonoTextStyle::new(&FONT_5X8, BinaryColor::On);
    let text_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);

    let headline = if engine.is_perfect_solve() {
        "PERFECT!"
    } else {
        "SOLVED!"
    };
    Text::with_text_style(headline, Point::new(center_x, WON_Y + 4), text_5x8, top_center)
        .draw(display)
        .unwrap();

    Line::new(
        Point::new(WON_X + 3, WON_Y + 14),
        Point::new(WON_X + (WON_W as i32) - 4, WON_Y + 14),
    )
    .into_styled(stroke_on)
    .draw(display)
    .unwrap();

    // Format `MOV:<m> PAR:<p>` (switching to compact `M:<m> P:<p>` if moves >= 100).
    let mut mov_itoa = itoa::Buffer::new();
    let mov_s = mov_itoa.format(engine.moves()).as_bytes();
    let mut par_itoa = itoa::Buffer::new();
    let par_s = par_itoa.format(engine.par()).as_bytes();
    let (m_tag, p_tag): (&[u8], &[u8]) = if engine.moves() >= 100 {
        (b"M:", b" P:")
    } else {
        (b"MOV:", b" PAR:")
    };
    let mut stat_buf = [0u8; 20];
    let stat_str = push_quad(&mut stat_buf, m_tag, mov_s, p_tag, par_s);
    Text::with_text_style(stat_str, Point::new(center_x, WON_Y + 18), text_4x6, top_center)
        .draw(display)
        .unwrap();

    let mut str_itoa = itoa::Buffer::new();
    let mut str_buf = [0u8; 16];
    let streak_str = push_pair(
        &mut str_buf,
        b"STREAK: ",
        str_itoa.format(engine.streak()).as_bytes(),
    );
    Text::with_text_style(
        streak_str,
        Point::new(center_x, WON_Y + 27),
        text_4x6,
        top_center,
    )
    .draw(display)
    .unwrap();

    // Stacked `NEXT LVL` / `CHG MODE` action buttons.
    let btn_x = 10;
    let btn_w: u32 = 44;
    let btn_h: u32 = 12;
    let actions = [
        (WonChoice::Next, "NEXT LVL", WON_Y + 39),
        (WonChoice::Mode, "CHG MODE", WON_Y + 54),
    ];

    for (item, label, by) in actions {
        let selected = choice == item;
        let rect = Rectangle::new(Point::new(btn_x, by), Size::new(btn_w, btn_h));
        let fg = if selected {
            rect.into_styled(fill_on).draw(display).unwrap();
            BinaryColor::Off
        } else {
            rect.into_styled(stroke_on).draw(display).unwrap();
            BinaryColor::On
        };
        let style = MonoTextStyle::new(&FONT_4X6, fg);
        Text::with_text_style(label, Point::new(center_x, by + 3), style, top_center)
            .draw(display)
            .unwrap();
    }
}

// ============================================================================
// Zero-Allocation Pixel & ASCII Formatting Helpers
// ============================================================================

#[inline(always)]
fn plot<D: DrawTarget<Color = BinaryColor>>(display: &mut D, x: i32, y: i32, color: BinaryColor)
where
    <D as DrawTarget>::Error: Debug,
{
    Pixel(Point::new(x, y), color).draw(display).unwrap();
}

#[inline]
fn push_pair<'a>(out: &'a mut [u8], a: &[u8], b: &[u8]) -> &'a str {
    let n1 = a.len().min(out.len());
    out[..n1].copy_from_slice(&a[..n1]);
    let rem = out.len() - n1;
    let n2 = b.len().min(rem);
    out[n1..n1 + n2].copy_from_slice(&b[..n2]);
    core::str::from_utf8(&out[..n1 + n2]).unwrap_or("")
}

#[inline]
fn push_quad<'a>(out: &'a mut [u8], a: &[u8], b: &[u8], c: &[u8], d: &[u8]) -> &'a str {
    let mut pos = 0usize;
    for part in [a, b, c, d] {
        let rem = out.len() - pos;
        let n = part.len().min(rem);
        out[pos..pos + n].copy_from_slice(&part[..n]);
        pos += n;
    }
    core::str::from_utf8(&out[..pos]).unwrap_or("")
}
