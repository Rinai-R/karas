//! Where the words of the marks go: beside their mark, never on one and not on each other. They stay
//! where they are for as long as that is so, and there are none where there is no room.

use gpui::{Bounds, Point, Size, point, size};

use super::notes::Shape;

/// Between the words and what was marked, and at least between new words and others. Those that are
/// there already may come closer, or a zoom would send them to and fro.
const GAP: f32 = 8.0;
const BETWEEN: f32 = 6.0;
/// How much of them is beside the mark at least, or they would seem to belong to nothing.
const HOLD: f32 = 24.0;

#[derive(Clone, Copy, Debug, PartialEq)]
enum Side {
    Below,
    Above,
    Right,
    Left,
}

/// A place beside a mark, which goes along with it.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Place {
    side: Side,
    /// From the start of the mark, across it above and below, and down it at the sides.
    along: f32,
    /// The words began where they needed this width to reach the mark.
    least: f32,
}

/// How large the words are, and how large they get once they are written on or unfolded.
#[derive(Clone, Copy, Debug)]
pub struct Needed {
    pub now: Size<f32>,
    pub most: Size<f32>,
    /// Those of few are more important than that there are none.
    pub is_empty: bool,
}

/// What can be seen of the window, and where things are once one goes there.
#[derive(Clone, Copy, Debug)]
pub struct Areas {
    pub seen: Bounds<f32>,
    pub whole: Bounds<f32>,
}

fn holds(area: &Bounds<f32>, all: &Bounds<f32>) -> bool {
    all.left() >= area.left() - 0.5
        && all.top() >= area.top() - 0.5
        && all.right() <= area.right() + 0.5
        && all.bottom() <= area.bottom() + 0.5
}

impl Place {
    /// Where something of this size is, which grows away from the mark.
    pub fn of(self, marked: Bounds<f32>, needed: Size<f32>) -> Bounds<f32> {
        // A mark that gets smaller takes what was at its end along.
        let along = |long: f32| self.along.min((long - HOLD).max(0.0));
        let (across, down) = (along(marked.size.width), along(marked.size.height));
        let least = match self.side {
            Side::Below | Side::Above => self.least.max(HOLD - across),
            Side::Right | Side::Left => self.least,
        };
        let needed = size(needed.width.max(least), needed.height);
        let at = match self.side {
            Side::Below => point(marked.left() + across, marked.bottom() + GAP),
            Side::Above => point(marked.left() + across, marked.top() - GAP - needed.height),
            Side::Right => point(marked.right() + GAP, marked.top() + down),
            Side::Left => point(marked.left() - GAP - needed.width, marked.top() + down),
        };
        Bounds::new(at, needed)
    }

    pub fn grows_up(self) -> bool {
        self.side == Side::Above
    }

    /// The places for it within `area`, with room for all that it may become, the best first. Those
    /// that begin with the mark or end with it look best. After them come those right next to
    /// something in the way, of which one is free if anything is.
    fn all(
        marked: Bounds<f32>,
        needed: Needed,
        area: Bounds<f32>,
        in_the_way: &[Bounds<f32>],
    ) -> impl Iterator<Item = Self> {
        let Needed { now, most, .. } = needed;
        // Only what is seen of it can have something beside it.
        let within = |at: Point<f32>| {
            point(at.x.clamp(area.left(), area.right()), at.y.clamp(area.top(), area.bottom()))
        };
        let (from, to) = (within(marked.origin), within(marked.bottom_right()));
        let across = |x: f32| x.min(area.right() - now.width).max(area.left()) - marked.left();
        let down = |y: f32| y.min(area.bottom() - most.height).max(area.top()) - marked.top();
        let mut places = Vec::with_capacity(8 + in_the_way.len() * 8);
        // While they are written their width changes, and where they begin has to stay.
        let is_written = now.width != most.width;
        let least = if is_written { most.width } else { 0.0 };
        let mut add = |side, along| {
            let least = if side == Side::Left { least } else { 0.0 };
            places.push(Self { side, along, least });
        };
        for side in [Side::Below, Side::Above] {
            add(side, across(from.x));
            // Once done, fewer words would have to reach from there to the mark.
            if !is_written {
                add(side, across(to.x - now.width));
            }
        }
        for side in [Side::Right, Side::Left] {
            add(side, down(from.y));
            add(side, down(to.y - now.height));
        }
        for other in in_the_way {
            for side in [Side::Below, Side::Above] {
                add(side, other.right() - marked.left());
                add(side, other.left() - now.width - marked.left());
            }
            for side in [Side::Right, Side::Left] {
                add(side, other.bottom() - marked.top());
                add(side, other.top() - now.height - marked.top());
            }
        }
        // It has to be beside the mark, and not only on that side of it.
        let is_beside = move |place: &Self| {
            let (own, long) = match place.side {
                Side::Below | Side::Above => (now.width, marked.size.width),
                Side::Right | Side::Left => (now.height, marked.size.height),
            };
            place.along >= HOLD - own && place.along <= (long - HOLD).max(0.0)
        };
        let firsts = if is_written { 6 } else { 8 };
        places.into_iter().enumerate().filter_map(move |(at, place)| {
            // Above and below they only move along if they get too wide. Most never do.
            let wide = if matches!(place.side, Side::Below | Side::Above) { now.width } else { most.width };
            let has_room = holds(&area, &place.of(marked, size(wide, most.height)));
            (has_room && (at < firsts || is_beside(&place))).then_some(place)
        })
    }

