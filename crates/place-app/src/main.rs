mod assets;
mod cache;
#[cfg(feature = "demo")]
mod demo;
mod masonry;
mod player;
mod settings;
mod text_input;
mod theme;
mod ui;
mod workspace;

use gpui::{
    App, AppContext, Application, Bounds, Menu, MenuItem, TitlebarOptions, WindowBounds,
    WindowOptions, point, px, size,
};
use workspace::{
    AddLink, ChooseFiles, FocusSearch, OpenSettings, Paste, Quit, ToggleSidebar, Workspace,
};

fn main() {
    let start = std::time::Instant::now();
    Application::new()
        .with_assets(assets::Assets)
        .run(move |cx: &mut App| {
            let lib = match place_core::Library::open_default() {
                Ok(l) => l,
                Err(e) => {
                    eprintln!("could not open the library: {e:#}");
                    cx.quit();
                    return;
                }
            };
            let settings = settings::AppSettings::load();
            cx.set_global(theme::Theme::new(&settings, cx.window_appearance()));
            text_input::bind_keys(cx);
            workspace::bind_keys(cx);
            cx.on_action(|_: &Quit, cx| cx.quit());
            cx.on_window_closed(|cx| {
                if cx.windows().is_empty() {
                    cx.quit();
                }
            })
            .detach();
            cx.set_menus(vec![
                Menu {
                    name: "UI Place".into(),
                    items: vec![
                        MenuItem::action("Settings…", OpenSettings),
                        MenuItem::separator(),
                        MenuItem::action("Quit UI Place", Quit),
                    ],
                },
                Menu {
                    name: "File".into(),
                    items: vec![
                        MenuItem::action("Add Link…", AddLink),
                        MenuItem::action("Add Files…", ChooseFiles),
                        MenuItem::action("Paste Image or Link", Paste),
                    ],
                },
                Menu {
                    name: "View".into(),
                    items: vec![
                        MenuItem::action("Search", FocusSearch),
                        MenuItem::action("Sidebar", ToggleSidebar),
                    ],
                },
            ]);
            let glass = settings.glass;
            let bounds = Bounds::centered(None, size(px(1280.0), px(820.0)), cx);
            let window = cx.open_window(
                WindowOptions {
                    window_bounds: Some(WindowBounds::Windowed(bounds)),
                    window_min_size: Some(size(px(860.0), px(560.0))),
                    titlebar: Some(TitlebarOptions {
                        title: Some("UI Place".into()),
                        appears_transparent: true,
                        traffic_light_position: Some(point(px(16.0), px(16.0))),
                    }),
                    window_background: workspace::background(glass),
                    ..Default::default()
                },
                |window, cx| cx.new(|cx| Workspace::new(lib, settings, window, cx)),
            );
            match window {
                Ok(_w) => {
                    if std::env::var_os("UIPLACE_BENCH").is_some() {
                        eprintln!("window ready in {} ms", start.elapsed().as_millis());
                    }
                    #[cfg(feature = "demo")]
                    demo::run_if_asked(_w, cx);
                    cx.activate(true);
                }
                Err(e) => {
                    eprintln!("could not open the window: {e:#}");
                    cx.quit();
                }
            }
        });
}
