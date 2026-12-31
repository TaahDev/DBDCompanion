//! Killer randomizer: a row of killer cards that spins and stops on a random killer.
//!
//! The winner is drawn first (every enabled killer has the same chance), then a **reel** is built around
//! it: the cards that are on display right now, a run of random cards, the winner and the two cards
//! next to it. Reel, start moment and duration are all a renderer needs, so the OBS page and the
//! on-screen overlay show the same spin, and a page that connects later joins in at the right place.
//!
//! Nothing is persisted: after a restart the overlay shows the first cards of the catalog again.

use std::hash::{BuildHasher, Hasher, RandomState};
use std::time::Instant;

use crate::duel::Clock;
use crate::killers::{KILLERS, Killer};

/// Cards that are visible at once; the arrow points at the middle one.
pub const VISIBLE_CARDS: usize = 5;
/// Cards on each side of the middle one.
const SIDE_CARDS: usize = VISIBLE_CARDS / 2;
/// Cards that pass the arrow during one spin.
const SPIN_CARDS: usize = 40;
/// Length of a spin.
pub const SPIN_MS: u64 = 6_000;

/// Small random number generator (SplitMix64), good enough for picking cards.
#[derive(Clone, Debug)]
pub struct Rng(u64);

impl Rng {
    pub fn seeded(seed: u64) -> Self {
        Self(seed)
    }

    /// Seeded with the random keys the standard library gets from the operating system.
    pub fn from_entropy() -> Self {
        Self(RandomState::new().build_hasher().finish())
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        z ^ (z >> 31)
    }

    /// `0..n` (`n` > 0). The bias of the modulo is far below anything noticeable for a small `n`.
    fn below(&mut self, n: usize) -> usize {
        (self.next() % n as u64) as usize
    }
}

/// The reel and the moment it started to spin.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RandomizerModel {
    reel: Vec<&'static Killer>,
    /// `None` until the first spin.
    started: Option<Clock>,
}

/// Immutable copy for the renderers.
pub type RandomizerSnapshot = RandomizerModel;

impl Default for RandomizerModel {
    fn default() -> Self {
        Self::new()
    }
}

impl RandomizerModel {
    /// Before the first spin the reel is the whole catalog (so a page can load every portrait).
    pub fn new() -> Self {
        Self { reel: KILLERS.iter().collect(), started: None }
    }

    /// Spins to a random killer of `pool`; only killers of the pool pass by. `false` while a spin is
    /// still running or if the pool is empty.
    pub fn spin(&mut self, now: Clock, pool: &[&'static Killer], rng: &mut Rng) -> bool {
        if pool.is_empty() || self.is_spinning(now.at) {
            return false;
        }
        let winner = pool[rng.below(pool.len())];
        let rest = self.target();
        let mut reel = self.reel[rest - SIDE_CARDS..=rest + SIDE_CARDS].to_vec();
        let target = SIDE_CARDS + SPIN_CARDS;
        for i in reel.len()..=target + SIDE_CARDS {
            if i == target {
                reel.push(winner);
                continue;
            }
            // The same killer is not on display twice at once. A pool that is too small for that
            // gets the largest distance between equal cards that is possible (0 = any card).
            let free = (0..VISIBLE_CARDS)
                .rev()
                .map(|distance| {
                    let near_winner = i.abs_diff(target) <= distance;
                    let taken = &reel[i - distance..];
                    let fits = |k: &&'static Killer| !taken.contains(k) && !(near_winner && *k == winner);
                    pool.iter().copied().filter(fits).collect::<Vec<_>>()
                })
                .find(|free| !free.is_empty())
                .unwrap_or_else(|| pool.to_vec());
            reel.push(free[rng.below(free.len())]);
        }
        self.reel = reel;
        self.started = Some(now);
        true
    }

    pub fn reel(&self) -> &[&'static Killer] {
        &self.reel
    }

    pub fn started(&self) -> Option<Clock> {
        self.started
    }

    /// Index of the card under the arrow when a spin starts.
    pub const fn start(&self) -> usize {
        SIDE_CARDS
    }

    /// Index of the card under the arrow once the reel stands still.
    pub fn target(&self) -> usize {
        if self.started.is_some() { self.reel.len() - 1 - SIDE_CARDS } else { SIDE_CARDS }
    }

    /// Milliseconds since the last spin started; `None` before the first one.
    pub fn elapsed_ms(&self, now: Instant) -> Option<u64> {
        self.started.map(|c| now.saturating_duration_since(c.at).as_millis() as u64)
    }

    pub fn is_spinning(&self, now: Instant) -> bool {
        self.elapsed_ms(now).is_some_and(|ms| ms < SPIN_MS)
    }

    /// The drawn killer, once the reel has stopped on it.
    pub fn result(&self, now: Instant) -> Option<&'static Killer> {
        (self.started.is_some() && !self.is_spinning(now)).then(|| self.reel[self.target()])
    }

