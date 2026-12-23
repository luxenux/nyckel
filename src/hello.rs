//! What Nyckel says when it opens: something kind that fits the time of day.
use crate::diary::Moment;

/// The day of the week, with Sunday as 0.
fn weekday(m: &Moment) -> u32 { let t = [0, 3, 2, 5, 0, 3, 5, 1, 4, 6, 2, 4]; let y = m.year - (m.month < 3) as i32; (y + y / 4 - y / 100 + y / 400 + t[(m.month.clamp(1, 12) - 1) as usize] + m.day as i32).rem_euclid(7) as u32 }

/// A greeting and a line to go with it. `seed` picks among them and stays the same while the app is open, `last` is the
/// album that was on most recently, and without one this is somebody's first visit.
pub fn hello(m: &Moment, seed: u32, last: Option<&str>) -> (&'static str, String) {
    let Some(last) = last else { return ("Welcome! I'm glad you're here :)", "This is all your music. Press play on anything that makes you smile.".into()) };
    let day = weekday(m); let (heads, lines): (&[&str], &[&str]) = match m.hour {
        5..=11 => (&["Good morning :)", "Good morning :)", "Morning, sunshine :)", "Hey, good morning"], &["New day, fresh start. What shall we wake up to?", "No rush. Let's ease into it with something you love.", "Whatever today brings, it gets a good soundtrack.", "You showed up, and that's already a good start.", "First a song, then the rest of the world."]),
        12..=17 => (&["Good afternoon :)", "Good afternoon :)", "Hey, you :)", "Good to see you :)"], &["I hope the day is being kind to you.", "You've come this far today. That deserves a song.", "Take a breath. This one's just for you.", "Got a minute? Your favourites missed you.", "Whatever you're up to, I'm in."]),
        18..=22 => (&["Good evening :)", "Good evening :)", "There you are :)", "Hey, nice to see you"], &["You did enough today. Now for something nice.", "Put your feet up, I'll take care of the music.", "However today went, this part is yours.", "Let's make the evening a good one.", "Turn it up, or turn it down. Both are perfect."]),
        _ => (&["Up late? Me too.", "Up late? Me too.", "Still awake? Same here :)", "Hey, night owl :)"], &["Songs sound better when the world is quiet.", "Stay as long as you like. I'm not going anywhere.", "Can't sleep? Let's find something soft.", "Just you, me and the music.", "Tomorrow can wait for one more song."]),
    };
    let special = match (m.month, m.day, m.hour) { (1, 1, _) => Some(("Happy New Year :)", "I hope it's full of songs you haven't met yet.")), (12, 31, 18..) => Some(("One last night of the year :)", "You made it through all of it. Let's play it out properly.")), _ => None };
    if let Some((a, b)) = special { return (a, b.into()) }
    let n = seed as usize; let head = match (day, m.hour, n % 2) { (5, 15..=22, 0) => "It's Friday :)", (0 | 6, 7..=17, 0) => "Happy weekend :)", (1, 5..=11, 0) => "Monday. We've got this :)", _ => heads[n / 2 % heads.len()] };
    // Now and then it remembers what was on.
    let line = if n % 5 == 0 && !last.is_empty() && last.chars().count() <= 40 { format!("Shall we go on with {last}, or try something new?") } else { lines[n / 7 % lines.len()].into() }; (head, line)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn at(year: i32, month: u32, day: u32, hour: u32) -> Moment { Moment { year, month, day, hour, min: 0 } }

    #[test]
    fn knows_the_day() { for (y, m, d, w) in [(2026, 12, 23, 3), (2024, 2, 29, 4), (2027, 1, 1, 5), (2000, 1, 1, 6)] { assert_eq!(weekday(&at(y, m, d, 9)), w, "{y}-{m}-{d}") } }
    #[test]
    fn greets_by_the_clock() {
        let said = |h| (0..200).map(|s| hello(&at(2026, 12, 23, h), s, Some("Blue")).0).collect::<std::collections::HashSet<_>>(); assert!(said(8).contains("Good morning :)") && said(14).contains("Good afternoon :)") && said(20).contains("Good evening :)") && said(1).contains("Up late? Me too.") && said(23).contains("Up late? Me too."));
        for h in 0..24 { for d in 21..28 { for s in 0..200 { let (a, b) = hello(&at(2026, 12, d, h), s, Some("Blue")); assert!((5..=36).contains(&a.len()) && b.ends_with(['.', '?']) && format!("{a}{b}").is_ascii(), "{a} {b}") } } }
        assert!(hello(&at(2026, 12, 23, 8), 3, None).0.starts_with("Welcome")); assert_eq!(hello(&at(2027, 1, 1, 0), 9, Some("Blue")).0, "Happy New Year :)");
    }
}
