//! The bell at the top right: notifications plugins send, newest first.

use std::rc::Rc;
use std::time::{Duration, Instant};

use gpui::{App, AppContext, Context, Entity, Global, Hsla, SharedString, Window};

use crate::theme::Theme;
use crate::workspace::Workspace;

type OnOpen = Rc<dyn Fn(&mut Workspace, &mut Window, &mut Context<Workspace>)>;

/// Kept this many; the oldest go first.
const KEEP: usize = 50;

pub struct Notification {
    pub(crate) title: SharedString,
    pub(crate) body: Option<SharedString>,
    pub(crate) color: Hsla,
    pub(crate) on_open: Option<OnOpen>,
}

impl Notification {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self {
            title: title.into(),
            body: None,
            color: Theme::accent(),
            on_open: None,
        }
    }

    /// A second line, cut to fit.
    pub fn body(mut self, body: impl Into<SharedString>) -> Self {
        self.body = Some(body.into());
        self
    }

    /// The dot's color, such as `Theme::warning()` for something to check.
    pub fn color(mut self, color: Hsla) -> Self {
        self.color = color;
        self
    }

    /// What clicking it does, in the window it was clicked in.
    pub fn on_open(
        mut self,
        f: impl Fn(&mut Workspace, &mut Window, &mut Context<Workspace>) + 'static,
    ) -> Self {
        self.on_open = Some(Rc::new(f));
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct NotificationId(pub(crate) u64);

pub(crate) struct Entry {
    pub id: NotificationId,
    pub n: Notification,
    pub at: Instant,
    pub opened: bool,
}

/// The app's notifications, shared by its windows.
#[derive(Default)]
pub(crate) struct Center {
    pub entries: Vec<Entry>,
    /// Arrived since the list was last open.
    pub unseen: usize,
    next: u64,
}

struct GlobalCenter(Entity<Center>);

impl Global for GlobalCenter {}

pub(crate) fn center(cx: &mut App) -> Entity<Center> {
    if let Some(c) = cx.try_global::<GlobalCenter>() {
        return c.0.clone();
    }
    let c = cx.new(|_| Center::default());
    cx.set_global(GlobalCenter(c.clone()));
    c
}

/// Adds a notification to the bell in every window.
pub fn notify(n: Notification, cx: &mut App) -> NotificationId {
    center(cx).update(cx, |c, cx| {
        let id = NotificationId(c.next);
        c.next += 1;
        c.entries.insert(
            0,
            Entry {
                id,
                n,
                at: Instant::now(),
                opened: false,
            },
        );
        c.entries.truncate(KEEP);
        c.unseen += 1;
        cx.notify();
        id
    })
}

/// Takes one back, such as a request that was answered some other way.
pub fn dismiss(id: NotificationId, cx: &mut App) {
    center(cx).update(cx, |c, cx| {
        let Some(ix) = c.entries.iter().position(|e| e.id == id) else {
            return;
        };
        c.entries.remove(ix);
        // the unseen ones are the newest
        if ix < c.unseen {
            c.unseen -= 1;
        }
        cx.notify();
    });
}

impl Center {
    pub fn seen(&mut self, cx: &mut Context<Self>) {
        if self.unseen > 0 {
            self.unseen = 0;
            cx.notify();
        }
    }

    pub fn clear(&mut self, cx: &mut Context<Self>) {
        self.entries.clear();
        self.unseen = 0;
        cx.notify();
    }

    /// Marks it opened and hands back what to run.
    pub fn open(&mut self, id: NotificationId, cx: &mut Context<Self>) -> Option<OnOpen> {
        let e = self.entries.iter_mut().find(|e| e.id == id)?;
        e.opened = true;
        cx.notify();
        e.n.on_open.clone()
    }
}

pub(crate) fn ago(d: Duration) -> String {
    let m = d.as_secs() / 60;
    match m {
        0 => "now".into(),
        1..=59 => format!("{m} min"),
        60..=1439 => format!("{} h", m / 60),
        _ => format!("{} d", m / 1440),
    }
}

/// One line of the list. The UI font is monospaced, and gpui leaves the
/// text clipped without an ellipsis here, so it's cut by characters.
pub(crate) fn fit(text: &str) -> String {
    const MAX: usize = 38;
    if text.chars().count() <= MAX {
        return text.to_string();
    }
    text.chars().take(MAX - 1).collect::<String>() + "…"
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn times_and_lines_stay_short() {
        assert_eq!(ago(Duration::from_secs(20)), "now");
        assert_eq!(ago(Duration::from_secs(5 * 60)), "5 min");
        assert_eq!(ago(Duration::from_secs(3 * 3600)), "3 h");
        assert_eq!(ago(Duration::from_secs(2 * 86400)), "2 d");
        assert_eq!(
            fit("They can send you queries"),
            "They can send you queries"
        );
        let long = fit("CEMS 7292 DB (241) · Refund totals for Dec audit");
        assert_eq!(long.chars().count(), 38);
        assert!(long.ends_with('…'));
    }
}
