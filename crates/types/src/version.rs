//! Version vectors: which edits, by which device, a file version contains.
//!
//! Each device increments only its own counter, so (device, counter) names
//! one edit. Version A dominates B when A has seen every edit B has seen.

use crate::DeviceId;

/// How two versions relate.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Order {
    Equal,
    /// Left has seen everything right has, and more.
    Greater,
    Less,
    /// Each has an edit the other has not seen: a conflict.
    Concurrent,
}

/// Sorted by device, no zero counters, so equal versions compare equal.
#[derive(Debug, Clone, Default, PartialEq, Eq, Hash)]
pub struct VersionVector {
    counters: Vec<(DeviceId, u64)>,
}

impl VersionVector {
    pub fn new() -> Self {
        Self::default()
    }

    /// From pairs in any order. Zero counters are dropped; a device listed
    /// twice keeps its highest counter.
    pub fn from_pairs(pairs: impl IntoIterator<Item = (DeviceId, u64)>) -> Self {
        let mut v = Self::new();
        for (device, counter) in pairs {
            if counter > v.get(&device) {
                v.set(device, counter);
            }
        }
        v
    }

    pub fn pairs(&self) -> &[(DeviceId, u64)] {
        &self.counters
    }

    pub fn is_empty(&self) -> bool {
        self.counters.is_empty()
    }

    pub fn get(&self, device: &DeviceId) -> u64 {
        match self.counters.binary_search_by(|(d, _)| d.cmp(device)) {
            Ok(i) => self.counters[i].1,
            Err(_) => 0,
        }
    }

    fn set(&mut self, device: DeviceId, counter: u64) {
        match self.counters.binary_search_by(|(d, _)| d.cmp(&device)) {
            Ok(i) => self.counters[i].1 = counter,
            Err(i) => self.counters.insert(i, (device, counter)),
        }
    }

    /// The next version after a local edit on `device`.
    pub fn bumped(&self, device: DeviceId) -> Self {
        let mut next = self.clone();
        next.set(device, self.get(&device) + 1);
        next
    }

    /// The smallest version that dominates or equals both.
    pub fn merged(&self, other: &Self) -> Self {
        let mut out = self.clone();
        for &(device, counter) in &other.counters {
            if counter > out.get(&device) {
                out.set(device, counter);
            }
        }
        out
    }

    pub fn compare(&self, other: &Self) -> Order {
        let (mut more, mut less) = (false, false);
        let (mut i, mut j) = (0, 0);
        let (a, b) = (&self.counters, &other.counters);
        while i < a.len() || j < b.len() {
            let pick = match (a.get(i), b.get(j)) {
                (Some(x), Some(y)) => x.0.cmp(&y.0),
                (Some(_), None) => std::cmp::Ordering::Less,
                (None, _) => std::cmp::Ordering::Greater,
            };
            match pick {
                std::cmp::Ordering::Less => {
                    more = true;
                    i += 1;
                }
                std::cmp::Ordering::Greater => {
                    less = true;
                    j += 1;
                }
                std::cmp::Ordering::Equal => {
                    more |= a[i].1 > b[j].1;
                    less |= a[i].1 < b[j].1;
                    i += 1;
                    j += 1;
                }
            }
        }
        match (more, less) {
            (false, false) => Order::Equal,
            (true, false) => Order::Greater,
            (false, true) => Order::Less,
            (true, true) => Order::Concurrent,
        }
    }

    /// True when this version has seen every edit in `other`.
    pub fn dominates_or_equals(&self, other: &Self) -> bool {
        matches!(self.compare(other), Order::Equal | Order::Greater)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    fn dev(n: u8) -> DeviceId {
        DeviceId([n; 32])
    }

    fn vv(pairs: &[(u8, u64)]) -> VersionVector {
        VersionVector::from_pairs(pairs.iter().map(|&(d, c)| (dev(d), c)))
    }

    #[test]
    fn basic_orders() {
        assert_eq!(vv(&[(1, 1)]).compare(&vv(&[(1, 1)])), Order::Equal);
        assert_eq!(vv(&[(1, 2)]).compare(&vv(&[(1, 1)])), Order::Greater);
        assert_eq!(vv(&[(1, 1)]).compare(&vv(&[(1, 1), (2, 1)])), Order::Less);
        assert_eq!(
            vv(&[(1, 2)]).compare(&vv(&[(1, 1), (2, 1)])),
            Order::Concurrent
        );
        assert_eq!(VersionVector::new().compare(&vv(&[(3, 1)])), Order::Less);
    }

    #[test]
    fn zero_counters_vanish() {
        assert_eq!(vv(&[(1, 0), (2, 3)]), vv(&[(2, 3)]));
    }

    fn arb_vv() -> impl Strategy<Value = VersionVector> {
        proptest::collection::vec((0u8..4, 0u64..4), 0..5)
            .prop_map(|p| VersionVector::from_pairs(p.into_iter().map(|(d, c)| (dev(d), c))))
    }

    proptest! {
        #[test]
        fn compare_is_antisymmetric(a in arb_vv(), b in arb_vv()) {
            let flipped = match a.compare(&b) {
                Order::Greater => Order::Less,
                Order::Less => Order::Greater,
                o => o,
            };
            prop_assert_eq!(b.compare(&a), flipped);
        }

        #[test]
        fn merge_dominates_both_and_is_commutative(a in arb_vv(), b in arb_vv()) {
            let m = a.merged(&b);
            prop_assert!(m.dominates_or_equals(&a));
            prop_assert!(m.dominates_or_equals(&b));
            prop_assert_eq!(m, b.merged(&a));
        }

        #[test]
        fn bump_is_strictly_greater(a in arb_vv(), d in 0u8..4) {
            prop_assert_eq!(a.bumped(dev(d)).compare(&a), Order::Greater);
        }
    }
}
