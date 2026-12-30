//! Days of a month, as rows of weeks.

/// 0 = Sunday, for any date after 1752.
pub fn weekday(y: i32, m: i32, d: i32) -> i32 {
    let y = if m < 3 { y - 1 } else { y };
    (y + y / 4 - y / 100 + y / 400 + [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4][m as usize - 1] + d) % 7
}

pub fn length(y: i32, m: i32) -> i32 {
    match m {
        4 | 6 | 9 | 11 => 30,
        2 if (y % 4 == 0 && y % 100 != 0) || y % 400 == 0 => 29,
        2 => 28,
        _ => 31,
    }
}

/// `by` months after a month.
pub fn shift(y: i32, m: i32, by: i32) -> (i32, i32) {
    let n = y * 12 + m - 1 + by;
    (n.div_euclid(12), n.rem_euclid(12) + 1)
}

/// Six weeks of (day, whether it's in this month). `first` is the day a week
/// starts with, 0 = Sunday.
pub fn weeks(y: i32, m: i32, first: i32) -> Vec<[(i32, bool); 7]> {
    let lead = (weekday(y, m, 1) - first).rem_euclid(7);
    let (py, pm) = shift(y, m, -1);
    let (len, before) = (length(y, m), length(py, pm));
    (0..6)
        .map(|w| {
            std::array::from_fn(|k| match w * 7 + k as i32 - lead + 1 {
                d if d < 1 => (before + d, false),
                d if d > len => (d - len, false),
                d => (d, true),
            })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn months_are_right() {
        assert_eq!((weekday(2026, 12, 29), weekday(2000, 2, 29), weekday(2024, 1, 1)), (2, 2, 1));
        assert_eq!((length(2024, 2), length(2100, 2), length(2000, 2), length(2026, 11)), (29, 28, 29, 30));
        assert_eq!((shift(2026, 12, 1), shift(2026, 1, -1), shift(2026, 5, -17)), ((2027, 1), (2025, 12), (2024, 12)));
        let w = weeks(2026, 12, 1);
        // 1 December 2026 is a Tuesday, so a Monday week starts in November.
        assert_eq!((w[0][0], w[0][1], w[4][3], w[4][4]), ((30, false), (1, true), (31, true), (1, false)));
        assert_eq!(weeks(2026, 2, 0)[0][0], (1, true));
    }
}
