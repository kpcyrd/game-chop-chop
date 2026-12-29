use super::config::{
    FoodEffect, GridPos, SCREEN_H, SCREEN_W, WALL_TOP_Y,
};
use super::engine::{DeathReason, GameStatus, SnakeEngine};
use core::fmt::Debug;
use embedded_graphics::{
    Pixel,
    draw_target::DrawTarget,
    geometry::{Point, Size},
    mono_font::{
        MonoTextStyle,
        ascii::{FONT_4X6, FONT_5X8},
    },
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{Line, PrimitiveStyle, Rectangle},
    text::{Alignment, Baseline, Text},
};

/// Power-of-two animation mask (`16` frames = ~1.18 s at ~13.5 fps).
const FOOD_ANIM_MASK: u32 = 0x0F;

/// Number of `ON` frames out of 16 for `FoodEffect::SubtleBlink` (`87.5%` duty cycle).
const SUBTLE_BLINK_ON_FRAMES: u32 = 14;

/// Number of halo `ON` frames out of 16 for `FoodEffect::Pulse` on a `1x1` food target.
const PULSE_HALO_ON_FRAMES: u32 = 3;

/// Number of cross-arm `ON` frames out of 16 for `FoodEffect::Pulse` on a `3x3` cross target.
const PULSE_CROSS_ON_FRAMES: u32 = 12;

/// Centered Game Over / Victory modal geometry (`54 x 50 px`), leaving a `4-px` playable
/// inspection margin inside all perimeter walls so exact wall/body impact sites stay visible.
const MODAL_X: i32 = 5;
const MODAL_Y: i32 = 44;
const MODAL_W: u32 = 54;
const MODAL_H: u32 = 50;

/// Renders the complete `64x128` portrait Snake frame:
/// 1. Top `64x10` HUD bar (score + optional `logic_render_us` live telemetry).
/// 2. `1-px` fatal perimeter wall border (`x = 0..=63`, `y = 10..=127`).
/// 3. Food pixel(s) according to `FoodEffect` (`Steady`, `SubtleBlink`, or `Pulse`).
/// 4. Contiguous `1x1` snake body via zero-modulo slice iteration.
/// 5. Centered high-contrast modal overlay on `GameOver` or `Won`.
pub fn render<D: DrawTarget<Color = BinaryColor>>(
    engine: &SnakeEngine,
    logic_render_us: u32,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    draw_hud(engine, logic_render_us, display);
    draw_walls(display);
    draw_food(engine, display);
    draw_body(engine, display);

    match engine.status() {
        GameStatus::Playing => {}
        GameStatus::Won => draw_modal(
            "YOU WIN!",
            "FULL GRID",
            engine.score(),
            display,
        ),
        GameStatus::GameOver(reason) => {
            let subtitle = match reason {
                DeathReason::Wall => "HIT WALL",
                DeathReason::SelfCollision => "HIT SELF",
            };
            draw_modal("GAME OVER", subtitle, engine.score(), display);
        }
    }
}

