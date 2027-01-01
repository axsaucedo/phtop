//! What the person sees and does: the order of the rows, what is chosen, and each key and click.
use crate::draw;
use crate::mac::{Key, Machine};
use crate::who::{Guard, Row};
use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq, Debug)]
pub enum Col {
    Program,
    Session,
    Piece,
    Id,
    Cores,
    Memory,
    Disk,
    Runs,
    What,
}

impl Col {
    pub fn number(self) -> bool {
        matches!(self, Col::Id | Col::Cores | Col::Memory | Col::Disk | Col::Runs)
    }
    fn of(self, r: &Row) -> f64 {
        match self {
            Col::Id => r.key.0 as f64,
            Col::Cores => r.cores,
            Col::Memory => r.mem as f64,
            Col::Disk => r.disk,
            Col::Runs => r.age as f64,
            _ => 0.0,
        }
    }
    fn word(self, r: &Row) -> String {
        match self {
            Col::Session => r.session.to_lowercase(),
            Col::Piece => r.piece.to_lowercase(),
            Col::What => r.kind.word().into(),
            _ => r.name.to_lowercase(),
        }
    }
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Press {
    Char(char),
    Up,
    Down,
    PageUp,
    PageDown,
    Home,
    End,
    Enter,
    Escape,
    /// Ctrl-C and F10, also while something is typed.
    Quit,
    Back,
    Click(usize, usize),
    Wheel(bool),
    /// The mouse moved.
    Over,
}

/// The rows stay where they are for so long after a key or a move of the mouse, and as long as something is chosen.
const STILL: Duration = Duration::from_secs(10);
/// A click so soon after the rows changed places was meant for what stood there before.
const JUST: Duration = Duration::from_millis(600);
pub struct App {
    pub rows: Vec<Row>,
    pub col: Col,
    pub down: bool,
    pub tree: bool,
    /// The tree was switched, so the rows have to be made anew.
    pub tree_asked: bool,
    pub find: String,
    pub finding: bool,
    pub chosen: HashSet<Key>,
    /// The program that is to be chosen with all that it started, once the tree is there.
    family: Option<Key>,
    /// The place of the cursor among the rows that are shown, and the first of them on the screen.
    pub at: usize,
    pub top: usize,
    pub open: Option<Key>,
    /// The list of the keys is open.
    pub help: bool,
    pub note: String,
    pub ending: Option<bool>,
    pub results: Vec<String>,
    pub machine: Machine,
    pub guard: Guard,
    pub ph_silent: bool,
    /// What each session does, by its name.
    pub states: HashMap<String, String>,
    pub size: (usize, usize),
    pub quit: bool,
    /// What the search leaves out. Asked anew only when rows may move, since a row can get other words while the person chooses.
    hidden: HashSet<Key>,
    touched: Option<Instant>,
    moved: Option<Instant>,
}

impl App {
    pub fn new() -> App {
        App {
            rows: Vec::new(),
            col: Col::Memory,
            down: true,
            tree: false,
            tree_asked: false,
            find: String::new(),
            finding: false,
            chosen: HashSet::new(),
            family: None,
            at: 0,
            top: 0,
            open: None,
            help: false,
            note: String::new(),
            ending: None,
            results: Vec::new(),
            machine: Machine::default(),
            guard: Guard::default(),
            ph_silent: false,
            states: HashMap::new(),
            size: (80, 24),
            quit: false,
            hidden: HashSet::new(),
            touched: None,
            moved: None,
        }
    }

    pub fn still(&self) -> bool {
        !self.chosen.is_empty() || self.open.is_some() || self.help || self.touched.is_some_and(|t| t.elapsed() < STILL)
    }

