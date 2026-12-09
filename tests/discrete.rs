use adars::{DArray, Discrete, RangedI8, RangedU8};

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Discrete)]
enum Day {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Discrete)]
enum Light {
    Red,
    Green,
}

/// Checks the `Discrete` contract: `index` and `from_index` are inverse and
/// agree with `Ord`.
fn check_contract<T: Discrete + core::fmt::Debug>() {
    let all: Vec<T> = T::range().collect();
    assert_eq!(all.len(), T::COUNT);
    for (i, v) in all.iter().enumerate() {
        assert_eq!(v.index(), i);
        assert_eq!(T::from_index(i), Some(*v));
    }
    assert!(
        all.windows(2).all(|w| w[0] < w[1]),
        "Ord disagrees with index"
    );
    assert_eq!(T::from_index(T::COUNT), None);
}

#[test]
fn contract_holds_everywhere() {
    check_contract::<Day>();
    check_contract::<bool>();
    check_contract::<u8>();
    check_contract::<i8>();
    check_contract::<RangedI8<-5, 5>>();
    check_contract::<RangedU8<10, 20>>();
    check_contract::<(Light, Day)>();
    check_contract::<(bool, Light, RangedU8<1, 3>)>();
}

#[test]
fn enum_attributes() {
    assert_eq!(Day::COUNT, 7);
    assert_eq!(Day::first(), Day::Mon);
    assert_eq!(Day::last(), Day::Sun);
    assert_eq!(Day::Mon.succ(), Some(Day::Tue));
    assert_eq!(Day::Mon.pred(), None);
    assert_eq!(Day::Sun.succ(), None);
    assert_eq!(Day::Thu.index(), 3);
    assert_eq!(Day::from_index(4), Some(Day::Fri));
}

#[test]
fn ranges_are_inclusive_and_reversible() {
    let week: Vec<_> = Day::Mon.to(Day::Fri).collect();
    assert_eq!(week, [Day::Mon, Day::Tue, Day::Wed, Day::Thu, Day::Fri]);
    assert_eq!(Day::Fri.to(Day::Mon).count(), 0);
    assert_eq!(
        Day::Sat.to(Day::Sun).rev().collect::<Vec<_>>(),
        [Day::Sun, Day::Sat]
    );
    assert_eq!(Day::range().len(), 7);
    assert!(Day::Mon.to(Day::Fri).contains(Day::Wed));
    assert!(!Day::Mon.to(Day::Fri).contains(Day::Sat));
}

#[test]
fn ranged_integers_are_discrete() {
    type Floor = RangedI8<-2, 10>;
    assert_eq!(Floor::COUNT, 13);
    assert_eq!(Floor::first(), -2);
    assert_eq!(Floor::lit::<0>().index(), 2);
    assert_eq!(Floor::LAST.succ(), None);
}

#[test]
fn darray_indexing_and_slices() {
    let mut hours: DArray<Day, u32, 7> = DArray::default();
    for d in Day::Mon.to(Day::Fri) {
        hours[d] = 8;
    }
    hours[Day::Sat] = 3;
    assert_eq!(hours.slice(Day::Mon.to(Day::Fri)), &[8; 5]);
    assert_eq!(hours.slice(Day::Sun.to(Day::Mon)), &[] as &[u32]);
    assert_eq!(hours.iter().map(|(_, h)| *h).sum::<u32>(), 43);
    let weekend: Vec<_> = hours
        .iter()
        .filter(|(d, _)| *d >= Day::Sat)
        .map(|(d, _)| d)
        .collect();
    assert_eq!(weekend, [Day::Sat, Day::Sun]);

    let doubled = hours.map(|h| h * 2);
    assert_eq!(doubled[Day::Sat], 6);
    assert_eq!(
        format!("{:?}", DArray::<Light, u8, 2>::filled(1)),
        "{Red: 1, Green: 1}"
    );
}

#[test]
fn darray_two_dimensional() {
    type Row = RangedU8<1, 3>;
    type Col = RangedU8<1, 4>;
    let grid =
        DArray::<(Row, Col), u32, 12>::from_fn(|(r, c)| r.get() as u32 * 10 + c.get() as u32);
    assert_eq!(grid[(Row::lit::<2>(), Col::lit::<3>())], 23);
    assert_eq!(grid.as_slice()[0], 11);
    assert_eq!(grid.as_slice()[11], 34);
}
