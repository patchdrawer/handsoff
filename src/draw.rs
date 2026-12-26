//! Draws the grid into a buffer of pixels.

use crate::grid::{Area, Grid};

/// Blue, green, red and opacity, with the colors already multiplied by the opacity.
type Color = [u8; 4];

const CLEAR: Color = [0, 0, 0, 0];
const DIMMED: Color = [0, 0, 0, 110];
const BOX: Color = [0, 0, 0, 200];
const BLACK: Color = [0, 0, 0, 255];
const LINE: Color = [64, 208, 255, 255];
const TEXT: Color = [255, 255, 255, 255];
const TARGET: Color = [64, 64, 255, 255];

const GLYPH_WIDTH: u32 = 5;
const GLYPH_HEIGHT: u32 = 7;

struct Canvas<'a> {
    pixels: &'a mut [u8],
    size: Area,
}

impl Canvas<'_> {
    /// Replaces what was there. Parts outside the screen are left out.
    fn fill(&mut self, area: Area, color: Color) {
        let right = (area.x + area.width).min(self.size.width) as usize;
        let bottom = (area.y + area.height).min(self.size.height) as usize;
        let left = (area.x as usize).min(right);
        let stride = self.size.width as usize * 4;
        for row in self
            .pixels
            .chunks_exact_mut(stride)
            .take(bottom)
            .skip(area.y as usize)
        {
            row[left * 4..right * 4].as_chunks_mut().0.fill(color);
        }
    }

    /// A dot in the middle of `center`, with a black edge to stand out on any background.
    fn dot(&mut self, center: (u32, u32), radius: u32) {
        for (radius, color) in [(radius + 1, BLACK), (radius, TARGET)] {
            let area = Area {
                x: center.0.saturating_sub(radius),
                y: center.1.saturating_sub(radius),
                width: 2 * radius,
                height: 2 * radius,
            };
            self.fill(area, color);
        }
    }

    /// The lines around the cells of `area`.
    fn lines(&mut self, area: Area) {
        // Thinner in small areas, to hide less of what is below
        let thickness = if area.height < 100 { 1 } else { 2 };
        for (edge, color) in [(1, BLACK), (0, LINE)] {
            let (before, width) = (thickness / 2 + edge, thickness + 2 * edge);
            for part in 0..=3 {
                let x = area.x + area.width * part / 3;
                let y = area.y + area.height * part / 3;
                self.fill(
                    Area {
                        x: x.saturating_sub(before).min(self.size.width - thickness),
                        width,
                        ..area
                    },
                    color,
                );
                self.fill(
                    Area {
                        y: y.saturating_sub(before).min(self.size.height - thickness),
                        height: width,
                        ..area
                    },
                    color,
                );
            }
        }
    }

    /// Makes an area that is too small for numbers easy to find.
    fn frame(&mut self, area: Area) {
        for (margin, color) in [(7, BLACK), (6, LINE), (3, BLACK), (2, CLEAR)] {
            let (x, y) = (area.x.saturating_sub(margin), area.y.saturating_sub(margin));
            let outer = Area {
                x,
                y,
                width: area.x + area.width + margin - x,
                height: area.y + area.height + margin - y,
            };
            self.fill(outer, color);
        }
    }

    /// Text on a dark box whose top left corner is at `x` and `y`.
    fn label(&mut self, text: &str, (x, y): (u32, u32), scale: u32) {
        let (width, height) = label_size(text, scale);
        self.fill(
            Area {
                x,
                y,
                width,
                height,
            },
            BOX,
        );
        for (index, c) in (0..).zip(text.chars()) {
            for (row, bits) in (0..).zip(glyph(c)) {
                for column in (0..GLYPH_WIDTH).filter(|column| bits >> (4 - column) & 1 == 1) {
                    let pixel = Area {
                        x: x + (1 + index * (GLYPH_WIDTH + 1) + column) * scale,
                        y: y + (1 + row) * scale,
                        width: scale,
                        height: scale,
                    };
                    self.fill(pixel, TEXT);
                }
            }
        }
    }
}

fn label_size(text: &str, scale: u32) -> (u32, u32) {
    let letters = text.chars().count() as u32;
    (
        (letters * (GLYPH_WIDTH + 1) + 1) * scale,
        (GLYPH_HEIGHT + 2) * scale,
    )
}