    /// A new look. While the person chooses, each row keeps its place, new ones come below, and one that has ended stays and says so.
    pub fn update(&mut self, new: Vec<Row>) {
        if self.still() && !self.rows.is_empty() && !self.tree_asked {
            let mut by: HashMap<Key, Row> = new.into_iter().map(|r| (r.key, r)).collect();
            for r in &mut self.rows {
                if let Some(n) = by.remove(&r.key) {
                    *r = Row { depth: r.depth, ..n };
                } else {
                    (r.ended, r.unknown, r.cores, r.disk, r.mem) = (true, false, 0.0, 0.0, 0);
                }
                if r.ended || r.lock.is_some() {
                    self.chosen.remove(&r.key);
                }
            }
            let mut rest: Vec<Row> = by.into_values().collect();
            rest.sort_by(|a, b| self.compare(a, b));
            let out: Vec<Key> = rest.iter().filter(|r| !self.has(r)).map(|r| r.key).collect();
            self.hidden.extend(out);
            self.rows.extend(rest);
        } else {
            let before = self.places();
            self.rows = new;
            self.order();
            self.search();
            let after = self.places();
            // The cursor goes with its program. On the first row it stays, which is the largest one.
            if let Some(to) = before.get(self.at).filter(|_| self.at > 0).and_then(|k| after.iter().position(|a| a == k)) {
                self.at = to;
            }
            if before != after {
                self.moved = Some(Instant::now());
            }
            self.tree_asked = false;
            let free: HashSet<Key> = self.rows.iter().filter(|r| r.lock.is_none()).map(|r| r.key).collect();
            self.chosen.retain(|k| free.contains(k));
            if let Some(k) = self.family.take() {
                self.choose_family(k);
            }
        }
        self.keep_in();
    }

    fn places(&self) -> Vec<Key> {
        self.shown().iter().map(|i| self.rows[*i].key).collect()
    }

    fn compare(&self, a: &Row, b: &Row) -> Ordering {
        let o = if self.col.number() {
            self.col.of(a).total_cmp(&self.col.of(b))
        } else {
            let (a, b) = (self.col.word(a), self.col.word(b));
            if a.is_empty() != b.is_empty() {
                return a.is_empty().cmp(&b.is_empty()); // the empty ones last, whichever way it is sorted
            }
            a.cmp(&b)
        };
        (if self.down { o.reverse() } else { o }).then(a.key.cmp(&b.key))
    }

    fn order(&mut self) {
        let mut rows = std::mem::take(&mut self.rows);
        rows.retain(|r| !r.ended);
        rows.sort_by(|a, b| self.compare(a, b));
        self.rows = if self.tree { self.as_tree(rows) } else { rows };
    }

    /// Each program below the one that started it. Beside each other they are sorted by the sum of all that is below them.
    fn as_tree(&self, rows: Vec<Row>) -> Vec<Row> {
        let place: HashMap<i32, usize> = rows.iter().enumerate().filter(|(_, r)| r.key.0 > 1).map(|(i, r)| (r.key.0, i)).collect();
        let up: Vec<Option<usize>> = rows.iter().enumerate().map(|(i, r)| place.get(&r.ppid).copied().filter(|u| *u != i)).collect();
        let mut sum = vec![0.0; rows.len()];
        let mut below: HashMap<Option<usize>, Vec<usize>> = HashMap::new();
        for (i, r) in rows.iter().enumerate() {
            below.entry(up[i]).or_default().push(i);
            if matches!(self.col, Col::Runs | Col::Id) {
                sum[i] = self.col.of(r);
                continue;
            }
            std::iter::successors(Some(i), |j| up[*j]).take(50).for_each(|j| sum[j] += self.col.of(r));
        }
        if self.col.number() {
            for l in below.values_mut() {
                l.sort_by(|a, b| if self.down { sum[*b].total_cmp(&sum[*a]) } else { sum[*a].total_cmp(&sum[*b]) });
            }
        }
        let first = |of: Option<usize>, depth: usize| below.get(&of).into_iter().flatten().rev().map(move |i| (*i, depth)).collect::<Vec<_>>();
        let mut rows: Vec<Option<Row>> = rows.into_iter().map(Some).collect();
        let (mut out, mut todo) = (Vec::new(), first(None, 0));
        while let Some((i, depth)) = todo.pop() {
            out.extend(rows[i].take().map(|r| Row { depth, ..r }));
            todo.extend(first(Some(i), depth + 1));
        }
        out
    }