/// Draws the top `64x10` HUD bar (`y in 0..10`) using zero-allocation stack byte buffers.
/// - Normal view: `"SCORE:<n>"` in `FONT_5X8`.
/// - Telemetry view (`Button::Center` toggle): `"S:<n>"` left + `"<us>us"` right in `FONT_4X6`.
fn draw_hud<D: DrawTarget<Color = BinaryColor>>(
    engine: &SnakeEngine,
    logic_render_us: u32,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let text_5x8 = MonoTextStyle::new(&FONT_5X8, BinaryColor::On);
    let mut num_buf = itoa::Buffer::new();
    let score_str = num_buf.format(engine.score());

    let mut line_buf = [0u8; 20];
    if !engine.debug_hud() {
        let label = push_pair(&mut line_buf, b"SCORE:", score_str.as_bytes());
        Text::with_baseline(label, Point::new(1, 1), text_5x8, Baseline::Top)
            .draw(display)
            .unwrap();
    } else {
        // Left: compact score ("S:7192" max = 30 px -> x = 1..=30)
        let left_label = push_pair(&mut line_buf, b"S:", score_str.as_bytes());
        Text::with_baseline(left_label, Point::new(1, 1), text_5x8, Baseline::Top)
            .draw(display)
            .unwrap();

        // Right: live CPU frame time in microseconds ("412us" = 20 px -> x = 43..=62)
        let mut us_itoa = itoa::Buffer::new();
        let us_digits = us_itoa.format(logic_render_us);
        let mut right_buf = [0u8; 16];
        let right_label = push_pair(&mut right_buf, us_digits.as_bytes(), b"us");
        let text_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
        let width_px = (right_label.len() as i32) * 4;
        let right_x = ((SCREEN_W as i32) - 1 - width_px).max(32);

        Text::with_baseline(right_label, Point::new(right_x, 2), text_4x6, Baseline::Top)
            .draw(display)
            .unwrap();
    }
}

/// Draws the `1-px` fatal perimeter wall rectangle spanning `x = 0..=63`, `y = 10..=127`.
#[inline]
fn draw_walls<D: DrawTarget<Color = BinaryColor>>(display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let wall_height = (SCREEN_H - WALL_TOP_Y) as u32; // 118 px (y = 10..=127)
    Rectangle::new(
        Point::new(0, WALL_TOP_Y as i32),
        Size::new(SCREEN_W as u32, wall_height),
    )
    .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
    .draw(display)
    .unwrap();
}

/// Draws the active food target according to `config.food_extent` and `config.food_effect`.
/// Freezes steady-on whenever `status != GameStatus::Playing` so post-mortem screens never
/// hide the food pixel on an off-blink frame.
fn draw_food<D: DrawTarget<Color = BinaryColor>>(engine: &SnakeEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let food = engine.food();
    let extent = engine.config().food_extent;

    if engine.status() != GameStatus::Playing {
        plot_pixel(display, food);
        if extent > 0 {
            draw_cardinal_arms(engine, food, display);
        }
        return;
    }

    let phase = engine.ticks() & FOOD_ANIM_MASK;
    match engine.config().food_effect {
        FoodEffect::Steady => {
            plot_pixel(display, food);
            if extent > 0 {
                draw_cardinal_arms(engine, food, display);
            }
        }
        FoodEffect::SubtleBlink => {
            if phase < SUBTLE_BLINK_ON_FRAMES {
                plot_pixel(display, food);
                if extent > 0 {
                    draw_cardinal_arms(engine, food, display);
                }
            }
        }
        FoodEffect::Pulse => {
            // Always keep the 1x1 center pixel lit so steering alignment is never lost.
            plot_pixel(display, food);
            let show_arms = if extent == 0 {
                phase < PULSE_HALO_ON_FRAMES
            } else {
                phase < PULSE_CROSS_ON_FRAMES
            };
            if show_arms {
                draw_cardinal_arms(engine, food, display);
            }
        }
    }
}

/// Draws the 4 cardinal neighbor pixels around `center`, clipping against perimeter walls
/// and existing snake body pixels so visual pulses never overwrite walls or mask the snake.
fn draw_cardinal_arms<D: DrawTarget<Color = BinaryColor>>(
    engine: &SnakeEngine,
    center: GridPos,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let arms = [
        GridPos::new(center.x.saturating_sub(1), center.y),
        GridPos::new(center.x.saturating_add(1), center.y),
        GridPos::new(center.x, center.y.saturating_sub(1)),
        GridPos::new(center.x, center.y.saturating_add(1)),
    ];

    for arm in arms {
        if arm.is_playable() && !engine.is_occupied(arm) {
            plot_pixel(display, arm);
        }
    }
}

