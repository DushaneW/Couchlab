//! Summary statistics for small benchmark samples (typically 5–20 runs).

use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Summary {
    pub n: usize,
    pub min: f64,
    pub median: f64,
    pub q1: f64,
    pub q3: f64,
    /// Only reported for n >= 10; with fewer samples it is just the maximum.
    pub p90: Option<f64>,
    pub max: f64,
}

/// Linear-interpolated quantile (type 7, the R/NumPy default) of sorted data.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    let pos = q * (sorted.len() - 1) as f64;
    let lo = pos.floor() as usize;
    let hi = pos.ceil() as usize;
    sorted[lo] + (sorted[hi] - sorted[lo]) * (pos - lo as f64)
}

pub fn summarize(samples: &[f64]) -> Option<Summary> {
    if samples.is_empty() || samples.iter().any(|v| !v.is_finite()) {
        return None;
    }
    let mut s = samples.to_vec();
    s.sort_by(|a, b| a.total_cmp(b));
    Some(Summary {
        n: s.len(),
        min: s[0],
        median: quantile(&s, 0.5),
        q1: quantile(&s, 0.25),
        q3: quantile(&s, 0.75),
        p90: (s.len() >= 10).then(|| quantile(&s, 0.9)),
        max: s[s.len() - 1],
    })
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Verdict {
    /// Lower values in `after` (for latency: faster).
    Lower,
    Higher,
    /// The interquartile ranges overlap or the change is below the threshold.
    NoClearDifference,
    /// Not enough samples to say anything.
    Insufficient,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Comparison {
    pub before: Summary,
    pub after: Summary,
    pub median_delta: f64,
    pub median_delta_pct: f64,
    pub verdict: Verdict,
    pub method: String,
}

/// Heuristic comparison: a difference is reported only when the
/// interquartile ranges do not overlap AND the median moved by more than
/// `min_rel_change` (e.g. 0.05). This is deliberately conservative and is not
/// a significance test; the method string says so.
pub fn compare(before: &[f64], after: &[f64], min_rel_change: f64) -> Option<Comparison> {
    let b = summarize(before)?;
    let a = summarize(after)?;
    let delta = a.median - b.median;
    let pct = if b.median != 0.0 { delta / b.median * 100.0 } else { 0.0 };
    let verdict = if b.n < 3 || a.n < 3 {
        Verdict::Insufficient
    } else if a.q3 < b.q1 && -delta > b.median.abs() * min_rel_change {
        Verdict::Lower
    } else if a.q1 > b.q3 && delta > b.median.abs() * min_rel_change {
        Verdict::Higher
    } else {
        Verdict::NoClearDifference
    };
    Some(Comparison {
        before: b,
        after: a,
        median_delta: delta,
        median_delta_pct: pct,
        verdict,
        method: format!(
            "Interquartile ranges must not overlap and the median must move by more than {:.0}%. \
             Heuristic, not a statistical significance test; needs at least 3 runs per side.",
            min_rel_change * 100.0
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn summary_values() {
        let s = summarize(&[5.0, 1.0, 3.0, 2.0, 4.0]).unwrap();
        assert_eq!((s.min, s.median, s.max), (1.0, 3.0, 5.0));
        assert_eq!((s.q1, s.q3), (2.0, 4.0));
        assert_eq!(s.p90, None);
        let ten: Vec<f64> = (1..=10).map(f64::from).collect();
        assert!((summarize(&ten).unwrap().p90.unwrap() - 9.1).abs() < 1e-9);
        assert!(summarize(&[]).is_none());
        assert!(summarize(&[1.0, f64::NAN]).is_none());
    }

    #[test]
    fn comparison_verdicts() {
        let before = [900.0, 920.0, 950.0, 910.0, 930.0];
        let faster = [600.0, 620.0, 610.0, 640.0, 615.0];
        assert_eq!(compare(&before, &faster, 0.05).unwrap().verdict, Verdict::Lower);
        assert_eq!(compare(&faster, &before, 0.05).unwrap().verdict, Verdict::Higher);
        let noisy = [700.0, 1200.0, 905.0, 650.0, 1100.0];
        assert_eq!(compare(&before, &noisy, 0.05).unwrap().verdict, Verdict::NoClearDifference);
        // Separated but tiny change: below threshold.
        let tiny = [890.0, 891.0, 892.0, 893.0, 894.0];
        let tiny2 = [895.0, 896.0, 897.0, 898.0, 899.0];
        assert_eq!(compare(&tiny2, &tiny, 0.05).unwrap().verdict, Verdict::NoClearDifference);
        assert_eq!(compare(&[1.0, 2.0], &[0.1, 0.2], 0.05).unwrap().verdict, Verdict::Insufficient);
    }
}
