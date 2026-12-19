//! Tests of the shapes of box drawing and block elements: that each has ink, meets its neighbours
//! at the cell's sides at several sizes of cell, and that a few are drawn as they should look.
//!
//! Must not depend on: the GPU, a font or the rest of this crate.

use super::*;

/// Cells as they come: 13 pt at scales 1 and 2, then taller rows than a font asks for, and one a
/// double line only just fits in.
const SIZES: [([u32; 2], u32); 5] = [
    ([8, 16], 1),
    ([16, 31], 2),
    ([9, 20], 1),
    ([18, 39], 2),
    ([3, 5], 1),
];

fn coverage(c: char, size: [u32; 2], line: u32) -> Vec<u8> {
    let shape = CellShape::of(c).unwrap_or_else(|| panic!("{c} is no shape"));
    (shape.coverage(size, line)).unwrap_or_else(|| panic!("{c} draws nothing"))
}

/// `c` in a small square cell, a row a line: `#` for a whole pixel, `.` for none.
fn picture(c: char) -> String {
    let rows = coverage(c, [7, 7], 1);
    (rows.chunks_exact(7))
        .map(|row| {
            let pixels = row.iter().map(|&pixel| match pixel {
                0 => '.',
                u8::MAX => '#',
                _ => '+',
            });
            pixels.chain(['\n']).collect::<String>()
        })
        .collect()
}

/// The pixels along a side of a cell: up, right, down or left.
fn side(pixels: &[u8], [width, height]: [u32; 2], side: usize) -> Vec<u8> {
    let (width, height) = (width as usize, height as usize);
    match side {
        0 => pixels[..width].to_vec(),
        1 => (0..height)
            .map(|row| pixels[(row + 1) * width - 1])
            .collect(),
        2 => pixels[(height - 1) * width..].to_vec(),
        _ => (0..height).map(|row| pixels[row * width]).collect(),
    }
}

#[test]
fn the_shapes_are_box_drawing_and_block_elements() {
    assert_eq!(CellShape::of('\u{24FF}'), None);
    assert_eq!(CellShape::of('\u{25A0}'), None);
    assert_eq!(CellShape::of('a'), None);
    for c in '\u{2500}'..='\u{259F}' {
        for (size, line) in SIZES {
            let drawn = coverage(c, size, line);
            assert_eq!(drawn.len() as u32, size[0] * size[1], "{c}");
            assert!(drawn.iter().any(|&pixel| pixel > 0), "{c} at {size:?}");
        }
    }
    assert!(CellShape(0).coverage([0, 16], 1).is_none());
    assert!(CellShape(0).coverage([8, 0], 1).is_none());
}

/// What makes lines join: at each side, a character has just the pixels the straight line of
/// its arm's weight has there, and none where it has no arm.
#[test]
fn an_arm_meets_the_next_cells_at_its_side() {
    let lines = [[' ', '│', '┃', '║'], [' ', '─', '━', '═']];
    for (size, line) in SIZES {
        for place in 0..0x80 {
            let Some(arms) = arms_at(place) else {
                continue;
            };
            let drawn = CellShape(place).coverage(size, line).unwrap();
            for (at, arm) in arms.into_iter().enumerate() {
                let c = lines[at % 2][arm as usize];
                let straight = match arm {
                    Arm::None => vec![0; drawn.len()],
                    _ => coverage(c, size, line),
                };
                // In a cell too small for it, an arm's neighbour reaches the side itself.
                if size[0] > 6 * line && size[1] > 6 * line {
                    let (has, wants) = (side(&drawn, size, at), side(&straight, size, at));
                    assert_eq!(
                        has,
                        wants,
                        "U+{:X} side {at} at {size:?}",
                        0x2500 + u32::from(place)
                    );
                }
            }
        }
    }
}

/// An arc ends in the pixels of the straight lines it goes on as.
#[test]
fn an_arc_meets_straight_lines() {
    let arcs = [('╭', [2, 1]), ('╮', [2, 3]), ('╯', [0, 3]), ('╰', [0, 1])];
    for (size, line) in &SIZES[..4] {
        for (c, ends) in arcs {
            let drawn = coverage(c, *size, *line);
            for at in 0..4 {
                let straight = coverage(if at % 2 == 0 { '│' } else { '─' }, *size, *line);
                let want = match ends.contains(&at) {
                    true => side(&straight, *size, at),
                    false => vec![0; side(&straight, *size, at).len()],
                };
                assert_eq!(side(&drawn, *size, at), want, "{c} side {at} at {size:?}");
            }
        }
    }
}

