use super::assets::{FLAPPY_LOGO, LOGO_W, collectible_icon, player_sprite};
use super::config::{
    CEILING_Y, COLLECTIBLE_W, FLOOR_Y, PILLAR_CAP_H, PILLAR_CAP_W, PILLAR_W, PLAYER_X_NORMAL,
    PLAYER_W, SCREEN_H, SCREEN_W, SKY_MIN_Y, SNARKY_QUIPS, SecretMode, TELEGRAPH_LOOKAHEAD_PX,
    rank_for_score,
};
use super::engine::{FlappyEngine, GameOverChoice, Phase, Pillar};
use core::fmt::Debug;
use embedded_graphics::{
    Pixel,
    draw_target::DrawTarget,
    geometry::{OriginDimensions, Point, Size},
    image::Image,
    mono_font::{
        MonoTextStyle,
        ascii::{FONT_4X6, FONT_5X8},
    },
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{Line, PrimitiveStyle, Rectangle},
    text::{Alignment, Baseline, Text, TextStyleBuilder},
};

/// Game Over modal geometry (`58 x 96 px`), leaving crashed pillars & rails visible around the frame.
const MODAL_X: i32 = 3;
const MODAL_Y: i32 = 18;
const MODAL_W: u32 = 58;
const MODAL_H: u32 = 96;

/// Zero-allocation `DrawTarget` wrapper applying `±2 px` collision screen shake, viewport
/// clipping (`0..64 x 0..128`), and instant 10-point Light Mode <-> Dark Mode inversion.
struct FlappyCanvas<'a, D> {
    inner: &'a mut D,
    dx: i32,
    dy: i32,
    invert: bool,
}

impl<D> OriginDimensions for FlappyCanvas<'_, D> {
    #[inline]
    fn size(&self) -> Size {
        Size::new(SCREEN_W as u32, SCREEN_H as u32)
    }
}

impl<D: DrawTarget<Color = BinaryColor>> DrawTarget for FlappyCanvas<'_, D> {
    type Color = BinaryColor;
    type Error = D::Error;

    #[inline]
    fn draw_iter<I>(&mut self, pixels: I) -> Result<(), Self::Error>
    where
        I: IntoIterator<Item = Pixel<Self::Color>>,
    {
        let dx = self.dx;
        let dy = self.dy;
        let invert = self.invert;

        self.inner.draw_iter(pixels.into_iter().filter_map(|Pixel(pt, color)| {
            let sx = pt.x + dx;
            let sy = pt.y + dy;
            if sx >= 0 && sx < SCREEN_W && sy >= 0 && sy < SCREEN_H {
                let mapped = if invert { color.invert() } else { color };
                Some(Pixel(Point::new(sx, sy), mapped))
            } else {
                None
            }
        }))
    }
}

/// Projects a canonical `[x, x + w)` horizontal span into `MIRROR MODE` (`64 - w - x`) or normal `x`
/// without mirroring HUD digits or floating text strings backwards.
#[inline(always)]
const fn project_x(x: i32, w: i32, mirrored: bool) -> i32 {
    if mirrored {
        SCREEN_W - w - x
    } else {
        x
    }
}

/// Renders the active Flappy Nerd screen (`Title`, `Playing`, `Dying`, or `GameOver`).
pub fn render<D: DrawTarget<Color = BinaryColor>>(engine: &FlappyEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    if engine.phase() == Phase::Title {
        render_title(engine, display);
        return;
    }

    // Pre-fill white background when Light Mode is active (`main.rs` clears to `Off` each frame).
    let invert = engine.light_mode();
    if invert {
        Rectangle::new(Point::new(0, 0), Size::new(SCREEN_W as u32, SCREEN_H as u32))
            .into_styled(PrimitiveStyle::with_fill(BinaryColor::On))
            .draw(display)
            .unwrap();
    }

    let (dx, dy) = engine.shake_offset();
    let mut canvas = FlappyCanvas {
        inner: display,
        dx,
        dy,
        invert,
    };

    draw_hud(engine, &mut canvas);
    draw_rails(engine, &mut canvas);
    draw_collectibles(engine, &mut canvas);
    draw_player(engine, &mut canvas);
    draw_pillars_and_telegraph(engine, &mut canvas);
    draw_particles(engine, &mut canvas);
    draw_vibe_emote(engine, &mut canvas);

    if engine.phase() == Phase::GameOver {
        // Render the Game Over modal unshaken on top of the frozen run backdrop.
        canvas.dx = 0;
        canvas.dy = 0;
        draw_gameover_modal(engine, &mut canvas);
    }
}

