use super::*;

fn sum(numbers: &[f64]) -> String {
    let mut sum = Sum::default();
    numbers.iter().for_each(|number| sum.add(*number));
    sum.words()
}

#[test]
fn numbers_are_added_up_as_somebody_does_with_a_pencil() {
    for (numbers, says) in [
        (&[0.1, 0.2][..], "0.3"),
        (&[99.99, 99.99, 99.99], "299.97"),
        (&[1.5, -1.5], "0"),
        (&[-0.25, 0.05], "-0.2"),
        (&[], "0"),
        (&[1200.0], "1200"),
        // A number of a book, and the largest whole numbers that a cell holds as they are.
        (&[9_783_161_484_100.0, 1.0], "9783161484101"),
        (
            &[9_007_199_254_740_991.0, 9_007_199_254_740_991.0],
            "18014398509481982",
        ),
    ] {
        assert_eq!(sum(numbers), says, "{numbers:?}");
    }
    // What is no whole number of billionths, or too large, is said to be about right.
    assert_eq!(sum(&[1e-12, 1.0]), "about 1.000000000001");
    assert!(sum(&[1e300, 1.0]).starts_with("about 1"));
}

#[test]
fn a_part_of_the_rows_is_called_that() {
    let read = |rows| Totals {
        of_all: Group {
            rows,
            sum: Sum::default(),
        },
        ..Totals::default()
    };
    assert_eq!(read(5).in_part(5), None);
    let told = read(5000).in_part(5001).unwrap();
    assert!(
        told.contains("first 5000 rows alone") && told.contains("5001"),
        "{told}"
    );
}