    /// Reel position under the arrow, in cards: fast at first, then slowing down to a stop.
    /// `web/overlay-randomizer/randomizer.js` uses the same curve.
    pub fn position(&self, now: Instant) -> f64 {
        let t = self.elapsed_ms(now).map_or(1.0, |ms| (ms as f64 / SPIN_MS as f64).min(1.0));
        let (start, target) = (self.start() as f64, self.target() as f64);
        start + (target - start) * (1.0 - (1.0 - t).powi(3))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::Duration;

    fn all() -> Vec<&'static Killer> {
        KILLERS.iter().collect()
    }

    fn later(c: Clock, ms: u64) -> Clock {
        Clock { at: c.at + Duration::from_millis(ms), unix_ms: c.unix_ms + ms }
    }

    #[test]
    fn idle_reel_has_every_killer_and_no_result() {
        let m = RandomizerModel::new();
        let now = Instant::now();
        assert_eq!(m.reel().len(), KILLERS.len());
        assert_eq!((m.is_spinning(now), m.result(now)), (false, None));
        assert_eq!(m.position(now), 2.0);
    }

    #[test]
    fn a_spin_runs_ends_and_blocks_another_one_meanwhile() {
        let mut m = RandomizerModel::new();
        let mut rng = Rng::seeded(1);
        let t0 = Clock::now();
        assert!(m.spin(t0, &all(), &mut rng));
        assert_eq!(m.position(t0.at), m.start() as f64);
        assert!(!m.spin(later(t0, SPIN_MS - 1), &all(), &mut rng), "still spinning");
        assert_eq!(m.result(later(t0, SPIN_MS - 1).at), None, "the result is not known early");
        let end = later(t0, SPIN_MS);
        assert_eq!(m.position(end.at), m.target() as f64);
        assert_eq!(m.result(end.at), Some(m.reel()[m.target()]));
        assert!(m.spin(end, &all(), &mut rng));
    }

    #[test]
    fn the_reel_only_moves_forward() {
        let mut m = RandomizerModel::new();
        let t0 = Clock::now();
        m.spin(t0, &all(), &mut Rng::seeded(3));
        let mut last = m.position(t0.at);
        for ms in (50..=SPIN_MS + 100).step_by(50) {
            let p = m.position(later(t0, ms).at);
            assert!(p >= last);
            last = p;
        }
    }

    #[test]
    fn spins_continue_from_the_visible_cards_without_duplicates() {
        let mut m = RandomizerModel::new();
        let mut rng = Rng::seeded(7);
        let mut now = Clock::now();
        for _ in 0..300 {
            let rest = m.target();
            let shown = m.reel()[rest - 2..=rest + 2].to_vec();
            assert!(m.spin(now, &all(), &mut rng));
            assert_eq!(m.reel()[..VISIBLE_CARDS], shown[..], "no jump when the spin starts");
            for w in m.reel().windows(VISIBLE_CARDS) {
                for (i, k) in w.iter().enumerate() {
                    assert!(!w[i + 1..].contains(k), "{} is visible twice", k.name);
                }
            }
            now = later(now, SPIN_MS);
        }
    }

    #[test]
    fn every_killer_is_drawn_about_equally_often() {
        let mut m = RandomizerModel::new();
        let mut rng = Rng::seeded(42);
        let mut now = Clock::now();
        let mut counts = std::collections::HashMap::new();
        for _ in 0..KILLERS.len() * 200 {
            m.spin(now, &all(), &mut rng);
            now = later(now, SPIN_MS);
            *counts.entry(m.result(now.at).unwrap().slug).or_insert(0u32) += 1;
        }
        assert_eq!(counts.len(), KILLERS.len());
        assert!(counts.values().all(|n| (130..=270).contains(n)), "{counts:?}");
    }

    #[test]
    fn only_killers_of_the_pool_are_drawn_and_shown() {
        for size in 1..=8 {
            let pool: Vec<&'static Killer> = KILLERS.iter().rev().take(size).collect();
            let mut m = RandomizerModel::new();
            let mut rng = Rng::seeded(size as u64);
            let mut now = Clock::now();
            let mut drawn = std::collections::HashSet::new();
            for _ in 0..200 {
                assert!(m.spin(now, &pool, &mut rng));
                now = later(now, SPIN_MS);
                assert!(m.reel()[VISIBLE_CARDS..].iter().all(|k| pool.contains(k)));
                drawn.insert(m.result(now.at).unwrap().slug);
            }
            assert_eq!(drawn.len(), size, "every killer of the pool gets drawn");
        }
    }

    #[test]
    fn an_empty_pool_does_not_spin() {
        let mut m = RandomizerModel::new();
        assert!(!m.spin(Clock::now(), &[], &mut Rng::seeded(1)));
        assert_eq!(m, RandomizerModel::new());
    }

    #[test]
    fn entropy_differs_between_generators() {
        assert_ne!(Rng::from_entropy().next(), Rng::from_entropy().next());
    }
}
