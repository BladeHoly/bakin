//! The seeded random numbers of the mixes, «Radio» and the «random» order of a smart
//! playlist: the same seed (the day plus a name) gives the same choice all day.
//!
//! Python seeds `random.Random` (Mersenne Twister) with that string; this is xoshiro256**
//! seeded from the SHA-1 of the same string. The choices are made the same way (weighted
//! picks, `sample`, Fisher–Yates `shuffle`), but with other numbers: on the day Bakin
//! switches from Python to Rust the day's mixes change once (RYP §4, accepted; docs/QA.md
//! › C212). Not replicating Mersenne Twister on purpose. The generator is written here, not
//! taken from `rand`, so a crate update can never reshuffle a day's mixes.

pub struct Rng {
    s: [u64; 4],
}

impl Rng {
    pub fn new(seed: &str) -> Rng {
        let digest = sha1_smol::Sha1::from(seed.as_bytes()).digest().bytes();
        let mut x = u64::from_le_bytes(digest[..8].try_into().unwrap_or_default())
            ^ u64::from_le_bytes(digest[8..16].try_into().unwrap_or_default()).rotate_left(17);
        let mut s = [0u64; 4];
        for w in s.iter_mut() {
            // splitmix64
            x = x.wrapping_add(0x9e37_79b9_7f4a_7c15);
            let mut z = x;
            z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
            z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
            *w = z ^ (z >> 31);
        }
        Rng { s }
    }

    pub fn next_u64(&mut self) -> u64 {
        let s = &mut self.s;
        let out = s[1].wrapping_mul(5).rotate_left(7).wrapping_mul(9);
        let t = s[1] << 17;
        s[2] ^= s[0];
        s[3] ^= s[1];
        s[1] ^= s[2];
        s[0] ^= s[3];
        s[2] ^= t;
        s[3] = s[3].rotate_left(45);
        out
    }

    /// `random()`: [0, 1) with 53 bits.
    pub fn random(&mut self) -> f64 {
        (self.next_u64() >> 11) as f64 * (1.0 / (1u64 << 53) as f64)
    }

    /// `uniform(a, b)`.
    pub fn uniform(&mut self, a: f64, b: f64) -> f64 {
        a + (b - a) * self.random()
    }

    /// `randbelow(n)`: 0..n without bias (n > 0).
    pub fn below(&mut self, n: usize) -> usize {
        let n = n as u64;
        let zone = u64::MAX - u64::MAX % n;
        loop {
            let x = self.next_u64();
            if x < zone {
                return (x % n) as usize;
            }
        }
    }

    /// `shuffle(v)`: Fisher–Yates from the end, as Python does.
    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            let j = self.below(i + 1);
            v.swap(i, j);
        }
    }

    /// `sample(pop, k)`: k different elements in the order picked (k ≤ len).
    pub fn sample<T: Clone>(&mut self, pop: &[T], k: usize) -> Vec<T> {
        let mut pool: Vec<T> = pop.to_vec();
        let n = pool.len();
        let k = k.min(n);
        let mut out = Vec::with_capacity(k);
        for i in 0..k {
            let j = self.below(n - i);
            out.push(pool[j].clone());
            pool.swap(j, n - i - 1);
        }
        out
    }
}

#[cfg(test)]
mod tests {
    use super::Rng;

    #[test]
    fn same_seed_same_numbers_and_fair_enough() {
        let (mut a, mut b) = (Rng::new("2027-01-15daily"), Rng::new("2027-01-15daily"));
        assert!((0..100).all(|_| a.next_u64() == b.next_u64()));
        assert_ne!(Rng::new("2027-01-15daily").next_u64(), Rng::new("2027-01-16daily").next_u64());
        let mut r = Rng::new("x");
        let mut counts = [0usize; 10];
        for _ in 0..100_000 {
            counts[r.below(10)] += 1;
        }
        assert!(counts.iter().all(|&c| (9_000..11_000).contains(&c)), "{counts:?}");
        let mut v: Vec<u32> = (0..50).collect();
        r.shuffle(&mut v);
        let mut sorted = v.clone();
        sorted.sort();
        assert_eq!(sorted, (0..50).collect::<Vec<_>>());
        let s = r.sample(&v, 20);
        assert_eq!(s.len(), 20);
        assert_eq!(s.iter().collect::<std::collections::HashSet<_>>().len(), 20);
        assert!((0..1000).map(|_| r.random()).all(|x| (0.0..1.0).contains(&x)));
    }
}
