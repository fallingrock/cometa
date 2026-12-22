//! Overlay controls are rectangular hit targets even where the artwork is
//! smaller. Their placement is measured in logical points, not device pixels.

fn step_split(split: f32, dir: f32, coarse: bool) -> f32 {
    ((split * 100.).round() + dir * if coarse { 10. } else { 1. }).clamp(5., 95.) / 100.
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn divider_keys_are_exact_and_keep_both_sides_visible() {
        assert_eq!(step_split(0.5, 1., false), 0.51);
        assert_eq!(step_split(0.51, -1., true), 0.41);
        assert_eq!(step_split(0.91, 1., true), 0.95);
        assert_eq!(step_split(0.07, -1., true), 0.05);
    }
}
