#[allow(
    clippy::float_cmp,
    reason = "The fold and half-even correction depend on exact residuals"
)]
pub(super) fn finish_sum(mut partials: Vec<f64>) -> f64 {
    let Some(mut high) = partials.pop() else {
        return 0.0;
    };
    let mut low = 0.0;
    while let Some(partial) = partials.pop() {
        let previous = high;
        high = previous + partial;
        low = partial - (high - previous);
        if low != 0.0 {
            break;
        }
    }
    // Round half to even across the remaining partials.
    if partials
        .last()
        .is_some_and(|next| (low < 0.0 && *next < 0.0) || (low > 0.0 && *next > 0.0))
    {
        let doubled = low * 2.0;
        let rounded = high + doubled;
        if doubled == rounded - high {
            high = rounded;
        }
    }
    high
}