/// `pixels` holds 4 bytes for each pixel of the screen.
pub fn draw(pixels: &mut [u8], grid: &Grid) {
    let (screen, area) = (grid.screen(), grid.area());
    let mut canvas = Canvas {
        pixels,
        size: screen,
    };
    canvas.fill(screen, DIMMED);
    canvas.fill(area, CLEAR);

    if grid.can_zoom() {
        canvas.lines(area);
        for number in 1..=9 {
            let cell = area.cell(number);
            let scale = (cell.height / 20).clamp(1, 7);
            canvas.label(&number.to_string(), (cell.x + 1, cell.y + 1), scale);
        }
    } else {
        canvas.frame(area);
    }
    canvas.dot(area.center(), if area.height < 100 { 2 } else { 5 });

    let help = if grid.can_zoom() {
        "SAY A NUMBER, CLICK, BACK OR CANCEL"
    } else {
        "SAY CLICK, BACK OR CANCEL"
    };
    let scale = (screen.height / 360).max(1);
    let (width, height) = label_size(help, scale);
    let margin = 8 * scale;
    let bottom = screen.height.saturating_sub(height + margin);
    let zoomed_over_it = area != screen && area.y + area.height > bottom;
    canvas.label(
        help,
        (
            screen.width.saturating_sub(width) / 2,
            if zoomed_over_it { margin } else { bottom },
        ),
        scale,
    );
}

/// The rows of a character from top to bottom, with one bit for each pixel. Only has the characters used here.
fn glyph(c: char) -> [u8; GLYPH_HEIGHT as usize] {
    match c {
        '1' => [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
        '2' => [0x0E, 0x11, 0x01, 0x02, 0x04, 0x08, 0x1F],
        '3' => [0x1F, 0x02, 0x04, 0x02, 0x01, 0x11, 0x0E],
        '4' => [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
        '5' => [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
        '6' => [0x06, 0x08, 0x10, 0x1E, 0x11, 0x11, 0x0E],
        '7' => [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
        '8' => [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
        '9' => [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x02, 0x0C],
        'A' => [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
        'B' => [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
        'C' => [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
        'E' => [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
        'I' => [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
        'K' => [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
        'L' => [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
        'M' => [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
        'N' => [0x11, 0x11, 0x19, 0x15, 0x13, 0x11, 0x11],
        'O' => [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'R' => [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
        'S' => [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
        'U' => [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
        'Y' => [0x11, 0x11, 0x11, 0x0A, 0x04, 0x04, 0x04],
        ',' => [0x00, 0x00, 0x00, 0x00, 0x0C, 0x04, 0x08],
        _ => [0; GLYPH_HEIGHT as usize],
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn drawn(grid: &Grid) -> impl Fn(u32, u32) -> Color + use<> {
        let Area { width, height, .. } = grid.screen();
        let mut pixels = vec![0; (width * height * 4) as usize];
        draw(&mut pixels, grid);
        move |x, y| pixels.as_chunks().0[(y * width + x) as usize]
    }

    #[test]
    fn marks_where_the_click_lands_at_every_zoom() {
        let mut grid = Grid::new((1920, 1080));
        for _ in 0..5 {
            let (x, y) = grid.area().center();
            assert_eq!(drawn(&grid)(x, y), TARGET);
            grid.zoom(9);
        }
    }

    #[test]
    fn dims_only_what_is_outside_the_zoomed_area() {
        let mut grid = Grid::new((1920, 1080));
        assert_eq!(drawn(&grid)(500, 300), CLEAR);
        grid.zoom(1);
        let pixel = drawn(&grid);
        assert_eq!(pixel(300, 200), CLEAR);
        assert_eq!(pixel(1500, 500), DIMMED);
    }

    #[test]
    fn fits_screens_of_any_size() {
        for size in [(1, 1), (40, 30), (1080, 1920), (3841, 2161)] {
            let mut grid = Grid::new(size);
            for number in [9, 1, 9, 5, 9] {
                drop(drawn(&grid));
                grid.zoom(number);
            }
        }
    }

    #[test]
    fn help_moves_out_of_the_way() {
        let mut grid = Grid::new((1920, 1080));
        assert_eq!(drawn(&grid)(960, 1040), BOX);
        grid.zoom(8);
        assert_eq!(drawn(&grid)(960, 1040), CLEAR);
    }
}
