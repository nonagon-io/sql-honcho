mod alert;
mod browser;
mod catalog;
mod commands;
mod connection_dialog;
pub mod connections;
pub mod controls;
mod editor_view;
mod find;
mod grid;
pub mod input;
mod keymap;
pub mod notifications;
mod palette;
mod plan_view;
pub mod plugin;
mod prompt;
mod query;
mod reach;

mod diff_view;
mod project_pane;
mod routine_form;
#[cfg(test)]
mod tests;
pub mod theme;
pub mod workspace;
mod workspace_form;

use std::borrow::Cow;
use std::collections::HashMap;
use std::path::PathBuf;

use gpui::{
    px, size, App, AppContext, Application, Bounds, TitlebarOptions, WindowBounds,
    WindowDecorations, WindowOptions,
};

pub use input::TextInput;
pub use notifications::{Notification, NotificationId};
pub use plugin::{Command, Panel, Place, Plugin};
pub use query::{Choice, Pick, QueryTab, RunFinished};
use workspace::Workspace;

/// A bare binary has no bundle to take an icon from, so the Dock would show
/// the generic one.
#[cfg(target_os = "macos")]
fn set_dock_icon() {
    use objc2::{AllocAnyThread, MainThreadMarker};
    use objc2_app_kit::{NSApplication, NSImage};
    use objc2_foundation::NSData;

    let Some(mtm) = MainThreadMarker::new() else {
        return;
    };
    let data = NSData::with_bytes(include_bytes!("../../../assets/icon/png/1024.png"));
    if let Some(image) = NSImage::initWithData(NSImage::alloc(), &data) {
        unsafe { NSApplication::sharedApplication(mtm).setApplicationIconImage(Some(&image)) };
    }
}

/// The app's icons and the plugins' files, all built in.
struct Assets(HashMap<&'static str, &'static [u8]>);

impl Default for Assets {
    fn default() -> Self {
        Self(HashMap::from([(
            "icons/bell.svg",
            include_bytes!("../../../assets/icons/bell.svg").as_slice(),
        )]))
    }
}

impl gpui::AssetSource for Assets {
    fn load(&self, path: &str) -> gpui::Result<Option<Cow<'static, [u8]>>> {
        Ok(self.0.get(path).map(|b| Cow::Borrowed(*b)))
    }

    fn list(&self, path: &str) -> gpui::Result<Vec<gpui::SharedString>> {
        Ok(self
            .0
            .keys()
            .filter(|k| k.starts_with(path))
            .map(|k| (*k).into())
            .collect())
    }
}

/// Opens the main window with `paths` (SQL files or folders) and runs until
/// the last window closes.
pub fn run(paths: Vec<PathBuf>, plugins: Vec<Box<dyn Plugin>>) {
    let mut assets = Assets::default();
    for p in &plugins {
        assets.0.extend(p.assets());
    }
    Application::new()
        .with_assets(assets)
        .run(move |cx: &mut App| {
            theme::init_font(cx);
            connections::Connections::init(cx);
            plugin::install(plugins, cx);
            // after the plugins, for their commands' shortcuts
            keymap::install(cx);
            #[cfg(target_os = "macos")]
            set_dock_icon();
            if keymap::Platform::current() == keymap::Platform::Linux {
                cx.set_prompt_builder(prompt::build);
            }
            cx.set_menus(commands::native_menus(cx));
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();

            let bounds = Bounds::centered(None, size(px(1120.), px(780.)), cx);
            cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    titlebar: Some(TitlebarOptions {
                        title: Some("sql-honcho".into()),
                        ..Default::default()
                    }),
                    // gpui asks for server decorations by default, but GNOME and
                    // weston don't draw any, which leaves the window without a title
                    // bar. Only Linux looks at this.
                    window_decorations: Some(WindowDecorations::Client),
                    // matches the .desktop file, so docks show its icon
                    app_id: Some("sql-honcho".into()),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| Workspace::new(paths, window, cx)),
            )
            .expect("failed to open window");
            cx.activate(true);
        });
}