    /// The best one if nothing else has to be heeded.
    pub fn beside(marked: Bounds<f32>, needed: Needed, area: Bounds<f32>) -> Option<Self> {
        Self::all(marked, needed, area, &[]).next()
    }

    /// As near as it can be to where it is, for more words than fitted there.
    fn nudged(self, marked: Bounds<f32>, now: Size<f32>, area: Bounds<f32>) -> Option<Self> {
        let all = self.of(marked, now);
        let by = match self.side {
            Side::Below | Side::Above => (area.right() - all.right()).min(0.0),
            Side::Right | Side::Left => (area.bottom() - all.bottom()).min(0.0),
        };
        let from = match self.side {
            Side::Below | Side::Above => all.left() - marked.left(),
            Side::Right | Side::Left => all.top() - marked.top(),
        };
        let nudged = if by < 0.0 { Self { along: from + by, ..self } } else { self };
        holds(&area, &nudged.of(marked, now)).then_some(nudged)
    }
}

/// Gives each mark the place for its words, from those they had. The one that is written comes first
/// and is always where it can be seen.
pub fn arrange(
    shapes: &[Shape],
    needed: &[Needed],
    old: &[Option<Place>],
    written: Option<usize>,
    areas: Areas,
) -> Vec<Option<Place>> {
    let marked: Vec<_> = shapes.iter().map(Shape::keep_clear).collect();
    let others = |mark: usize| (0..shapes.len()).filter(move |other| *other != mark);
    let mut places = vec![None; shapes.len()];
    let mut taken: Vec<Bounds<f32>> = Vec::new();

    if let Some(mark) = written {
        let (marked_here, needs) = (marked[mark], needed[mark]);
        let is_seen = marked_here.intersects(&areas.seen);
        let kept = old[mark].and_then(|place| match is_seen {
            true => place.nudged(marked_here, needs.now, areas.seen),
            // It went out of sight, and its words with it.
            false => Some(place),
        });
        let place = kept.or_else(|| {
            let words: Vec<_> =
                others(mark).filter_map(|at| Some(old[at]?.of(marked[at], needed[at].now))).collect();
            let hides = |place: &Place| {
                let here = place.of(marked_here, needs.now);
                let on_mark = others(mark).any(|at| shapes[at].is_below(&here));
                let in_mark = others(mark).any(|at| marked[at].intersects(&here));
                let on_words = words.iter().any(|words| words.intersects(&here));
                usize::from(on_mark) * 4 + usize::from(in_mark) * 2 + usize::from(on_words)
            };
            Place::all(marked_here, needs, areas.seen, &[]).min_by_key(hides)
        });
        taken.extend(place.map(|place| place.of(marked_here, needs.now)));
        places[mark] = place;
    }

    let mut order: Vec<_> = (0..shapes.len()).filter(|mark| Some(*mark) != written).collect();
    order.sort_by_key(|mark| needed[*mark].is_empty);
    let is_on_mark = |mark: usize, here: &Bounds<f32>| others(mark).any(|at| shapes[at].is_below(here));
    for &mark in &order {
        let Some(place) = old[mark] else { continue };
        let here = place.of(marked[mark], needed[mark].now);
        let is_free = holds(&areas.whole, &here)
            && !taken.iter().any(|words| words.intersects(&here))
            && !is_on_mark(mark, &here);
        if is_free {
            places[mark] = Some(place);
            taken.push(here);
        }
    }
    for &mark in &order {
        if places[mark].is_some() {
            continue;
        }
        let hides = |place: &Place| {
            let here = place.of(marked[mark], needed[mark].now);
            let around = here.dilate(BETWEEN);
            let is_free = !taken.iter().any(|words| words.intersects(&around)) && !is_on_mark(mark, &here);
            // Within a large mark it may be, if there is nothing better.
            is_free.then(|| others(mark).any(|at| marked[at].intersects(&here)))
        };
        // A little farther than it has to be, as they are no whole numbers.
        let words = taken.iter().map(|words| words.dilate(BETWEEN + 0.1));
        let in_the_way: Vec<_> = words.chain(others(mark).map(|at| marked[at].dilate(0.1))).collect();
        let free = Place::all(marked[mark], needed[mark], areas.whole, &in_the_way);
        let best = free.filter_map(|place| Some((hides(&place)?, place))).min_by_key(|(hides, _)| *hides);
        places[mark] = best.map(|(_, place)| place);
        taken.extend(places[mark].map(|place| place.of(marked[mark], needed[mark].now)));
    }
    places
}

