//! Purely visual, visible-idle-time behaviour; never interacts with the PC.
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Antic {
    Jump,
    Graze,
    Yawn,
    Bump,
    Smoke,
    Wallow,
    Gallop,
    Swim,
    Splash,
    Shake,
    SmokeFire,
    Poop,
}

impl Antic {
    pub const SPARK: f32 = 0.6;
    pub const ROLL_START: f32 = Self::SPARK + 5.4;
    pub const ROLL_TIME: f32 = 1.2;

    pub fn duration(self) -> f32 {
        match self {
            Self::Jump => 0.9,
            Self::Graze => 4.0,
            Self::Yawn => 2.8,
            Self::Bump => 1.0,
            Self::Smoke => 6.0,
            Self::Wallow => 4.5,
            Self::Gallop => 3.6,
            Self::Swim => 9.,
            Self::Splash => 2.5,
            Self::Shake => 1.6,
            Self::SmokeFire => Self::ROLL_START + Self::ROLL_TIME + 0.5,
            Self::Poop => 1.8,
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct Playing {
    pub kind: Antic,
    pub elapsed: f32,
}

impl Playing {
    pub fn progress(self) -> f32 {
        (self.elapsed / self.kind.duration()).clamp(0.0, 1.0)
    }
}

pub struct Antics {
    rng: u64,
    until_next: f32,
    pub playing: Option<Playing>,
}

impl Default for Antics {
    fn default() -> Self {
        // Non-cryptographic animation variety only; never stored or transmitted.
        let seed = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_or(1, |time| time.as_nanos() as u64);
        Self {
            rng: seed | 1,
            until_next: 8.0,
            playing: None,
        }
    }
}

impl Antics {
    fn next(&mut self) -> u64 {
        self.rng ^= self.rng << 13;
        self.rng ^= self.rng >> 7;
        self.rng ^= self.rng << 17;
        self.rng
    }

    fn choose(roll: u32) -> Option<Antic> {
        // One decision per 7–16 visible idle seconds, not per frame.
        match roll % 10_000 {
            0..4500 => Some(Antic::Smoke),
            4500..5500 => Some(Antic::Jump),
            5500..6500 => Some(Antic::Graze),
            6500..7000 => Some(Antic::Yawn),
            7000..7700 => Some(Antic::Wallow),
            7700..8400 => Some(Antic::Gallop),
            8400..9200 => Some(Antic::Swim),
            9200..9550 => Some(Antic::Splash),
            9550..9950 => Some(Antic::Shake),
            _ => Some(Antic::Poop),
        }
    }

    // One chance when a headwind arrives, independent of the frame rate.
    pub fn ember(&mut self, headwind: bool, onset: bool) {
        let Some(active) = self.playing else { return };
        if active.kind == Antic::SmokeFire && active.elapsed < Antic::SPARK && !headwind {
            self.cancel();
        } else if active.kind == Antic::Smoke
            && active.elapsed >= 0.5
            && headwind
            && onset
            && self.next().is_multiple_of(4)
        {
            self.playing = Some(Playing {
                kind: Antic::SmokeFire,
                elapsed: 0.,
            });
        }
    }

    pub fn moving(&self) -> bool {
        self.playing.is_none_or(|active| active.kind == Antic::Jump)
    }

    pub fn cancel(&mut self) {
        self.playing = None;
        self.until_next = self.until_next.max(3.0);
    }

    pub fn advance(&mut self, elapsed: f32, idle: bool, hit_edge: bool) {
        if !idle {
            self.cancel();
            return;
        }
        let elapsed = elapsed.clamp(0.0, 0.2);
        if let Some(mut active) = self.playing {
            active.elapsed += elapsed;
            if active.elapsed < active.kind.duration() {
                self.playing = Some(active);
            } else {
                self.playing = None;
                self.until_next = 7.0 + (self.next() % 9000) as f32 / 1000.0;
            }
            return;
        }
        if hit_edge && self.next().is_multiple_of(3) {
            self.playing = Some(Playing {
                kind: Antic::Bump,
                elapsed: 0.0,
            });
            return;
        }
        self.until_next -= elapsed;
        if self.until_next <= 0.0 {
            self.playing = Self::choose((self.next() % 10_000) as u32)
                .map(|kind| Playing { kind, elapsed: 0.0 });
            self.until_next = 7.0 + (self.next() % 9000) as f32 / 1000.0;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn idle_choices_keep_their_relative_rarity_and_never_ignite_directly() {
        let count = |kind| {
            (0..10_000)
                .filter(|roll| Antics::choose(*roll) == Some(kind))
                .count()
        };
        assert_eq!(count(Antic::Smoke), 4500);
        for kind in [
            Antic::Jump,
            Antic::Graze,
            Antic::Yawn,
            Antic::Wallow,
            Antic::Gallop,
            Antic::Swim,
            Antic::Shake,
            Antic::Splash,
        ] {
            assert!(count(kind) > 0);
        }
        assert_eq!(count(Antic::SmokeFire), 0);
        assert_eq!(count(Antic::Poop), 50);
    }

    #[test]
    fn spark_requires_a_lucky_headwind_during_smoking() {
        let mut caught = 0;
        for seed in 1..=100 {
            let mut antics = Antics {
                rng: seed,
                until_next: 1.,
                playing: Some(Playing {
                    kind: Antic::Smoke,
                    elapsed: 1.,
                }),
            };
            antics.ember(false, true);
            antics.ember(true, false);
            assert_eq!(antics.rng, seed);
            antics.ember(true, true);
            let after = antics.rng;
            antics.ember(true, false);
            assert_eq!(antics.rng, after);
            if antics.playing.unwrap().kind == Antic::SmokeFire {
                caught += 1;
                antics.ember(false, false);
                assert!(antics.playing.is_none());
            }
        }
        assert_eq!(caught, 25);
    }

    #[test]
    fn every_antic_runs_while_idle_and_yields_to_app_actions() {
        for kind in [
            Antic::Jump,
            Antic::Graze,
            Antic::Yawn,
            Antic::Bump,
            Antic::Smoke,
            Antic::Wallow,
            Antic::Gallop,
            Antic::Swim,
            Antic::Splash,
            Antic::Shake,
            Antic::SmokeFire,
            Antic::Poop,
        ] {
            let mut antics = Antics {
                rng: 1,
                until_next: 1.0,
                playing: Some(Playing { kind, elapsed: 0.5 }),
            };
            antics.advance(0.1, true, false);
            assert_eq!(antics.playing.unwrap().kind, kind);
            antics.advance(0.1, false, false);
            assert!(antics.playing.is_none());
        }
    }

    #[test]
    fn wallow_and_smoke_fire_finish_without_looping_or_replaying_hidden_time() {
        let mut antics = Antics {
            rng: 1,
            until_next: 8.0,
            playing: Some(Playing {
                kind: Antic::Wallow,
                elapsed: Antic::Wallow.duration() - 0.01,
            }),
        };
        antics.advance(0.1, true, false);
        assert!(antics.playing.is_none());
        antics.playing = Some(Playing {
            kind: Antic::SmokeFire,
            elapsed: Antic::SmokeFire.duration() - 0.01,
        });
        antics.advance(0.1, true, false);
        assert!(antics.playing.is_none());
        antics.advance(3600.0, true, false);
        assert!(antics.playing.is_none());
        assert!(antics.until_next >= 6.8);
    }

    #[test]
    fn wall_bumps_are_optional_and_the_clock_is_seeded_per_instance() {
        let mut bumps = 0;
        for seed in 1..100 {
            let mut antics = Antics {
                rng: seed,
                until_next: 8.0,
                playing: None,
            };
            antics.advance(0.1, true, true);
            if antics
                .playing
                .is_some_and(|active| active.kind == Antic::Bump)
            {
                bumps += 1;
            }
        }
        assert!(bumps > 10 && bumps < 80);
        assert!(Antics::default().rng != 0);
    }
}