// ============================================================================
// Title Screen (Secret D-Pad Combos, Career Rank & Bobbing Mascot)
// ============================================================================

fn render_title<D: DrawTarget<Color = BinaryColor>>(engine: &FlappyEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let center_x = SCREEN_W / 2;
    let text_on = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
    let text_off = MonoTextStyle::new(&FONT_4X6, BinaryColor::Off);
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill_on = PrimitiveStyle::with_fill(BinaryColor::On);
    let top_center = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    // 1. Winged cat-ear `FLAPPY NERD` crest (`48 x 26 px`).
    let logo_x = (SCREEN_W - (LOGO_W as i32)) / 2;
    Image::new(&FLAPPY_LOGO, Point::new(logo_x, 3))
        .draw(display)
        .unwrap();

    // 2. Animated `12 x 12` cat-ear character bobbing & flapping (flips live on `MIRROR MODE`).
    let mode = engine.secret_mode();
    let is_flapping = (engine.ticks() & 4) != 0;
    let bob_y = if is_flapping { 33 } else { 35 };
    let sprite = player_sprite(is_flapping, mode.is_mirrored());
    Image::new(sprite, Point::new((SCREEN_W - PLAYER_W) / 2, bob_y))
        .draw(display)
        .unwrap();

    // 3. Secret Mode banner (`UP,UP` / `LEFT,RIGHT` / `DOWN,DOWN`).
    if mode == SecretMode::Normal {
        Text::with_text_style(mode.badge_label(), Point::new(center_x, 51), text_on, top_center)
            .draw(display)
            .unwrap();
    } else {
        Rectangle::new(Point::new(4, 49), Size::new(56, 10))
            .into_styled(fill_on)
            .draw(display)
            .unwrap();
        Text::with_text_style(mode.badge_label(), Point::new(center_x, 51), text_off, top_center)
            .draw(display)
            .unwrap();
    }
    Text::with_text_style(mode.perk_label(), Point::new(center_x, 61), text_on, top_center)
        .draw(display)
        .unwrap();

    Line::new(Point::new(6, 70), Point::new(SCREEN_W - 7, 70))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

    // 4. Session High Score & Tech-Career Rank (`INTERN` -> `ADA LOVELACE`).
    let mut score_itoa = itoa::Buffer::new();
    let mut best_buf = [0u8; 16];
    let best_str = push_pair(
        &mut best_buf,
        b"BEST: ",
        score_itoa.format(engine.high_score()).as_bytes(),
    );
    Text::with_text_style(best_str, Point::new(center_x, 74), text_on, top_center)
        .draw(display)
        .unwrap();
    Text::with_text_style(
        rank_for_score(engine.high_score()),
        Point::new(center_x, 83),
        text_on,
        top_center,
    )
    .draw(display)
    .unwrap();

    // 5. Exclusive `CENTER: FLY` start button (`D-Pad` stays strictly reserved for combos).
    Rectangle::new(Point::new(4, 97), Size::new(56, 12))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
    Text::with_text_style("CENTER: FLY", Point::new(center_x, 100), text_on, top_center)
        .draw(display)
        .unwrap();

    Text::with_text_style(
        "RST: LAUNCHER",
        Point::new(center_x, SCREEN_H - 9),
        text_on,
        top_center,
    )
    .draw(display)
    .unwrap();
}

// ============================================================================
// Active Flight HUD, Ceiling/Floor Rails, Player, Pillars & Particles
// ============================================================================

/// Draws the top `64 x 10` HUD bar:
/// - Left (`FONT_5X8`): Live score (`x = 1, y = 1`)
/// - Right (`FONT_4X6`): `0.8 s` collectible status toast (`CAFFEINATED`, `COZY`, `RTFM!`, `SHIPPED!`)
///   or active secret mode tag (`SNR`, `MIR`, `ZEN`).
fn draw_hud<D: DrawTarget<Color = BinaryColor>>(engine: &FlappyEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let text_5x8 = MonoTextStyle::new(&FONT_5X8, BinaryColor::On);
    let text_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);

    let mut score_itoa = itoa::Buffer::new();
    let score_str = score_itoa.format(engine.score());
    Text::with_baseline(score_str, Point::new(1, 1), text_5x8, Baseline::Top)
        .draw(display)
        .unwrap();

    let right_label = if let Some(toast) = engine.active_toast() {
        Some(toast)
    } else {
        match engine.secret_mode() {
            SecretMode::Normal => None,
            SecretMode::SeniorDev => Some("SNR"),
            SecretMode::Mirror => Some("MIR"),
            SecretMode::TeaAndZen => Some("ZEN"),
        }
    };

    if let Some(label) = right_label {
        let right_style = TextStyleBuilder::new()
            .alignment(Alignment::Right)
            .baseline(Baseline::Top)
            .build();
        Text::with_text_style(label, Point::new(SCREEN_W - 1, 2), text_4x6, right_style)
            .draw(display)
            .unwrap();
    }
}

