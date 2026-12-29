//! Shuffle: a series, or one season, in random order. Every episode plays once. "Next", "Previous", the "Play next"
//! prompt and autoplay all follow the shuffled order, until the player is closed or something else is started.

use super::*;
use foyer_core::roulette::Rng;

/// Episodes in the order they play: (id, title).
type Order = Vec<(String, String)>;

/// Lined up by the Shuffle button, until its first episode opens. Kept apart from what is playing, because starting it
/// first closes whatever the mini player had open.
static WAITING: Mutex<Option<Order>> = Mutex::new(None);
/// What is playing in shuffled order, and the place reached in it.
static PLAYING: Mutex<Option<(Order, usize)>> = Mutex::new(None);

/// Something starts playing: from here on in shuffled order if the Shuffle button started it.
pub fn begin(id: &str) {
    let order = WAITING.lock().unwrap().take().filter(|o| o.first().is_some_and(|f| f.0 == id));
    *PLAYING.lock().unwrap() = order.map(|o| (o, 0));
}

/// The player closed.
pub fn end() {
    *PLAYING.lock().unwrap() = None;
}

pub fn on() -> bool {
    PLAYING.lock().unwrap().is_some()
}

/// The shuffled order, now that this title opens (None: not shuffling).
pub fn order_at(id: &str, title: &str) -> Option<Order> {
    let mut playing = PLAYING.lock().unwrap();
    let (order, at) = playing.as_mut()?;
    *at = place(order, *at, id, title);
    Some(order.clone())
}

/// Where a title is in the order. One that isn't in it came from "Play next": it goes in after the last one, so the
/// shuffle carries on behind it.
fn place(order: &mut Order, at: usize, id: &str, title: &str) -> usize {
    if let Some(i) = order.iter().position(|e| e.0 == id) {
        return i;
    }
    let i = (at + 1).min(order.len());
    order.insert(i, (id.to_string(), title.to_string()));
    i
}

/// The episodes to shuffle: ones that are there to play, without the specials unless that is all there is.
fn pool(episodes: Vec<Item>, whole_series: bool) -> Vec<Item> {
    let there: Vec<Item> = episodes.into_iter().filter(|e| !e.is_missing()).collect();
    if whole_series && there.iter().any(|e| e.parent_index_number != Some(0)) {
        return there.into_iter().filter(|e| e.parent_index_number != Some(0)).collect();
    }
    there
}

impl Ctx {
    /// The Shuffle button on a series' or season's page.
    pub fn shuffle(&self, id: String, kind: String, series: String) {
        let Some((client, uid)) = self.session() else { return };
        let ctx = self.clone();
        self.rt.spawn(async move {
            let whole = kind == "Series";
            let found = if whole { cached_series(&client, &uid, &id).await } else { client.episodes(&uid, &series, &id).await.ok() };
            let failed = found.is_none();
            let mut episodes = pool(found.unwrap_or_default(), whole);
            Rng::random().shuffle(&mut episodes);
            let order: Order = episodes.iter().map(|e| (e.id.clone(), episode_title(e, ""))).collect();
            let _ = slint::invoke_from_event_loop(move || {
                let Some(ui) = ctx.ui.upgrade() else { return };
                // Gone elsewhere, or something else opened, while the episodes were on their way.
                if ui.get_detail().id != id.as_str() || ui.get_page() != "detail" || (ui.get_playing() && !ui.get_mini()) {
                    return;
                }
                let Some(first) = order.first().map(|e| e.0.clone()) else {
                    let why = if failed { "Couldn't get the episodes from your server." } else { "There are no episodes to shuffle." };
                    return ctx.show_toast(&ui, why.into());
                };
                *WAITING.lock().unwrap() = Some(order);
                ctx.play(first, false, false);
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn order(ids: &[&str]) -> Order {
        ids.iter().map(|i| (i.to_string(), format!("Episode {i}"))).collect()
    }

    fn ids(o: &Order) -> Vec<&str> {
        o.iter().map(|e| e.0.as_str()).collect()
    }

    fn episode(id: &str, season: i32) -> Item {
        serde_json::from_value(serde_json::json!({ "Id": id, "Name": id, "Type": "Episode", "ParentIndexNumber": season })).unwrap()
    }

    /// One test, because what is playing is shared by the whole app.
    #[test]
    fn only_the_shuffle_button_starts_a_shuffle() {
        *WAITING.lock().unwrap() = Some(order(&["c", "a", "b"]));
        // The mini player's film closes first; that must not lose what is lined up.
        end();
        begin("c");
        assert!(on());
        assert_eq!(ids(&order_at("c", "").unwrap()), ["c", "a", "b"]);
        assert_eq!(ids(&order_at("a", "").unwrap()), ["c", "a", "b"]);
        end();
        assert!(order_at("b", "").is_none());
        // Something else opened instead: plays as usual, and nothing is left lined up.
        *WAITING.lock().unwrap() = Some(order(&["c", "a", "b"]));
        begin("film");
        assert!(!on());
        begin("c");
        assert!(!on());
    }

    #[test]
    fn the_shuffle_carries_on_after_a_queued_title() {
        let mut o = order(&["c", "a", "b"]);
        assert_eq!(place(&mut o, 0, "a", ""), 1);
        assert_eq!(place(&mut o, 1, "film", "A film"), 2);
        assert_eq!(ids(&o), ["c", "a", "film", "b"]);
        // Opened again (a change of quality): still there once.
        assert_eq!(place(&mut o, 2, "film", "A film"), 2);
        assert_eq!(o.len(), 4);
    }

    #[test]
    fn specials_stay_out_of_a_whole_series() {
        let all = || vec![episode("s", 0), episode("a", 1), episode("b", 2)];
        let left = |v: Vec<Item>| v.into_iter().map(|e| e.id).collect::<Vec<_>>();
        assert_eq!(left(pool(all(), true)), ["a", "b"]);
        assert_eq!(left(pool(vec![episode("s", 0)], true)), ["s"], "unless there is nothing else");
        assert_eq!(left(pool(vec![episode("s", 0)], false)), ["s"], "or their own season was chosen");
    }

    #[test]
    fn every_episode_plays_once() {
        let mut v: Vec<usize> = (0..300).collect();
        Rng::new(7).shuffle(&mut v);
        assert_ne!(v, (0..300).collect::<Vec<_>>());
        v.sort();
        assert_eq!(v, (0..300).collect::<Vec<_>>());
    }
}