/// Streams all active snake body segments from the ring buffer's contiguous slice pair
/// directly into `DrawTarget::draw_iter` with zero modulo operations.
#[inline]
fn draw_body<D: DrawTarget<Color = BinaryColor>>(engine: &SnakeEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let (first, second) = engine.body_slices();
    display
        .draw_iter(
            first
                .iter()
                .chain(second.iter())
                .map(|pos| Pixel(Point::new(pos.x as i32, pos.y as i32), BinaryColor::On)),
        )
        .unwrap();
}

/// Renders a high-contrast modal box (`54 x 50 px`) with a `1-px` cleared outer halo
/// so surrounding snake coils and wall impact sites remain legible around the dialog.
fn draw_modal<D: DrawTarget<Color = BinaryColor>>(
    title: &str,
    subtitle: &str,
    score: u32,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    // Clear a 1-px margin outside the white modal border for crisp contrast over dense coils.
    Rectangle::new(
        Point::new(MODAL_X - 1, MODAL_Y - 1),
        Size::new(MODAL_W + 2, MODAL_H + 2),
    )
    .into_styled(PrimitiveStyle::with_fill(BinaryColor::Off))
    .draw(display)
    .unwrap();

    // Draw modal border frame.
    Rectangle::new(Point::new(MODAL_X, MODAL_Y), Size::new(MODAL_W, MODAL_H))
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(display)
        .unwrap();

    let center_x = (SCREEN_W as i32) / 2;
    let text_5x8 = MonoTextStyle::new(&FONT_5X8, BinaryColor::On);
    let text_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);

    Text::with_alignment(title, Point::new(center_x, MODAL_Y + 9), text_5x8, Alignment::Center)
        .draw(display)
        .unwrap();

    Text::with_alignment(
        subtitle,
        Point::new(center_x, MODAL_Y + 18),
        text_4x6,
        Alignment::Center,
    )
    .draw(display)
    .unwrap();

    Line::new(
        Point::new(MODAL_X + 3, MODAL_Y + 21),
        Point::new(MODAL_X + (MODAL_W as i32) - 4, MODAL_Y + 21),
    )
    .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
    .draw(display)
    .unwrap();

    let mut score_itoa = itoa::Buffer::new();
    let score_digits = score_itoa.format(score);
    let mut score_line = [0u8; 16];
    let score_str = push_pair(&mut score_line, b"SCR: ", score_digits.as_bytes());

    Text::with_alignment(
        score_str,
        Point::new(center_x, MODAL_Y + 30),
        text_5x8,
        Alignment::Center,
    )
    .draw(display)
    .unwrap();

    Text::with_alignment(
        "BTN: RETRY",
        Point::new(center_x, MODAL_Y + 39),
        text_4x6,
        Alignment::Center,
    )
    .draw(display)
    .unwrap();

    Text::with_alignment(
        "RST: MENU",
        Point::new(center_x, MODAL_Y + 46),
        text_4x6,
        Alignment::Center,
    )
    .draw(display)
    .unwrap();
}

/// Plots a single `1x1` lit pixel on `display`.
#[inline(always)]
fn plot_pixel<D: DrawTarget<Color = BinaryColor>>(display: &mut D, pos: GridPos)
where
    <D as DrawTarget>::Error: Debug,
{
    Pixel(Point::new(pos.x as i32, pos.y as i32), BinaryColor::On)
        .draw(display)
        .unwrap();
}

/// Concatenates two ASCII byte slices into `out` and returns the resulting `&str`
/// with zero heap allocation and zero `core::fmt` code-size overhead.
#[inline]
fn push_pair<'a>(out: &'a mut [u8], prefix: &[u8], suffix: &[u8]) -> &'a str {
    let n1 = prefix.len().min(out.len());
    out[..n1].copy_from_slice(&prefix[..n1]);
    let rem = out.len() - n1;
    let n2 = suffix.len().min(rem);
    out[n1..n1 + n2].copy_from_slice(&suffix[..n2]);
    core::str::from_utf8(&out[..n1 + n2]).unwrap_or("")
}
