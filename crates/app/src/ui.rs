//! The window: Suggested, Apps and All Software.

use std::cell::RefCell;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use adw::prelude::*;
use gtk::{gdk, gio, glib};
use nism_core::{Hint, Inventory, Plan};

use crate::fmt;

const APP_ID: &str = "io.github.tuzkituan.nism";

const CSS: &str = "
.pill { padding: 2px 10px; border-radius: 999px; font-size: smaller; font-weight: bold; }
.pill.extra { background: alpha(@warning_color, 0.15); color: @warning_color; }
.pill.unused { background: alpha(@accent_color, 0.15); color: @accent_color; }
";

pub fn run() -> glib::ExitCode {
    let app = adw::Application::builder().application_id(APP_ID).build();
    app.connect_startup(|_| {
        let css = gtk::CssProvider::new();
        css.load_from_string(CSS);
        if let Some(display) = gdk::Display::default() {
            gtk::style_context_add_provider_for_display(&display, &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        }
    });
    app.connect_activate(|app| match app.active_window() {
        Some(w) => w.present(),
        None => Ui::build(app).reload(),
    });
    app.run()
}

struct Ui {
    window: adw::ApplicationWindow,
    toasts: adw::ToastOverlay,
    stack: gtk::Stack,
    views: adw::ViewStack,
    suggested: gtk::ScrolledWindow,
    apps: gtk::ScrolledWindow,
    all: gtk::ScrolledWindow,
    search: gtk::SearchEntry,
    /// Lists the search box filters.
    searchable: RefCell<Vec<gtk::ListBox>>,
    inv: RefCell<Arc<Inventory>>,
}

/// A package the Suggested page offers to remove.
struct Candidate {
    pkg: usize,
    title: String,
    icon: Option<String>,
    hint: Hint,
    size: u64,
}

impl Ui {
    fn build(app: &adw::Application) -> Rc<Self> {
        let views = adw::ViewStack::new();
        let [suggested, apps, all] = [(); 3].map(|_| {
            gtk::ScrolledWindow::builder()
                .hscrollbar_policy(gtk::PolicyType::Never)
                .vexpand(true)
                .build()
        });
        views.add_titled_with_icon(&suggested, Some("suggested"), "Suggested", "starred-symbolic");
        views.add_titled_with_icon(&apps, Some("apps"), "Apps", "view-app-grid-symbolic");
        views.add_titled_with_icon(&all, Some("all"), "All Software", "package-x-generic-symbolic");

        let header = adw::HeaderBar::new();
        header.set_title_widget(Some(
            &adw::ViewSwitcher::builder()
                .stack(&views)
                .policy(adw::ViewSwitcherPolicy::Wide)
                .build(),
        ));
        let search_button = gtk::ToggleButton::builder()
            .icon_name("system-search-symbolic")
            .tooltip_text("Search")
            .build();
        header.pack_start(&search_button);
        let reload = gtk::Button::builder()
            .icon_name("view-refresh-symbolic")
            .tooltip_text("Reload")
            .build();
        header.pack_end(&reload);

        let search = gtk::SearchEntry::builder()
            .placeholder_text("Search apps and software")
            .hexpand(true)
            .build();
        let search_bar = gtk::SearchBar::builder()
            .child(&adw::Clamp::builder().maximum_size(500).child(&search).build())
            .build();
        search_bar.connect_entry(&search);
        search_button
            .bind_property("active", &search_bar, "search-mode-enabled")
            .bidirectional()
            .build();

        let loading = adw::StatusPage::builder()
            .title("Looking at Your Software")
            .child(&adw::Spinner::builder().width_request(32).height_request(32).build())
            .build();
        let stack = gtk::Stack::new();
        stack.add_named(&loading, Some("loading"));
        stack.add_named(&views, Some("main"));

        let toasts = adw::ToastOverlay::new();
        toasts.set_child(Some(&stack));
        let view = adw::ToolbarView::new();
        view.add_top_bar(&header);
        view.add_top_bar(&search_bar);
        view.set_content(Some(&toasts));

        gtk::Window::set_default_icon_name(APP_ID);
        let window = adw::ApplicationWindow::builder()
            .application(app)
            .title("NISM")
            .default_width(760)
            .default_height(680)
            .content(&view)
            .build();
        search_bar.set_key_capture_widget(Some(&window));
        app.set_accels_for_action("window.close", &["<Control>w"]);

        let ui = Rc::new(Self {
            window,
            toasts,
            stack,
            views,
            suggested,
            apps,
            all,
            search,
            searchable: RefCell::default(),
            inv: RefCell::new(Arc::new(Inventory::default())),
        });

        let weak = Rc::downgrade(&ui);
        ui.search.connect_search_changed(move |entry| {
            let Some(ui) = weak.upgrade() else {
                return;
            };
            // Suggestions aren't searchable; searching means looking at everything.
            if !entry.text().is_empty() && ui.views.visible_child_name().as_deref() == Some("suggested") {
                ui.views.set_visible_child_name("apps");
            }
            for list in ui.searchable.borrow().iter() {
                list.invalidate_filter();
            }
        });
        let weak = Rc::downgrade(&ui);
        reload.connect_clicked(move |_| {
            if let Some(ui) = weak.upgrade() {
                ui.reload();
            }
        });
        ui.window.present();
        ui
    }

    fn reload(self: &Rc<Self>) {
        self.stack.set_visible_child_name("loading");
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let inv = gio::spawn_blocking(Inventory::scan).await.unwrap_or_default();
            *ui.inv.borrow_mut() = Arc::new(inv);
            ui.fill();
            ui.stack.set_visible_child_name("main");
        });
    }

    fn fill(self: &Rc<Self>) {
        self.searchable.borrow_mut().clear();
        self.suggested.set_child(Some(&self.suggested_page()));
        self.apps.set_child(Some(&self.apps_page()));
        self.all.set_child(Some(&self.all_page()));
    }

    fn candidates(&self) -> Vec<Candidate> {
        let inv = self.inv.borrow();
        let mut out: Vec<Candidate> = inv
            .packages
            .iter()
            .enumerate()
            .filter_map(|(i, p)| {
                let apps: Vec<_> = inv.apps.iter().filter(|a| a.package == i).collect();
                if apps.is_empty() && !p.explicit {
                    return None;
                }
                let hint = inv.package_hint(i).filter(Hint::removable)?;
                let title = match apps.as_slice() {
                    [] => p.name.clone(),
                    apps => apps.iter().map(|a| a.name.as_str()).collect::<Vec<_>>().join(", "),
                };
                Some(Candidate {
                    pkg: i,
                    title,
                    icon: Some(
                        apps.first()
                            .and_then(|a| a.icon.clone())
                            .unwrap_or("package-x-generic-symbolic".into()),
                    ),
                    hint,
                    size: p.size,
                })
            })
            .collect();
        out.sort_by_key(|c| std::cmp::Reverse(c.size));
        out
    }

    fn suggested_page(self: &Rc<Self>) -> gtk::Widget {
        let candidates = self.candidates();
        let inv = self.inv.borrow().clone();
        let leftover_size: u64 = inv.leftovers.iter().map(|&i| inv.packages[i].size).sum();
        if candidates.is_empty() && inv.leftovers.is_empty() {
            return adw::StatusPage::builder()
                .icon_name("emblem-ok-symbolic")
                .title("All Tidy")
                .description("Nothing on this computer looks unneeded right now")
                .build()
                .upcast();
        }

        let total = candidates.iter().map(|c| c.size).sum::<u64>() + leftover_size;
        let content = column();
        let title = gtk::Label::builder()
            .label(format!("Up to {} can be freed", fmt::bytes(total)))
            .xalign(0.0)
            .css_classes(["title-2"])
            .build();
        let desc = gtk::Label::builder()
            .label(
                "These look like extras you don't need. Tick what to remove. Parts the system needs are never listed.",
            )
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label"])
            .build();
        content.append(&title);
        content.append(&desc);

        let selected: Rc<RefCell<BTreeSet<usize>>> = Rc::default();
        let remove = gtk::Button::builder()
            .label("Remove Selected")
            .halign(gtk::Align::Center)
            .sensitive(false)
            .css_classes(["destructive-action", "pill"])
            .build();
        let sizes: Rc<Vec<(usize, u64)>> = Rc::new(candidates.iter().map(|c| (c.pkg, c.size)).collect());
        let update = {
            let (selected, remove, sizes) = (selected.clone(), remove.clone(), sizes.clone());
            move || {
                let sel = selected.borrow();
                let size: u64 = sizes.iter().filter(|(p, _)| sel.contains(p)).map(|(_, s)| s).sum();
                remove.set_sensitive(!sel.is_empty());
                remove.set_label(&match sel.len() {
                    0 => "Remove Selected".to_string(),
                    n => format!("Remove {n} ({})", fmt::bytes(size)),
                });
            }
        };
        let update = Rc::new(update);

        let groups = [
            (
                "Bundled Extras",
                "Came with the system; most people never use them",
                true,
            ),
            ("Not Opened in a While", "You haven't used these for a long time", false),
        ];
        for (heading, sub, extras) in groups {
            let items: Vec<&Candidate> = candidates
                .iter()
                .filter(|c| matches!(c.hint, Hint::Extra(_)) == extras)
                .collect();
            if items.is_empty() {
                continue;
            }
            content.append(&group_heading(heading, sub));
            let list = list();
            for c in items {
                let row = adw::ActionRow::builder()
                    .title(esc(&c.title))
                    .subtitle(esc(&format!("{} · {}", c.hint.text(), fmt::bytes(c.size))))
                    .build();
                let check = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
                row.add_prefix(&icon(c.icon.as_deref()));
                row.add_prefix(&check);
                row.set_activatable_widget(Some(&check));
                let (selected, update, pkg) = (selected.clone(), update.clone(), c.pkg);
                check.connect_toggled(move |b| {
                    if b.is_active() {
                        selected.borrow_mut().insert(pkg);
                    } else {
                        selected.borrow_mut().remove(&pkg);
                    }
                    update();
                });
                list.append(&row);
            }
            content.append(&list);
        }

        if !candidates.is_empty() {
            let ui = self.clone();
            remove.connect_clicked(move |_| ui.remove(selected.borrow().iter().copied().collect()));
            content.append(&remove);
        }

        if !inv.leftovers.is_empty() {
            content.append(&group_heading(
                "Leftovers",
                "Installed for software that's gone; nothing uses them now",
            ));
            let list = list();
            let n = inv.leftovers.len();
            let row = adw::ActionRow::builder()
                .title(format!("{n} leftover {}", if n == 1 { "package" } else { "packages" }))
                .subtitle(fmt::bytes(leftover_size))
                .build();
            row.add_prefix(
                &gtk::Image::builder()
                    .icon_name("edit-clear-all-symbolic")
                    .pixel_size(32)
                    .build(),
            );
            let clean = gtk::Button::builder()
                .label("Clean Up")
                .valign(gtk::Align::Center)
                .build();
            let ui = self.clone();
            clean.connect_clicked(move |_| {
                let plan = nism_core::cleanup_plan(&ui.inv.borrow());
                ui.confirm(plan, "Clean Up");
            });
            row.add_suffix(&clean);
            list.append(&row);
            content.append(&list);
        }
        clamp(&content)
    }

    fn apps_page(self: &Rc<Self>) -> gtk::Widget {
        let inv = self.inv.borrow().clone();
        let content = column();
        content.append(&group_heading("Apps", "Everything with a launcher, A to Z"));
        let list = self.searchable_list();
        for app in &inv.apps {
            let p = &inv.packages[app.package];
            let row = self.package_row(
                &app.name,
                &app.comment,
                app.icon.as_deref(),
                app.package,
                inv.app_hint(app),
            );
            row.set_widget_name(&haystack(&[&app.name, &app.comment, &app.id, &p.name]));
            list.append(&row);
        }
        content.append(&list);
        clamp(&content)
    }

    fn all_page(self: &Rc<Self>) -> gtk::Widget {
        let inv = self.inv.borrow().clone();
        let content = column();
        content.append(&group_heading(
            "All Software",
            "Everything installed on purpose, largest first. What it pulled in goes with it.",
        ));
        let list = self.searchable_list();
        let mut chosen: Vec<usize> = (0..inv.packages.len()).filter(|&i| inv.packages[i].explicit).collect();
        chosen.sort_by_key(|&i| std::cmp::Reverse(inv.packages[i].size));
        for i in chosen {
            let p = &inv.packages[i];
            let app = inv.apps.iter().find(|a| a.package == i);
            let title = app.map_or(p.name.as_str(), |a| a.name.as_str());
            let subtitle = format!("{} · {}", p.source.label(), p.summary);
            let icon_name = app.map_or(Some("package-x-generic-symbolic"), |a| a.icon.as_deref());
            let row = self.package_row(title, &subtitle, icon_name, i, inv.package_hint(i));
            row.set_widget_name(&haystack(&[title, &p.name, &p.summary]));
            list.append(&row);
        }
        content.append(&list);
        clamp(&content)
    }

    fn searchable_list(&self) -> gtk::ListBox {
        let list = list();
        let search = self.search.clone();
        list.set_filter_func(move |row| {
            let q = search.text().to_lowercase();
            q.is_empty() || row.widget_name().contains(q.trim())
        });
        self.searchable.borrow_mut().push(list.clone());
        list
    }

    /// A row with the size, the hint, and a remove button (or a lock).
    fn package_row(
        self: &Rc<Self>,
        title: &str,
        subtitle: &str,
        icon_name: Option<&str>,
        pkg: usize,
        hint: Option<Hint>,
    ) -> adw::ActionRow {
        let size = self.inv.borrow().packages[pkg].size;
        let row = adw::ActionRow::builder()
            .title(esc(title))
            .subtitle(esc(subtitle))
            .subtitle_lines(1)
            .build();
        row.add_prefix(&icon(icon_name));
        match hint {
            Some(Hint::Protected) => {}
            Some(h) => {
                let class = if matches!(h, Hint::Extra(_)) { "extra" } else { "unused" };
                row.add_suffix(
                    &gtk::Label::builder()
                        .label(h.text())
                        .valign(gtk::Align::Center)
                        .css_classes(["pill", class])
                        .build(),
                );
            }
            None => {}
        }
        row.add_suffix(
            &gtk::Label::builder()
                .label(fmt::bytes(size))
                .css_classes(["dim-label", "numeric"])
                .build(),
        );
        if hint == Some(Hint::Protected) {
            row.add_suffix(
                &gtk::Image::builder()
                    .icon_name("changes-prevent-symbolic")
                    .tooltip_text("Needed by the system")
                    .build(),
            );
        } else {
            let remove = gtk::Button::builder()
                .icon_name("user-trash-symbolic")
                .tooltip_text("Remove")
                .valign(gtk::Align::Center)
                .css_classes(["flat", "circular"])
                .build();
            let ui = self.clone();
            remove.connect_clicked(move |_| ui.remove(vec![pkg]));
            row.add_suffix(&remove);
        }
        row
    }

    fn remove(self: &Rc<Self>, targets: Vec<usize>) {
        let inv = self.inv.borrow().clone();
        let ui = self.clone();
        glib::spawn_future_local(async move {
            let plan = gio::spawn_blocking(move || {
                let mut plan = nism_core::plan(&inv, &targets)?;
                nism_core::find_data(&inv, &targets, &mut plan);
                Ok::<_, String>(plan)
            })
            .await;
            match plan {
                Ok(Ok(plan)) => ui.confirm(plan, "Remove"),
                Ok(Err(e)) => ui.alert("Can't Remove", &e),
                Err(_) => ui.alert("Can't Remove", "Checking what would be removed failed."),
            }
        });
    }

    fn confirm(self: &Rc<Self>, plan: Plan, verb: &str) {
        if plan.is_empty() {
            return;
        }
        let n = plan.count();
        let dialog = adw::AlertDialog::new(
            Some(&format!("{verb} {n} {}?", if n == 1 { "Package" } else { "Packages" })),
            Some(&confirm_body(&plan)),
        );
        let list = list();
        for step in &plan.steps {
            for (name, size) in &step.removes {
                let row = adw::ActionRow::builder()
                    .title(esc(name))
                    .subtitle(step.source.label())
                    .build();
                row.add_suffix(
                    &gtk::Label::builder()
                        .label(fmt::bytes(*size))
                        .css_classes(["dim-label"])
                        .build(),
                );
                list.append(&row);
            }
        }
        // Off by default: settings and saved files are the person's, not the package's.
        let delete_data = gtk::CheckButton::builder().valign(gtk::Align::Center).build();
        if !plan.data.is_empty() {
            let data = adw::ExpanderRow::builder()
                .title("Also delete app data")
                .subtitle(format!(
                    "{} in {} {}: settings, caches and saved files",
                    fmt::bytes(plan.data_size()),
                    plan.data.len(),
                    if plan.data.len() == 1 { "place" } else { "places" }
                ))
                .build();
            data.add_prefix(&delete_data);
            for d in &plan.data {
                let row = adw::ActionRow::builder()
                    .title(esc(&d.path.display().to_string()))
                    .subtitle(if d.root {
                        "Needs your password"
                    } else {
                        "Your home folder"
                    })
                    .title_lines(2)
                    .build();
                row.add_suffix(
                    &gtk::Label::builder()
                        .label(fmt::bytes(d.size))
                        .css_classes(["dim-label"])
                        .build(),
                );
                data.add_row(&row);
            }
            list.append(&data);
        }
        dialog.set_extra_child(Some(
            &gtk::ScrolledWindow::builder()
                .child(&list)
                .hscrollbar_policy(gtk::PolicyType::Never)
                .propagate_natural_height(true)
                .max_content_height(320)
                .build(),
        ));
        dialog.add_response("cancel", "_Cancel");
        dialog.add_response("go", &format!("_{verb}"));
        dialog.set_response_appearance("go", adw::ResponseAppearance::Destructive);
        dialog.set_close_response("cancel");
        let ui = self.clone();
        dialog.connect_response(Some("go"), move |_, _| {
            let mut plan = plan.clone();
            plan.delete_data = delete_data.is_active();
            ui.execute(plan)
        });
        dialog.present(Some(&self.window));
    }

    fn execute(self: &Rc<Self>, plan: Plan) {
        let busy = adw::Dialog::builder().can_close(false).content_width(320).build();
        let body = gtk::Box::builder()
            .orientation(gtk::Orientation::Vertical)
            .spacing(18)
            .margin_top(36)
            .margin_bottom(36)
            .build();
        body.append(&adw::Spinner::builder().width_request(32).height_request(32).build());
        body.append(
            &gtk::Label::builder()
                .label("Removing…")
                .css_classes(["title-4"])
                .build(),
        );
        busy.set_child(Some(&body));
        busy.present(Some(&self.window));

        let ui = self.clone();
        glib::spawn_future_local(async move {
            let n = plan.count();
            let size = plan.size() + if plan.delete_data { plan.data_size() } else { 0 };
            let result = gio::spawn_blocking(move || plan.run())
                .await
                .unwrap_or(Err("Removal crashed".into()));
            busy.force_close();
            match result {
                Ok(()) => ui.toasts.add_toast(adw::Toast::new(&format!(
                    "Removed {n} {}, freed {}",
                    if n == 1 { "package" } else { "packages" },
                    fmt::bytes(size)
                ))),
                Err(e) if e == "Cancelled" => ui.toasts.add_toast(adw::Toast::new("Nothing was removed")),
                Err(e) => ui.alert("Removal Failed", &e),
            }
            ui.reload();
        });
    }

    fn alert(&self, heading: &str, body: &str) {
        let dialog = adw::AlertDialog::new(Some(heading), Some(body));
        dialog.add_response("ok", "_OK");
        dialog.present(Some(&self.window));
    }
}

