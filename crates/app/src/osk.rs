//! The TV's on-screen keyboard: its keys and where the highlight goes. Letters lie
//! as on a keyboard at a desk (q w e r t y), with shift and delete at the two ends
//! of the last row of letters, and one row under them of the same few keys every
//! time: numbers and signs, space, a new line where what is typed may have several,
//! and the key that finishes. (Crumpet Browser's keyboard, `src/shared/osk.ts`, still
//! has its letters in alphabetical order: the two no longer type alike.)

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Kind {
    Char,
    Space,
    Delete,
    Submit,
    Shift,
    Symbols,
    Letters,
    /// Begin a new line, where what is being typed may have several (a review).
    NewLine,
    /// Type it on a phone instead: asked for, not offered unasked, since it has the
    /// store answer on the home network (see `crumpet_fetch_accounts::handoff`).
    Phone,
}

#[derive(Clone, PartialEq, Eq, Debug)]
pub struct Key {
    pub kind: Kind,
    /// What is shown on the key, and for a letter what it types.
    pub label: String,
    /// Width in half keys; a row is at most [`COLUMNS`] wide.
    pub span: usize,
}

/// A row's width, counted in half keys: a letter is two, so that rows of ten, nine
/// and eleven keys can sit centred under one another as on a keyboard.
pub const COLUMNS: usize = 24;

/// Small letters, capitals, symbols.
#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub enum Face {
    #[default]
    Lower,
    Upper,
    Symbols,
}

/// Up, down, left, right: as the interface numbers them, 0 to 3.
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum Dir {
    Up,
    Down,
    Left,
    Right,
}

impl Dir {
    pub fn from(number: i32) -> Option<Dir> {
        [Dir::Up, Dir::Down, Dir::Left, Dir::Right].get(usize::try_from(number).ok()?).copied()
    }
}

fn chars(text: &str) -> Vec<Key> {
    text.chars().map(|c| Key { kind: Kind::Char, label: c.to_string(), span: 2 }).collect()
}

fn wide(kind: Kind, label: &str, span: usize) -> Key {
    Key { kind, label: label.to_string(), span }
}

/// The keys of a face. `lines`: what is typed may have several lines, so there is a
/// key for a new one. `phone`: a last row offers typing on a phone instead.
pub fn rows(face: Face, lines: bool, phone: bool) -> Vec<Vec<Key>> {
    // The row under the letters: the way to the other face, space, and the end.
    let last = |other: Key, delete: bool| {
        let taken = other.span + if delete { 4 } else { 0 } + if lines { 5 } else { 0 } + 6;
        let mut row = vec![other, wide(Kind::Space, "space", COLUMNS - taken)];
        if delete {
            row.push(wide(Kind::Delete, "delete", 4));
        }
        if lines {
            row.push(wide(Kind::NewLine, "New line", 5));
        }
        row.push(wide(Kind::Submit, "search", 6));
        row
    };
    let mut rows = if face == Face::Symbols {
        vec![
            chars("1234567890"),
            chars("!@#$%^&*()"),
            chars("-_=+[]{}\\|"),
            chars(";:'\"<>/?`~"),
            last(wide(Kind::Letters, "abc", 3), true),
        ]
    } else {
        let shift = face == Face::Upper;
        let c = |text: &str| chars(&if shift { text.to_uppercase() } else { text.to_string() });
        let mut third = vec![wide(Kind::Shift, if shift { "SHIFT" } else { "shift" }, 3)];
        third.extend(c("zxcvbnm"));
        third.extend(chars(",."));
        third.push(wide(Kind::Delete, "delete", 3));
        vec![c("qwertyuiop"), c("asdfghjkl"), third, last(wide(Kind::Symbols, "123", 3), false)]
    };
    if phone {
        rows.push(vec![wide(Kind::Phone, "Write it on your phone", 10)]);
    }
    rows
}

/// The left edge of each key in a row, in half keys. A row narrower than the
/// keyboard sits in its middle; the one that offers a phone sits at the right end.
pub fn starts(row: &[Key]) -> Vec<usize> {
    let width: usize = row.iter().map(|key| key.span).sum();
    let spare = COLUMNS.saturating_sub(width);
    let mut x = if row.first().is_some_and(|key| key.kind == Kind::Phone) { spare } else { spare / 2 };
    row.iter()
        .map(|key| {
            let start = x;
            x += key.span;
            start
        })
        .collect()
}

#[derive(Clone, Copy, PartialEq, Eq, Debug, Default)]
pub struct Model {
    pub face: Face,
    pub row: usize,
    pub index: usize,
    /// What is typed may have several lines (see [`rows`]).
    pub lines: bool,
    /// A phone may type it instead (see [`rows`]).
    pub phone: bool,
}

impl Model {
    pub fn rows(&self) -> Vec<Vec<Key>> {
        rows(self.face, self.lines, self.phone)
    }

    pub fn key(&self) -> Key {
        self.rows()[self.row][self.index].clone()
    }

    /// Where the highlighted key is, counting every key from the first.
    pub fn flat(&self) -> usize {
        self.rows()[..self.row].iter().map(Vec::len).sum::<usize>() + self.index
    }

    /// Put the highlight on the key that is `flat` keys from the first.
    pub fn point_at(&mut self, mut flat: usize) {
        for (row, keys) in self.rows().iter().enumerate() {
            if flat < keys.len() {
                (self.row, self.index) = (row, flat);
                return;
            }
            flat -= keys.len();
        }
    }

