//! Ranking (spec §6.5): AHP criterion weights (plan task 1.7.1) and absolute
//! TOPSIS scores (task 1.7.2).
//!
//! Pure functions only — no I/O, no clock.

/// Saaty's random consistency index by matrix size n (index = n); sizes
/// without an entry (n > 8) report CR 0, like the old app.
const RANDOM_INDEX: [f64; 9] = [0.0, 0.0, 0.0, 0.58, 0.90, 1.12, 1.24, 1.32, 1.41];

/// A matrix is consistent enough when its CR is below this (spec §6.5).
pub const CONSISTENT_CR: f64 = 0.10;

/// AHP result: criterion weights and the consistency figures shown in the
/// report (spec §6.5).
#[derive(Debug, Clone, PartialEq)]
pub struct Ahp {
    /// Criterion weights, in matrix row order; they sum to 1.
    pub weights: Vec<f64>,
    /// Principal eigenvalue estimate λmax.
    pub lambda_max: f64,
    /// Consistency index CI = (λmax − n) / (n − 1); 0 for n = 1.
    pub ci: f64,
    /// Consistency ratio CR = CI / RI(n); 0 where RI is 0 or unknown.
    pub cr: f64,
}

impl Ahp {
    /// Whether the matrix is consistent (CR < 0.10).
    pub fn is_consistent(&self) -> bool {
        self.cr < CONSISTENT_CR
    }
}

/// AHP weights from a pairwise-comparison matrix (spec §6.5, task 1.7.1; the
/// old `ahp_weights`): geometric mean of each row, normalised; λmax =
/// mean over i of (M·w)ᵢ / wᵢ; CI and CR from the RI table.
///
/// Returns `None` for an empty or non-square matrix or one with an entry that
/// is not a finite positive number — the old app would have crashed or
/// produced NaN weights.
pub fn ahp_weights<R: AsRef<[f64]>>(matrix: &[R]) -> Option<Ahp> {
    let n = matrix.len();
    let valid = n > 0
        && matrix.iter().all(|row| {
            let row = row.as_ref();
            row.len() == n && row.iter().all(|x| x.is_finite() && *x > 0.0)
        });
    if !valid {
        return None;
    }

    #[allow(clippy::cast_precision_loss)] // n ≤ a handful of criteria
    let nf = n as f64;
    let gm: Vec<f64> = matrix
        .iter()
        .map(|row| row.as_ref().iter().product::<f64>().powf(1.0 / nf))
        .collect();
    let total: f64 = gm.iter().sum();
    let weights: Vec<f64> = gm.iter().map(|g| g / total).collect();

    let lambda_max = matrix
        .iter()
        .zip(&weights)
        .map(|(row, wi)| {
            let mw: f64 = row.as_ref().iter().zip(&weights).map(|(m, w)| m * w).sum();
            mw / wi
        })
        .sum::<f64>()
        / nf;
    let ci = if n > 1 { (lambda_max - nf) / (nf - 1.0) } else { 0.0 };
    let cr = match RANDOM_INDEX.get(n) {
        Some(&ri) if ri > 0.0 => ci / ri,
        _ => 0.0,
    };

    Some(Ahp {
        weights,
        lambda_max,
        ci,
        cr,
    })
}