#[cfg(test)]
mod tests {
    use super::super::View;
    use super::super::notes::Mark;
    use super::*;

    const AREA: (Point<f32>, Point<f32>) = (point(12.0, 56.0), point(1380.0, 888.0));
    const MOST: Size<f32> = size(300.0, 88.0);

    fn areas() -> Areas {
        let all = Bounds::from_corners(AREA.0, AREA.1);
        Areas { seen: all, whole: all }
    }

    fn words(wide: f32) -> Needed {
        Needed { now: size(wide, 31.0), most: size(wide, 31.0), is_empty: false }
    }

    fn field() -> Needed {
        Needed { now: size(200.0, 31.0), most: MOST, is_empty: false }
    }

    fn shapes(lines: &[Vec<Point<f32>>], scale: f32) -> Vec<Shape> {
        let view = View { scale, at: point(0.0, 0.0) };
        let picture = Bounds::new(point(0.0, 0.0), size(1400.0 * scale, 900.0 * scale));
        let mark = |line: &Vec<Point<f32>>| Mark { line: line.clone(), note: String::new(), number: None, on: None, is_box: false };
        lines.iter().map(|line| Shape::new(&mark(line), view, picture, 1.0)).collect()
    }

    /// The words are on no mark and not on each other.
    #[track_caller]
    fn assert_apart(shapes: &[Shape], needed: &[Needed], places: &[Option<Place>]) -> usize {
        let here = |mark: usize| places[mark].map(|p| p.of(shapes[mark].keep_clear(), needed[mark].now));
        let all: Vec<_> = (0..shapes.len()).filter_map(here).collect();
        for (at, words) in all.iter().enumerate() {
            assert!(all[..at].iter().all(|other| !other.intersects(words)), "{all:?}");
            assert!(shapes.iter().all(|shape| !shape.is_below(words)), "{words:?}");
        }
        all.len()
    }

