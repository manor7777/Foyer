//! "Play next": titles lined up to follow what is playing. Chosen from the mini player's side of the app (a title's
//! page or a poster's menu) or sent by the server's remote control. They play in the order they were added, ahead of
//! the next episode, and even with autoplay off, because they were asked for. Closing the player clears them.
//!
//! Lock order: `SKIP` may be held when taking `QUEUE`, never the other way round.

use super::*;
use std::collections::VecDeque;

#[derive(Clone, Debug, PartialEq)]
pub struct Queued {
    pub id: String,
    /// Empty when the server's remote control queued it (it only sends ids).
    pub title: String,
}

impl Queued {
    pub fn untitled(id: String) -> Self {
        Queued { id, title: String::new() }
    }
}

static QUEUE: Mutex<VecDeque<Queued>> = Mutex::new(VecDeque::new());

pub fn peek() -> Option<Queued> {
    QUEUE.lock().unwrap().front().cloned()
}

/// Takes the next title out, to be played now.
pub fn pop() -> Option<Queued> {
    let q = QUEUE.lock().unwrap().pop_front()?;
    *OPENING.lock().unwrap() = Some(q.id.clone());
    Some(q)
}

/// The queued title on its way to the player.
static OPENING: Mutex<Option<String>> = Mutex::new(None);

/// Whether the title about to open came from the queue, and so carries on from its saved position: starting it from the
/// beginning would lose the place in something half watched. (The next episode of a series does start afresh.)
pub fn from_queue(id: &str) -> bool {
    OPENING.lock().unwrap().take().as_deref() == Some(id)
}

pub fn is_empty() -> bool {
    QUEUE.lock().unwrap().is_empty()
}

pub fn clear() {
    QUEUE.lock().unwrap().clear();
    *OPENING.lock().unwrap() = None;
}

/// The server's "play next" / "add to queue", and the rest of a list it asked to be played.
pub fn add_remote(ids: impl DoubleEndedIterator<Item = String>, first: bool) {
    let mut q = QUEUE.lock().unwrap();
    if first {
        ids.rev().for_each(|id| q.push_front(Queued::untitled(id)));
    } else {
        q.extend(ids.map(Queued::untitled));
    }
}

/// Lines a title up, or takes it out again if it is there already. Returns its place (1 = next), or None if removed.
fn toggle(q: &mut VecDeque<Queued>, item: Queued) -> Option<usize> {
    if let Some(i) = q.iter().position(|x| x.id == item.id) {
        q.remove(i);
        return None;
    }
    q.push_back(item);
    Some(q.len())
}

/// Shows the queue as it is now: the buttons' labels, the mini player's "Next" line and the player's Next button.
/// Call on the UI thread.
pub fn show(ui: &AppWindow) {
    let more_episodes = SKIP.lock().unwrap().next_ep.is_some();
    let (count, title) = {
        let q = QUEUE.lock().unwrap();
        (q.len(), q.front().map(|f| f.title.clone()).unwrap_or_default())
    };
    let g = ui.global::<QueueUi>();
    g.set_count(count as i32);
    g.set_next_title(title.into());
    g.set_rev(g.get_rev().wrapping_add(1));
    ui.set_player_has_next(count > 0 || more_episodes);
}

/// `show`, from any thread.
pub fn show_later(weak: &Weak<AppWindow>) {
    let _ = weak.upgrade_in_event_loop(|ui| show(&ui));
}

/// What is playing now (None: nothing, or live TV, which nothing can follow). Call from any thread.
pub fn now_playing(weak: &Weak<AppWindow>, id: Option<String>) {
    let _ = weak.upgrade_in_event_loop(move |ui| {
        let g = ui.global::<QueueUi>();
        g.set_on(id.is_some());
        g.set_now_id(id.unwrap_or_default().into());
        show(&ui);
    });
}

pub fn wire(ui: &AppWindow, ctx: &Ctx) {
    let g = ui.global::<QueueUi>();
    g.on_has(|id, _| QUEUE.lock().unwrap().iter().any(|q| q.id == id.as_str()));
    let c = ctx.clone();
    g.on_toggle(move |id, title| {
        let Some(ui) = c.ui.upgrade() else { return };
        // The film can end between the menu opening and the press.
        if id.is_empty() || !ui.global::<QueueUi>().get_on() {
            return;
        }
        let place = toggle(&mut QUEUE.lock().unwrap(), Queued { id: id.to_string(), title: title.to_string() });
        show(&ui);
        c.show_toast(&ui, match place {
            None => format!("Removed from the queue: {title}"),
            Some(1) => format!("Plays next: {title}"),
            Some(n) => format!("Added to the queue, number {n}: {title}"),
        });
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn film(id: &str) -> Queued {
        Queued { id: id.into(), title: format!("Film {id}") }
    }

    #[test]
    fn titles_play_in_the_order_they_were_added() {
        let mut q = VecDeque::new();
        assert_eq!(toggle(&mut q, film("2")), Some(1));
        assert_eq!(toggle(&mut q, film("3")), Some(2));
        assert_eq!(q.iter().map(|x| x.id.as_str()).collect::<Vec<_>>(), ["2", "3"]);
    }

    #[test]
    fn choosing_a_queued_title_again_takes_it_out() {
        let mut q = VecDeque::from([film("2"), film("3")]);
        assert_eq!(toggle(&mut q, film("2")), None);
        assert_eq!(q, [film("3")]);
    }

    #[test]
    fn next_goes_to_the_queue_before_the_next_episode() {
        {
            let mut k = SKIP.lock().unwrap();
            k.eps = vec![("e1".into(), "One".into()), ("e2".into(), "Two".into())];
            k.cur = 0;
            k.live = true;
            k.quit_sent = false;
        }
        add_remote(["b".to_string(), "c".to_string()].into_iter(), false);
        add_remote(["a".to_string()].into_iter(), true);
        let (tx, rx) = std::sync::mpsc::channel();
        goto_with(&tx, false);
        assert_eq!(SKIP.lock().unwrap().goto.take().as_deref(), Some("a"));
        assert!(from_queue("a"), "a queued title resumes");
        assert!(!from_queue("a"), "only the once");
        assert!(matches!(rx.try_recv(), Ok(player::Control::Quit)));
        assert_eq!(pop().map(|q| q.id).as_deref(), Some("b"));
        assert!(!from_queue("e2"), "the next episode starts from the beginning");
        clear();
        assert!(is_empty());
    }

    #[test]
    fn an_episode_is_only_told_to_stop_once() {
        let mut k = SKIP.lock().unwrap();
        let was = (k.live, k.quit_sent, k.kind);
        (k.live, k.quit_sent, k.kind) = (false, false, 2);
        assert!(!k.leave(), "nothing is playing yet");
        assert!(!k.quit_sent, "the episode that opens next must still show its progress");
        k.live = true;
        assert!(k.leave());
        assert_eq!(k.kind, 0, "the prompt goes away");
        assert!(!k.leave(), "a second press sends nothing");
        (k.live, k.quit_sent, k.kind) = was;
    }
}
