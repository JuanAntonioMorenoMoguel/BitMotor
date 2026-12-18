use super::{Vec2, TAU};

/// Random numbers with PCG32: the same seed gives the same sequence on every platform and compiler,
/// which is what daily seeds, replays and lockstep need (and the same sequence as the C++ version).
///     let mut random = Random::new(daily_seed);
///     let damage = random.int(3, 6);            // 3, 4, 5 or 6
///     if random.chance(0.1) { drop_loot(); }
///     let target = random.pick(&enemies);
#[derive(Clone, Debug)]
pub struct Random {
    state: u64,
    increment: u64,
}

impl Default for Random {
    #[inline]
    fn default() -> Self {
        Self::new(0x853c49e6748fea9b)
    }
}

impl Random {
    #[inline]
    pub fn new(seed: u64) -> Self {
        let mut r = Self { state: 0, increment: 0 };
        r.seed(seed, 0xda3e39cb94b95bdb);
        r
    }
    /// Restarts the sequence. Different `stream` values give independent sequences for the same seed.
    #[inline]
    pub fn seed(&mut self, seed: u64, stream: u64) {
        self.state = 0;
        self.increment = (stream << 1) | 1;
        self.next_u32();
        self.state = self.state.wrapping_add(seed);
        self.next_u32();
    }
    /// Next raw 32-bit number.
    #[inline]
    pub fn next_u32(&mut self) -> u32 {
        let old = self.state;
        self.state = old.wrapping_mul(6364136223846793005).wrapping_add(self.increment);
        let shifted = (((old >> 18) ^ old) >> 27) as u32;
        let rotation = (old >> 59) as u32;
        shifted.rotate_right(rotation)
    }
    /// Uniform in [0, 1).
    #[inline]
    pub fn unit(&mut self) -> f32 {
        (self.next_u32() >> 8) as f32 * (1.0 / 16777216.0)
    }
    /// Uniform in [low, high).
    #[inline]
    pub fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.unit()
    }
    /// Uniform integer in [low, high], both included, without modulo bias.
    #[inline]
    pub fn int(&mut self, low: i32, high: i32) -> i32 {
        if high <= low {
            return low;
        }
        let range = (high as i64 - low as i64 + 1) as u32;
        if range == 0 {
            return (low as i64 + self.next_u32() as i64) as i32;
        }
        let threshold = range.wrapping_neg() % range;
        let mut value = self.next_u32();
        while value < threshold {
            value = self.next_u32();
        }
        (low as i64 + (value % range) as i64) as i32
    }
    /// true with probability `probability` (0..1).
    #[inline]
    pub fn chance(&mut self, probability: f32) -> bool {
        self.unit() < probability
    }
    /// Random direction of length 1.
    #[inline]
    pub fn direction(&mut self) -> Vec2 {
        Vec2::from_angle(self.range(0.0, TAU), 1.0)
    }
    /// Uniform point inside a circle of the given radius centred on 0.
    #[inline]
    pub fn in_circle(&mut self, radius: f32) -> Vec2 {
        self.direction() * (self.unit().sqrt() * radius)
    }
    /// A random index in 0..count (count > 0).
    #[inline]
    pub fn index(&mut self, count: usize) -> usize {
        self.int(0, count as i32 - 1) as usize
    }
    /// A random element. None if the slice is empty.
    #[inline]
    pub fn pick<'a, T>(&mut self, items: &'a [T]) -> Option<&'a T> {
        if items.is_empty() {
            None
        } else {
            Some(&items[self.index(items.len())])
        }
    }
    /// Shuffles in place (Fisher-Yates).
    #[inline]
    pub fn shuffle<T>(&mut self, items: &mut [T]) {
        for i in (2..=items.len()).rev() {
            let j = self.index(i);
            items.swap(i - 1, j);
        }
    }
}
