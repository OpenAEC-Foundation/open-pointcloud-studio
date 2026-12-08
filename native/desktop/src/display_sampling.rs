//! Evenly thin the combined visible point stream to the viewport budget.

pub(crate) struct DisplaySampling {
    keep: usize,
    skip: usize,
    phase: usize,
    awaiting_visible: bool,
}

impl DisplaySampling {
    pub(crate) fn new(total: usize, budget: usize) -> Self {
        let keep = total.min(budget.max(1));
        let skip = total - keep;
        Self {
            keep,
            skip,
            phase: skip,
            awaiting_visible: false,
        }
    }

    /// Draw the first point in each sampling interval whose class is visible.
    /// Empty intervals use no budget. The phase continues across layers.
    pub(crate) fn draw_next_if(&mut self, visible: impl FnOnce() -> bool) -> bool {
        if self.phase >= self.skip {
            self.phase -= self.skip;
            self.awaiting_visible = true;
        } else {
            self.phase += self.keep;
        }
        if self.awaiting_visible && visible() {
            self.awaiting_visible = false;
            return true;
        }
        false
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
    fn hidden_classes_leave_room_for_later_points_in_the_same_interval() {
        let visible = [false, true, true, true, false, false, false, true];
        let mut sampling = DisplaySampling::new(visible.len(), 4);
        let picked: Vec<_> = (0..visible.len())
            .filter(|&i| sampling.draw_next_if(|| visible[i]))
            .collect();
        assert_eq!(picked, [1, 2, 7]);
    }

    #[test]
    fn sampling_keeps_the_budget_and_the_same_phase_across_layers() {
        for total in 1..40 {
            for budget in 1..=total + 1 {
                let mut sampling = DisplaySampling::new(total, budget);
                let actual: Vec<_> = (0..total)
                    .filter(|_| sampling.draw_next_if(|| true))
                    .collect();
                let keep = budget.min(total);
                let expected: Vec<_> = (0..keep).map(|i| (i * total).div_ceil(keep)).collect();
                assert_eq!(actual, expected);
                assert_eq!(sampling.estimated(total), keep);
            }
        }
    }
}
