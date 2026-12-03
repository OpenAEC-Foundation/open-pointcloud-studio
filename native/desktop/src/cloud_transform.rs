use pointcloud_core::{Bounds, IndexedPoint, Point};

/// An affine edit of source coordinates. The disk source and octree keep their
/// original coordinate system; UI consumers map records when they read them.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct CloudTransform {
    pub scale: [f64; 3],
    pub offset: [f64; 3],
}

impl Default for CloudTransform {
    fn default() -> Self {
        Self {
            scale: [1.0; 3],
            offset: [0.0; 3],
        }
    }
}

impl CloudTransform {
    pub fn is_identity(self) -> bool {
        self == Self::default()
    }

    pub fn xyz(self, source: [f64; 3]) -> [f64; 3] {
        std::array::from_fn(|axis| source[axis] * self.scale[axis] + self.offset[axis])
    }

    /// Displacement of the source bounding-box centre. Computing the difference
    /// directly keeps a small translation independent of the survey origin.
    pub fn centre_shift(self, source: Bounds) -> [f64; 3] {
        std::array::from_fn(|axis| {
            let centre = source.min[axis].midpoint(source.max[axis]);
            (self.scale[axis] - 1.0).mul_add(centre, self.offset[axis])
        })
    }

    pub fn source_xyz(self, world: [f64; 3]) -> Option<[f64; 3]> {
        self.scale
            .iter()
            .all(|value| value.is_finite() && value.abs() > f64::EPSILON)
            .then(|| {
                std::array::from_fn(|axis| (world[axis] - self.offset[axis]) / self.scale[axis])
            })
    }

    /// Map a surface normal through the inverse-transpose of this scale.
    /// The determinant sign keeps it aligned with transformed triangle winding.
    pub fn normal(self, source: [f32; 3]) -> Option<[f32; 3]> {
        if self
            .scale
            .iter()
            .any(|value| !value.is_finite() || value.abs() <= f64::EPSILON)
        {
            return None;
        }
        // Preserve the missing-normal marker so mesh export can fill just
        // this vertex from the transformed faces.
        if source == [0.; 3] {
            return Some(source);
        }
        let orientation = if self
            .scale
            .iter()
            .filter(|value| **value < 0.0)
            .count()
            .is_multiple_of(2)
        {
            1.0
        } else {
            -1.0
        };
        let mapped = std::array::from_fn::<_, 3, _>(|axis| {
            f64::from(source[axis]) / self.scale[axis] * orientation
        });
        let length = mapped.iter().map(|value| value * value).sum::<f64>().sqrt();
        (length.is_finite() && length > f64::EPSILON)
            .then(|| mapped.map(|value| (value / length) as f32))
    }

    pub fn point(self, mut point: Point) -> Point {
        point.xyz = self.xyz(point.xyz);
        point
    }

    pub fn record(self, mut record: IndexedPoint) -> IndexedPoint {
        record.point = self.point(record.point);
        record
    }

    pub fn bounds(self, source: Bounds) -> Bounds {
        let a = self.xyz(source.min);
        let b = self.xyz(source.max);
        Bounds {
            min: std::array::from_fn(|axis| a[axis].min(b[axis])),
            max: std::array::from_fn(|axis| a[axis].max(b[axis])),
        }
    }

    pub fn axes(self, source: Option<[[f64; 3]; 3]>) -> Option<[[f64; 3]; 3]> {
        let source = source?;
        let mut axes = [[0.0; 3]; 3];
        for (index, direction) in source.into_iter().enumerate() {
            let scaled = std::array::from_fn(|axis| direction[axis] * self.scale[axis]);
            let length = scaled.iter().map(|value| value * value).sum::<f64>().sqrt();
            if !length.is_finite() || length <= f64::EPSILON {
                return None;
            }
            axes[index] = scaled.map(|value| value / length);
        }
        Some(axes)
    }

    pub fn translated(self, delta: [f64; 3], source: Bounds) -> Option<Self> {
        let next = Self {
            offset: std::array::from_fn(|axis| self.offset[axis] + delta[axis]),
            ..self
        };
        next.valid_for(source).then_some(next)
    }

    pub fn scaled_about(self, factors: [f64; 3], pivot: [f64; 3], source: Bounds) -> Option<Self> {
        let next = Self {
            scale: std::array::from_fn(|axis| self.scale[axis] * factors[axis]),
            offset: std::array::from_fn(|axis| {
                pivot[axis] + (self.offset[axis] - pivot[axis]) * factors[axis]
            }),
        };
        next.valid_for(source).then_some(next)
    }

    fn valid_for(self, source: Bounds) -> bool {
        self.scale.iter().all(|value| value.is_finite())
            && self.offset.iter().all(|value| value.is_finite())
            && self
                .bounds(source)
                .min
                .into_iter()
                .chain(self.bounds(source).max)
                .all(|value| value.is_finite())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn composed_edits_preserve_world_bounds_even_for_negative_scale() {
        let source = Bounds {
            min: [10.0, 20.0, 30.0],
            max: [20.0, 40.0, 50.0],
        };
        let moved = CloudTransform::default()
            .translated([5.0, -10.0, 0.0], source)
            .unwrap();
        let scaled = moved
            .scaled_about([-2.0, 0.5, 1.0], moved.bounds(source).center(), source)
            .unwrap();
        assert_eq!(scaled.xyz([10.0, 20.0, 30.0]), [30.0, 15.0, 30.0]);
        assert_eq!(scaled.bounds(source).min, [10.0, 15.0, 30.0]);
        assert_eq!(scaled.bounds(source).max, [30.0, 25.0, 50.0]);
    }

    #[test]
    fn centre_shift_keeps_small_moves_at_survey_coordinates_and_accounts_for_scale() {
        let source = Bounds {
            min: [208400.0, 474950.0, -10.0],
            max: [208500.0, 475050.0, 30.0],
        };
        let shift = [0.0004, -0.0004, 0.0006];
        let moved = CloudTransform::default().translated(shift, source).unwrap();
        assert_eq!(moved.centre_shift(source), shift);

        let scaled = CloudTransform::default()
            .scaled_about([-1.0, 0.5, 2.0], source.min, source)
            .unwrap();
        assert_eq!(scaled.centre_shift(source), [-100.0, -25.0, 20.0]);
    }

    #[test]
    fn inverse_point_coordinates_handle_reflection_and_reject_flat_axis() {
        let transform = CloudTransform {
            scale: [-2.0, 0.5, 3.0],
            offset: [100.0, -4.0, 1.0],
        };
        let source = [8.0, 12.0, 2.0];
        assert_eq!(transform.source_xyz(transform.xyz(source)), Some(source));
        assert!(CloudTransform {
            scale: [0.0, 1.0, 1.0],
            offset: [0.0; 3],
        }
        .source_xyz(source)
        .is_none());
    }
}