    #[test]
    fn the_field_is_beside_what_was_marked_wherever_that_is() {
        let area = areas().seen;
        let mut sides = [0; 4];
        for (wide, high) in [(40.0, 60.0), (500.0, 300.0), (300.0, 780.0), (1300.0, 500.0), (1000.0, 640.0)] {
            for step in 0..400 {
                let at = point((step % 20) as f32 * 80.0 - 100.0, (step / 20) as f32 * 55.0 - 100.0);
                let marked = Bounds::new(at, size(wide, high));
                let seen = marked.intersect(&area);
                if seen.size.width < HOLD || seen.size.height < HOLD {
                    continue;
                }
                let Some(place) = Place::beside(marked, field(), area) else {
                    assert!(seen.size.width > 1368.0 - 2.0 * 308.0 && seen.size.height > 832.0 - 2.0 * 96.0, "{marked:?}");
                    continue;
                };
                // As it is first, and as large as it gets.
                let first = place.of(marked, field().now);
                let last = place.nudged(marked, MOST, area).expect("room for more").of(marked, MOST);
                assert!(holds(&area, &last), "{last:?}");
                for field in [first, last] {
                    assert!(!field.intersects(&marked), "{field:?} on {marked:?}");
                }
                assert!(first.left() == last.left() || (last.right() - area.right()).abs() < 0.1);
                assert!(first.top() == last.top() || first.bottom() == last.bottom());
                sides[place.side as usize] += 1;
            }
        }
        assert!(sides.iter().all(|times| *times > 0), "{sides:?}");
    }

    #[test]
    fn words_stay_while_there_is_room_and_go_where_there_is_none() {
        let lines: Vec<_> = (0..40)
            .map(|at| vec![point(60.0 + (at % 8) as f32 * 160.0, 130.0 + (at / 8) as f32 * 150.0)])
            .collect();
        let needed = vec![words(120.0); 40];
        let none = vec![None; 40];
        let (near, far) = (shapes(&lines, 1.0), shapes(&lines, 0.7));
        let areas = |scale: f32| {
            let whole = Bounds::new(point(0.0, 0.0), size(1400.0 * scale, 900.0 * scale));
            Areas { seen: whole, whole }
        };
        let first = arrange(&near, &needed, &none, None, areas(1.0));
        assert_eq!(assert_apart(&near, &needed, &first), 40);
        // Another mark changes nothing for those that aren't where it is.
        let more = [lines.as_slice(), &[vec![point(700.0, 860.0)]]].concat();
        let old = [first.as_slice(), &[None]].concat();
        let after = arrange(&shapes(&more, 1.0), &vec![words(120.0); 41], &old, Some(40), areas(1.0));
        assert_eq!(after[..40], first);

        let small = arrange(&far, &needed, &first, None, areas(0.7));
        let left = assert_apart(&far, &needed, &small);
        assert!((8..40).contains(&left), "{left}");
        // It rests: the same once more, and a little closer or farther.
        for scale in [0.7, 0.702, 0.7, 0.704, 0.7] {
            assert_eq!(arrange(&shapes(&lines, scale), &needed, &small, None, areas(scale)), small);
        }
        let again = arrange(&near, &needed, &small, None, areas(1.0));
        assert_eq!(assert_apart(&near, &needed, &again), 40);
    }

    /// Looks everywhere around a mark for room, step by step.
    fn has_room(shapes: &[Shape], needed: &[Needed], places: &[Option<Place>], mark: usize, area: &Bounds<f32>) -> bool {
        let marked: Vec<_> = shapes.iter().map(Shape::keep_clear).collect();
        let (own, now) = (marked[mark], needed[mark].now);
        let words: Vec<_> = (0..shapes.len())
            .filter_map(|at| Some(places[at]?.of(marked[at], needed[at].now).dilate(BETWEEN + 1.0)))
            .collect();
        let others: Vec<_> = (0..shapes.len()).filter(|at| *at != mark).map(|at| marked[at].dilate(1.0)).collect();
        let is_free = |at: Point<f32>| {
            let here = Bounds::new(at, now);
            holds(area, &here) && !words.iter().chain(&others).any(|other| other.intersects(&here))
        };
        let steps = |from: f32, to: f32| (from.ceil() as i32..=to.floor() as i32).map(|at| at as f32);
        let mut xs = steps(own.left() + HOLD - now.width, own.right() - HOLD);
        let mut ys = steps(own.top() + HOLD - now.height, own.bottom() - HOLD);
        xs.any(|x| is_free(point(x, own.bottom() + GAP)) || is_free(point(x, own.top() - GAP - now.height)))
            || ys.any(|y| is_free(point(own.right() + GAP, y)) || is_free(point(own.left() - GAP - now.width, y)))
    }

