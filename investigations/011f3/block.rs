//! Experimental two-row normal complementarity kernel.

#[derive(Clone, Copy, Debug)]
pub(crate) struct Matrix {
    pub diagonal: [f64; 2],
    pub cross: f64,
    det: f64,
}

#[derive(Clone, Copy, Debug)]
pub(crate) struct Solution {
    pub impulses: [f64; 2],
    pub residual: [f64; 2],
    /// 0 both, 1 first, 2 second, 3 neither.
    pub active: usize,
}

impl Matrix {
    pub(crate) fn new(diagonal: [f64; 2], cross: f64) -> Option<Self> {
        let [a, b] = diagonal;
        let det = a * b - cross * cross;
        let trace = a + b;
        if !(a > 0.0 && b > 0.0 && det.is_finite() && det > 1e-8 * trace * trace) {
            return None;
        }
        Some(Self {
            diagonal,
            cross,
            det,
        })
    }

    /// Each row contains the two signed cross products r × n for its endpoints.
    pub(crate) fn from_levers(
        mass: [f64; 2],
        inertia: [f64; 2],
        levers: [[f64; 2]; 2],
    ) -> Option<Self> {
        let k = |i: usize, j: usize| {
            mass[0]
                + mass[1]
                + inertia[0] * levers[i][0] * levers[j][0]
                + inertia[1] * levers[i][1] * levers[j][1]
        };
        Self::new([k(0, 0), k(1, 1)], k(0, 1))
    }

    /// Remove the current normal accumulators from the measured velocity.
    /// Tangent and other groups' impulses remain part of this local solve.
    pub(crate) fn solve(self, velocity_minus_target: [f64; 2], old: [f64; 2]) -> Option<Solution> {
        let [a, b] = self.diagonal;
        let c = self.cross;
        let q = [
            velocity_minus_target[0] - (a * old[0] + c * old[1]),
            velocity_minus_target[1] - (c * old[0] + b * old[1]),
        ];
        let candidates = [
            [
                (c * q[1] - b * q[0]) / self.det,
                (c * q[0] - a * q[1]) / self.det,
            ],
            [-q[0] / a, 0.0],
            [0.0, -q[1] / b],
            [0.0; 2],
        ];
        for (active, x) in candidates.into_iter().enumerate() {
            if x.iter().any(|v| !v.is_finite() || *v < 0.0) {
                continue;
            }
            let kx = [a * x[0] + c * x[1], c * x[0] + b * x[1]];
            let w = [q[0] + kx[0], q[1] + kx[1]];
            let tolerance =
                256.0 * f64::EPSILON * q.into_iter().chain(kx).map(f64::abs).fold(1.0, f64::max);
            if (0..2).all(|i| {
                w[i].is_finite() && w[i] >= -tolerance && (x[i] == 0.0 || w[i].abs() <= tolerance)
            }) {
                return Some(Solution {
                    impulses: x,
                    residual: w,
                    active,
                });
            }
        }
        None
    }
}

#[cfg(test)]
mod checks {
    use super::*;

    fn assert_close(x: f64, y: f64) {
        assert!(
            (x - y).abs() <= 1e-9 * x.abs().max(y.abs()).max(1.0),
            "{x} vs {y}"
        );
    }

    #[test]
    fn known_active_sets_and_finite_complementarity() {
        let k = Matrix::new([2.0, 2.0], 1.0).unwrap();
        for (q, expect, active) in [
            ([-3.0, -3.0], [1.0, 1.0], 0),
            ([-2.0, 0.0], [1.0, 0.0], 1),
            ([0.0, -2.0], [0.0, 1.0], 2),
            ([1.0, 2.0], [0.0, 0.0], 3),
        ] {
            let result = k.solve(q, [0.0; 2]).unwrap();
            assert_eq!(result.active, active);
            assert_eq!(result.impulses, expect);
            for (x, w) in result.impulses.into_iter().zip(result.residual) {
                assert!(x >= 0.0 && w >= 0.0);
                assert_close(x * w, 0.0);
            }
        }
    }