/// Draws the `1-px` ceiling rail (`y = 10`) and `4-px` scrolling server-floor cable track (`y = 124..128`).
fn draw_rails<D: DrawTarget<Color = BinaryColor>>(engine: &FlappyEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);

    Line::new(Point::new(0, CEILING_Y), Point::new(SCREEN_W - 1, CEILING_Y))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
    Line::new(Point::new(0, FLOOR_Y), Point::new(SCREEN_W - 1, FLOOR_Y))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

    let scroll = engine.floor_scroll_px();
    let mirrored = engine.secret_mode().is_mirrored();

    for x in 0..SCREEN_W {
        let phase = if mirrored {
            (x - scroll) & 3
        } else {
            (x + scroll) & 3
        };
        if phase == 0 {
            plot(display, x, FLOOR_Y + 1, BinaryColor::On);
            let slant_x = if mirrored { x + 1 } else { x - 1 };
            if slant_x >= 0 && slant_x < SCREEN_W {
                plot(display, slant_x, FLOOR_Y + 2, BinaryColor::On);
            }
        }
    }
    Line::new(
        Point::new(0, SCREEN_H - 1),
        Point::new(SCREEN_W - 1, SCREEN_H - 1),
    )
    .into_styled(stroke_on)
    .draw(display)
    .unwrap();
}

/// Draws active `8 x 8` Nerd Collectibles (`Coffee`, `Tea`, `Book`, `Laptop`) with a subtle 1-px bob.
fn draw_collectibles<D: DrawTarget<Color = BinaryColor>>(engine: &FlappyEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let mirrored = engine.secret_mode().is_mirrored();
    let bob = ((engine.ticks() >> 2) & 1) as i32;

    for item in engine.collectibles() {
        if !item.active {
            continue;
        }
        let sx = project_x(item.x_px(), COLLECTIBLE_W, mirrored);
        if sx + COLLECTIBLE_W <= 0 || sx >= SCREEN_W {
            continue;
        }
        let sy = (item.y_px as i32) - bob;
        Image::new(collectible_icon(item.kind), Point::new(sx, sy))
            .draw(display)
            .unwrap();
    }
}

/// Draws the `12 x 12` cat-ear nerd sprite (`glide` vs `flap`, normal vs `MIRROR MODE`).
fn draw_player<D: DrawTarget<Color = BinaryColor>>(engine: &FlappyEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let mirrored = engine.secret_mode().is_mirrored();
    let sx = project_x(PLAYER_X_NORMAL, PLAYER_W, mirrored);
    let sy = engine.player_y_px();
    let sprite = player_sprite(engine.is_flapping(), mirrored);
    Image::new(sprite, Point::new(sx, sy))
        .draw(display)
        .unwrap();
}