    /// The places in `rows` of those that are shown.
    pub fn shown(&self) -> Vec<usize> {
        self.rows.iter().enumerate().filter(|(_, r)| !self.hidden.contains(&r.key)).map(|(i, _)| i).collect()
    }

    fn has(&self, r: &Row) -> bool {
        let f = self.find.to_lowercase();
        f.is_empty() || r.key.0.to_string() == f || [r.name.as_str(), &r.session, &r.piece, r.kind.word()].iter().any(|s| s.to_lowercase().contains(&f))
    }

    fn search(&mut self) {
        self.hidden = self.rows.iter().filter(|r| !self.has(r)).map(|r| r.key).collect();
    }

    pub fn keep_in(&mut self) {
        let (n, room) = (self.shown().len(), draw::room(self.size.1));
        self.at = self.at.min(n.saturating_sub(1));
        self.top = self.top.clamp((self.at + 1).saturating_sub(room), self.at).min(n.saturating_sub(room));
    }

    fn sort(&mut self, col: Col) {
        self.down = if col == self.col { !self.down } else { col.number() };
        self.col = col;
        self.order();
        (self.at, self.top) = (0, 0);
    }

    fn sort_down(&mut self, col: Col) {
        self.sort(col);
        if !self.down {
            self.sort(col);
        }
    }

    fn next_col(&mut self) {
        let all: Vec<Col> = draw::columns(self.size.0).into_iter().map(|c| c.0).collect();
        let now = all.iter().position(|c| *c == self.col).unwrap_or(0);
        self.sort(all[(now + 1) % all.len()]);
    }

    /// Chooses a program and all that is below it in the tree, or lets them go if all were chosen. What is locked stays out.
    fn choose_family(&mut self, top: Key) {
        let Some(name) = self.rows.iter().find(|r| r.key == top).map(|r| r.name.clone()) else {
            return self.note = "It has ended.".into();
        };
        self.at = self.places().iter().position(|k| *k == top).unwrap_or(0);
        let up: HashMap<i32, i32> = self.rows.iter().map(|r| (r.key.0, r.ppid)).collect();
        let below = |r: &&Row| std::iter::successors(Some(r.key.0), |p| up.get(p).copied().filter(|p| *p > 1)).take(50).any(|p| p == top.0);
        let all: Vec<(Key, bool)> = self.rows.iter().filter(below).map(|r| (r.key, r.lock.is_none())).collect();
        let free: HashSet<Key> = all.iter().filter(|a| a.1).map(|a| a.0).collect();
        if !free.contains(&top) {
            return self.note = format!("{name} can't be chosen now, so nothing was.");
        }
        if free.iter().all(|k| self.chosen.contains(k)) {
            self.chosen.retain(|k| !free.contains(k));
            return self.note = format!("{name} and all that it started are let go.");
        }
        let locked = match all.len() - free.len() {
            0 => String::new(),
            n => format!(" {n} below it can't be chosen."),
        };
        self.note = format!("{name} is chosen with all that it started: {} in all.{locked}", free.len());
        self.chosen.extend(free);
    }

    /// Whether the row under the cursor could be chosen or let go. With `all` also what it started: that needs the tree, where each has a row.
    fn choose(&mut self, all: bool) -> bool {
        let Some(r) = self.shown().get(self.at).map(|i| &self.rows[*i]) else { return false };
        if self.moved.is_some_and(|m| m.elapsed() < JUST) {
            self.note = "The rows had just changed places, so nothing was chosen. Once more.".into();
        } else if r.ended {
            self.note = format!("{} has ended.", r.name);
        } else if let Some(why) = r.lock {
            self.note = format!("{} can't be chosen. {why}", r.name);
        } else {
            let k = r.key;
            if all {
                // Without the search, or some of them would be chosen and not be seen.
                self.find.clear();
                (self.family, self.tree, self.tree_asked) = (Some(k), true, true);
            } else if !self.chosen.remove(&k) {
                self.chosen.insert(k);
            }
            return true;
        }
        false
    }

