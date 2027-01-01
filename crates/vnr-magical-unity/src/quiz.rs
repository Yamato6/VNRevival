//! How the game draws questions and shuffles their answers, as `M-UNITY.sdll`
//! does it (FORMATS.md, "The quiz in play").
//!
//! The module links the C runtime's `rand` (the MSVC linear congruential
//! generator) and seeds it once with `GetTickCount`. Every draw takes the
//! same calls in the same order as the original: `Stage_NewGame`
//! (`0x100047d0`) one call for the first question, `Quiz_Ask`
//! (`0x10003c80`) one call for the next question and ten for the shuffle.

/// The C runtime's `rand`: `state = state · 214013 + 2531011`, returning bits
/// 16…30 of the new state.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct MsvcRand(u32);

impl MsvcRand {
    /// `srand(seed)`.
    pub fn new(seed: u32) -> Self {
        Self(seed)
    }

    /// The generator's state, to save and restore it.
    pub fn state(&self) -> u32 {
        self.0
    }

    /// `rand()`: 0 … 32767.
    pub fn rand(&mut self) -> u32 {
        self.0 = self.0.wrapping_mul(214_013).wrapping_add(2_531_011);
        (self.0 >> 16) & 0x7fff
    }
}

/// A question as asked: which one, and which answer each plate shows.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Asked {
    /// The question, `QUIZ%04d`.
    pub question: usize,
    /// Plate `i` shows `ANSER<order[i]>`; the plate showing `ANSER0` is right.
    pub order: [u8; 4],
}

impl Asked {
    /// Whether a pick of plate `plate` (0 … 3) is right.
    pub fn is_right(&self, plate: usize) -> bool {
        self.order.get(plate) == Some(&0)
    }

    /// The plate that shows the right answer.
    pub fn right_plate(&self) -> usize {
        self.order.iter().position(|&a| a == 0).unwrap_or(0)
    }
}

/// The drawn-question flags and the next question.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Draw {
    /// One flag per question: asked since the last new game or continue.
    asked: Vec<bool>,
    /// The question the next [`Draw::ask`] shows.
    current: usize,
    /// Whether the "every question asked" warning was given.
    warned: bool,
}

impl Draw {
    /// A draw over `count` questions (at least one).
    pub fn new(count: usize) -> Self {
        assert!(count > 0, "a quiz needs at least one question");
        Self {
            asked: vec![false; count],
            current: 0,
            warned: false,
        }
    }

    /// Number of questions.
    pub fn count(&self) -> usize {
        self.asked.len()
    }

    /// The question the next [`Draw::ask`] shows.
    pub fn current(&self) -> usize {
        self.current
    }

    /// The flags of the questions asked so far.
    pub fn asked(&self) -> &[bool] {
        &self.asked
    }

    /// Puts back a saved draw; `false` if it does not fit this quiz.
    pub fn restore(&mut self, asked: Vec<bool>, current: usize) -> bool {
        if asked.len() != self.asked.len() || current >= asked.len() {
            return false;
        }
        self.asked = asked;
        self.current = current;
        true
    }

    /// `Stage_NewGame`: clears the flags and starts at `rand() % MAX`.
    pub fn new_game(&mut self, rand: &mut MsvcRand) {
        self.asked.fill(false);
        self.current = rand.rand() as usize % self.count();
    }

