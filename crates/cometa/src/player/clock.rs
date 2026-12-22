//! An exact session clock for long recordings and the edges of gaps.

/// Use the same millisecond grid as dt_text_ms. Only the leading component
/// can exceed 59. Never truncate a paste or silently clamp an invalid request.
pub(super) fn parse(input: &str, duration: f64) -> Option<f64> {
    fn number(part: &str) -> Option<u64> {
        if !part.bytes().all(|c| c.is_ascii_digit()) {
            return None;
        }
        part.parse().ok()
    }
    let input = input.trim();
    let (clock, fraction) = match input.split_once(['.', ',']) {
        Some((whole, part)) if part.len() <= 3 => {
            (whole, number(part)? * 10u64.pow(3 - part.len() as u32))
        }
        Some(_) => return None,
        None => (input, 0),
    };
    let mut parts = clock.split(':');
    let mut seconds = number(parts.next()?)?;
    for (i, part) in parts.enumerate() {
        let n = number(part)?;
        if i >= 2 || n >= 60 {
            return None;
        }
        seconds = seconds.checked_mul(60)?.checked_add(n)?;
    }
    let ms = seconds.checked_mul(1000)?.checked_add(fraction)?;
    let target = ms as f64 / 1000.;
    // A displayed end time may be a fraction of a millisecond beyond the file.
    if ms != 0 && duration.is_finite() && ms == (duration * 1000.).round() as u64 {
        return Some(duration);
    }
    (duration.is_finite() && target <= duration).then_some(target)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::mission::dt_text_ms;

    #[test]
    fn exact_clock_normalizes_input_and_preserves_the_displayed_end() {
        for (text, at) in [
            ("0", 0.),
            (" 5 ", 5.),
            ("11,9", 11.9),
            ("00:12.03", 12.03),
            ("1:02:03.004", 3723.004),
            ("62:03,004", 3723.004),
            ("3600.001", 3600.001),
        ] {
            assert_eq!(parse(text, 4000.), Some(at), "{text}");
            assert_eq!(parse(&dt_text_ms(at), 4000.), Some(at));
        }
        for end in [0., 1.001, 4.1234, 59.9998, 3599.9999] {
            assert_eq!(parse(&dt_text_ms(end), end), Some(end));
        }
    }

    #[test]
    fn exact_clock_rejects_bad_times_without_clamping() {
        for invalid in [
            "",
            "+1",
            "-0",
            "1e1",
            "NaN",
            "inf",
            "1.",
            ".2",
            "1..0",
            "0,0.2",
            "4.1234",
            ":1",
            "0::1",
            "0:0:0:0",
            "0:60",
            "0:60:00",
            "1.5:00",
            "25.001",
            "18446744073709551615",
            "18446744073709551615:00:00",
            "18446744073709551.616",
            "1\n2",
            " 12 ms",
        ] {
            assert_eq!(parse(invalid, 25.), None, "{invalid}");
        }
        assert_eq!(parse("0", f64::NAN), None);
    }
}
