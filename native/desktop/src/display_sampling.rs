//! Evenly thin the combined visible point stream to the viewport budget.

pub(crate) struct DisplaySampling {
    keep: usize,
    skip: usize,
    phase: usize,
}

impl DisplaySampling {
    pub(crate) fn new(total: usize, budget: usize) -> Self {
        let keep = total.min(budget.max(1));
        let skip = total - keep;
        Self {
            keep,
            skip,
            phase: skip,
        }
    }

    /// Keep the first point, then distribute the remaining picks across all
    /// layers. Exactly `keep` of `total` steps succeed, including when their
    /// ratio is fractional. Subtracting before adding avoids overflow.
    pub(crate) fn draw_next(&mut self) -> bool {
        if self.phase >= self.skip {
            self.phase -= self.skip;
            true
        } else {
            self.phase += self.keep;
            false
        }
    }

    /// Estimate how much of a subset is drawn at the same sampling rate.
    pub(crate) fn estimated(&self, count: usize) -> usize {
        if self.skip == 0 {
            count
        } else {
            ((count as u128 * self.keep as u128) / (self.keep + self.skip) as u128) as usize
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sampling_keeps_the_budget_and_the_same_phase_across_layers() {
        for total in 1..40 {
            for budget in 1..=total + 1 {
                let mut sampling = DisplaySampling::new(total, budget);
                let actual: Vec<_> = (0..total).filter(|_| sampling.draw_next()).collect();
                let keep = budget.min(total);
                let expected: Vec<_> = (0..keep).map(|i| (i * total).div_ceil(keep)).collect();
                assert_eq!(actual, expected);
                assert_eq!(sampling.estimated(total), keep);
            }
        }
    }
}
