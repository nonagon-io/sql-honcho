//! What another build of the app can add without changing this crate.

use std::rc::Rc;

use gpui::{AnyView, App, Context, Entity, Global, Render, SharedString, Subscription, Window};

use crate::workspace::Workspace;

pub trait Plugin: 'static {
    /// Runs once at startup, before the first window opens.
    fn init(&self, _cx: &mut App) {}

    /// Side panels for a new window, shown as tabs after Database and
    /// Project.
    fn panels(&self, _window: &mut Window, _cx: &mut App) -> Vec<Panel> {
        Vec::new()
    }
}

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