/// Draws all active server-rack / book-stack pillars, shatterable 1-px dashed "Glass Ceilings",
/// and the `2-px` entry-bezel gap telegraph for upcoming off-screen pillars.
fn draw_pillars_and_telegraph<D: DrawTarget<Color = BinaryColor>>(
    engine: &FlappyEngine,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let mirrored = engine.secret_mode().is_mirrored();
    let gap_h = engine.secret_mode().gap_height();
    let blink_on = (engine.ticks() & 8) != 0;

    for pillar in engine.pillars() {
        if !pillar.active {
            continue;
        }

        let canonical_x = pillar.x_px();
        let gap_top = pillar.gap_top_px();
        let gap_bottom = gap_top + gap_h;

        // 2-px Entry-Bezel Gap Telegraph when a pillar is `1..=14 px` off-screen!
        if canonical_x >= SCREEN_W && canonical_x <= SCREEN_W + TELEGRAPH_LOOKAHEAD_PX {
            let bezel_x = if mirrored { 0 } else { SCREEN_W - 2 };
            let fill_on = PrimitiveStyle::with_fill(BinaryColor::On);
            Rectangle::new(Point::new(bezel_x, gap_top), Size::new(2, 2))
                .into_styled(fill_on)
                .draw(display)
                .unwrap();
            Rectangle::new(Point::new(bezel_x, gap_bottom - 2), Size::new(2, 2))
                .into_styled(fill_on)
                .draw(display)
                .unwrap();
            continue;
        }

        let sx = project_x(canonical_x, PILLAR_W, mirrored);
        if sx + PILLAR_CAP_W < 0 || sx - 1 >= SCREEN_W {
            continue;
        }

        draw_single_pillar(pillar, sx, gap_top, gap_bottom, blink_on, display);

        // Shatterable 1-px vertically dashed "Glass Ceiling" across the gap.
        if pillar.glass_ceiling {
            let gx = project_x(canonical_x + (PILLAR_W / 2), 1, mirrored);
            if gx >= 0 && gx < SCREEN_W {
                let mut gy = gap_top;
                while gy < gap_bottom {
                    if ((gy - gap_top) & 3) < 2 {
                        plot(display, gx, gy, BinaryColor::On);
                    }
                    gy += 1;
                }
            }
        }
    }
}

/// Renders one `8 px`-wide server-rack (`style == 0`) or book-stack (`style == 1`) pillar pair
/// with `10 x 3 px` flared cap flanges and crisp 1-bit interior detail lines.
fn draw_single_pillar<D: DrawTarget<Color = BinaryColor>>(
    pillar: &Pillar,
    sx: i32,
    gap_top: i32,
    gap_bottom: i32,
    blink_on: bool,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill_off = PrimitiveStyle::with_fill(BinaryColor::Off);
    let cap_x = sx - 1;

    // --- Upper Pillar (`y = SKY_MIN_Y .. gap_top`) ---
    let top_h = gap_top - SKY_MIN_Y;
    if top_h > 0 {
        Rectangle::new(Point::new(sx, SKY_MIN_Y), Size::new(PILLAR_W as u32, top_h as u32))
            .into_styled(fill_off)
            .draw(display)
            .unwrap();
        Rectangle::new(Point::new(sx, SKY_MIN_Y), Size::new(PILLAR_W as u32, top_h as u32))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();

        // Interior 1-bit rack/book detail rungs (stepped by 5 px — zero modulo).
        let mut ry = gap_top - PILLAR_CAP_H - 3;
        let mut slot_idx = 0u8;
        while ry > SKY_MIN_Y + 1 {
            draw_pillar_detail_rung(sx, ry, pillar.style, slot_idx, blink_on, display);
            ry -= 5;
            slot_idx = slot_idx.wrapping_add(1);
        }

        // Flared `10 x 3 px` lower cap lip at the top of the gap.
        let cap_h = top_h.min(PILLAR_CAP_H);
        let cap_y = gap_top - cap_h;
        Rectangle::new(Point::new(cap_x, cap_y), Size::new(PILLAR_CAP_W as u32, cap_h as u32))
            .into_styled(fill_off)
            .draw(display)
            .unwrap();
        Rectangle::new(Point::new(cap_x, cap_y), Size::new(PILLAR_CAP_W as u32, cap_h as u32))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();
    }

    // --- Lower Pillar (`y = gap_bottom .. FLOOR_Y`) ---
    let bot_h = FLOOR_Y - gap_bottom;
    if bot_h > 0 {
        Rectangle::new(Point::new(sx, gap_bottom), Size::new(PILLAR_W as u32, bot_h as u32))
            .into_styled(fill_off)
            .draw(display)
            .unwrap();
        Rectangle::new(Point::new(sx, gap_bottom), Size::new(PILLAR_W as u32, bot_h as u32))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();

        let mut ry = gap_bottom + PILLAR_CAP_H + 3;
        let mut slot_idx = 0u8;
        while ry < FLOOR_Y - 2 {
            draw_pillar_detail_rung(sx, ry, pillar.style, slot_idx, blink_on, display);
            ry += 5;
            slot_idx = slot_idx.wrapping_add(1);
        }

        let cap_h = bot_h.min(PILLAR_CAP_H);
        Rectangle::new(
            Point::new(cap_x, gap_bottom),
            Size::new(PILLAR_CAP_W as u32, cap_h as u32),
        )
        .into_styled(fill_off)
        .draw(display)
        .unwrap();
        Rectangle::new(
            Point::new(cap_x, gap_bottom),
            Size::new(PILLAR_CAP_W as u32, cap_h as u32),
        )
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();
    }
}

