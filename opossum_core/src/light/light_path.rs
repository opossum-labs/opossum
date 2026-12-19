#![warn(missing_docs)]
//! The path light takes from its source: which of the surfaces it met it passed, went through or
//! was reflected by.

/// What became of a ray at a surface it met.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SurfaceOutcome {
    /// The surface did not act on the ray: it ran beside the surface or through a bore.
    Passed,
    /// The ray went on through the surface.
    Transmitted,
    /// The surface sent the ray back, as a part split off or by total reflection.
    Reflected,
}

/// The path a ray took since its source: the [`SurfaceOutcome`] at each surface it met, in order.
///
/// It tells apart the arms light was split into, and light that ran beside a component from light
/// through it. Rays of one source that were never parted have equal paths.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct LightPath(
    /// The outcomes mixed into one number. It is zero before the first surface.
    u64,
);
impl LightPath {
    /// Adds a surface the ray met to its path.
    ///
    /// # Arguments
    ///
    /// * `outcome` - what became of the ray there.
    pub(crate) const fn record_surface_outcome(&mut self, outcome: SurfaceOutcome) {
        // an odd factor loses nothing of the path so far and lets the order count: reflected then
        // transmitted differs from transmitted then reflected
        const FACTOR: u64 = 0x9e37_79b9_7f4a_7c15;
        let outcome = match outcome {
            SurfaceOutcome::Passed => 1,
            SurfaceOutcome::Transmitted => 2,
            SurfaceOutcome::Reflected => 3,
        };
        self.0 = self.0.wrapping_mul(FACTOR).wrapping_add(outcome);
    }
}

#[cfg(test)]
mod test {
    use super::*;
    use std::collections::HashSet;

    /// Every sequence of up to eight outcomes is a path of its own, the empty one included: the
    /// order of the outcomes and their number count. There are (3⁹ − 1)/2 = 9841 of them.
    #[test]
    fn every_sequence_of_outcomes_is_its_own_path() {
        let mut paths = vec![LightPath::default()];
        let mut longest = paths.clone();
        for _ in 0..8 {
            longest = longest
                .iter()
                .flat_map(|path| {
                    [
                        SurfaceOutcome::Passed,
                        SurfaceOutcome::Transmitted,
                        SurfaceOutcome::Reflected,
                    ]
                    .map(|outcome| {
                        let mut longer = *path;
                        longer.record_surface_outcome(outcome);
                        longer
                    })
                })
                .collect();
            paths.extend(&longest);
        }
        assert_eq!(paths.len(), 9841);
        assert_eq!(paths.iter().collect::<HashSet<_>>().len(), paths.len());
    }
}
