//! Numbers as people say them. Speech engines write "twenty minutes" as "20 minutes", so a
//! search must treat the two as the same. Covers English whole numbers up to 999,999 and years.

const SMALL: [&str; 20] = [
    "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven", "twelve",
    "thirteen", "fourteen", "fifteen", "sixteen", "seventeen", "eighteen", "nineteen",
];
const TENS: [&str; 8] = ["twenty", "thirty", "forty", "fifty", "sixty", "seventy", "eighty", "ninety"];

/// The most words that one number takes: "nine hundred and ninety nine thousand nine hundred and ninety nine".
pub const LONGEST: usize = 11;

/// Every word that can be part of a spoken number.
pub fn names() -> impl Iterator<Item = &'static str> {
    SMALL.into_iter().chain(TENS).chain(["hundred", "thousand", "oh"])
}

fn say(n: u32, and: bool, out: &mut Vec<&'static str>) {
    match n {
        0..=19 => out.push(SMALL[n as usize]),
        20..=99 => {
            out.push(TENS[n as usize / 10 - 2]);
            let rest = n % 10;
            if rest > 0 {
                say(rest, and, out);
            }
        }
        _ => {
            let (unit, name) = if n < 1000 { (100, "hundred") } else { (1000, "thousand") };
            say(n / unit, and, out);
            out.push(name);
            let rest = n % unit;
            if rest > 0 {
                if and && rest < 100 {
                    out.push("and");
                }
                say(rest, and, out);
            }
        }
    }
}

/// The ways to say a number written in digits.
pub fn spoken(digits: &str) -> Vec<Vec<&'static str>> {
    let whole = digits.len() <= 6 && digits.bytes().all(|b| b.is_ascii_digit()) && (digits == "0" || !digits.starts_with('0'));
    let Some(n) = digits.parse::<u32>().ok().filter(|_| whole) else { return Vec::new() };
    let mut ways = Vec::new();
    for and in [false, true] {
        let mut way = Vec::new();
        say(n, and, &mut way);
        if way.len() > 1 && way[0] == "one" && ["hundred", "thousand"].contains(&way[1]) {
            let mut other = way.clone();
            other[0] = "a";
            ways.push(other);
        }
        ways.push(way);
    }
    let (high, low) = (n / 100, n % 100);
    if (11..=99).contains(&high) && high % 10 + low > 0 {
        let mut way = Vec::new();
        say(high, false, &mut way);
        match low {
            0 => way.push("hundred"),
            1..=9 => way.push("oh"),
            _ => {}
        }
        if low > 0 {
            say(low, false, &mut way);
        }
        ways.push(way);
    }
    ways.sort();
    ways.dedup();
    ways
}

/// The digits for a number in words, or None if the words are not exactly one number.
pub fn digits(words: &[&str]) -> Option<String> {
    let add = |words: &[&str]| {
        let (mut total, mut part) = (0u32, 0u32);
        for word in words {
            let small = SMALL.iter().position(|s| s == word).or_else(|| Some(TENS.iter().position(|t| t == word)? * 10 + 20));
            match (*word, small) {
                (_, Some(n)) => part += n as u32,
                ("a", _) => part += 1,
                ("and" | "oh", _) => {}
                ("hundred", _) => part *= 100,
                ("thousand", _) => (total, part) = (total + part * 1000, 0),
                _ => return None,
            }
        }
        Some(total + part)
    };
    if words.len() > LONGEST {
        return None;
    }
    // Sums are only guesses: "two five" adds up to 7. Saying the guess aloud must give the words back.
    let years = (1..words.len()).filter_map(|cut| Some(add(&words[..cut])? * 100 + add(&words[cut..])?));
    add(words).into_iter().chain(years).map(|n| n.to_string()).find(|d| spoken(d).iter().any(|way| way == words))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn numbers_read_the_same_both_ways() {
        for n in (0..=3000).chain([9_999, 10_000, 99_999, 100_000, 505_050, 999_999]) {
            for way in spoken(&n.to_string()) {
                assert!(way.len() <= LONGEST);
                assert_eq!(digits(&way), Some(n.to_string()), "{way:?}");
            }
        }
        let read = |s: &str| digits(&s.split(' ').collect::<Vec<_>>());
        assert_eq!(read("nineteen ninety five").as_deref(), Some("1995"));
        assert_eq!(read("twenty twenty six").as_deref(), Some("2026"));
        assert_eq!(read("a hundred and five").as_deref(), Some("105"));
        for not in ["two five", "five twenty", "hundred", "and", "a", "oh", "twenty eleven hundred", "one camera"] {
            assert_eq!(read(not), None, "{not}");
        }
        assert!(spoken("007").is_empty() && spoken("1234567").is_empty() && spoken("mp3").is_empty());
    }
}