#[test]
fn halves_and_quarters_fill_a_cell_together() {
    let pairs = [
        ('▀', '▄'),
        ('▌', '▐'),
        ('▚', '▞'),
        ('▘', '▟'),
        ('▝', '▙'),
        ('▖', '▜'),
        ('▗', '▛'),
    ];
    for (size, line) in SIZES {
        assert!(
            coverage('█', size, line)
                .iter()
                .all(|&pixel| pixel == u8::MAX)
        );
        for (one, other) in pairs {
            let both = coverage(one, size, line);
            let both = both.iter().zip(coverage(other, size, line));
            assert!(
                both.map(|(a, b)| a ^ b).all(|pixel| pixel == u8::MAX),
                "{one}{other}"
            );
        }
    }
}

#[test]
fn eighths_grow_by_steps() {
    let full = |c, size: [u32; 2]| {
        let drawn = coverage(c, size, 1);
        drawn.iter().filter(|&&pixel| pixel == u8::MAX).count()
    };
    for size in [[8, 16], [9, 20], [18, 39]] {
        let tall: Vec<usize> = ('▁'..='█').map(|c| full(c, size)).collect();
        assert!(tall.is_sorted_by(|a, b| a < b), "{size:?}: {tall:?}");
        let wide: Vec<usize> = ('█'..='▏').map(|c| full(c, size)).collect();
        assert!(wide.is_sorted_by(|a, b| a > b), "{size:?}: {wide:?}");
    }
}

#[test]
fn crossings_are_drawn_whole() {
    let drawn = |c| picture(c);
    assert_eq!(
        drawn('┼'),
        "...#...\n...#...\n...#...\n#######\n...#...\n...#...\n...#...\n"
    );
    assert_eq!(
        drawn('╔'),
        ".......\n.......\n..#####\n..#....\n..#.###\n..#.#..\n..#.#..\n"
    );
    assert_eq!(
        drawn('╬'),
        "..#.#..\n..#.#..\n###.###\n.......\n###.###\n..#.#..\n..#.#..\n"
    );
    // A line ends on the near one of two, and goes through both where it goes on.
    assert_eq!(
        drawn('╟'),
        "..#.#..\n..#.#..\n..#.#..\n..#.###\n..#.#..\n..#.#..\n..#.#..\n"
    );
    assert_eq!(
        drawn('╫'),
        "..#.#..\n..#.#..\n..#.#..\n#######\n..#.#..\n..#.#..\n..#.#..\n"
    );
    // Two lines end on the one they leave.
    assert_eq!(
        drawn('╞'),
        "...#...\n...#...\n...####\n...#...\n...####\n...#...\n...#...\n"
    );
    assert_eq!(
        drawn('╒'),
        ".......\n.......\n...####\n...#...\n...####\n...#...\n...#...\n"
    );
}

/// Each has its dashes, and the first and the last reach the cell's sides in the pixels of the
/// straight line, so that a row of them looks even.
#[test]
fn dashes_go_from_side_to_side() {
    let dashed = [
        ("╌╎", "─│", 2),
        ("╍╏", "━┃", 2),
        ("┄┆", "─│", 3),
        ("┅┇", "━┃", 3),
        ("┈┊", "─│", 4),
        ("┉┋", "━┃", 4),
    ];
    for (size, line) in &SIZES[..4] {
        for (pair, straight, count) in dashed {
            for (at, (c, whole)) in pair.chars().zip(straight.chars()).enumerate() {
                let drawn = coverage(c, *size, *line);
                let whole = coverage(whole, *size, *line);
                for at in [1 - at, 3 - at] {
                    let (has, wants) = (side(&drawn, *size, at), side(&whole, *size, at));
                    assert_eq!(has, wants, "{c} side {at} at {size:?}");
                }
                // Along the middle of the line.
                let (width, height) = (size[0] as usize, size[1] as usize);
                let along: Vec<u8> = match at {
                    0 => (0..width)
                        .map(|x| (0..height).map(|y| drawn[y * width + x]).max().unwrap())
                        .collect(),
                    _ => (drawn.chunks_exact(width))
                        .map(|row| *row.iter().max().unwrap())
                        .collect(),
                };
                let dashes = along.chunk_by(|a, b| a == b).filter(|run| run[0] > 0);
                assert_eq!(dashes.count(), count, "{c} at {size:?}");
            }
        }
    }
}
