//! Read-only F4 review of the most recent simulator exercise. Playback only
//! moves a local clock. The guide, simulator, flight journal and map stay put.
use cometa_core::demo_guide::Sample;

/// Clamp at the last actual observation. Never extrapolate a lost reference.
pub(crate) fn interpolate(samples: &[Sample], at: f64) -> Option<Sample> {
    let i = samples.partition_point(|s| s.t <= at);
    if i == 0 {
        return samples.first().copied();
    }
    let a = samples[i - 1];
    let Some(b) = samples.get(i) else {
        return Some(a);
    };
    let u = (at - a.t) / (b.t - a.t);
    let between = |a: [f64; 2], b: [f64; 2]| std::array::from_fn(|i| a[i] + u * (b[i] - a[i]));
    Some(Sample {
        t: at,
        drone: between(a.drone, b.drone),
        target: between(a.target, b.target),
        height: a.height + u * (b.height - a.height),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cursor_interpolates_but_never_extrapolates_the_target_after_loss() {
        let first = Sample {
            t: 0.,
            drone: [1., 2.],
            target: [2., 4.],
            height: 3.,
        };
        let last = Sample {
            t: 1.,
            drone: [5., 6.],
            target: [6., 8.],
            height: 7.,
        };
        assert_eq!(interpolate(&[], 3.), None);
        assert_eq!(interpolate(&[first], 0.), Some(first));
        let samples = [first, last];
        let middle = interpolate(&samples, 0.25).unwrap();
        assert_eq!(middle.target, [3., 5.]);
        assert_eq!(middle.drone, [2., 3.]);
        assert_eq!(middle.height, 4.);
        assert_eq!(interpolate(&samples, 3.), Some(last));
    }
}
