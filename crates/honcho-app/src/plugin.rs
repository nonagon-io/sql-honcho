//! What another build of the app can add without changing this crate.

use std::rc::Rc;

use gpui::{
    Action, AnyView, App, Context, Entity, Global, Render, SharedString, Subscription, Window,
};

use crate::workspace::Workspace;

pub trait Plugin: 'static {
    /// Runs once at startup, before the first window opens.
    fn init(&self, _cx: &mut App) {}

    /// Side panels for a new window, shown as tabs after Database and
    /// Project.
    fn panels(&self, _window: &mut Window, _cx: &mut App) -> Vec<Panel> {
        Vec::new()
    }

    /// Views shown at the right end of the tab bar, before the bell. Each
    /// draws its own button and hides itself by rendering nothing.
    fn tools(&self, _window: &mut Window, _cx: &mut App) -> Vec<AnyView> {
        Vec::new()
    }

    /// Files for `svg().path(..)`, such as `("pro/people.svg", bytes)`.
    /// Asked once, before the app starts.
    fn assets(&self) -> Vec<(&'static str, &'static [u8])> {
        Vec::new()
    }

    /// Commands for the menus and the command palette. Asked again each
    /// time the menus are rebuilt, so call [`refresh_menus`] when what
    /// [`Command::shown_when`] looks at changes.
    fn commands(&self) -> Vec<Command> {
        Vec::new()
    }
}

/// Which menu a plugin command goes in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Place {
    /// Under About: the app menu on macOS, Help elsewhere.
    App,
    File,
    Edit,
    Connection,
    View,
}

/// A menu item and palette entry. The plugin handles the action itself,
/// with `cx.on_action` in [`Plugin::init`].
pub struct Command {
    pub(crate) label: &'static str,
    pub(crate) place: Place,
    pub(crate) action: fn() -> Box<dyn Action>,
    pub(crate) keys: Option<&'static str>,
    pub(crate) shown: fn(&App) -> bool,
}

impl Command {
    pub fn new(label: &'static str, place: Place, action: fn() -> Box<dyn Action>) -> Self {
        Self {
            label,
            place,
            action,
            keys: None,
            shown: |_| true,
        }
    }

    /// A shortcut that works anywhere in the window, written the way gpui
    /// parses it. "P-" stands for cmd on macOS and ctrl elsewhere, so
    /// "P-alt-s" is ⌥⌘S on a Mac.
    pub fn keys(mut self, keys: &'static str) -> Self {
        self.keys = Some(keys);
        self
    }

    /// Hides the command from the menus and the palette while this is
    /// false. The shortcut stays bound, so the action handler should check
    /// too.
    pub fn shown_when(mut self, shown: fn(&App) -> bool) -> Self {
        self.shown = shown;
        self
    }
}

/// Rebuilds the menus, for when a plugin command's `shown_when` changes.
pub fn refresh_menus(cx: &mut App) {
    cx.set_menus(crate::commands::native_menus(cx));
    let n = cx.try_global::<MenusChanged>().map_or(0, |m| m.0);
    cx.set_global(MenusChanged(n + 1));
}

/// Bumped by [`refresh_menus`], so windows drawing their own menu bar
/// rebuild it.
#[derive(Default)]
pub(crate) struct MenusChanged(usize);

impl Global for MenusChanged {}

type Badge = Box<dyn Fn(&App) -> Option<usize>>;
type Watch = Box<dyn FnOnce(&mut Context<Workspace>) -> Subscription>;

/// A tab in the sidebar.
pub struct Panel {
    pub(crate) label: SharedString,
    pub(crate) view: AnyView,
    badge: Badge,
    watch: Option<Watch>,
}

impl Panel {
    pub fn new<V: Render>(label: impl Into<SharedString>, view: Entity<V>) -> Self {
        let watched = view.clone();
        Self {
            label: label.into(),
            view: view.into(),
            badge: Box::new(|_| None),
            // the badge lives in the workspace's tab bar, so it has to
            // redraw when the panel changes
            watch: Some(Box::new(move |cx| {
                cx.observe(&watched, |_, _, cx| cx.notify())
            })),
        }
    }

    /// A count shown next to the label while it's above zero, such as
    /// requests waiting. `V` is the panel's view type.
    pub fn badge<V: 'static>(mut self, count: impl Fn(&V) -> usize + 'static) -> Self {
        let view = self
            .view
            .clone()
            .downcast::<V>()
            .unwrap_or_else(|_| panic!("badge type doesn't match the panel's view"));
        self.badge = Box::new(move |cx| Some(count(view.read(cx))).filter(|n| *n > 0));
        self
    }

    pub(crate) fn badge_count(&self, cx: &App) -> Option<usize> {
        (self.badge)(cx)
    }

    pub(crate) fn watch(&mut self, cx: &mut Context<Workspace>) -> Option<Subscription> {
        self.watch.take().map(|w| w(cx))
    }
}

#[derive(Default)]
pub(crate) struct Plugins(pub Vec<Rc<dyn Plugin>>);

impl Global for Plugins {}

pub(crate) fn install(plugins: Vec<Box<dyn Plugin>>, cx: &mut App) {
    for p in &plugins {
        p.init(cx);
    }
    cx.set_global(Plugins(plugins.into_iter().map(Rc::from).collect()));
}

/// Every plugin's panels for a new window.
pub(crate) fn panels(window: &mut Window, cx: &mut App) -> Vec<Panel> {
    let plugins = cx
        .try_global::<Plugins>()
        .map(|p| p.0.clone())
        .unwrap_or_default();
    plugins.iter().flat_map(|p| p.panels(window, cx)).collect()
}

/// Every plugin's commands, shown or not.
pub(crate) fn commands(cx: &App) -> Vec<Command> {
    cx.try_global::<Plugins>()
        .map(|p| p.0.iter().flat_map(|p| p.commands()).collect())
        .unwrap_or_default()
}

/// Every plugin's tool buttons for a new window.
pub(crate) fn tools(window: &mut Window, cx: &mut App) -> Vec<AnyView> {
    let plugins = cx
        .try_global::<Plugins>()
        .map(|p| p.0.clone())
        .unwrap_or_default();
    plugins.iter().flat_map(|p| p.tools(window, cx)).collect()
}
