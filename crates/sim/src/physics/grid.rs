use super::vec2::Vec2;

/// Balls sorted into square cells, so that neighbors are found without testing every pair.
///
/// Within a cell the balls keep their order, which makes the order of the pairs deterministic.
pub(super) struct Grid {
    /// Half the edge of the covered square, whose middle is the origin.
    extent: f32,
    /// Cells per row, including an empty one on each side.
    row: usize,
    /// Start of each cell in `members`. One entry more than there are cells.
    starts: Vec<u32>,
    members: Vec<Member>,
    /// Cell of each ball.
    cells: Vec<u32>,
}

#[derive(Clone, Copy)]
pub(super) struct Member {
    pub ball: u32,
    pub position: Vec2,
}

impl Grid {
    /// Reserves memory for cells down to `min_cell`.
    pub fn new(extent: f32, min_cell: f32, max_balls: usize) -> Self {
        let row = Self::row(extent, min_cell);
        Self {
            extent,
            row: 0,
            starts: Vec::with_capacity(row * row + 1),
            members: Vec::with_capacity(max_balls),
            cells: Vec::with_capacity(max_balls),
        }
    }

    #[cfg(test)]
    pub fn capacity(&self) -> usize {
        self.starts.capacity() + self.members.capacity() + self.cells.capacity()
    }

    fn row(extent: f32, cell: f32) -> usize {
        (2.0 * extent / cell) as usize + 3
    }

    /// Sorts the balls into cells of the given size. Balls closer than that are then neighbors.
    /// Balls to skip are left out.
    pub fn rebuild(&mut self, positions: &[Vec2], skip: &[bool], cell: f32) {
        let row = Self::row(self.extent, cell);
        self.row = row;
        self.starts.clear();
        self.starts.resize(row * row + 1, 0);

        // Balls outside of the square count for the cell next to them.
        let last = (row - 3) as f32;
        let index = |value: f32| ((value + self.extent) / cell).clamp(0.0, last) as usize + 1;
        self.cells.clear();
        for (position, &skip) in positions.iter().zip(skip) {
            let cell = index(position.y) * row + index(position.x);
            self.cells.push(cell as u32);
            self.starts[cell] += u32::from(!skip);
        }
        let mut end = 0;
        for start in &mut self.starts {
            end += *start;
            *start = end;
        }
        // Every entry now is the end of its cell. Filling from the back turns it into the start.
        let empty = Member {
            ball: 0,
            position: Vec2::ZERO,
        };
        self.members.clear();
        self.members.resize(end as usize, empty);
        for (ball, &cell) in self.cells.iter().enumerate().rev() {
            if skip[ball] {
                continue;
            }
            let start = &mut self.starts[cell as usize];
            *start -= 1;
            self.members[*start as usize] = Member {
                ball: ball as u32,
                position: positions[ball],
            };
        }
    }

    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// Possible neighbors of the member at `slot`. Each pair is found from one side only.
    pub fn neighbors(&self, slot: usize) -> impl Iterator<Item = &Member> {
        let cell = self.cells[self.members[slot].ball as usize] as usize;
        let below = cell + self.row;
        let right = self.starts[cell + 2] as usize;
        let (left, end) = (self.starts[below - 1], self.starts[below + 2]);
        self.members[slot + 1..right]
            .iter()
            .chain(&self.members[left as usize..end as usize])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_close_pair_is_found_once() {
        // Includes the corners, places outside of the square and several balls at one place.
        let mut positions = vec![
            Vec2::new(-50.0, -50.0),
            Vec2::new(50.0, 50.0),
            Vec2::new(53.0, 49.0),
            Vec2::new(-50.0, 50.0),
            Vec2::new(50.0, -50.0),
            Vec2::new(50.0, -50.0),
        ];
        for n in 0..300 {
            let n = n as f32;
            positions.push(Vec2::new(
                (n * 7.31) % 100.0 - 50.0,
                (n * 3.77) % 100.0 - 50.0,
            ));
        }
        let mut grid = Grid::new(50.0, 4.0, positions.len());
        for cell in [4.0, 9.7, 50.0, 200.0] {
            grid.rebuild(&positions, &vec![false; positions.len()], cell);
            let close = |a: Vec2, b: Vec2| (a - b).length() < cell;
            let mut found = Vec::new();
            for (slot, member) in grid.members().iter().enumerate() {
                for other in grid.neighbors(slot) {
                    if close(member.position, other.position) {
                        found.push((member.ball.min(other.ball), member.ball.max(other.ball)));
                    }
                }
            }
            found.sort();
            let mut expected = Vec::new();
            for a in 0..positions.len() {
                for b in a + 1..positions.len() {
                    if close(positions[a], positions[b]) {
                        expected.push((a as u32, b as u32));
                    }
                }
            }
            assert_eq!(found, expected, "cell {cell}");
        }
    }
}