fn column() -> gtk::Box {
    gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(12)
        .margin_top(24)
        .margin_bottom(24)
        .margin_start(12)
        .margin_end(12)
        .build()
}

fn clamp(child: &gtk::Box) -> gtk::Widget {
    adw::Clamp::builder().maximum_size(800).child(child).build().upcast()
}

fn list() -> gtk::ListBox {
    gtk::ListBox::builder()
        .selection_mode(gtk::SelectionMode::None)
        .css_classes(["boxed-list"])
        .build()
}

fn group_heading(title: &str, subtitle: &str) -> gtk::Box {
    let b = gtk::Box::builder()
        .orientation(gtk::Orientation::Vertical)
        .spacing(2)
        .margin_top(12)
        .build();
    b.append(
        &gtk::Label::builder()
            .label(title)
            .xalign(0.0)
            .css_classes(["heading"])
            .build(),
    );
    b.append(
        &gtk::Label::builder()
            .label(subtitle)
            .xalign(0.0)
            .wrap(true)
            .css_classes(["dim-label", "caption"])
            .build(),
    );
    b
}

fn icon(name: Option<&str>) -> gtk::Image {
    let theme = gdk::Display::default().map(|d| gtk::IconTheme::for_display(&d));
    let image = match name {
        Some(path) if path.starts_with('/') => gtk::Image::from_file(path),
        Some(n) if theme.is_none_or(|t| t.has_icon(n)) => gtk::Image::from_icon_name(n),
        _ => gtk::Image::from_icon_name("application-x-executable"),
    };
    image.set_pixel_size(32);
    image
}

fn haystack(parts: &[&str]) -> String {
    parts.join(" ").to_lowercase()
}

/// Row titles are markup; names like "Greeter & Tour" need escaping.
fn esc(text: &str) -> glib::GString {
    glib::markup_escape_text(text)
}

fn confirm_body(plan: &Plan) -> String {
    let mut lines = Vec::new();
    if plan.size() > 0 {
        lines.push(format!("This frees {}.", fmt::bytes(plan.size())));
    }
    if plan.needs_password() {
        lines.push("You'll be asked for your password.".into());
    }
    lines.extend(plan.notes.iter().cloned());
    lines.join(" ")
}