    #[test]
    fn static_kinematic_and_unequal_dynamic_endpoint_geometry() {
        let floor =
            Matrix::from_levers([0.0, 0.5], [0.0, 0.25], [[0.0, -2.0], [0.0, 1.0]]).unwrap();
        assert_eq!(floor.diagonal, [1.5, 0.75]);
        assert_eq!(floor.cross, 0.0);
        // A zero-inverse-property kinematic endpoint changes the input velocity,
        // with the same effective matrix as a static endpoint.
        assert_eq!(
            floor.solve([-3.0, 0.0], [0.0; 2]).unwrap().impulses,
            [2.0, 0.0]
        );
        let two =
            Matrix::from_levers([0.25, 0.5], [0.5, 0.75], [[-1.0, 2.0], [2.0, -1.0]]).unwrap();
        assert_eq!(two.diagonal, [4.25, 3.5]);
        assert_eq!(two.cross, -1.75);
        let x = two.solve([-2.5, -1.75], [0.0; 2]).unwrap().impulses;
        assert_eq!(x, [1.0, 1.0]);
    }

    #[test]
    fn accumulated_impulse_can_decrease_and_warm_start_keeps_the_solution() {
        let k = Matrix::new([2.0, 2.0], 1.0).unwrap();
        let result = k.solve([3.0, 3.0], [2.0, 2.0]).unwrap();
        assert_eq!(result.impulses, [1.0, 1.0]);
        assert_eq!(
            k.solve([0.0, 0.0], [1.0, 1.0]).unwrap().impulses,
            [1.0, 1.0]
        );
        assert_eq!(k.solve([5.0, 6.0], [1.0, 1.0]).unwrap().impulses, [0.0; 2]);
    }

    #[test]
    fn near_coincident_indefinite_and_nonfinite_matrices_use_scalar_rejection() {
        assert!(Matrix::from_levers([1.0, 0.0], [1.0, 0.0], [[0.0; 2], [1e-9, 0.0]]).is_none());
        assert!(Matrix::new([1.0, 1.0], 2.0).is_none());
        assert!(Matrix::new([1.0, f64::NAN], 0.0).is_none());
        assert!(Matrix::new([1e-11, 1.0], 0.0).is_none());
        assert!(
            Matrix::new([1.0, 1.0], 0.0)
                .unwrap()
                .solve([f64::NAN, 0.0], [0.0; 2])
                .is_none()
        );
    }

    #[test]
    fn independent_projected_minimization_and_contact_order_reversal() {
        // Independently minimize the convex quadratic by coordinate descent,
        // starting at zero. This reference never selects an active set.
        let mut seed: u64 = 0x011f3;
        let mut rand = || {
            seed = seed
                .wrapping_mul(6364136223846793005)
                .wrapping_add(1442695040888963407);
            f64::from((seed >> 32) as u32) / 4294967296.0
        };
        let mut max_residual: f64 = 0.0;
        let mut max_reference_error: f64 = 0.0;
        for _ in 0..1000 {
            let a = 0.25 + rand() * 10.0;
            let b = 0.25 + rand() * 10.0;
            let c = (2.0 * rand() - 1.0) * 0.95 * (a * b).sqrt();
            let q = [rand() * 20.0 - 10.0, rand() * 20.0 - 10.0];
            let old = [rand() * 5.0, rand() * 5.0];
            let measured = [
                q[0] + a * old[0] + c * old[1],
                q[1] + c * old[0] + b * old[1],
            ];
            let result = Matrix::new([a, b], c)
                .unwrap()
                .solve(measured, old)
                .unwrap();
            let mut ref_x = [0.0; 2];
            for _ in 0..1000 {
                ref_x[0] = (-(q[0] + c * ref_x[1]) / a).max(0.0);
                ref_x[1] = (-(q[1] + c * ref_x[0]) / b).max(0.0);
            }
            let reversed = Matrix::new([b, a], c)
                .unwrap()
                .solve([measured[1], measured[0]], [old[1], old[0]])
                .unwrap();
            for i in 0..2 {
                let x = result.impulses[i];
                let w = result.residual[i];
                assert!(x >= 0.0 && w >= -1e-10);
                assert_close(x * w, 0.0);
                assert_close(x, ref_x[i]);
                assert_close(x, reversed.impulses[1 - i]);
                max_residual = max_residual.max(if x > 0.0 { w.abs() } else { (-w).max(0.0) });
                max_reference_error = max_reference_error.max((x - ref_x[i]).abs());
            }
        }
        println!(
            "analytic 1000 systems: max local residual {max_residual:e}, max reference error {max_reference_error:e}"
        );
    }
}