    /// `Quiz_Ask`: flags the current question, moves `rand() % MAX + 1`
    /// steps forward over unflagged questions (wrapping), then shuffles the
    /// answers with five swaps.
    pub fn ask(&mut self, rand: &mut MsvcRand) -> Asked {
        let count = self.count();
        let question = self.current;
        self.asked[question] = true;
        if self.asked.iter().all(|&a| a) {
            // The original steps forever here; with 499 questions and at most
            // about a hundred asked between two clears, it never gets here.
            if !self.warned {
                eprintln!("マジカル★ユニティー: every question was asked; asking them again");
                self.warned = true;
            }
            self.asked.fill(false);
            self.asked[question] = true;
            if count == 1 {
                self.asked[question] = false;
            }
        }
        let mut steps = rand.rand() as usize % count + 1;
        while steps != 0 {
            self.current = (self.current + 1) % count;
            if !self.asked[self.current] {
                steps -= 1;
            }
        }
        let mut order = [0u8, 1, 2, 3];
        for _ in 0..5 {
            let a = (rand.rand() >> 8) as usize & 3;
            let b = (rand.rand() >> 8) as usize & 3;
            order.swap(a, b);
        }
        Asked { question, order }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rand_is_the_msvc_generator() {
        // srand(1) is the C runtime's default: 41, 18467, 6334, 26500, 19169.
        let mut r = MsvcRand::new(1);
        let first: Vec<u32> = (0..5).map(|_| r.rand()).collect();
        assert_eq!(first, [41, 18467, 6334, 26500, 19169]);
        let mut r = MsvcRand::new(0);
        assert_eq!(r.rand(), 38);
        assert_eq!(r.rand(), 7719);
        assert!((0..10_000).all(|_| r.rand() <= 0x7fff));
    }

    #[test]
    fn new_game_starts_at_rand_mod_max_and_clears_the_flags() {
        let mut draw = Draw::new(499);
        let mut r = MsvcRand::new(1);
        draw.ask(&mut r);
        draw.new_game(&mut r);
        assert!(draw.asked().iter().all(|&a| !a));
        let mut expected = MsvcRand::new(1);
        for _ in 0..11 {
            expected.rand();
        }
        assert_eq!(draw.current(), expected.rand() as usize % 499);
    }

    #[test]
    fn asking_takes_eleven_calls_draw_first_then_five_swaps() {
        let mut draw = Draw::new(10);
        let mut r = MsvcRand::new(7);
        draw.new_game(&mut r);
        let start = draw.current();
        let before = r;
        let asked = draw.ask(&mut r);
        assert_eq!(asked.question, start);

        // The same by hand.
        let mut h = before;
        let steps = h.rand() as usize % 10 + 1;
        let mut flags = [false; 10];
        flags[start] = true;
        let mut cur = start;
        let mut left = steps;
        while left != 0 {
            cur = (cur + 1) % 10;
            if !flags[cur] {
                left -= 1;
            }
        }
        let mut order = [0u8, 1, 2, 3];
        for _ in 0..5 {
            let a = (h.rand() >> 8) as usize & 3;
            let b = (h.rand() >> 8) as usize & 3;
            order.swap(a, b);
        }
        assert_eq!(draw.current(), cur);
        assert_eq!(asked.order, order);
        assert_eq!(r, h);
        let mut sorted = asked.order;
        sorted.sort();
        assert_eq!(sorted, [0, 1, 2, 3]);
        assert!(asked.is_right(asked.right_plate()));
        assert_eq!((0..4).filter(|&p| asked.is_right(p)).count(), 1);
    }

    #[test]
    fn no_question_repeats_until_the_flags_are_cleared() {
        for seed in [0, 1, 0x1234_5678, u32::MAX] {
            let mut draw = Draw::new(37);
            let mut r = MsvcRand::new(seed);
            draw.new_game(&mut r);
            let mut seen = [false; 37];
            for _ in 0..37 {
                let q = draw.ask(&mut r).question;
                assert!(!seen[q], "question {q} asked twice (seed {seed})");
                seen[q] = true;
            }
            assert!(seen.iter().all(|&s| s));
        }
    }

    #[test]
    fn the_draw_wraps_around() {
        let mut draw = Draw::new(5);
        assert!(draw.restore(vec![false, true, true, true, false], 4));
        // From 4, one or more steps over unflagged questions: 0, then 4
        // is flagged by the ask itself, so every step lands on 0.
        let asked = draw.ask(&mut MsvcRand::new(3)).question;
        assert_eq!(asked, 4);
        assert_eq!(draw.current(), 0);
    }

    #[test]
    fn asking_every_question_starts_again() {
        let mut draw = Draw::new(3);
        let mut r = MsvcRand::new(5);
        draw.new_game(&mut r);
        for _ in 0..10 {
            draw.ask(&mut r);
        }
        let mut one = Draw::new(1);
        assert_eq!(one.ask(&mut r).question, 0);
        assert_eq!(one.ask(&mut r).question, 0);
    }
}