/// Absolute TOPSIS score (spec §6.5, task 1.7.2; the old `topsis_abs`):
/// fixed reference points — ideal 1 and anti-ideal 0 on every criterion — so
/// scores are comparable between scans. With weighted Euclidean distances
/// d⁺ = ‖w·(1 − x)‖ and d⁻ = ‖w·x‖, `score = d⁻ / (d⁺ + d⁻)`; 1.0 is the
/// ideal job. Returns 0.0 when both distances are 0 (all weights 0).
///
/// `values` and `weights` pair up by position; extra entries on either side
/// are ignored (the old `zip`). Criterion values are expected in 0–1.
pub fn topsis_abs(values: &[f64], weights: &[f64]) -> f64 {
    let (dp2, dn2) = values.iter().zip(weights).fold((0.0, 0.0), |(dp, dn), (x, w)| {
        (dp + (w * (1.0 - x)).powi(2), dn + (w * x).powi(2))
    });
    let (dp, dn) = (dp2.sqrt(), dn2.sqrt());
    if dp + dn > 0.0 { dn / (dp + dn) } else { 0.0 }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used, clippy::expect_used)]

    use super::*;
    use crate::config::Config;

    /// Spec §15 / old suite: the default matrix gives weights summing to 1,
    /// ≈ 57.1 / 28.6 / 14.3 %, and is consistent.
    #[test]
    fn ahp_default_matrix() {
        let ahp = ahp_weights(&Config::default().ahp_matrix).expect("valid");
        assert!((ahp.weights.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        let pct: Vec<f64> = ahp.weights.iter().map(|w| (w * 1000.0).round() / 10.0).collect();
        assert_eq!(pct, vec![57.1, 28.6, 14.3]);
        // A perfectly consistent matrix: λmax = n, CI = CR = 0.
        assert!((ahp.lambda_max - 3.0).abs() < 1e-9);
        assert!(ahp.ci.abs() < 1e-9 && ahp.cr.abs() < 1e-9);
        assert!(ahp.is_consistent());
    }

    /// An inconsistent matrix: CR from the RI table, flagged inconsistent.
    #[test]
    fn ahp_inconsistent_matrix() {
        // A > B, B > C, but C > A strongly.
        let m = [[1.0, 3.0, 1.0 / 5.0], [1.0 / 3.0, 1.0, 3.0], [5.0, 1.0 / 3.0, 1.0]];
        let ahp = ahp_weights(&m).expect("valid");
        assert!((ahp.weights.iter().sum::<f64>() - 1.0).abs() < 1e-9);
        assert!(ahp.lambda_max > 3.0);
        assert!((ahp.cr - ahp.ci / 0.58).abs() < 1e-12);
        assert!(!ahp.is_consistent(), "cr = {}", ahp.cr);
    }

    /// Other sizes: n = 1 and 2 have CR 0; n = 4 uses RI 0.90; n = 9 (no RI)
    /// reports CR 0; equal judgements give equal weights.
    #[test]
    fn ahp_sizes() {
        let one = ahp_weights(&[[1.0]]).expect("valid");
        assert_eq!((one.weights.clone(), one.ci, one.cr), (vec![1.0], 0.0, 0.0));

        let two = ahp_weights(&[[1.0, 3.0], [1.0 / 3.0, 1.0]]).expect("valid");
        assert!((two.weights[0] - 0.75).abs() < 1e-9);
        assert_eq!(two.cr, 0.0);

        let m4 = vec![
            vec![1.0, 2.0, 9.0, 1.0],
            vec![0.5, 1.0, 1.0, 7.0],
            vec![1.0 / 9.0, 1.0, 1.0, 1.0],
            vec![1.0, 1.0 / 7.0, 1.0, 1.0],
        ];
        let four = ahp_weights(&m4).expect("valid");
        assert!(four.cr > 0.0 && (four.cr - four.ci / 0.90).abs() < 1e-12);

        let nine = vec![vec![1.0; 9]; 9];
        let ahp = ahp_weights(&nine).expect("valid");
        assert_eq!(ahp.cr, 0.0);
        assert!(ahp.weights.iter().all(|w| (w - 1.0 / 9.0).abs() < 1e-12));
    }

    /// Invalid matrices give `None`.
    #[test]
    fn ahp_rejects_invalid() {
        let empty: [[f64; 0]; 0] = [];
        assert!(ahp_weights(&empty).is_none());
        assert!(ahp_weights(&[vec![1.0, 2.0], vec![0.5]]).is_none());
        assert!(ahp_weights(&[[1.0, 0.0], [1.0, 1.0]]).is_none());
        assert!(ahp_weights(&[[1.0, -2.0], [-0.5, 1.0]]).is_none());
        assert!(ahp_weights(&[[1.0, f64::NAN], [1.0, 1.0]]).is_none());
        assert!(ahp_weights(&[[1.0, f64::INFINITY], [0.0, 1.0]]).is_none());
    }

    /// Spec §15 / old suite: bounds 1 and 0.
    #[test]
    fn topsis_bounds() {
        let w = [0.5, 0.3, 0.2];
        assert!((topsis_abs(&[1.0, 1.0, 1.0], &w) - 1.0).abs() < 1e-12);
        assert!(topsis_abs(&[0.0, 0.0, 0.0], &w).abs() < 1e-12);
    }

    /// Midpoint, weighting, monotonicity and the degenerate zero-weight case.
    #[test]
    fn topsis_values() {
        let w = [0.5, 0.3, 0.2];
        // All criteria 0.5 → equidistant → 0.5.
        assert!((topsis_abs(&[0.5, 0.5, 0.5], &w) - 0.5).abs() < 1e-12);
        // A hand-computed case: d⁺ = ‖(0.1, 0.15, 0.2)‖, d⁻ = ‖(0.4, 0.15, 0)‖.
        let dp = (0.1f64.powi(2) + 0.15f64.powi(2) + 0.2f64.powi(2)).sqrt();
        let dn = (0.4f64.powi(2) + 0.15f64.powi(2)).sqrt();
        assert!((topsis_abs(&[0.8, 0.5, 0.0], &w) - dn / (dp + dn)).abs() < 1e-12);
        // The heavier criterion matters more.
        assert!(topsis_abs(&[1.0, 0.0, 0.0], &w) > topsis_abs(&[0.0, 1.0, 0.0], &w));
        // Raising any criterion never lowers the score.
        assert!(topsis_abs(&[0.6, 0.5, 0.5], &w) > topsis_abs(&[0.5, 0.5, 0.5], &w));
        // All weights zero (or nothing to compare) → 0.
        assert_eq!(topsis_abs(&[0.7, 0.7], &[0.0, 0.0]), 0.0);
        assert_eq!(topsis_abs(&[], &[]), 0.0);
    }

    /// With the default AHP weights, the default thresholds read sensibly:
    /// an all-0.5 job sits exactly at `min_score`.
    #[test]
    fn topsis_with_default_ahp() {
        let cfg = Config::default();
        let w = ahp_weights(&cfg.ahp_matrix).expect("valid").weights;
        assert!((topsis_abs(&[0.5, 0.5, 0.5], &w) - cfg.min_score).abs() < 1e-12);
        assert!(topsis_abs(&[0.9, 0.5, 1.0], &w) > topsis_abs(&[0.5, 0.9, 1.0], &w));
    }
}
