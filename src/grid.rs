//! Which part of the screen the user has zoomed into.

/// Without room for at least this many pixels, zooming in again makes no difference to a click.
const MIN_ZOOM_SIZE: u32 = 36;

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum GridCommand {
    Open,
    /// The number of the cell, 1 to 9.
    Zoom(u32),
    Back,
    Click,
    Cancel,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

impl Area {
    /// Numbers go from left to right and top to bottom, starting at 1.
    pub fn cell(self, number: u32) -> Self {
        let (column, row) = ((number - 1) % 3, (number - 1) / 3);
        let split = |start, length, part| start + length * part / 3;
        let (x, y) = (
            split(self.x, self.width, column),
            split(self.y, self.height, row),
        );
        Self {
            x,
            y,
            width: split(self.x, self.width, column + 1) - x,
            height: split(self.y, self.height, row + 1) - y,
        }
    }

    pub fn center(self) -> (u32, u32) {
        (self.x + self.width / 2, self.y + self.height / 2)
    }
}

pub struct Grid {
    screen: Area,
    zoomed: Vec<Area>,
}

impl Grid {
    pub fn new((width, height): (u32, u32)) -> Self {
        let screen = Area {
            x: 0,
            y: 0,
            width,
            height,
        };
        Self {
            screen,
            zoomed: Vec::new(),
        }
    }

    pub fn screen(&self) -> Area {
        self.screen
    }

    pub fn area(&self) -> Area {
        self.zoomed.last().copied().unwrap_or(self.screen)
    }

    pub fn can_zoom(&self) -> bool {
        self.area().width.min(self.area().height) >= MIN_ZOOM_SIZE
    }

    pub fn zoom(&mut self, number: u32) {
        if self.can_zoom() {
            self.zoomed.push(self.area().cell(number));
        }
    }

    pub fn back(&mut self) {
        self.zoomed.pop();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn area(x: u32, y: u32, width: u32, height: u32) -> Area {
        Area {
            x,
            y,
            width,
            height,
        }
    }

    #[test]
    fn numbers_go_left_to_right_and_down() {
        let screen = area(0, 0, 1920, 1080);
        assert_eq!(screen.cell(1), area(0, 0, 640, 360));
        assert_eq!(screen.cell(3), area(1280, 0, 640, 360));
        assert_eq!(screen.cell(4), area(0, 360, 640, 360));
        assert_eq!(screen.cell(9), area(1280, 720, 640, 360));
    }

    #[test]
    fn cells_leave_no_gaps() {
        let odd = area(5, 7, 71, 40);
        let row = [1, 2, 3].map(|number| odd.cell(number));
        assert_eq!(row[0].x + row[0].width, row[1].x);
        assert_eq!(row[1].x + row[1].width, row[2].x);
        assert_eq!(row[2].x + row[2].width, 5 + 71);
        assert_eq!(odd.cell(9).y + odd.cell(9).height, 7 + 40);
    }

    #[test]
    fn zooms_in_and_back_out() {
        let mut grid = Grid::new((1920, 1080));
        assert_eq!(grid.area().center(), (960, 540));
        grid.zoom(6);
        grid.zoom(1);
        assert_eq!(grid.area(), area(1280, 360, 213, 120));
        grid.back();
        assert_eq!(grid.area(), area(1280, 360, 640, 360));
        grid.back();
        grid.back();
        assert_eq!(grid.area(), grid.screen());
    }

    #[test]
    fn stops_zooming_when_a_click_can_not_get_more_precise() {
        let mut grid = Grid::new((1920, 1080));
        for _ in 0..4 {
            assert!(grid.can_zoom());
            grid.zoom(5);
        }
        assert!(!grid.can_zoom());
        let smallest = grid.area();
        assert_eq!((smallest.width, smallest.height), (24, 13));
        grid.zoom(5);
        assert_eq!(grid.area(), smallest);
    }
}
