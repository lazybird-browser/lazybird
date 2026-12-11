//! The theme picker's page of Zed's themes. It finds themes among Zed's extensions, as Zed's extensions page does
//! with its Themes filter. Clicking a theme tries it in the window until the user keeps a theme or closes the picker.
//! The themes that the user installs go in Lazybird's profile, apart from Zed's.

use std::{collections::HashSet, time::Duration};

use gpui::{
    AnyElement, Context, Entity, EventEmitter, FocusHandle, Focusable, Hsla, SharedString,
    Subscription, Task, Window, div, prelude::*, px,
};
use gpui_component::{
    Disableable as _, Icon, Sizable as _,
    button::{Button, ButtonVariants as _},
    input::{Input, InputEvent, InputState},
};
use gpui_kit_assets::IconName;

use crate::{
    hub::Hub,
    theme::{Theme, ThemeEntry, parse_zed_theme_family},
    zed_themes::{ThemeExtension, ThemeFile},
};

/// The search waits for the user to stop typing for this long.
const SEARCH_DELAY: Duration = Duration::from_millis(300);
/// Zed's API lists every theme extension for an empty search. The list shows the most downloaded ones.
const MAX_RESULTS: usize = 100;

enum Load<T> {
    Loading,
    Loaded(T),
    Failed(SharedString),
}

/// The extension whose themes show under it.
struct OpenedExtension {
    id: String,
    themes: Load<Vec<ThemeEntry>>,
    /// The files that the extension's download had, which an install keeps. An installed extension has none.
    files: Option<Vec<ThemeFile>>,
    _task: Task<()>,
}

pub(super) enum ThemeBrowserEvent {
    /// The window shows the theme while the user tries it, and its own theme again for `None`.
    Try(Option<Theme>),
    /// The theme becomes the one for the appearance that the window's chrome is in. It is installed by then.
    Keep(SharedString),
    /// The user goes back to the picker's list of themes.
    Back,
}

pub(super) struct ThemeBrowser {
    /// The colors of the window that the page is in.
    pub(super) colors: Theme,
    query: Entity<InputState>,
    results: Load<Vec<ThemeExtension>>,
    installed: Vec<ThemeExtension>,
    opened: Option<OpenedExtension>,
    /// The theme that the window shows while the user tries it.
    previewed: Option<SharedString>,
    /// The theme that the window has for its appearance.
    kept: SharedString,
    /// The extensions that install or uninstall now.
    busy: HashSet<String>,
    error: Option<SharedString>,
    search_task: Task<()>,
    _subscriptions: Vec<Subscription>,
}

impl ThemeBrowser {
    pub(super) fn new(
        colors: Theme,
        kept: SharedString,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let query =
            cx.new(|cx| InputState::new(window, cx).placeholder("Search Zed themes\u{2026}"));
        let subscription = cx.subscribe_in(&query, window, |this, _, event: &InputEvent, _, cx| {
            if let InputEvent::Change = event {
                this.search(true, cx);
            }
        });
        let installed = Hub::global(cx)
            .theme_store()
            .map(|store| store.installed())
            .unwrap_or_default();
        let mut this = Self {
            colors,
            query,
            results: Load::Loading,
            installed,
            opened: None,
            previewed: None,
            kept,
            busy: HashSet::new(),
            error: None,
            search_task: Task::ready(()),
            _subscriptions: vec![subscription],
        };
        this.search(false, cx);
        this
    }

    fn search(&mut self, wait: bool, cx: &mut Context<Self>) {
        let query = self.query.read(cx).value().to_string();
        let source = Hub::global(cx).theme_source();
        self.search_task = cx.spawn(async move |this, cx| {
            if wait {
                cx.background_executor().timer(SEARCH_DELAY).await;
            }
            this.update(cx, |this, cx| {
                if matches!(this.results, Load::Failed(_)) {
                    this.results = Load::Loading;
                }
                cx.notify();
            })
            .ok();
            let found = cx
                .background_spawn(async move { source.search(&query) })
                .await;
            this.update(cx, |this, cx| {
                this.results = match found {
                    Ok(mut extensions) => {
                        extensions.truncate(MAX_RESULTS);
                        Load::Loaded(extensions)
                    }
                    Err(error) => Load::Failed(format!("{error:#}").into()),
                };
                cx.notify();
            })
            .ok();
        });
    }

