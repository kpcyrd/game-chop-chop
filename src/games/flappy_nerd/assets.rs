#![allow(dead_code)]

use super::config::CollectibleKind;
use embedded_graphics::{image::ImageRaw, pixelcolor::BinaryColor};

// ============================================================================
// Title Screen Crest (`48 x 26 px` -> `156 B` in `.rodata` XIP Flash, `0 B` SRAM)
// ============================================================================

pub const LOGO_W: usize = 48;
pub const LOGO_H: usize = 26;
const LOGO_ROW_BYTES: usize = LOGO_W / 8;
const LOGO_BUF_LEN: usize = LOGO_ROW_BYTES * LOGO_H;

/// Winged cat-ear nerd emblem above bold `FLAPPY NERD` arcade lettering.
const FLAPPY_LOGO_ART: [&[u8; LOGO_W]; LOGO_H] = [
    b"..................##........##..................",
    b".................####......####.................",
    b"......#####......##############......#####......",
    b"....#########...####.###########...#########....",
    b"......########...##..#######.###..########......",
    b"........#######...##########.##..#######........",
    b"..........#####...###.##.##.###..#####..........",
    b"............###...#############..###............",
    b"...................###########..................",
    b".....................#######....................",
    b"................................................",
    b"...######.##......####..#####..#####..##..##....",
    b"...##.....##.....##..##.##..##.##..##.##..##....",
    b"...#####..##.....######.#####..#####...####.....",
    b"...##.....##.....##..##.##.....##.......##......",
    b"...##.....##.....##..##.##.....##.......##......",
    b"...##.....######.##..##.##.....##.......##......",
    b"................................................",
    b".......##...##..#######..######...######........",
    b".......###..##..##.......##...##..##...##.......",
    b".......####.##..######...######...##...##.......",
    b".......##.####..##.......##..##...##...##.......",
    b".......##..###..##.......##...##..##...##.......",
    b".......##...##..#######..##...##..######........",
    b"................................................",
    b"....########################################....",
];

const fn pack_48x26(rows: &[&[u8; LOGO_W]; LOGO_H]) -> [u8; LOGO_BUF_LEN] {
    let mut out = [0u8; LOGO_BUF_LEN];
    let mut r = 0;
    while r < LOGO_H {
        let mut c = 0;
        while c < LOGO_W {
            if rows[r][c] == b'#' {
                let byte_idx = r * LOGO_ROW_BYTES + (c >> 3);
                out[byte_idx] |= 1u8 << (7 - (c & 7));
            }
            c += 1;
        }
        r += 1;
    }
    out
}

const FLAPPY_LOGO_BYTES: [u8; LOGO_BUF_LEN] = pack_48x26(&FLAPPY_LOGO_ART);
pub const FLAPPY_LOGO: ImageRaw<'static, BinaryColor> =
    ImageRaw::new(&FLAPPY_LOGO_BYTES, LOGO_W as u32);

// ============================================================================
// Cat-Ear Nerd Player Sprites (`12 x 12 px` -> `24 B` per frame in `.rodata`)
// ============================================================================

const SPRITE_DIM: usize = 12;
const SPRITE_ROW_BYTES: usize = 2; // ceil(12 / 8) = 2 big-endian bytes per row
const SPRITE_BUF_LEN: usize = SPRITE_ROW_BYTES * SPRITE_DIM; // 24 bytes

/// Frame 0 (Glide / Fall): Pointed cat-ear headband, cheeky asymmetrical hairstyle
/// (spiky undercut back tuft + sweeping side-bangs over front brow), expressive forward
/// eyes, hoodie torso, and sleeve/wing tucked up-back.
const PLAYER_GLIDE_ART: [&[u8; SPRITE_DIM]; SPRITE_DIM] = [
    b"..#.....#...",
    b".###...###..",
    b"..########..",
    b"####.#######",
    b".#.######.##",
    b"..#########.",
    b"..##.#.#....",
    b"..#######...",
    b"###.#####...",
    b".##.######..",
    b"...######...",
    b"...##..##...",
];

/// Frame 1 (Upward Flap): Swept bang lifts slightly, sleeve/wing thrusts downward,
/// and boots kick back for snappy flap feedback on every button press.
const PLAYER_FLAP_ART: [&[u8; SPRITE_DIM]; SPRITE_DIM] = [
    b"..#.....#...",
    b".###...###..",
    b"..#########.",
    b"###..#######",
    b"..#######.##",
    b"..#########.",
    b"..##.#.#....",
    b"..#######...",
    b"...######...",
    b"..########..",
    b"###.#####...",
    b".#..##..##..",
];

/// Packs a `12 x 12` ASCII bitmap into `ImageRaw` big-endian rows, optionally mirroring
/// horizontally at compile time for `MIRROR MODE` (`LEFT, RIGHT` secret combo).
const fn pack_12x12(rows: &[&[u8; SPRITE_DIM]; SPRITE_DIM], flip_h: bool) -> [u8; SPRITE_BUF_LEN] {
    let mut out = [0u8; SPRITE_BUF_LEN];
    let mut r = 0;
    while r < SPRITE_DIM {
        let mut c = 0;
        while c < SPRITE_DIM {
            let src_c = if flip_h { SPRITE_DIM - 1 - c } else { c };
            if rows[r][src_c] == b'#' {
                let byte_idx = r * SPRITE_ROW_BYTES + (c >> 3);
                out[byte_idx] |= 1u8 << (7 - (c & 7));
            }
            c += 1;
        }
        r += 1;
    }
    out
}