    pub fn press(&mut self, p: Press) {
        if p != Press::Over {
            self.note.clear();
            let find = self.find.clone();
            self.act(p);
            if find != self.find {
                self.search();
                (self.at, self.top) = (0, 0);
            }
        }
        self.touched = Some(Instant::now());
        self.keep_in();
    }

    fn act(&mut self, p: Press) {
        if p == Press::Quit {
            return self.quit = true;
        }
        if self.family.is_some() {
            return; // the tree isn't there yet, and this key was meant for it
        }
        if !self.results.is_empty() {
            self.results.clear();
            if p == Press::Char('f') {
                self.ending = Some(true);
            }
            return;
        }
        if self.open.take().is_some() | std::mem::take(&mut self.help) {
            return; // any key closes a box, and does only that
        }
        if self.finding {
            match p {
                Press::Char(c) => return self.find.push(c),
                Press::Back => {
                    self.find.pop();
                    return;
                }
                Press::Enter => return self.finding = false,
                Press::Escape => {
                    self.finding = false;
                    return self.find.clear();
                }
                _ => {}
            }
        }
        let page = draw::room(self.size.1).max(2) - 1;
        match p {
            Press::Up | Press::Char('k') => self.at = self.at.saturating_sub(1),
            Press::Down | Press::Char('j') => self.at += 1,
            Press::PageUp => self.at = self.at.saturating_sub(page),
            Press::PageDown => self.at += page,
            Press::Home | Press::Char('g') => self.at = 0,
            Press::End | Press::Char('G') => self.at = usize::MAX - 1,
            Press::Wheel(true) => self.at = self.at.saturating_sub(3),
            Press::Wheel(false) => self.at += 3,
            Press::Char('s') => self.next_col(),
            Press::Char('P') => self.sort_down(Col::Cores),
            Press::Char('M') => self.sort_down(Col::Memory),
            Press::Char('?') => self.help = true,
            Press::Char('r') => self.sort(self.col),
            Press::Char('/') => self.finding = true,
            Press::Char('t') => {
                (self.tree, self.tree_asked) = (!self.tree, true);
                self.chosen.clear();
                (self.at, self.top) = (0, 0);
            }
            Press::Char(' ') => self.at += usize::from(self.choose(false)),
            Press::Char('a') => drop(self.choose(true)),
            Press::Char('x' | 'f') => self.ending = Some(p == Press::Char('f')),
            Press::Char('q') => self.quit = true,
            Press::Enter => self.open = self.shown().get(self.at).map(|i| self.rows[*i].key),
            Press::Escape if !self.chosen.is_empty() => self.chosen.clear(),
            Press::Escape if !self.find.is_empty() => self.find.clear(),
            Press::Escape => self.note = "q closes phtop.".into(),
            Press::Click(x, y) => {
                let head = draw::head(self.size.1);
                if y + 1 == head {
                    if let Some(c) = draw::columns(self.size.0).into_iter().find(|c| (c.1..=c.1 + c.2).contains(&x)) {
                        self.sort(c.0);
                    }
                } else if y >= head && y < head + draw::room(self.size.1) && self.top + y - head < self.shown().len() {
                    self.at = self.top + y - head;
                    self.choose(false);
                }
            }
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::who::Kind;

    fn row(pid: i32, name: &str, mem: u64, ppid: i32, kind: Kind) -> Row {
        Row {
            key: (pid, 1),
            ppid,
            name: name.into(),
            n: 1,
            session: String::new(),
            piece: String::new(),
            cores: 0.0,
            unknown: false,
            mem,
            disk: 0.0,
            age: 0,
            kind,
            agent: false,
            agent_inside: false,
            window: false,
            lock: (kind == Kind::Ph).then_some("It is ph."),
            depth: 0,
            parts: vec![],
            ended: false,
        }
    }
    fn names(a: &App) -> Vec<&str> {
        a.shown().iter().map(|i| a.rows[*i].name.as_str()).collect()
    }
    fn app(rows: Vec<Row>) -> App {
        let mut a = App { size: (120, 30), ..App::new() };
        a.update(rows);
        a.moved = None;
        a
    }
    fn some(mem: [u64; 3]) -> Vec<Row> {
        vec![row(2, "a", mem[0], 0, Kind::Yours), row(3, "b", mem[1], 0, Kind::Yours), row(4, "c", mem[2], 0, Kind::Ph)]
    }

    #[test]
    fn rows_keep_their_place_while_the_person_chooses() {
        let mut a = app(some([3, 2, 1]));
        a.press(Press::Click(5, draw::head(30) + 1));
        assert_eq!(a.chosen, HashSet::from([(3, 1)]));
        a.touched = None; // long ago, but b is still chosen
        a.update(vec![row(5, "new", 99, 0, Kind::Yours), row(3, "b", 50, 0, Kind::Yours), row(4, "c", 60, 0, Kind::Ph)]);
        assert_eq!(names(&a), ["a", "b", "c", "new"]);
        assert!(a.rows[0].ended);
        a.press(Press::Escape);
        a.touched = None;
        a.update(some([1, 2, 3]));
        assert_eq!(names(&a), ["c", "b", "a"]);
        a.press(Press::Char(' '));
        assert!(a.chosen.is_empty() && a.note.contains("changed places"));
    }

    #[test]
    fn ph_itself_and_a_program_that_ended_cannot_be_chosen() {
        let mut a = app(some([3, 2, 1]));
        a.press(Press::End);
        a.press(Press::Char(' '));
        assert!(a.chosen.is_empty() && a.note.contains("can't be chosen"));
        a.press(Press::Home);
        a.press(Press::Char(' '));
        assert_eq!(a.chosen.len(), 1);
        a.update(some([0, 2, 1]).split_off(1));
        assert!(a.chosen.is_empty()); // it ended while it was chosen
    }

    #[test]
    fn a_search_moves_no_row_while_the_person_chooses_and_the_cursor_goes_with_its_program() {
        let mut a = app(some([3, 2, 1]));
        "/yours".chars().for_each(|c| a.press(Press::Char(c)));
        a.press(Press::Enter);
        assert_eq!(names(&a), ["a", "b"]);
        a.press(Press::End);
        a.press(Press::Char(' '));
        let mut new = some([3, 2, 1]);
        new[0].kind = Kind::InPh; // it hasn't the word any more, and stays all the same
        new[1].lock = Some("In doubt."); // so it isn't chosen any more
        a.update(new);
        assert_eq!((names(&a), a.chosen.len(), a.at), (vec!["a", "b"], 0, 1));
        a.press(Press::Escape);
        a.touched = None;
        a.at = 1;
        a.update(some([1, 3, 2]));
        assert_eq!((names(&a), a.at), (vec!["b", "c", "a"], 0));
    }

    #[test]
    fn ctrl_c_closes_it_also_in_a_search_and_escape_never_does() {
        let mut a = app(some([3, 2, 1]));
        "/3".chars().for_each(|c| a.press(Press::Char(c)));
        assert_eq!(names(&a), ["b"]); // by its number
        a.press(Press::Escape);
        a.press(Press::Escape);
        assert!(!a.quit && a.note.contains("q closes"));
        "/q".chars().for_each(|c| a.press(Press::Char(c)));
        assert!(!a.quit);
        a.press(Press::Quit);
        assert!(a.quit);
    }

    #[test]
    fn the_tree_puts_a_program_below_its_parent_and_the_heaviest_branch_first() {
        let mut a = app(vec![]);
        a.press(Press::Char('t'));
        a.update(vec![
            row(2, "small", 1, 1, Kind::Yours),
            row(3, "large", 50, 1, Kind::Yours),
            row(4, "child", 90, 2, Kind::Yours),
            row(5, "kid", 2, 2, Kind::Yours),
        ]);
        let depth: Vec<usize> = a.rows.iter().map(|r| r.depth).collect();
        assert_eq!((names(&a), depth), (vec!["small", "child", "kid", "large"], vec![0, 1, 1, 0]));
    }

    #[test]
    fn a_chooses_a_program_with_all_that_it_started_and_lets_them_go_again() {
        let all = || {
            let mut l = vec![row(2, "other", 99, 1, Kind::Yours), row(3, "top", 50, 1, Kind::Yours), row(4, "child", 9, 3, Kind::Yours)];
            l.extend([row(5, "grandchild", 2, 4, Kind::Yours), row(6, "locked", 1, 4, Kind::Ph), row(7, "beside", 1, 1, Kind::Yours)]);
            l
        };
        let mut a = app(all());
        "/top".chars().for_each(|c| a.press(Press::Char(c)));
        a.press(Press::Enter);
        a.press(Press::Char('a'));
        // Nothing is chosen before the tree is there, in which each of them has a row.
        assert!(a.chosen.is_empty() && a.tree && a.tree_asked && a.find.is_empty());
        // Keys of the same read come before the tree, and would act on the first row of the table.
        a.press(Press::Char(' '));
        a.press(Press::Escape);
        assert!(a.chosen.is_empty() && a.family.is_some());
        a.update(all());
        assert_eq!(a.chosen, HashSet::from([(3, 1), (4, 1), (5, 1)]));
        assert!(a.note.contains("3 in all. 1 below it can't"), "{}", a.note);
        assert_eq!((names(&a)[a.at], a.shown().len()), ("top", 6));
        a.moved = None;
        a.press(Press::Char('a'));
        a.update(all());
        assert!(a.chosen.is_empty() && a.note.contains("let go"));
        // What is locked itself takes nothing with it, and one that has ended meanwhile neither.
        a.moved = None;
        a.at = names(&a).iter().position(|n| *n == "locked").unwrap();
        a.press(Press::Char('a'));
        assert!(a.family.is_none() && a.note.contains("can't be chosen"));
        a.at = names(&a).iter().position(|n| *n == "top").unwrap();
        a.press(Press::Char('a'));
        a.update(all().split_off(2));
        assert!(a.chosen.is_empty() && a.note.contains("ended"));
        a.moved = None;
        a.at = names(&a).iter().position(|n| *n == "child").unwrap();
        a.press(Press::Char('a'));
        let mut new = all();
        new[2].lock = Some("In doubt.");
        a.update(new);
        assert!(a.chosen.is_empty() && a.note.contains("so nothing was"));
    }

    #[test]
    fn the_number_of_a_program_is_a_column_to_sort_by() {
        let mut a = app(some([1, 3, 2]));
        a.sort(Col::Id);
        assert_eq!(names(&a), ["c", "b", "a"]);
        a.sort(Col::Id);
        assert_eq!(names(&a), ["a", "b", "c"]);
    }

    #[test]
    fn x_and_f_only_ask_and_a_result_goes_away_with_any_key() {
        let mut app = App::new();
        for (key, force) in [('x', false), ('f', true)] {
            app.press(Press::Char(key));
            assert_eq!(app.ending.take(), Some(force));
        }
        for (key, asks) in [('x', None), ('y', None), ('f', Some(true))] {
            app.results = vec!["stayed".into()];
            app.press(Press::Over);
            assert!(!app.results.is_empty());
            app.press(Press::Char(key));
            assert_eq!((app.ending.take(), app.results.len()), (asks, 0));
        }
        app.finding = true;
        app.press(Press::Char('x'));
        assert_eq!((app.ending, app.find.as_str()), (None, "x"));
    }
}
