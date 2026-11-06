use sha2::{Digest, Sha256};

/// v1 seed derivation: prefix, master LE u64, then each UTF-8 component's LE u64
/// byte length and bytes. The first eight SHA-256 bytes are an LE u64.
pub fn derive(master: u64, components: &[&str]) -> u64 {
    let mut hash = Sha256::new();
    hash.update(b"diff-dirs.fixture/v1\0");
    hash.update(master.to_le_bytes());
    for component in components {
        hash.update((component.len() as u64).to_le_bytes());
        hash.update(component.as_bytes());
    }
    u64::from_le_bytes(hash.finalize()[..8].try_into().unwrap())
}

#[derive(Clone, Debug)]
pub struct SplitMix64(pub u64);

impl SplitMix64 {
    pub fn next_u64(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let mut x = self.0;
        x = (x ^ (x >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        x = (x ^ (x >> 27)).wrapping_mul(0x94d049bb133111eb);
        x ^ (x >> 31)
    }

    /// Uniform [0, end), with rejection instead of modulo bias.
    pub fn below(&mut self, end: u64) -> u64 {
        assert!(end > 0);
        let threshold = end.wrapping_neg() % end;
        loop {
            let value = self.next_u64();
            if value >= threshold {
                return value % end;
            }
        }
    }

    pub fn shuffle<T>(&mut self, values: &mut [T]) {
        for i in (1..values.len()).rev() {
            values.swap(i, self.below(i as u64 + 1) as usize);
        }
    }
}

/// A dynamically weighted pool: O(log N) draw/update, O(N) retained integers.
pub(crate) struct WeightedPool {
    tree: Vec<u64>,
    weights: Vec<u64>,
}

impl WeightedPool {
    pub fn new(capacity: usize) -> Self {
        Self {
            tree: vec![0; capacity + 1],
            weights: vec![0; capacity],
        }
    }

    pub fn set(&mut self, index: usize, weight: u64) {
        let old = self.weights[index];
        self.weights[index] = weight;
        let mut at = index + 1;
        while at < self.tree.len() {
            self.tree[at] = self.tree[at] - old + weight;
            at += at.isolate_lowest_one();
        }
    }

    pub fn draw(&self, rng: &mut SplitMix64) -> Option<usize> {
        let mut total = 0;
        let mut i = self.weights.len();
        while i > 0 {
            total += self.tree[i];
            i &= i - 1;
        }
        if total == 0 {
            return None;
        }
        let mut value = rng.below(total);
        let mut index = 0;
        let mut bit = self.tree.len().next_power_of_two() >> 1;
        while bit > 0 {
            let next = index + bit;
            if next < self.tree.len() && self.tree[next] <= value {
                value -= self.tree[next];
                index = next;
            }
            bit >>= 1;
        }
        Some(index)
    }
}
