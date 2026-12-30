use crate::display::{SCREEN_HEIGHT, SCREEN_WIDTH};
use core::fmt::Debug;
use embedded_graphics::{
    draw_target::DrawTarget,
    geometry::{Point, Size},
    image::{Image, ImageRaw},
    mono_font::{MonoTextStyle, ascii::FONT_4X6},
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{PrimitiveStyle, Rectangle},
    text::{Alignment, Baseline, Text},
};

/// Pixel dimensions of the compile-time packed `SNAKE` crest & title logo (`48 x 36 px`).
const LOGO_W: usize = 48;
const LOGO_H: usize = 36;
const LOGO_W_BYTES: usize = LOGO_W / 8;
const LOGO_BUF_LEN: usize = LOGO_W_BYTES * LOGO_H;

/// Vertical layout offsets modeled on `chop_chop::intro` for the `64x128` portrait OLED.
const LOGO_Y_POSITION: i32 = 10;
const HEADLINE_Y_POSITION: i32 = 58;
const TEXT_Y_POSITION: i32 = 78;
const FOOTER_Y_POSITION: i32 = SCREEN_HEIGHT - 16;
const LINE_HEIGHT: i32 = 7;

/// Source pixel art (`48 x 36`) compiled at build time into `1-bpp` flash bytes (`216 B` in `.rodata`).
/// Depicts a coiled serpent striking toward a food gem above bold arcade `SNAKE` lettering.
const SNAKE_LOGO_ART: [&[u8; LOGO_W]; LOGO_H] = [
    b"................................................",
    b"..........................#######...............",
    b"..........########################...#......#...",
    b"........#####################.#####.#......###..",
    b".......#############################......#####.",
    b".......####...............#########.#......###..",
    b".......####..........................#......#...",
    b".......####.....................................",
    b".......####.....................................",
    b".......########################.................",
    b"........########################................",
    b".........########################...............",
    b".............................####...............",
    b".............................####...............",
    b".............................####...............",
    b".............................####...............",
    b"..........#######################...............",
    b"....############################................",
    b"........#######################.................",
    b"................................................",
    b"................................................",
    b"................................................",
    b".######...##....##....####....##....##..########",
    b"########..###...##...######...##...##...########",
    b"##....##..####..##..##....##..##..##....##......",
    b"##........##.##.##..##....##..##.##.....##......",
    b".######...##.##.##..########..####......#######.",
    b"..######..##..####..########..####......#######.",
    b"......##..##...###..##....##..##.##.....##......",
    b"##....##..##....##..##....##..##..##....##......",
    b"########..##....##..##....##..##...##...########",
    b".######...##....##..##....##..##....##..########",
    b"................................................",
    b"................................................",
    b"..############################################..",
    b"................................................",
];

/// Packs `SNAKE_LOGO_ART` into big-endian `1-bpp` bytes at compile time (zero SRAM, zero runtime cost).
const fn pack_logo(rows: &[&[u8; LOGO_W]; LOGO_H]) -> [u8; LOGO_BUF_LEN] {
    let mut out = [0u8; LOGO_BUF_LEN];
    let mut row = 0;
    while row < LOGO_H {
        let mut col = 0;
        while col < LOGO_W {
            if rows[row][col] == b'#' {
                let byte_idx = row * LOGO_W_BYTES + (col >> 3);
                let bit_shift = 7 - (col & 7);
                out[byte_idx] |= 1u8 << bit_shift;
            }
            col += 1;
        }
        row += 1;
    }
    out
}

const SNAKE_LOGO_BYTES: [u8; LOGO_BUF_LEN] = pack_logo(&SNAKE_LOGO_ART);
const SNAKE_LOGO: ImageRaw<BinaryColor> = ImageRaw::new(&SNAKE_LOGO_BYTES, LOGO_W as u32);

/// Snake title / intro screen mirroring `chop_chop::intro::Intro`.
pub struct Intro {
    pub start: bool,
}

impl Intro {
    pub const fn new() -> Self {
        Self { start: false }
    }

    #[inline(always)]
    pub fn button_down(&mut self) {
        self.button_center();
    }

    #[inline(always)]
    pub fn button_right(&mut self) {
        self.button_center();
    }

    #[inline(always)]
    pub fn button_center(&mut self) {
        self.start = true;
    }

    pub fn render<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        self.render_logo(display);
        self.render_headline(display);
        self.render_text(display);
        self.render_footer(display);
    }

    #[inline(always)]
    fn render_logo<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        let x = (SCREEN_WIDTH - (SNAKE_LOGO.size().width as i32)) / 2;
        Image::new(&SNAKE_LOGO, Point::new(x, LOGO_Y_POSITION))
            .draw(display)
            .unwrap();
    }

    fn text<D: DrawTarget<Color = BinaryColor>>(
        &self,
        y_offset: i32,
        lines: &[&str],
        display: &mut D,
    ) where
        <D as DrawTarget>::Error: Debug,
    {
        let style = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
        let center_x = SCREEN_WIDTH / 2;

        for (num, line) in lines.iter().enumerate() {
            let y = y_offset + (num as i32 * LINE_HEIGHT);
            Text::with_text_style(
                line,
                Point::new(center_x, y),
                style,
                embedded_graphics::text::TextStyleBuilder::new()
                    .alignment(Alignment::Center)
                    .baseline(Baseline::Top)
                    .build(),
            )
            .draw(display)
            .unwrap();
        }
    }

    #[inline(always)]
    fn render_headline<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        self.text(HEADLINE_Y_POSITION, &["FANGTASTIC", "Arcade Edition"], display);
    }

    #[inline(always)]
    fn render_text<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        self.text(
            TEXT_Y_POSITION,
            &["Eat to grow,", "speed climbs", "avoid walls!"],
            display,
        );
    }

    #[inline(always)]
    fn render_footer<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        let badge_w: u32 = 52;
        let badge_h: u32 = 12;
        let badge_x = (SCREEN_WIDTH - (badge_w as i32)) / 2;

        Rectangle::new(
            Point::new(badge_x, FOOTER_Y_POSITION),
            Size::new(badge_w, badge_h),
        )
        .into_styled(PrimitiveStyle::with_stroke(BinaryColor::On, 1))
        .draw(display)
        .unwrap();

        let style = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
        Text::with_text_style(
            "PRESS BTN",
            Point::new(SCREEN_WIDTH / 2, FOOTER_Y_POSITION + 3),
            style,
            embedded_graphics::text::TextStyleBuilder::new()
                .alignment(Alignment::Center)
                .baseline(Baseline::Top)
                .build(),
        )
        .draw(display)
        .unwrap();
    }
}