/// Draws a single 1-bit detail row inside an `8 px` pillar shaft:
/// - `style == 0` (Server Rack): slot vent + blinking LED status pip
/// - `style == 1` (Book Stack): full horizontal book-cover divider + spine notch
#[inline]
fn draw_pillar_detail_rung<D: DrawTarget<Color = BinaryColor>>(
    sx: i32,
    ry: i32,
    style: u8,
    slot_idx: u8,
    blink_on: bool,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    if style == 0 {
        // Server blade vent (`sx + 2 ..= sx + 3`) + alternating LED status dot at `sx + 5`.
        plot(display, sx + 2, ry, BinaryColor::On);
        plot(display, sx + 3, ry, BinaryColor::On);
        if ((slot_idx & 1) == 0) ^ blink_on {
            plot(display, sx + 5, ry, BinaryColor::On);
        }
    } else {
        // Stacked book divider (`sx + 1 ..= sx + 6`) + spine label pip below.
        for dx in 1..(PILLAR_W - 1) {
            plot(display, sx + dx, ry, BinaryColor::On);
        }
        let pip_x = if (slot_idx & 1) == 0 { sx + 2 } else { sx + 5 };
        plot(display, pip_x, ry + 2, BinaryColor::On);
    }
}

/// Renders active flap particles, shattered glass ceiling splinters, and item pickup sparkles.
fn draw_particles<D: DrawTarget<Color = BinaryColor>>(engine: &FlappyEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    let mirrored = engine.secret_mode().is_mirrored();

    for p in engine.particles() {
        if p.ttl == 0 {
            continue;
        }
        let w = if p.is_shard { 2 } else { 1 };
        let sx = project_x(p.x_px(), w, mirrored);
        let sy = p.y_px();
        if sy > CEILING_Y && sy < FLOOR_Y {
            plot(display, sx, sy, BinaryColor::On);
            if p.is_shard {
                plot(display, sx + 1, sy, BinaryColor::On);
            }
        }
    }
}

/// Renders the floating `Right`-button vibe emote (`"meow"`, `"<3"`, `":3"`, `"purr"`) upright.
fn draw_vibe_emote<D: DrawTarget<Color = BinaryColor>>(engine: &FlappyEngine, display: &mut D)
where
    <D as DrawTarget>::Error: Debug,
{
    if let Some((emote, raw_y)) = engine.active_vibe() {
        let mirrored = engine.secret_mode().is_mirrored();
        let text_w = (emote.len() as i32) * 4;
        let player_sx = project_x(PLAYER_X_NORMAL, PLAYER_W, mirrored);
        let raw_x = if mirrored {
            player_sx - text_w + 2
        } else {
            player_sx + PLAYER_W - 2
        };
        let sx = raw_x.clamp(1, SCREEN_W - text_w - 1);
        let sy = raw_y.clamp(SKY_MIN_Y + 1, FLOOR_Y - 7);

        // Clear a tight `1-px` readable backing box so `"meow"` pops cleanly against pillars.
        Rectangle::new(
            Point::new(sx - 1, sy - 1),
            Size::new((text_w + 1) as u32, 7),
        )
        .into_styled(PrimitiveStyle::with_fill(BinaryColor::Off))
        .draw(display)
        .unwrap();

        let text_style = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
        Text::with_baseline(emote, Point::new(sx, sy), text_style, Baseline::Top)
            .draw(display)
            .unwrap();
    }
}

// ============================================================================
// Snarky 2027 Tech-Feminist Game Over Modal
// ============================================================================

