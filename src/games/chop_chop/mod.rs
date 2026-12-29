pub(crate) mod game;
pub(crate) mod gameover;
pub(crate) mod gfx;
pub(crate) mod intro;
pub(crate) mod narrator;
pub(crate) mod pieces;

use self::game::{Game, SwitchTo};
use self::gameover::{Decision, Gameover};
use self::intro::Intro;
use crate::games::{Button, GameId, GameMeta};
use crate::random::Random;
use core::fmt::Debug;
use embedded_graphics::{draw_target::DrawTarget, pixelcolor::BinaryColor};
use rand_core::RngCore;

pub const META: GameMeta = GameMeta {
    id: GameId::ChopChop,
    title: "CHOP-CHOP",
    subtitle: "TIMBER PUZZLE",
};

#[allow(clippy::large_enum_variant)]
pub enum ChopChop {
    Intro(Intro),
    Game(Game),
    Gameover(Gameover),
}

impl ChopChop {
    pub fn new<R: RngCore>(_random: &mut Random<R>) -> Self {
        Self::Intro(Intro::new())
    }

    fn start_game(&mut self, level: u32) {
        let mut game = Game::new(level);
        match level {
            0 => {
                game.add_obstacle_at_row(7);
            }
            1 => {
                game.add_obstacle_at_row(2);
            }
            2 => {
                game.add_obstacle_at_row(13);
                game.add_obstacle_at_row(7);
            }
            3 => {
                game.add_obstacle_at_row(15);
                game.add_obstacle_at_row(4);
                game.add_obstacle_at_row(1);
            }
            4 => {
                game.add_obstacle_at_row(4);
                game.add_tough_obstacle_at_row(7);
            }
            5 => {
                game.add_tough_obstacle_at_row(4);
                game.add_obstacle_at_row(7);
            }
            num => match num % 4 {
                0 => {
                    game.add_obstacle_at_row(3);
                    game.add_obstacle_at_row(4);
                    game.add_obstacle_at_row(5);
                    game.add_obstacle_at_row(6);
                }
                1 => {
                    game.add_tough_obstacle_at_row(4);
                    game.add_obstacle_at_row(5);
                }
                2 => {
                    game.add_obstacle_at_row(2);
                    game.add_obstacle_at_row(6);
                    game.add_obstacle_at_row(14);
                }
                _ => {
                    game.add_obstacle_at_row(1);
                    game.add_obstacle_at_row(5);
                    game.add_tough_obstacle_at_row(13);
                }
            },
        }
        *self = Self::Game(game);
    }

    pub fn on_button(&mut self, button: Button) {
        match button {
            Button::Up => match self {
                Self::Intro(_) => (),
                Self::Game(game) => game.button_up(),
                Self::Gameover(gameover) => gameover.button_up(),
            },
            Button::Down => match self {
                Self::Intro(intro) => intro.button_down(),
                Self::Game(game) => game.button_down(),
                Self::Gameover(gameover) => gameover.button_down(),
            },
            Button::Right => match self {
                Self::Intro(intro) => intro.button_right(),
                Self::Game(game) => game.button_right(),
                Self::Gameover(gameover) => gameover.button_right(),
            },
            Button::Left => match self {
                Self::Intro(_) => (),
                Self::Game(game) => game.button_left(),
                Self::Gameover(_) => (),
            },
            Button::Center => match self {
                Self::Intro(intro) => intro.button_center(),
                Self::Game(game) => game.button_center(),
                Self::Gameover(gameover) => gameover.button_center(),
            },
        }
    }

    pub fn tick<R: RngCore>(&mut self, random: &mut Random<R>) {
        match self {
            Self::Intro(intro) => {
                if intro.start {
                    self.start_game(0);
                }
            }
            Self::Game(game) => {
                game.tick(random);
                match game.transition() {
                    Some(SwitchTo::NextLevel(level)) => {
                        self.start_game(level);
                    }
                    Some(SwitchTo::GameOver(level)) => {
                        *self = Self::Gameover(Gameover::new(level));
                    }
                    None => (),
                }
            }
            Self::Gameover(gameover) => match gameover.decision() {
                Some(Decision::Quit) => {
                    *self = Self::Intro(Intro::new());
                }
                Some(Decision::Restart) => self.start_game(0),
                None => (),
            },
        }
    }

    pub fn render<D: DrawTarget<Color = BinaryColor>>(&self, display: &mut D)
    where
        <D as DrawTarget>::Error: Debug,
    {
        match self {
            Self::Intro(intro) => intro.render(display),
            Self::Game(game) => game.render(display),
            Self::Gameover(gameover) => gameover.render(display),
        }
    }
}
