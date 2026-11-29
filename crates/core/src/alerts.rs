//! What each title may alert about: the choices made on the Manage alerts page.

use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Clone, Copy, PartialEq, Debug, Default)]
pub enum Alert {
    /// Each new episode, or batch of them.
    Every,
    /// When it first arrives.
    Once,
    /// When a whole season is in.
    Season,
    #[default]
    Never,
}

/// The user's choice for one title. Requested titles are known by their TMDB number, library titles by
/// item id; a requested title gets both once it is in the library.
#[derive(Serialize, Deserialize, Clone, Default, Debug)]
#[serde(default)]
pub struct TitleRule {
    pub tv: bool,
    pub tmdb: i64,
    pub item: String,
    pub name: String,
    pub alert: Alert,
}

impl TitleRule {
    pub fn is(&self, tv: bool, tmdb: i64, item: &str) -> bool {
        (tmdb > 0 && self.tmdb == tmdb && self.tv == tv) || (!item.is_empty() && self.item == item)
    }
}

/// Whether a look at a requested series announces its new episodes as a batch. `present` counts the
/// requested seasons' episodes in the library, `new` those not seen before. (Whole seasons are separate.)
pub fn announces_batch(alert: Alert, new: usize, present: usize) -> bool {
    match alert {
        Alert::Every => new > 0,
        // All of them new: this is the first anything of the request has arrived.
        Alert::Once => new > 0 && new == present,
        Alert::Season | Alert::Never => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn announces_only_what_was_chosen() {
        assert!(announces_batch(Alert::Once, 12, 12));
        assert!(!announces_batch(Alert::Once, 11, 23));
        assert!(announces_batch(Alert::Every, 11, 23));
        assert!(!announces_batch(Alert::Every, 0, 23));
        assert!(!announces_batch(Alert::Never, 12, 12) && !announces_batch(Alert::Season, 12, 12));
    }

    #[test]
    fn a_rule_matches_by_tmdb_or_library_item() {
        let r = TitleRule { tv: true, tmdb: 5, item: "9".into(), ..Default::default() };
        assert!(r.is(true, 5, "") && r.is(true, 0, "9"));
        assert!(!r.is(false, 5, "") && !r.is(true, 0, ""));
    }
}
