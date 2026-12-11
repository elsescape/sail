//! Amounts of CPU and memory.

/// Reads an amount such as `100m`, `64Mi` or `1.5`, in cores or bytes.
pub fn parse_quantity(text: &str) -> Option<f64> {
    const UNITS: [(&str, f64); 15] = [
        ("Ki", 1024.),
        ("Mi", 1_048_576.),
        ("Gi", 1_073_741_824.),
        ("Ti", 1_099_511_627_776.),
        ("Pi", 1_125_899_906_842_624.),
        ("Ei", 1_152_921_504_606_846_976.),
        ("n", 1e-9),
        ("u", 1e-6),
        ("m", 1e-3),
        ("k", 1e3),
        ("M", 1e6),
        ("G", 1e9),
        ("T", 1e12),
        ("P", 1e15),
        ("E", 1e18),
    ];
    let text = text.trim();
    let (number, unit) = UNITS
        .iter()
        .find_map(|(suffix, unit)| Some((text.strip_suffix(suffix)?, *unit)))
        .unwrap_or((text, 1.));
    let number: f64 = number.parse().ok()?;
    number.is_finite().then_some(number * unit)
}

/// Writes cores as `250m` or `1.5`.
pub fn format_cpu(cores: f64) -> String {
    let millis = (cores * 1000.).round();
    if millis == 0. && cores > 0. {
        "<1m".into()
    } else if millis < 1000. {
        format!("{millis}m")
    } else {
        short(cores)
    }
}

/// Writes bytes as `64Mi` or `1.5Gi`.
pub fn format_memory(bytes: f64) -> String {
    const UNITS: [&str; 5] = ["Ki", "Mi", "Gi", "Ti", "Pi"];
    let mut amount = bytes / 1024.;
    let mut unit = 0;
    while amount >= 1024. && unit + 1 < UNITS.len() {
        amount /= 1024.;
        unit += 1;
    }
    format!("{}{}", short(amount), UNITS[unit])
}

/// With as many decimals as are of interest.
fn short(number: f64) -> String {
    let text = if number < 10. {
        format!("{number:.2}")
    } else if number < 100. {
        format!("{number:.1}")
    } else {
        return format!("{number:.0}");
    };
    text.trim_end_matches('0').trim_end_matches('.').into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_amounts() {
        for (text, amount) in [
            ("100m", 0.1),
            ("2", 2.),
            ("1500000n", 0.0015),
            ("64Mi", 67_108_864.),
            ("1k", 1000.),
            ("1e3", 1000.),
        ] {
            let read = parse_quantity(text).unwrap();
            assert!((read - amount).abs() < 1e-9, "{text} {read}");
        }
        assert_eq!(parse_quantity("lots"), None);
        assert_eq!(parse_quantity(""), None);
    }

    #[test]
    fn writes_amounts() {
        assert_eq!(format_cpu(0.0), "0m");
        assert_eq!(format_cpu(0.0002), "<1m");
        assert_eq!(format_cpu(0.25), "250m");
        assert_eq!(format_cpu(1.5), "1.5");
        assert_eq!(format_cpu(18.), "18");
        assert_eq!(format_memory(0.), "0Ki");
        assert_eq!(format_memory(67_108_864.), "64Mi");
        assert_eq!(format_memory(1_610_612_736.), "1.5Gi");
        assert_eq!(format_memory(16_816_517_120.), "15.7Gi");
    }
}
