//! Choosing something to watch at random, leaning towards what the user already watches.

/// A small random number generator (splitmix64): the same seed gives the same sequence.
pub struct Rng(u64);

impl Rng {
    pub fn new(seed: u64) -> Rng {
        Rng(seed)
    }

    /// The same text always gives the same sequence.
    pub fn from_text(text: &str) -> Rng {
        Rng(text.bytes().fold(0xcbf29ce484222325, |h, b| (h ^ b as u64).wrapping_mul(0x100000001b3)))
    }

    pub fn random() -> Rng {
        Rng(uuid::Uuid::new_v4().as_u128() as u64)
    }

    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e3779b97f4a7c15);
        let z = (self.0 ^ (self.0 >> 30)).wrapping_mul(0xbf58476d1ce4e5b9);
        let z = (z ^ (z >> 27)).wrapping_mul(0x94d049bb133111eb);
        z ^ (z >> 31)
    }

    /// 0..n (0 when `n` is 0).
    pub fn below(&mut self, n: usize) -> usize {
        (self.next() % n.max(1) as u64) as usize
    }

    pub fn shuffle<T>(&mut self, v: &mut [T]) {
        for i in (1..v.len()).rev() {
            v.swap(i, self.below(i + 1));
        }
    }
}

/// How often each genre turns up in the user's titles; a favourite counts three times.
pub fn genre_weights<'a>(titles: impl Iterator<Item = (&'a [String], bool)>) -> Vec<(String, usize)> {
    let mut out: Vec<(String, usize)> = Vec::new();
    for (genres, favourite) in titles {
        let w = if favourite { 3 } else { 1 };
        for g in genres {
            match out.iter_mut().find(|(n, _)| n == g) {
                Some(e) => e.1 += w,
                None => out.push((g.clone(), w)),
            }
        }
    }
    out
}

/// The genre to pick from this time, or None for anything at all: one spin in three, and whenever nothing is known.
pub fn spin_genre(weights: &[(String, usize)], rng: &mut Rng) -> Option<String> {
    let total: usize = weights.iter().map(|w| w.1).sum();
    if total == 0 || rng.below(3) == 0 {
        return None;
    }
    let mut at = rng.below(total);
    for (g, w) in weights {
        if at < *w {
            return Some(g.clone());
        }
        at -= w;
    }
    None
}

/// Which of the candidates (watched already?, came up recently?) to land on. Mostly something not watched yet.
pub fn land_on(candidates: &[(bool, bool)], rng: &mut Rng) -> Option<usize> {
    let rewatch = rng.below(5) == 0;
    let group = |f: &dyn Fn(bool, bool) -> bool| -> Vec<usize> { candidates.iter().enumerate().filter(|(_, (w, r))| f(*w, *r)).map(|(i, _)| i).collect() };
    let groups = [group(&|w, r| !r && (rewatch || !w)), group(&|_, r| !r), group(&|_, _| true)];
    let best = groups.iter().find(|g| !g.is_empty())?;
    Some(best[rng.below(best.len())])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn genres_follow_what_is_watched_and_favourites_count_more() {
        let (a, b) = (vec!["Drama".to_string(), "Crime".to_string()], vec!["Drama".to_string()]);
        let w = genre_weights([(a.as_slice(), false), (b.as_slice(), true)].into_iter());
        assert_eq!(w, [("Drama".to_string(), 4), ("Crime".to_string(), 1)]);
        let mut rng = Rng::new(7);
        let (mut drama, mut crime, mut any) = (0, 0, 0);
        for _ in 0..3000 {
            match spin_genre(&w, &mut rng).as_deref() {
                Some("Drama") => drama += 1,
                Some(_) => crime += 1,
                None => any += 1,
            }
        }
        assert!(drama > crime * 3 && crime > 200, "{drama} {crime}");
        assert!((800..1200).contains(&any), "{any}");
        assert_eq!(spin_genre(&[], &mut rng), None);
    }

    #[test]
    fn lands_on_something_new_when_it_can() {
        let mut rng = Rng::new(1);
        assert_eq!(land_on(&[], &mut rng), None);
        for _ in 0..200 {
            assert_ne!(land_on(&[(false, true), (true, false), (false, false)], &mut rng), Some(0), "just had that one");
        }
        assert_eq!(land_on(&[(true, false)], &mut rng), Some(0), "a watched title beats nothing");
        assert_eq!(land_on(&[(true, true)], &mut rng), Some(0));
    }

    #[test]
    fn the_same_text_shuffles_the_same_way() {
        let order = |t: &str| {
            let mut v: Vec<u32> = (0..20).collect();
            Rng::from_text(t).shuffle(&mut v);
            v
        };
        assert_eq!(order("ann"), order("ann"));
        assert_ne!(order("ann"), order("bo"));
    }
}