    #[test]
    fn words_are_shown_wherever_there_is_room() {
        // Always the same ones, all over the place.
        let mut seed = 7_u32;
        let mut next = |most: f32| {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 8) as f32 / (1 << 24) as f32 * most
        };
        let (mut shown, mut hidden) = (0, 0);
        for round in 0..60 {
            let count = 8 + round % 24;
            let lines: Vec<_> = (0..count)
                .map(|_| {
                    let at = point(500.0 + next(420.0), 300.0 + next(300.0));
                    if next(1.0) < 0.3 { vec![at, at + point(next(90.0), next(60.0))] } else { vec![at] }
                })
                .collect();
            let needed: Vec<_> = (0..count).map(|_| words(70.0 + next(150.0))).collect();
            let shapes = shapes(&lines, 1.0);
            let places = arrange(&shapes, &needed, &vec![None; count], None, areas());
            assert_apart(&shapes, &needed, &places);
            for mark in 0..count {
                let Some(_) = places[mark] else {
                    hidden += 1;
                    assert!(!has_room(&shapes, &needed, &places, mark, &areas().whole), "{mark} in round {round}");
                    continue;
                };
                shown += 1;
            }
        }
        assert!(shown > 200 && hidden > 100, "{shown} and {hidden}");
    }

    #[test]
    fn what_is_written_has_the_right_of_way() {
        // The second is right where the words of the first are.
        let lines = [vec![point(300.0, 300.0)], vec![point(700.0, 300.0)]];
        let shapes = shapes(&lines, 1.0);
        let needed = [words(120.0), words(120.0)];
        let places = arrange(&shapes, &needed, &[None, None], None, areas());
        let wide = Needed { now: size(300.0, 88.0), most: MOST, is_empty: false };
        let old = [places[0], places[0].map(|place| Place { along: -290.0, ..place })];
        let now = arrange(&shapes, &[words(200.0), wide], &old, Some(1), areas());
        assert_eq!(now[1], old[1]);
        assert_apart(&shapes, &[words(200.0), wide], &now);

        // There is no room around all of it, and none for what is inside of a narrow mark.
        let all = self::shapes(&[vec![point(20.0, 60.0), point(1370.0, 880.0)]], 1.0);
        assert_eq!(arrange(&all, &[field()], &[None], Some(0), areas()), [None]);
    }

    #[test]
    fn a_few_words_take_no_more_room_than_they_need_once_they_are_done() {
        let lines: Vec<_> = (0..6).map(|at| vec![point(666.0 + at as f32 * 68.0, 340.0)]).collect();
        let (mut needed, mut places) = (Vec::new(), Vec::new());
        // One after the other, and each asks for its words first.
        for mark in 0..lines.len() {
            let shapes = shapes(&lines[..=mark], 1.0);
            places.push(None);
            needed.push(Needed { now: size(143.0, 31.0), most: MOST, is_empty: true });
            places = arrange(&shapes, &needed, &places, Some(mark), areas());
            needed[mark] = words(89.0);
            places = arrange(&shapes, &needed, &places, None, areas());
        }
        let shapes = shapes(&lines, 1.0);
        assert_eq!(assert_apart(&shapes, &needed, &places), 6);
        for (shape, place) in shapes.iter().zip(&places) {
            assert_eq!(place.unwrap().of(shape.keep_clear(), needed[0].now).size.width, 89.0);
        }
    }

    #[test]
    fn what_was_written_at_the_edge_stays_and_still_reaches_its_mark() {
        let shape = shapes(&[vec![point(1340.0, 300.0)]], 1.0);
        let place = arrange(&shape, &[field()], &[None], Some(0), areas());
        let marked = shape[0].keep_clear();
        let written = place[0].unwrap().of(marked, field().now);
        let done = arrange(&shape, &[words(70.0)], &place, None, areas());
        let words = done[0].unwrap().of(marked, size(70.0, 31.0));
        assert_eq!(words.origin, written.origin);
        assert!(words.right() > marked.left(), "{words:?} {marked:?}");
    }
}