    fn is_installed(&self, id: &str) -> bool {
        self.installed.iter().any(|extension| extension.id == id)
    }

    fn toggle_extension(&mut self, extension: &ThemeExtension, cx: &mut Context<Self>) {
        if self
            .opened
            .as_ref()
            .is_some_and(|opened| opened.id == extension.id)
        {
            self.opened = None;
            cx.notify();
            return;
        }
        let id = extension.id.clone();
        let installed = self.is_installed(&id);
        let hub = Hub::global(cx);
        let (store, source) = (hub.theme_store(), hub.theme_source());
        let task = cx.spawn({
            let id = id.clone();
            async move |this, cx| {
                let files = cx
                    .background_spawn({
                        let id = id.clone();
                        async move {
                            match store.filter(|_| installed) {
                                Some(store) => store.files_of(&id),
                                None => source.download(&id),
                            }
                        }
                    })
                    .await;
                this.update(cx, |this, cx| {
                    let Some(opened) = this.opened.as_mut().filter(|opened| opened.id == id) else {
                        return;
                    };
                    match files {
                        Ok(files) => {
                            opened.themes = Load::Loaded(themes_of(&files));
                            if !installed {
                                opened.files = Some(files);
                            }
                        }
                        Err(error) => opened.themes = Load::Failed(format!("{error:#}").into()),
                    }
                    cx.notify();
                })
                .ok();
            }
        });
        self.opened = Some(OpenedExtension {
            id,
            themes: Load::Loading,
            files: None,
            _task: task,
        });
        cx.notify();
    }

    fn try_theme(&mut self, theme: &ThemeEntry, cx: &mut Context<Self>) {
        self.previewed = Some(theme.name.clone());
        cx.emit(ThemeBrowserEvent::Try(theme.colors));
        cx.notify();
    }

    pub(super) fn stop_trying(&mut self, cx: &mut Context<Self>) {
        self.previewed = None;
        cx.emit(ThemeBrowserEvent::Try(None));
        cx.notify();
    }

    /// Installs the extension first when it is not installed.
    fn keep_theme(
        &mut self,
        extension: &ThemeExtension,
        theme: SharedString,
        cx: &mut Context<Self>,
    ) {
        if self.busy.contains(&extension.id) {
            return;
        }
        if self.is_installed(&extension.id) {
            self.previewed = None;
            self.kept = theme.clone();
            cx.emit(ThemeBrowserEvent::Keep(theme));
        } else {
            // The window tries the theme until the install ends.
            self.install(extension, Some(theme), cx);
        }
        cx.notify();
    }

