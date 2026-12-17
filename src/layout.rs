/// Groups boxes into lines, top to bottom, each one left to right.
/// `bbox` gives `[x0, y0, x1, y1]`.
pub(crate) fn into_lines<T>(mut items: Vec<T>, bbox: impl Fn(&T) -> [f32; 4]) -> Vec<Vec<T>> {
    let middle = |b: [f32; 4]| (b[1] + b[3]) / 2.0;
    items.sort_by(|a, b| middle(bbox(a)).total_cmp(&middle(bbox(b))));
    let mut lines: Vec<Vec<T>> = vec![];
    for item in items {
        let current = bbox(&item);
        if let Some(line) = lines.last_mut() {
            let first = bbox(&line[0]);
            if middle(current) - middle(first) < (first[3] - first[1]) * 0.35 {
                line.push(item);
                continue;
            }
        }
        lines.push(vec![item]);
    }
    for line in &mut lines {
        line.sort_by(|a, b| bbox(a)[0].total_cmp(&bbox(b)[0]));
    }
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn groups_by_height_and_orders_left_to_right() {
        let boxes = vec![[50.0, 1.0, 60.0, 11.0], [0.0, 20.0, 10.0, 30.0], [0.0, 0.0, 10.0, 10.0]];
        let lines = into_lines(boxes, |b| *b);
        assert_eq!(lines.len(), 2);
        assert_eq!(lines[0][0][0], 0.0);
        assert_eq!(lines[0][1][0], 50.0);
    }
}
