use crate::display::{SCREEN_HEIGHT, SCREEN_WIDTH};
use crate::games::{Button, GAMES, GameId};
use crate::random::Random;
use core::fmt::Debug;
use embedded_graphics::{
    draw_target::DrawTarget,
    geometry::{Point, Size},
    mono_font::{
        MonoTextStyle,
        ascii::{FONT_4X6, FONT_5X8, FONT_6X10},
    },
    pixelcolor::BinaryColor,
    prelude::*,
    primitives::{Line, PrimitiveStyle, Rectangle},
    text::{Alignment, Text},
};
use rand_core::RngCore;

const MAX_VISIBLE_CARDS: usize = 3;
const CARD_X: i32 = 2;
const CARD_WIDTH: u32 = (SCREEN_WIDTH - 4) as u32; // 60 px
const CARD_HEIGHT: u32 = 24;
const CARD_STEP_Y: i32 = 28;
const LIST_TOP_Y: i32 = 22;

pub struct Launcher {
    selected: usize,
    chosen: Option<GameId>,
}

impl Launcher {
    pub const fn new() -> Self {
        Self {
            selected: 0,
            chosen: None,
        }
    }

    pub fn take_chosen_game(&mut self) -> Option<GameId> {
        self.chosen.take()
    }

    pub fn on_button(&mut self, button: Button) {
        if GAMES.is_empty() {
            return;
        }

        match button {
            Button::Up => {
                if self.selected == 0 {
                    self.selected = GAMES.len() - 1;
                } else {
                    self.selected -= 1;
                }
            }
            Button::Down => {
                if self.selected + 1 >= GAMES.len() {
                    self.selected = 0;
                } else {
                    self.selected += 1;
                }
            }
            Button::Center => {
                self.chosen = Some(GAMES[self.selected].id);
            }
            Button::Left | Button::Right => {}
        }
    }

    pub fn tick<R: RngCore>(&mut self, random: &mut Random<R>) {
        // Stir ROSC timing jitter into Ascon while idling on the selector screen
        random.absorb();
    }

    pub fn render<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        let text_on_5x8 = MonoTextStyle::new(&FONT_5X8, BinaryColor::On);
        let text_on_4x6 = MonoTextStyle::new(&FONT_4X6, BinaryColor::On);
        let stroke_on = PrimitiveStyle::with_stroke(BinaryColor::On, 1);
        let fill_on = PrimitiveStyle::with_fill(BinaryColor::On);

        let center_x = SCREEN_WIDTH / 2;

        // Header
        Text::with_alignment("SELECT GAME", Point::new(center_x, 10), text_on_5x8, Alignment::Center)
            .draw(display)
            .unwrap();
        Line::new(Point::new(2, 15), Point::new(SCREEN_WIDTH - 3, 15))
            .into_styled(stroke_on)
            .draw(display)
            .unwrap();

        // Compute visible window without division/modulo
        let window_start = if self.selected >= MAX_VISIBLE_CARDS {
            self.selected + 1 - MAX_VISIBLE_CARDS
        } else {
            0
        };
        let window_end = (window_start + MAX_VISIBLE_CARDS).min(GAMES.len());

        for (slot, idx) in (window_start..window_end).enumerate() {
            let meta = &GAMES[idx];
            let is_selected = idx == self.selected;
            let card_y = LIST_TOP_Y + (slot as i32) * CARD_STEP_Y;

            let rect = Rectangle::new(
                Point::new(CARD_X, card_y),
                Size::new(CARD_WIDTH, CARD_HEIGHT),
            );

            let fg = if is_selected {
                rect.into_styled(fill_on).draw(display).unwrap();
                BinaryColor::Off
            } else {
                rect.into_styled(stroke_on).draw(display).unwrap();
                BinaryColor::On
            };

            // Auto-fit titles > 9 chars so they stay inside the 60 px card
            if meta.title.len() <= 9 {
                let title_style = MonoTextStyle::new(&FONT_6X10, fg);
                Text::with_alignment(
                    meta.title,
                    Point::new(center_x, card_y + 11),
                    title_style,
                    Alignment::Center,
                )
                .draw(display)
                .unwrap();
            } else {
                let title_style = MonoTextStyle::new(&FONT_5X8, fg);
                Text::with_alignment(
                    meta.title,
                    Point::new(center_x, card_y + 10),
                    title_style,
                    Alignment::Center,
                )
                .draw(display)
                .unwrap();
            }

            let sub_style = MonoTextStyle::new(&FONT_4X6, fg);
            Text::with_alignment(
                meta.subtitle,
                Point::new(center_x, card_y + 20),
                sub_style,
                Alignment::Center,
            )
            .draw(display)
            .unwrap();
        }

        // Footer hint
        let footer_line_y = SCREEN_HEIGHT - 13;
        Line::new(
            Point::new(2, footer_line_y),
            Point::new(SCREEN_WIDTH - 3, footer_line_y),
        )
        .into_styled(stroke_on)
        .draw(display)
        .unwrap();

        Text::with_alignment(
            "UP/DN + BTN",
            Point::new(center_x, SCREEN_HEIGHT - 4),
            text_on_4x6,
            Alignment::Center,
        )
        .draw(display)
        .unwrap();
    }
}