    fn install(
        &mut self,
        extension: &ThemeExtension,
        then_keep: Option<SharedString>,
        cx: &mut Context<Self>,
    ) {
        let hub = Hub::global(cx);
        let Some(store) = hub.theme_store() else {
            self.error = Some("Lazybird has no profile to keep themes in.".into());
            cx.notify();
            return;
        };
        let source = hub.theme_source();
        let files = self
            .opened
            .as_ref()
            .filter(|opened| opened.id == extension.id)
            .and_then(|opened| opened.files.clone());
        let extension = extension.clone();
        self.busy.insert(extension.id.clone());
        self.error = None;
        cx.spawn(async move |this, cx| {
            let installed = cx
                .background_spawn({
                    let (store, extension) = (store.clone(), extension.clone());
                    async move {
                        let files = match files {
                            Some(files) => files,
                            None => source.download(&extension.id)?,
                        };
                        store.install(&extension, &files)
                    }
                })
                .await;
            // Every window lists the new themes, even after the picker closed.
            if installed.is_ok() {
                cx.update(Hub::reload_themes);
            }
            this.update(cx, |this, cx| {
                this.busy.remove(&extension.id);
                match installed {
                    Ok(()) => {
                        this.installed = store.installed();
                        if let Some(theme) = then_keep {
                            this.previewed = None;
                            this.kept = theme.clone();
                            cx.emit(ThemeBrowserEvent::Keep(theme));
                        }
                    }
                    Err(error) => {
                        this.error =
                            Some(format!("Unable to install {}: {error:#}", extension.name).into());
                        // The window still tries the theme. So it shows its own again.
                        if then_keep.is_some() {
                            this.stop_trying(cx);
                        }
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn uninstall(&mut self, extension: &ThemeExtension, cx: &mut Context<Self>) {
        let Some(store) = Hub::global(cx).theme_store() else {
            return;
        };
        let extension = extension.clone();
        self.busy.insert(extension.id.clone());
        self.error = None;
        // Its themes come from the download again, when the user opens it again.
        if self
            .opened
            .as_ref()
            .is_some_and(|opened| opened.id == extension.id)
        {
            self.opened = None;
        }
        cx.spawn(async move |this, cx| {
            let removed = cx
                .background_spawn({
                    let (store, id) = (store.clone(), extension.id.clone());
                    async move { store.uninstall(&id) }
                })
                .await;
            if removed.is_ok() {
                cx.update(Hub::reload_themes);
            }
            this.update(cx, |this, cx| {
                this.busy.remove(&extension.id);
                match removed {
                    Ok(()) => this.installed = store.installed(),
                    Err(error) => {
                        this.error =
                            Some(format!("Unable to remove {}: {error:#}", extension.name).into())
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    fn render_extension(
        &self,
        extension: &ThemeExtension,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let id = extension.id.clone();
        let installed = self.is_installed(&id);
        let opened = self.opened.as_ref().filter(|opened| opened.id == id);
        let busy = self.busy.contains(&id);
        let details: Vec<String> = [
            (!extension.authors.is_empty()).then(|| author_names(&extension.authors)),
            (extension.download_count > 0)
                .then(|| format!("{} downloads", count(extension.download_count))),
        ]
        .into_iter()
        .flatten()
        .collect();

        let button = if busy {
            Button::new(SharedString::from(format!("extension-busy-{id}")))
                .label(if installed {
                    "Removing\u{2026}"
                } else {
                    "Installing\u{2026}"
                })
                .ghost()
                .small()
                .disabled(true)
        } else if installed {
            let extension = extension.clone();
            let selector = format!("uninstall-{id}");
            Button::new(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone())
                .label("Remove")
                .ghost()
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.uninstall(&extension, cx);
                }))
        } else {
            let extension = extension.clone();
            let selector = format!("install-{id}");
            Button::new(SharedString::from(selector.clone()))
                .debug_selector(move || selector.clone())
                .label("Install")
                .icon(IconName::Download)
                .small()
                .on_click(cx.listener(move |this, _, _, cx| {
                    cx.stop_propagation();
                    this.install(&extension, None, cx);
                }))
        };

        let header = div()
            .id(SharedString::from(format!("extension-{id}")))
            .debug_selector({
                let id = id.clone();
                move || format!("extension-{id}")
            })
            .px_3()
            .py_2()
            .flex()
            .items_start()
            .gap_2()
            .cursor_pointer()
            .when(opened.is_some(), |this| this.bg(theme.selected))
            .hover(|this| this.bg(theme.hover))
            .child(
                div()
                    .pt(px(3.))
                    .flex_none()
                    .text_color(theme.muted_text)
                    .child(
                        Icon::new(if opened.is_some() {
                            IconName::ChevronDown
                        } else {
                            IconName::ChevronRight
                        })
                        .size(px(12.)),
                    ),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .child(
                        div()
                            .flex()
                            .items_baseline()
                            .gap_2()
                            .child(
                                div()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(extension.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(theme.muted_text)
                                    .child(format!("v{}", extension.version)),
                            )
                            .when(installed, |this| {
                                this.child(
                                    div()
                                        .text_size(px(11.))
                                        .text_color(theme.accent)
                                        .child("Installed"),
                                )
                            }),
                    )
                    .when_some(extension.description.clone(), |this, description| {
                        this.child(
                            div()
                                .text_size(px(12.))
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(description),
                        )
                    })
                    .when(!details.is_empty(), |this| {
                        this.child(
                            div()
                                .text_size(px(11.))
                                .text_color(theme.muted_text)
                                .overflow_hidden()
                                .whitespace_nowrap()
                                .text_ellipsis()
                                .child(details.join(" \u{b7} ")),
                        )
                    }),
            )
            .child(div().flex_none().child(button))
            .on_click(cx.listener({
                let extension = extension.clone();
                move |this, _, _, cx| this.toggle_extension(&extension, cx)
            }));

        div()
            .flex()
            .flex_col()
            .child(header)
            .when_some(opened, |this, opened| {
                this.child(self.render_themes(extension, opened, theme, cx))
            })
            .into_any_element()
    }

    fn render_themes(
        &self,
        extension: &ThemeExtension,
        opened: &OpenedExtension,
        theme: Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let message = |text: SharedString| {
            div()
                .pl(px(34.))
                .py_2()
                .text_size(px(12.))
                .text_color(theme.muted_text)
                .child(text)
                .into_any_element()
        };
        let themes = match &opened.themes {
            Load::Loading => return message("Getting the themes\u{2026}".into()),
            Load::Failed(error) => return message(error.clone()),
            Load::Loaded(themes) if themes.is_empty() => {
                return message("The extension has no themes that Lazybird can read.".into());
            }
            Load::Loaded(themes) => themes,
        };
        div()
            .pb_1()
            .flex()
            .flex_col()
            .children(themes.iter().enumerate().map(|(index, entry)| {
                let previewed = self.previewed.as_ref() == Some(&entry.name);
                let kept = self.kept == entry.name;
                let name = entry.name.clone();
                div()
                    .id(("zed-theme", index))
                    .debug_selector({
                        let name = name.clone();
                        move || format!("zed-theme-{name}")
                    })
                    .h(px(30.))
                    .pl(px(34.))
                    .pr_3()
                    .flex()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .when(previewed, |this| this.bg(theme.accent.opacity(0.2)))
                    .when(!previewed, |this| this.hover(|this| this.bg(theme.hover)))
                    .child(
                        div().flex_none().text_color(theme.muted_text).child(
                            Icon::new(if entry.is_dark {
                                IconName::Moon
                            } else {
                                IconName::Sun
                            })
                            .size(px(12.)),
                        ),
                    )
                    .when_some(entry.colors, |this, colors| {
                        this.child(swatches(&colors, theme.border))
                    })
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(name.clone()),
                    )
                    .when(kept && !previewed, |this| {
                        this.child(
                            div()
                                .flex_none()
                                .flex()
                                .items_center()
                                .gap_1()
                                .text_size(px(11.))
                                .text_color(theme.accent)
                                .child(Icon::new(IconName::Check).size(px(12.)))
                                .child("In use"),
                        )
                    })
                    .when(previewed, |this| {
                        let extension = extension.clone();
                        let name = name.clone();
                        this.child(
                            Button::new(("use-theme", index))
                                .debug_selector(|| "use-theme".into())
                                .label(if self.is_installed(&extension.id) {
                                    "Use"
                                } else {
                                    "Install and Use"
                                })
                                .primary()
                                .xsmall()
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    cx.stop_propagation();
                                    this.keep_theme(&extension, name.clone(), cx);
                                })),
                        )
                    })
                    .on_click(cx.listener({
                        let entry = entry.clone();
                        move |this, _, _, cx| this.try_theme(&entry, cx)
                    }))
            }))
            .into_any_element()
    }
}

impl EventEmitter<ThemeBrowserEvent> for ThemeBrowser {}

impl Focusable for ThemeBrowser {
    fn focus_handle(&self, cx: &gpui::App) -> FocusHandle {
        self.query.focus_handle(cx)
    }
}

impl Render for ThemeBrowser {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = self.colors;
        let query = self.query.read(cx).value().trim().to_owned();

        let mut list: Vec<AnyElement> = Vec::new();
        let section = |title: &'static str| {
            div()
                .px_3()
                .pt_3()
                .pb_1()
                .text_size(px(11.))
                .font_weight(gpui::FontWeight::SEMIBOLD)
                .text_color(theme.muted_text)
                .child(title)
                .into_any_element()
        };
        // Before a search, the installed themes come first, as in Zed's extensions page.
        let shows_installed = query.is_empty() && !self.installed.is_empty();
        if shows_installed {
            list.push(section("INSTALLED"));
            for extension in &self.installed {
                list.push(self.render_extension(extension, theme, cx));
            }
        }
        match &self.results {
            Load::Loading => list.push(
                div()
                    .p_3()
                    .text_color(theme.muted_text)
                    .child("Searching Zed's extensions\u{2026}")
                    .into_any_element(),
            ),
            Load::Failed(error) => list.push(
                div()
                    .p_3()
                    .text_color(theme.warning)
                    .child(error.clone())
                    .into_any_element(),
            ),
            Load::Loaded(results) => {
                let results: Vec<&ThemeExtension> = results
                    .iter()
                    .filter(|extension| !shows_installed || !self.is_installed(&extension.id))
                    .collect();
                if shows_installed && !results.is_empty() {
                    list.push(section("MORE THEMES"));
                }
                if results.is_empty() && !shows_installed {
                    list.push(
                        div()
                            .p_3()
                            .text_color(theme.muted_text)
                            .child("No themes match.")
                            .into_any_element(),
                    );
                }
                for extension in results {
                    list.push(self.render_extension(extension, theme, cx));
                }
            }
        }

        div()
            .id("theme-browser")
            .debug_selector(|| "theme-browser".into())
            .size_full()
            .flex()
            .flex_col()
            .text_size(px(13.))
            .child(
                div()
                    .p_2()
                    .flex()
                    .items_center()
                    .gap_1()
                    .border_b_1()
                    .border_color(theme.border)
                    .child(
                        Button::new("theme-browser-back")
                            .debug_selector(|| "theme-browser-back".into())
                            .icon(IconName::ArrowLeft)
                            .ghost()
                            .small()
                            .tooltip("Your Themes")
                            .on_click(
                                cx.listener(|_, _, _, cx| cx.emit(ThemeBrowserEvent::Back)),
                            ),
                    )
                    .child(
                        div()
                            .flex_1()
                            .child(Input::new(&self.query).h(px(30.)).bordered(false)),
                    ),
            )
            .when_some(self.error.clone(), |this, error| {
                this.child(
                    div()
                        .px_3()
                        .py_2()
                        .border_b_1()
                        .border_color(theme.border)
                        .text_size(px(12.))
                        .text_color(theme.warning)
                        .child(error),
                )
            })
            .child(
                div()
                    .id("theme-extensions")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .children(list),
            )
            .child(
                div()
                    .px_3()
                    .py_2()
                    .flex()
                    .items_center()
                    .gap_2()
                    .border_t_1()
                    .border_color(theme.border)
                    .text_size(px(11.))
                    .text_color(theme.muted_text)
                    .child(div().flex_1().min_w_0().child(if self.previewed.is_some() {
                        "The window shows this theme until you use it or stop trying it."
                    } else {
                        "Open an extension to see its themes, and click one to try it. Lazybird keeps \
                         the themes you install in its own profile, apart from Zed's."
                    }))
                    .when(self.previewed.is_some(), |this| {
                        this.child(
                            Button::new("stop-trying")
                                .debug_selector(|| "stop-trying".into())
                                .label("Stop Trying")
                                .ghost()
                                .xsmall()
                                .on_click(cx.listener(|this, _, _, cx| this.stop_trying(cx))),
                        )
                    }),
            )
    }
}

fn themes_of(files: &[ThemeFile]) -> Vec<ThemeEntry> {
    files
        .iter()
        .flat_map(|file| match parse_zed_theme_family(&file.contents) {
            Ok(themes) => themes,
            Err(error) => {
                log::warn!("Skipping the theme file {}: {error:#}", file.name);
                Vec::new()
            }
        })
        .collect()
}

/// The theme's main colors, as small dots.
fn swatches(colors: &Theme, border: Hsla) -> impl IntoElement {
    div().flex_none().flex().gap(px(2.)).children(
        [colors.chrome, colors.field, colors.accent, colors.text]
            .into_iter()
            .map(move |color| {
                div()
                    .size(px(10.))
                    .rounded_full()
                    .bg(color)
                    .border_1()
                    .border_color(border)
            }),
    )
}

/// The authors' names, without their email addresses.
fn author_names(authors: &[String]) -> String {
    authors
        .iter()
        .map(|author| author.split('<').next().unwrap_or(author).trim())
        .filter(|name| !name.is_empty())
        .collect::<Vec<_>>()
        .join(", ")
}

/// A count as Zed's extensions page shows it, for example 1.3M.
fn count(value: u64) -> String {
    match value {
        0..1_000 => value.to_string(),
        1_000..1_000_000 => format!("{}K", value / 1_000),
        _ => format!("{:.1}M", value as f64 / 1_000_000.),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shows_counts_and_authors_briefly() {
        assert_eq!(count(999), "999");
        assert_eq!(count(221_317), "221K");
        assert_eq!(count(1_265_722), "1.3M");
        assert_eq!(
            author_names(&[
                "Catppuccin <releases@catppuccin.com>".into(),
                "Someone".into()
            ]),
            "Catppuccin, Someone"
        );
    }
}
