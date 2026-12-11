// Port of renderer/src/parser/utils.ts

/// `combinations`: all subsets (as index lists) of `0..n`, in the order of the TS `reduce`.
pub fn combinations(n: usize) -> Vec<Vec<usize>> {
    let mut acc: Vec<Vec<usize>> = vec![vec![]];
    for curr in 0..n {
        let extra: Vec<Vec<usize>> = acc
            .iter()
            .map(|a| {
                let mut v = a.clone();
                v.push(curr);
                v
            })
            .collect();
        acc.extend(extra);
    }
    acc
}

/// `avg`
pub fn avg(arr: &[f64]) -> f64 {
    arr.iter().fold(0.0, |a, b| a + b) / arr.len() as f64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn combinations_order() {
        assert_eq!(combinations(2), vec![vec![], vec![0], vec![1], vec![0, 1]]);
        assert_eq!(avg(&[1.0, 2.0]), 1.5);
    }
}