fn draw_gameover_modal<D: DrawTarget<Color = BinaryColor>>(
    engine: &FlappyEngine,
    display: &mut D,
) where
    <D as DrawTarget>::Error: Debug,
{
    let center_x = SCREEN_W / 2;
    let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
    let fill_on = PrimitiveStyle::with_fill(BinaryColor::On);
    let fill_off = PrimitiveStyle::with_fill(BinaryColor::Off);
    let text_5x8 = MonoTextStyle::new(&FONT_5X8, BinaryColor::On);
    let text_4x6_on = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
    let text_4x6_off = MonoTextStyle::new(&FONT_4X6, BinaryColor::Off);
    let top_center = TextStyleBuilder::new()
        .alignment(Alignment::Center)
        .baseline(Baseline::Top)
        .build();

    // 1-px cleared outer halo + crisp modal card border (`58 x 96 px`).
    Rectangle::new(
        Point::new(MODAL_X - 1, MODAL_Y - 1),
        Size::new(MODAL_W + 2, MODAL_H + 2),
    )
    .into_styled(fill_off)
    .draw(display)
    .unwrap();
    Rectangle::new(Point::new(MODAL_X, MODAL_Y), Size::new(MODAL_W, MODAL_H))
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

    // Header
    Text::with_text_style(
        "GAME OVER",
        Point::new(center_x, MODAL_Y + 4),
        text_5x8,
        top_center,
    )
    .draw(display)
    .unwrap();
    Line::new(
        Point::new(MODAL_X + 3, MODAL_Y + 14),
        Point::new(MODAL_X + (MODAL_W as i32) - 4, MODAL_Y + 14),
    )
    .into_styled(stroke_on)
    .draw(display)
    .unwrap();

    // Random 2-line snarky feminist quip (`<= 13 chars` per line).
    let quip = &SNARKY_QUIPS[engine.quip_idx().min(SNARKY_QUIPS.len() - 1)];
    Text::with_text_style(
        quip.line1,
        Point::new(center_x, MODAL_Y + 18),
        text_4x6_on,
        top_center,
    )
    .draw(display)
    .unwrap();
    Text::with_text_style(
        quip.line2,
        Point::new(center_x, MODAL_Y + 26),
        text_4x6_on,
        top_center,
    )
    .draw(display)
    .unwrap();

    Line::new(
        Point::new(MODAL_X + 3, MODAL_Y + 35),
        Point::new(MODAL_X + (MODAL_W as i32) - 4, MODAL_Y + 35),
    )
    .into_styled(stroke_on)
    .draw(display)
    .unwrap();

    // Run Score, Session High Score & Career Rank (`INTERN` -> `ADA LOVELACE`).
    let mut scr_itoa = itoa::Buffer::new();
    let mut scr_buf = [0u8; 16];
    let scr_prefix: &[u8] = if engine.is_new_best() && engine.score() > 0 {
        b"NEW BEST:"
    } else {
        b"SCORE: "
    };
    let scr_str = push_pair(
        &mut scr_buf,
        scr_prefix,
        scr_itoa.format(engine.score()).as_bytes(),
    );
    Text::with_text_style(
        scr_str,
        Point::new(center_x, MODAL_Y + 39),
        text_4x6_on,
        top_center,
    )
    .draw(display)
    .unwrap();

    let mut best_itoa = itoa::Buffer::new();
    let mut best_buf = [0u8; 16];
    let best_str = push_pair(
        &mut best_buf,
        b"BEST:  ",
        best_itoa.format(engine.high_score()).as_bytes(),
    );
    Text::with_text_style(
        best_str,
        Point::new(center_x, MODAL_Y + 47),
        text_4x6_on,
        top_center,
    )
    .draw(display)
    .unwrap();

    Text::with_text_style(
        rank_for_score(engine.high_score()),
        Point::new(center_x, MODAL_Y + 56),
        text_4x6_on,
        top_center,
    )
    .draw(display)
    .unwrap();

    // Selectable `[ RETRY ]` and `[ TITLE ]` pills (`Center` confirms immediately).
    let btn_x = 10;
    let btn_w: u32 = 44;
    let btn_h: u32 = 11;
    let choices = [
        (GameOverChoice::Retry, "RETRY", MODAL_Y + 67),
        (GameOverChoice::Title, "TITLE", MODAL_Y + 80),
    ];

    for (choice, label, by) in choices {
        let selected = engine.gameover_choice() == choice;
        let rect = Rectangle::new(Point::new(btn_x, by), Size::new(btn_w, btn_h));
        let style = if selected {
            rect.into_styled(fill_on).draw(display).unwrap();
            text_4x6_off
        } else {
            rect.into_styled(stroke_on).draw(display).unwrap();
            text_4x6_on
        };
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
fn push_pair<'a>(out: &'a mut [u8], prefix: &[u8], suffix: &[u8]) -> &'a str {
    let n1 = prefix.len().min(out.len());
    out[..n1].copy_from_slice(&prefix[..n1]);
    let rem = out.len() - n1;
    let n2 = suffix.len().min(rem);
    out[n1..n1 + n2].copy_from_slice(&suffix[..n2]);
    core::str::from_utf8(&out[..n1 + n2]).unwrap_or("")
}