const PLAYER_GLIDE_R_BYTES: [u8; SPRITE_BUF_LEN] = pack_12x12(&PLAYER_GLIDE_ART, false);
const PLAYER_FLAP_R_BYTES: [u8; SPRITE_BUF_LEN] = pack_12x12(&PLAYER_FLAP_ART, false);
const PLAYER_GLIDE_L_BYTES: [u8; SPRITE_BUF_LEN] = pack_12x12(&PLAYER_GLIDE_ART, true);
const PLAYER_FLAP_L_BYTES: [u8; SPRITE_BUF_LEN] = pack_12x12(&PLAYER_FLAP_ART, true);

pub const PLAYER_GLIDE_RIGHT: ImageRaw<'static, BinaryColor> =
    ImageRaw::new(&PLAYER_GLIDE_R_BYTES, SPRITE_DIM as u32);
pub const PLAYER_FLAP_RIGHT: ImageRaw<'static, BinaryColor> =
    ImageRaw::new(&PLAYER_FLAP_R_BYTES, SPRITE_DIM as u32);
pub const PLAYER_GLIDE_LEFT: ImageRaw<'static, BinaryColor> =
    ImageRaw::new(&PLAYER_GLIDE_L_BYTES, SPRITE_DIM as u32);
pub const PLAYER_FLAP_LEFT: ImageRaw<'static, BinaryColor> =
    ImageRaw::new(&PLAYER_FLAP_L_BYTES, SPRITE_DIM as u32);

/// Selects the active `12 x 12` player sprite frame for normal or `MIRROR MODE` flight.
#[inline]
pub const fn player_sprite(is_flapping: bool, mirrored: bool) -> &'static ImageRaw<'static, BinaryColor> {
    match (is_flapping, mirrored) {
        (false, false) => &PLAYER_GLIDE_RIGHT,
        (true, false) => &PLAYER_FLAP_RIGHT,
        (false, true) => &PLAYER_GLIDE_LEFT,
        (true, true) => &PLAYER_FLAP_LEFT,
    }
}

// ============================================================================
// 8x8 Nerd Collectibles (`8 B` per icon in `.rodata` XIP Flash, `0 B` SRAM)
// ============================================================================

const ICON_DIM: usize = 8;

/// Steaming coffee mug (`CAFFEINATED`).
const COFFEE_ICON_ART: [&[u8; ICON_DIM]; ICON_DIM] = [
    b"..#..#..",
    b".#..#...",
    b".#####..",
    b".#####.#",
    b".#...#.#",
    b".#####.#",
    b".#####..",
    b"..###...",
];

/// Cozy teacup on a saucer (`COZY`).
const TEA_ICON_ART: [&[u8; ICON_DIM]; ICON_DIM] = [
    b"...#....",
    b"..#.....",
    b".#####..",
    b".#####.#",
    b".#####.#",
    b"..###...",
    b"........",
    b".######.",
];

/// Open technical manual / book with spine & text lines (`RTFM!`).
const BOOK_ICON_ART: [&[u8; ICON_DIM]; ICON_DIM] = [
    b"........",
    b".###.###",
    b".#.#.#.#",
    b".###.###",
    b".#.#.#.#",
    b".###.###",
    b"###.####",
    b"...#....",
];

/// Retro developer laptop with code prompt on screen (`SHIPPED!`).
const LAPTOP_ICON_ART: [&[u8; ICON_DIM]; ICON_DIM] = [
    b"........",
    b".######.",
    b".#.##.#.",
    b".#.#..#.",
    b".#....#.",
    b".######.",
    b"########",
    b".######.",
];

const fn pack_8x8(rows: &[&[u8; ICON_DIM]; ICON_DIM]) -> [u8; ICON_DIM] {
    let mut out = [0u8; ICON_DIM];
    let mut r = 0;
    while r < ICON_DIM {
        let mut byte = 0u8;
        let mut c = 0;
        while c < ICON_DIM {
            if rows[r][c] == b'#' {
                byte |= 1u8 << (7 - c);
            }
            c += 1;
        }
        out[r] = byte;
        r += 1;
    }
    out
}

const COFFEE_BYTES: [u8; ICON_DIM] = pack_8x8(&COFFEE_ICON_ART);
const TEA_BYTES: [u8; ICON_DIM] = pack_8x8(&TEA_ICON_ART);
const BOOK_BYTES: [u8; ICON_DIM] = pack_8x8(&BOOK_ICON_ART);
const LAPTOP_BYTES: [u8; ICON_DIM] = pack_8x8(&LAPTOP_ICON_ART);

pub const COFFEE_ICON: ImageRaw<'static, BinaryColor> =
    ImageRaw::new(&COFFEE_BYTES, ICON_DIM as u32);
pub const TEA_ICON: ImageRaw<'static, BinaryColor> = ImageRaw::new(&TEA_BYTES, ICON_DIM as u32);
pub const BOOK_ICON: ImageRaw<'static, BinaryColor> = ImageRaw::new(&BOOK_BYTES, ICON_DIM as u32);
pub const LAPTOP_ICON: ImageRaw<'static, BinaryColor> =
    ImageRaw::new(&LAPTOP_BYTES, ICON_DIM as u32);

/// Returns the `8 x 8` `ImageRaw` sprite for `kind`.
#[inline]
pub const fn collectible_icon(kind: CollectibleKind) -> &'static ImageRaw<'static, BinaryColor> {
    match kind {
        CollectibleKind::Coffee => &COFFEE_ICON,
        CollectibleKind::Tea => &TEA_ICON,
        CollectibleKind::Book => &BOOK_ICON,
        CollectibleKind::Laptop => &LAPTOP_ICON,
    }
}