    /// Put the highlight on the first key of this kind on the face that is showing.
    pub fn point_to(&mut self, kind: Kind) {
        for (row, keys) in self.rows().iter().enumerate() {
            if let Some(index) = keys.iter().position(|key| key.kind == kind) {
                (self.row, self.index) = (row, index);
                return;
            }
        }
    }

    /// For a shift, symbols or letters key: change face and say so. The highlight
    /// stays on the key that was pressed (or the one that took its place).
    pub fn switch_face(&mut self) -> bool {
        let (face, stay_on) = match self.key().kind {
            Kind::Shift if self.face == Face::Upper => (Face::Lower, Kind::Shift),
            Kind::Shift => (Face::Upper, Kind::Shift),
            Kind::Symbols => (Face::Symbols, Kind::Letters),
            Kind::Letters => (Face::Lower, Kind::Symbols),
            _ => return false,
        };
        self.face = face;
        self.point_to(stay_on);
        true
    }

    /// Move the highlight. False at an edge.
    pub fn step(&mut self, dir: Dir) -> bool {
        let rows = self.rows();
        let row = &rows[self.row];
        match dir {
            Dir::Left if self.index > 0 => self.index -= 1,
            Dir::Right if self.index + 1 < row.len() => self.index += 1,
            Dir::Up | Dir::Down => {
                let target = match dir {
                    Dir::Up if self.row > 0 => self.row - 1,
                    Dir::Down if self.row + 1 < rows.len() => self.row + 1,
                    _ => return false,
                };
                // Land on the key under the middle of this one (in quarter keys).
                let middle = starts(row)[self.index] * 2 + row[self.index].span;
                let under = starts(&rows[target]).iter().rposition(|start| middle >= start * 2).unwrap_or(0);
                (self.row, self.index) = (target, under);
            }
            _ => return false,
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_row_of_any_face_is_wider_than_the_keyboard() {
        for face in [Face::Lower, Face::Upper, Face::Symbols] {
            for (lines, phone) in [(false, false), (true, false), (true, true)] {
                let rows = rows(face, lines, phone);
                for row in &rows {
                    let width: usize = row.iter().map(|key| key.span).sum();
                    assert!(width <= COLUMNS, "{face:?}: {width}");
                }
                // The row under the letters, and the one with shift and delete at
                // its ends, are the keyboard's whole width.
                let under = &rows[rows.len() - 1 - usize::from(phone)];
                assert_eq!(under.iter().map(|key| key.span).sum::<usize>(), COLUMNS, "{face:?}");
                assert_eq!(under.iter().any(|key| key.kind == Kind::NewLine), lines);
            }
        }
        let third = &rows(Face::Lower, false, false)[2];
        assert_eq!((third[0].kind, third.last().unwrap().kind), (Kind::Shift, Kind::Delete));
        assert_eq!(third.iter().map(|key| key.span).sum::<usize>(), COLUMNS);
    }

    #[test]
    fn the_highlight_moves_as_the_keys_lie_and_stops_at_the_edges() {
        let mut k = Model::default();
        assert_eq!(k.key().label, "q");
        assert!(!k.step(Dir::Left) && !k.step(Dir::Up));
        // The second row begins half a key in: under q's right half is a.
        assert!(k.step(Dir::Down));
        assert_eq!(k.key().label, "a");
        assert!(k.step(Dir::Right) && k.step(Dir::Down));
        assert_eq!(k.key().label, "x", "under s");
        // Down the right-hand side to the key that finishes, and back up from it.
        k.point_at(9);
        assert_eq!(k.key().label, "p");
        for _ in 0..3 {
            assert!(k.step(Dir::Down));
        }
        assert_eq!(k.key().kind, Kind::Submit);
        assert!(!k.step(Dir::Down) && !k.step(Dir::Right));
        assert!(k.step(Dir::Up));
        assert_eq!(k.key().kind, Kind::Delete, "delete ends the last row of letters");
        assert!(k.step(Dir::Left));
        assert_eq!(k.key().label, ".");
    }

    #[test]
    fn a_review_gets_a_new_line_and_the_way_to_a_phone_is_the_last_thing() {
        let mut k = Model { lines: true, phone: true, ..Model::default() };
        k.point_to(Kind::NewLine);
        assert_eq!(k.row, 3);
        assert!(k.step(Dir::Down));
        assert_eq!(k.key().kind, Kind::Phone);
        assert!(!k.step(Dir::Down) && !k.step(Dir::Left) && !k.step(Dir::Right));
        // It sits at the right end, under the key that finishes.
        assert_eq!(starts(&k.rows()[4]), [COLUMNS - 10]);
        assert!(k.step(Dir::Up));
        assert_eq!(k.key().kind, Kind::Submit);
        // Without them the keyboard is the four rows it always is.
        assert_eq!(Model::default().rows().len(), 4);
    }

    #[test]
    fn shift_and_the_symbols_key_change_face_and_keep_their_place() {
        let mut k = Model::default();
        k.point_to(Kind::Shift);
        assert!(k.switch_face());
        assert_eq!((k.face, k.key().label.as_str()), (Face::Upper, "SHIFT"));
        assert_eq!(k.rows()[0][0].label, "Q");
        assert!(k.switch_face());
        assert_eq!(k.face, Face::Lower);
        k.point_to(Kind::Symbols);
        assert!(k.switch_face());
        assert_eq!((k.face, k.key().kind), (Face::Symbols, Kind::Letters));
        assert!(k.switch_face());
        assert_eq!((k.face, k.key().kind), (Face::Lower, Kind::Symbols));
        k.point_at(0);
        assert!(!k.switch_face(), "a letter is not a face key");
    }
}
