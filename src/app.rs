//! The window.

use crate::clean::Spot;
use crate::demo;
use crate::guard::Guard;
use crate::i18n::Lang;
use crate::map::{self, Limits, SIZES, SPANS, shorten};
use crate::model::{Item, Kind, now};
use crate::platform::{self, Drive};
use crate::remove::{self, Failure};
use crate::scan::{self, Event, Scan};
use crate::settings::Settings;
use crate::theme::{self, Palette};
use eframe::egui::{
    self, Align, Align2, Button, CornerRadius, Key, Layout, Margin, Modal, Rect, RichText, Role, ScrollArea, Sense,
    Stroke, TextEdit, ThemePreference, Ui, UiBuilder, WidgetInfo, epaint::StrokeKind, pos2, vec2,
};
use std::collections::{HashMap, HashSet};
use std::path::PathBuf;
use std::sync::atomic::Ordering::Relaxed;
use std::sync::mpsc::{Receiver, channel};
use std::time::{Duration, Instant};

#[derive(Clone, Copy, PartialEq)]
pub enum View {
    Find,
    Clean,
}

#[derive(Clone, Copy, PartialEq)]
enum Sort {
    Size,
    Used,
    Name,
}

/// Work done on another thread reports back with one of these.
enum Outcome {
    Recycled(Vec<(Item, Result<(), Failure>)>),
    Deleted(Box<Item>, Result<(), Failure>),
    Measured(Spot, u64),
    Cleaned(u64),
    Emptied(u64),
}

#[derive(Default)]
struct Aftermath {
    recycled: u64,
    failed: Vec<(Item, Failure, bool)>,
    uninstall: Vec<(Item, Option<Result<(), String>>)>,
}

enum Dialog {
    Confirm,
    Working(&'static str),
    After(Aftermath),
    EmptyBin,
    ConfirmClean,
}

pub struct Dusty {
    settings: Settings,
    saved: Settings,
    demo: bool,
    drives: Vec<Drive>,
    chosen: HashSet<PathBuf>,
    extra: Vec<PathBuf>,
    view: View,
    limits: Limits,
    items: Vec<Item>,
    now: i64,
    scan: Option<Scan>,
    scanned: bool,
    stopped: bool,
    kinds: HashSet<Kind>,
    search: String,
    sort: Sort,
    descending: bool,
    selected: HashSet<PathBuf>,
    scroll_to: Option<PathBuf>,
    dialog: Option<Dialog>,
    jobs: Vec<Receiver<Outcome>>,
    /// What just happened, and whether to offer emptying the Recycle Bin.
    notice: Option<(String, bool)>,
    spots: HashMap<Spot, u64>,
    ticked: HashSet<Spot>,
    asked_spots: bool,
    last_check: Instant,
}

impl Dusty {
    pub fn new(cc: &eframe::CreationContext<'_>, demo: bool) -> Self {
        theme::install(&cc.egui_ctx);
        let settings = Settings::load();
        let drives = if demo { demo::drives() } else { platform::drives() };
        let app = Dusty {
            limits: settings.limits(),
            saved: settings.clone(),
            settings,
            demo,
            chosen: drives.iter().map(|d| d.root.clone()).collect(),
            drives,
            extra: Vec::new(),
            view: View::Find,
            items: Vec::new(),
            now: now(),
            scan: None,
            scanned: false,
            stopped: false,
            kinds: HashSet::new(),
            search: String::new(),
            sort: Sort::Size,
            descending: true,
            selected: HashSet::new(),
            scroll_to: None,
            dialog: None,
            jobs: Vec::new(),
            notice: None,
            spots: HashMap::new(),
            ticked: Spot::ALL.into_iter().filter(|s| s.on_by_default()).collect(),
            asked_spots: false,
            last_check: Instant::now(),
        };
        app.apply_theme(&cc.egui_ctx);
        app
    }

    /// Puts the app into a given state for screenshots.
    pub fn stage(&mut self, ctx: &egui::Context, scene: &str, lang: Lang, dark: bool) {
        self.settings.lang = lang;
        self.settings.dark = Some(dark);
        self.saved = self.settings.clone();
        self.limits = Settings::default().limits();
        self.apply_theme(ctx);
        if scene != "welcome" {
            self.start_scan(ctx);
        }
        let old = |i: &&Item| ["Ironwake Online", "Riftline Arena", "phone_backup_2022.zip"].contains(&i.name.as_str());
        match scene {
            "clean" => self.view = View::Clean,
            "selected" | "confirm" | "after" => {
                self.selected = self.items.iter().filter(old).map(|i| i.path.clone()).collect();
                if scene != "selected" {
                    self.dialog = Some(Dialog::Confirm);
                }
                if scene == "after" {
                    self.carry_out(ctx);
                }
            }
            _ => {}
        }
    }

    fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.settings.dark {
            None => ThemePreference::System,
            Some(true) => ThemePreference::Dark,
            Some(false) => ThemePreference::Light,
        });
    }

    fn start_scan(&mut self, ctx: &egui::Context) {
        self.now = now();
        self.items.clear();
        self.selected.clear();
        self.notice = None;
        self.scanned = true;
        self.stopped = false;
        if self.demo {
            self.items = demo::items();
            return;
        }
        let roots = self.roots();
        let ctx = ctx.clone();
        self.scan = Some(scan::start(roots, move || ctx.request_repaint()));
    }

    /// Chosen drives plus added folders, without folders that a chosen drive already covers.
    fn roots(&self) -> Vec<PathBuf> {
        let mut roots: Vec<PathBuf> = self.chosen.iter().cloned().collect();
        roots.sort_by_key(|r| r.as_os_str().len());
        let mut kept: Vec<PathBuf> = Vec::new();
        for r in roots {
            if !kept.iter().any(|k| r.starts_with(k)) {
                kept.push(r);
            }
        }
        kept
    }

    fn job(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Outcome + Send + 'static) {
        let (tx, rx) = channel();
        let ctx = ctx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
        self.jobs.push(rx);
    }

    fn receive(&mut self, ctx: &egui::Context) {
        if let Some(scan) = &self.scan {
            let mut done = false;
            for event in scan.events.try_iter() {
                match event {
                    Event::Found(item) => self.items.push(item),
                    Event::Done => done = true,
                }
            }
            if done {
                self.scan = None;
            } else {
                ctx.request_repaint_after(Duration::from_millis(120));
            }
        }
        let mut outcomes = Vec::new();
        self.jobs.retain(|rx| match rx.try_recv() {
            Ok(outcome) => {
                outcomes.push(outcome);
                false
            }
            Err(std::sync::mpsc::TryRecvError::Empty) => true,
            Err(_) => false,
        });
        for outcome in outcomes {
            self.settle(ctx, outcome);
        }
    }

    fn settle(&mut self, ctx: &egui::Context, outcome: Outcome) {
        let l = self.settings.lang;
        match outcome {
            Outcome::Recycled(results) => {
                let mut after = match self.dialog.take() {
                    Some(Dialog::After(a)) => a,
                    _ => Aftermath::default(),
                };
                for (item, result) in results {
                    match result {
                        Ok(()) => {
                            after.recycled += item.size;
                            self.forget(&item);
                        }
                        Err(f) => after.failed.push((item, f, false)),
                    }
                }
                if after.recycled > 0 {
                    let size = l.size(after.recycled);
                    self.notice = Some((
                        match l {
                            Lang::En => {
                                format!("{size} moved to the Recycle Bin. The space is yours once you empty it.")
                            }
                            Lang::Hu => format!("{size} a Lomtárba került. A hely az ürítés után szabadul fel."),
                        },
                        true,
                    ));
                }
                after.uninstall =
                    self.picked().into_iter().filter(|i| !i.removal.is_trash()).map(|i| (i, None)).collect();
                let more = !after.failed.is_empty() || !after.uninstall.is_empty();
                self.dialog = more.then_some(Dialog::After(after));
                self.refresh_drives();
            }
            Outcome::Deleted(item, result) => {
                if let Some(Dialog::After(after)) = &mut self.dialog {
                    after.failed.retain(|(i, ..)| i.path != item.path);
                    if let Err(f) = &result {
                        after.failed.push(((*item).clone(), f.clone(), false));
                    }
                    if after.failed.is_empty() && after.uninstall.is_empty() {
                        self.dialog = None;
                    }
                }
                if result.is_ok() {
                    self.forget(&item);
                    self.notice = Some((freed(l, item.size), false));
                }
                self.refresh_drives();
            }
            Outcome::Measured(spot, size) => {
                self.spots.insert(spot, size);
            }
            Outcome::Cleaned(bytes) | Outcome::Emptied(bytes) => {
                self.dialog = None;
                self.notice = Some((freed(l, bytes), false));
                self.refresh_drives();
                self.measure_spots(ctx);
            }
        }
    }

    fn forget(&mut self, item: &Item) {
        self.items.retain(|i| i.path != item.path);
        self.selected.remove(&item.path);
    }

    fn refresh_drives(&mut self) {
        if !self.demo {
            self.drives = platform::drives();
        }
    }

    fn measure_spots(&mut self, ctx: &egui::Context) {
        self.spots.clear();
        self.asked_spots = true;
        for spot in Spot::ALL {
            if self.demo {
                self.spots.insert(spot, demo::spot_size(spot));
            } else {
                self.job(ctx, move || Outcome::Measured(spot, spot.size()));
            }
        }
    }

    fn picked(&self) -> Vec<Item> {
        self.items.iter().filter(|i| self.selected.contains(&i.path)).cloned().collect()
    }

    /// Recycles the picked files and folders. Installed things follow in the next dialog.
    fn carry_out(&mut self, ctx: &egui::Context) {
        let files: Vec<Item> = self.picked().into_iter().filter(|i| i.removal.is_trash()).collect();
        if self.demo {
            let results = files.into_iter().map(|i| (i, Ok(()))).collect();
            self.dialog = None;
            self.settle(ctx, Outcome::Recycled(results));
            return;
        }
        self.dialog =
            Some(Dialog::Working(self.settings.lang.t("Moving to the Recycle Bin…", "Áthelyezés a Lomtárba…")));
        self.job(ctx, move || {
            let guard = Guard::system();
            Outcome::Recycled(
                files
                    .into_iter()
                    .map(|i| {
                        let r = remove::recycle(&i, &guard);
                        (i, r)
                    })
                    .collect(),
            )
        });
    }

    fn passes(&self, item: &Item) -> bool {
        let needle = self.search.trim().to_lowercase();
        (self.kinds.is_empty() || self.kinds.contains(&item.kind))
            && (needle.is_empty()
                || item.name.to_lowercase().contains(&needle)
                || item.path.to_string_lossy().to_lowercase().contains(&needle))
    }

    /// Indices of what the list shows, in order.
    fn listed(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.items.len())
            .filter(|&i| self.limits.admits(&self.items[i], self.now) && self.passes(&self.items[i]))
            .collect();
        let items = &self.items;
        v.sort_by(|&a, &b| {
            let (a, b) = (&items[a], &items[b]);
            let order = match self.sort {
                Sort::Size => a.size.cmp(&b.size),
                Sort::Used => b.last_used.cmp(&a.last_used),
                Sort::Name => b.name.to_lowercase().cmp(&a.name.to_lowercase()),
            };
            let order = if self.descending { order.reverse() } else { order };
            order.then_with(|| a.path.cmp(&b.path))
        });
        v
    }

    fn toggle(&mut self, path: &PathBuf) {
        if !self.selected.remove(path) {
            self.selected.insert(path.clone());
        }
    }

    // ---- Drawing ----

    fn header(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        ui.horizontal(|ui| {
            ui.label(RichText::new("Dusty").font(theme::bold(26.0)));
            ui.add_space(18.0);
            for (view, label) in [
                (View::Find, l.t("Big and forgotten", "Nagy és elfeledett")),
                (View::Clean, l.t("Quick clean", "Gyors takarítás")),
            ] {
                let on = self.view == view;
                let text = RichText::new(label).font(theme::semi(16.0)).color(if on { p.ink } else { p.quiet });
                let r = ui.add(Button::new(text).frame(false));
                if on {
                    let line = r.rect;
                    ui.painter().hline(line.x_range(), r.rect.bottom() + 3.0, Stroke::new(3.0, p.action));
                }
                r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
                if r.clicked() {
                    self.view = view;
                }
                ui.add_space(12.0);
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                let dark = ui.ctx().theme() == egui::Theme::Dark;
                if ui.button(if dark { l.t("Light", "Világos") } else { l.t("Dark", "Sötét") }).clicked() {
                    self.settings.dark = Some(!dark);
                    self.apply_theme(ui.ctx());
                }
                if ui.button(l.t("Magyar", "English")).clicked() {
                    self.settings.lang = if l == Lang::En { Lang::Hu } else { Lang::En };
                }
                if self.scanned || self.view == View::Clean {
                    ui.add_space(12.0);
                    for d in self.drives.iter().take(4).rev() {
                        let free = l.size(d.free);
                        ui.label(
                            RichText::new(match l {
                                Lang::En => format!("{} {free} free", d.short()),
                                Lang::Hu => format!("{} {free} szabad", d.short()),
                            })
                            .color(p.quiet),
                        );
                        let (rect, _) = ui.allocate_exact_size(vec2(54.0, 10.0), Sense::hover());
                        theme::gauge(ui.painter(), rect, 1.0 - d.free as f32 / d.total.max(1) as f32, p, p.sheet);
                        ui.add_space(6.0);
                    }
                }
            });
        });
    }

    fn welcome(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        ui.add_space((ui.available_height() * 0.10).min(80.0));
        ui.horizontal(|ui| {
            ui.add_space((ui.available_width() - 720.0).max(0.0) * 0.5);
            ui.vertical(|ui| {
                ui.set_width(720.0_f32.min(ui.available_width()));
                ui.label(
                    RichText::new(l.t("Find what you stopped using", "Keresd meg, amit már nem használsz"))
                        .font(theme::bold(38.0)),
                );
                ui.label(
                    RichText::new(l.t(
                        "Games you finished years ago, old downloads, forgotten recordings. Pick where to look. Nothing is deleted until you say so.",
                        "Évekkel ezelőtt befejezett játékok, régi letöltések, elfelejtett felvételek. Válaszd ki, hol keressek. Amíg nem mondod, semmi sem törlődik.",
                    ))
                    .size(17.0)
                    .color(p.quiet),
                );
                ui.add_space(18.0);
                let drives = self.drives.clone();
                for d in &drives {
                    let on = self.chosen.contains(&d.root);
                    if drive_row(ui, p, l, d, on) {
                        if on { self.chosen.remove(&d.root) } else { self.chosen.insert(d.root.clone()) };
                    }
                }
                for folder in self.extra.clone() {
                    let mut on = self.chosen.contains(&folder);
                    if ui.checkbox(&mut on, folder.display().to_string()).clicked() {
                        if on { self.chosen.insert(folder) } else { self.chosen.remove(&folder) };
                    }
                }
                ui.add_space(14.0);
                ui.horizontal(|ui| {
                    if ui.add_enabled(!self.chosen.is_empty(), theme::primary(p, l.t("Start looking", "Keresés indítása"))).clicked() {
                        self.start_scan(ui.ctx());
                    }
                    if ui.add(Button::new(l.t("Add a folder", "Mappa hozzáadása")).min_size(vec2(0.0, 38.0))).clicked()
                        && let Some(folder) = rfd::FileDialog::new().pick_folder()
                    {
                        self.chosen.insert(folder.clone());
                        if !self.extra.contains(&folder) {
                            self.extra.push(folder);
                        }
                    }
                });
            });
        });
    }

    fn sentence(&mut self, ui: &mut Ui, found: &[usize]) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        ui.horizontal(|ui| {
            let big = |s: &str| RichText::new(s).font(theme::semi(20.0));
            ui.label(big(l.t("Show things over", "Mutasd, ami nagyobb, mint")));
            egui::ComboBox::from_id_salt("size")
                .width(96.0)
                .selected_text(big(&l.size(self.limits.size)).color(p.forgotten))
                .show_ui(ui, |ui| {
                    for s in SIZES {
                        ui.selectable_value(&mut self.limits.size, s, l.size(s));
                    }
                });
            ui.label(big(l.t("last used", "utoljára használva")));
            egui::ComboBox::from_id_salt("span")
                .width(180.0)
                .selected_text(big(l.span(self.limits.days)).color(p.forgotten))
                .show_ui(ui, |ui| {
                    for d in SPANS {
                        ui.selectable_value(&mut self.limits.days, d, l.span(d));
                    }
                });
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if self.scan.is_some() {
                    if ui.button(l.t("Stop", "Leállítás")).clicked() {
                        self.stopped = true;
                        if let Some(s) = &self.scan {
                            s.progress.stop.store(true, Relaxed);
                        }
                    }
                    ui.spinner();
                } else if ui.button(l.t("Look again", "Új keresés")).clicked() {
                    self.scanned = false;
                }
                ui.add_space(6.0);
                let total: u64 = found.iter().map(|&i| self.items[i].size).sum();
                if !found.is_empty() {
                    ui.label(RichText::new(l.size(total)).font(theme::bold(26.0)).color(p.forgotten));
                    ui.label(RichText::new(format!("{},", l.things(found.len()))).size(16.0).color(p.quiet));
                }
            });
        });
    }

    fn filters(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        ui.horizontal(|ui| {
            let mut counts: HashMap<Kind, usize> = HashMap::new();
            for i in self.items.iter().filter(|i| self.limits.admits(i, self.now)) {
                *counts.entry(i.kind).or_default() += 1;
            }
            ui.spacing_mut().item_spacing.x = 6.0;
            let everything = self.kinds.is_empty();
            if chip(ui, p, l.t("Everything", "Minden"), everything) {
                self.kinds.clear();
            }
            for k in Kind::ALL {
                let n = counts.get(&k).copied().unwrap_or(0);
                let on = self.kinds.contains(&k);
                if (n > 0 || on) && chip(ui, p, &format!("{} {n}", l.kinds(k)), on) {
                    if on {
                        self.kinds.remove(&k)
                    } else {
                        self.kinds.insert(k)
                    };
                }
            }
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                ui.add(
                    TextEdit::singleline(&mut self.search)
                        .hint_text(l.t("Search by name or folder", "Keresés név vagy mappa szerint"))
                        .desired_width(230.0)
                        .margin(Margin::symmetric(10, 7)),
                );
            });
        });
    }

    fn list(&mut self, ui: &mut Ui, found: &[usize]) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let frame = theme::sheet(p).inner_margin(Margin { left: 0, right: 0, top: 6, bottom: 4 });
        frame.show(ui, |ui| {
            ui.set_min_size(ui.available_size());
            if found.is_empty() {
                self.nothing(ui);
                return;
            }
            ui.spacing_mut().item_spacing.y = 0.0;
            let bar = ui.spacing().scroll.bar_width
                + ui.spacing().scroll.bar_inner_margin
                + ui.spacing().scroll.bar_outer_margin;

            // Column headings.
            let (head, _) = ui.allocate_exact_size(vec2(ui.available_width(), 32.0), Sense::hover());
            let cols = Columns::of(Rect::from_min_max(head.min, head.max - vec2(bar, 0.0)));
            let all = found.iter().all(|&i| self.selected.contains(&self.items[i].path));
            let r = ui.interact(cols.tick, ui.scope_id().with("all"), Sense::click());
            tick(ui, p, cols.tick, all, &r);
            r.widget_info(|| {
                WidgetInfo::selected(
                    Role::CheckBox,
                    true,
                    all,
                    l.t("Select everything shown", "Minden látható kijelölése"),
                )
            });
            if r.on_hover_text(l.t("Select everything shown", "Minden látható kijelölése")).clicked() {
                for &i in found {
                    let path = self.items[i].path.clone();
                    if all {
                        self.selected.remove(&path)
                    } else {
                        self.selected.insert(path)
                    };
                }
            }
            for (sort, rect, label, right) in [
                (Sort::Name, cols.name, l.t("Name", "Név"), false),
                (Sort::Used, cols.used, l.t("Last used", "Utoljára használva"), false),
                (Sort::Size, cols.size, l.t("Size", "Méret"), true),
            ] {
                let on = self.sort == sort;
                let r = ui.interact(rect, ui.scope_id().with(label), Sense::click());
                let colour = if on || r.hovered() { p.ink } else { p.quiet };
                let galley = ui.painter().layout_no_wrap(label.into(), theme::semi(14.0), colour);
                let width = galley.size().x;
                let x = if right { rect.right() - width } else { rect.left() };
                ui.painter().galley(pos2(x, rect.center().y - galley.size().y / 2.0), galley, colour);
                if on {
                    let cx = if right { x - 11.0 } else { x + width + 11.0 };
                    arrow(ui, pos2(cx, rect.center().y), self.descending, p);
                }
                focus_ring(ui, p, &r, rect);
                r.widget_info(|| WidgetInfo::labeled(Role::Button, true, label));
                if r.on_hover_cursor(egui::CursorIcon::PointingHand).clicked() {
                    self.descending = if on { !self.descending } else { true };
                    self.sort = sort;
                }
            }
            ui.painter().hline(head.x_range(), head.bottom(), Stroke::new(1.0, p.line));

            const ROW: f32 = 52.0;
            let mut area = ScrollArea::vertical().auto_shrink(false).id_salt("list");
            if let Some(path) = self.scroll_to.take()
                && let Some(n) = found.iter().position(|&i| self.items[i].path == path)
            {
                area = area.vertical_scroll_offset((n as f32 * ROW - ui.available_height() / 2.0 + ROW / 2.0).max(0.0));
            }
            area.show_rows(ui, ROW, found.len(), |ui, range| {
                for n in range {
                    self.row(ui, found[n], ROW);
                }
            });
        });
    }

    fn row(&mut self, ui: &mut Ui, index: usize, height: f32) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let item = &self.items[index];
        let id = ui.scope_id().with(&item.path);
        let (rect, _) = ui.allocate_exact_size(vec2(ui.available_width(), height), Sense::hover());
        let r = ui.interact(rect, id, Sense::click());
        let on = self.selected.contains(&item.path);
        let cols = Columns::of(rect);
        if on {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.action.gamma_multiply(0.12));
        } else if r.hovered() {
            ui.painter().rect_filled(rect, CornerRadius::ZERO, p.floor.gamma_multiply(0.5));
        }
        ui.painter().hline(rect.x_range(), rect.bottom(), Stroke::new(1.0, p.line.gamma_multiply(0.5)));
        tick(ui, p, cols.tick, on, &r);
        focus_ring(ui, p, &r, rect);

        let two_lines = |ui: &Ui, rect: Rect, top: &str, bottom: &str, colour| {
            let painter = ui.painter().with_clip_rect(rect.intersect(ui.clip_rect()));
            painter.text(pos2(rect.left(), rect.center().y - 1.0), Align2::LEFT_BOTTOM, top, theme::semi(15.0), colour);
            painter.text(
                pos2(rect.left(), rect.center().y + 2.0),
                Align2::LEFT_TOP,
                bottom,
                theme::text(13.0),
                p.quiet,
            );
        };
        // The end of a path says more than its middle.
        let room = (cols.name.width() / 7.0) as usize;
        two_lines(ui, cols.name, &shorten(&item.name, room), &middle(&item.path.display().to_string(), room), p.ink);
        let kind =
            item.store.map(|s| format!("{}, {s}", l.kind(item.kind))).unwrap_or_else(|| l.kind(item.kind).into());
        ui.painter().with_clip_rect(cols.kind.intersect(ui.clip_rect())).text(
            cols.kind.left_center(),
            Align2::LEFT_CENTER,
            kind,
            theme::text(14.0),
            p.quiet,
        );
        let days = item.idle_days(self.now);
        let age = p.age(map::age_fraction(days));
        two_lines(
            ui,
            cols.used,
            &l.ago(days),
            &l.evidence(item),
            if days < 90.0 { p.ink } else { p.ink.lerp_to_gamma(age, 0.85) },
        );
        ui.painter().text(cols.size.right_center(), Align2::RIGHT_CENTER, l.size(item.size), theme::semi(16.0), p.ink);

        let hint = l.t("Show in folder", "Megnyitás a mappában");
        let open = ui.interact(cols.open, id.with("open"), Sense::click());
        folder_icon(ui, cols.open.center(), if open.hovered() { p.action } else { p.quiet });
        focus_ring(ui, p, &open, cols.open);
        open.widget_info(|| WidgetInfo::labeled(Role::Button, true, hint));
        r.widget_info(|| {
            WidgetInfo::selected(Role::CheckBox, true, on, format!("{}, {}", item.name, l.size(item.size)))
        });
        let path = item.path.clone();
        if open.on_hover_text(hint).clicked() {
            if !self.demo {
                platform::show_in_folder(&path);
            }
        } else if r.clicked() {
            self.toggle(&path);
        }
    }

    fn nothing(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let filtered = !self.kinds.is_empty() || !self.search.trim().is_empty();
        let text = if self.scan.is_some() && self.items.is_empty() {
            l.t("Looking. Things appear here as they turn up.", "Keresek. Ami előkerül, itt jelenik meg.")
        } else if self.items.is_empty() {
            l.t(
                "Nothing over 100 MB here. Try another drive or folder.",
                "Itt semmi sincs 100 MB felett. Próbálj másik meghajtót vagy mappát.",
            )
        } else if filtered {
            l.t("Nothing matches the search and filters.", "Semmi sem felel meg a keresésnek és a szűrőknek.")
        } else {
            l.t(
                "Nothing is that big and that old. Drag the pink corner on the map down or to the left.",
                "Nincs ennyire nagy és ennyire régi elem. Húzd a térképen a rózsaszín sarkot lejjebb vagy balra.",
            )
        };
        ui.add_space(28.0);
        ui.vertical_centered(|ui| {
            ui.label(RichText::new(text).size(16.0).color(p.quiet));
            if filtered && !self.items.is_empty() && ui.button(l.t("Clear filters", "Szűrők törlése")).clicked() {
                self.kinds.clear();
                self.search.clear();
            }
        });
    }

    fn progress_line(&self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        let text = if let Some(scan) = &self.scan {
            let place = scan.progress.place.lock().map(|s| s.clone()).unwrap_or_default();
            let n = l.count(scan.progress.files.load(Relaxed));
            let place = middle(&place, 70);
            match l {
                Lang::En => format!("{n} files checked, now in {place}"),
                Lang::Hu => format!("{n} fájl átnézve, most itt: {place}"),
            }
        } else if self.stopped {
            l.t("Stopped early, so this list isn't complete.", "Leállítva, ezért a lista nem teljes.").into()
        } else {
            return;
        };
        ui.label(RichText::new(text).size(14.0).color(p.quiet));
    }

    fn footer(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        ui.horizontal(|ui| {
            ui.set_min_height(40.0);
            if let Some((text, bin)) = self.notice.clone()
                && self.selected.is_empty()
            {
                ui.label(RichText::new(text).size(16.0));
                if bin && ui.button(l.t("Empty the Recycle Bin", "Lomtár ürítése")).clicked() {
                    self.dialog = Some(Dialog::EmptyBin);
                }
                return;
            }
            // Hidden picks still count, so say how many the filter is hiding.
            let picked: Vec<&Item> = self.items.iter().filter(|i| self.selected.contains(&i.path)).collect();
            if picked.is_empty() {
                ui.label(
                    RichText::new(l.t(
                        "Tick what you want gone, in the list or on the map.",
                        "Jelöld ki a listán vagy a térképen, ami mehet.",
                    ))
                    .size(16.0)
                    .color(p.quiet),
                );
                return;
            }
            let total: u64 = picked.iter().map(|i| i.size).sum();
            let hidden = picked.iter().filter(|i| !(self.limits.admits(i, self.now) && self.passes(i))).count();
            let n = picked.len();
            ui.label(RichText::new(l.size(total)).font(theme::bold(24.0)));
            ui.label(
                RichText::new(match (l, hidden) {
                    (Lang::En, 0) => format!("in {} selected", l.things(n)),
                    (Lang::En, h) => format!("in {} selected, {h} not shown right now", l.things(n)),
                    (Lang::Hu, 0) => format!("{n} kijelölt elemben"),
                    (Lang::Hu, h) => format!("{n} kijelölt elemben, ebből {h} most nem látszik"),
                })
                .size(16.0)
                .color(p.quiet),
            );
            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                if ui.add(theme::primary(p, l.t("Remove…", "Eltávolítás…"))).clicked() {
                    self.dialog = Some(Dialog::Confirm);
                }
                if ui.add(Button::new(l.t("Clear selection", "Kijelölés törlése")).min_size(vec2(0.0, 38.0))).clicked()
                {
                    self.selected.clear();
                }
            });
        });
    }

    fn find_view(&mut self, ui: &mut Ui) {
        if !self.scanned {
            self.welcome(ui);
            return;
        }
        egui::Panel::bottom("footer")
            .frame(egui::Frame::new().inner_margin(Margin { top: 10, ..Margin::ZERO }))
            .show_separator_line(false)
            .show(ui, |ui| self.footer(ui));
        let found = self.listed();
        self.sentence(ui, &found);
        self.progress_line(ui);
        let height = (ui.available_height() * 0.42).clamp(170.0, 420.0);
        let mut limits = self.limits;
        let clicked = ui
            .allocate_ui_with_layout(vec2(ui.available_width(), height), Layout::top_down(Align::Min), |ui| {
                map::show(
                    ui,
                    &self.items,
                    |i| self.passes(i),
                    |i| self.selected.contains(&i.path),
                    &mut limits,
                    self.now,
                    self.settings.lang,
                )
            })
            .inner;
        self.limits = limits;
        if let Some(i) = clicked {
            let path = self.items[i].path.clone();
            self.toggle(&path);
            self.scroll_to = Some(path);
        }
        ui.add_space(2.0);
        self.filters(ui);
        self.list(ui, &found);
    }

    fn clean_view(&mut self, ui: &mut Ui) {
        let p = Palette::of(ui.ctx());
        let l = self.settings.lang;
        if !self.asked_spots {
            self.measure_spots(ui.ctx());
        }
        let total: u64 = self.ticked.iter().filter_map(|s| self.spots.get(s)).sum();
        egui::Panel::bottom("clean-footer")
            .frame(egui::Frame::new().inner_margin(Margin { top: 10, ..Margin::ZERO }))
            .show_separator_line(false)
            .show(ui, |ui| {
                ui.horizontal(|ui| {
                    ui.set_min_height(40.0);
                    if let Some((text, _)) = &self.notice {
                        ui.label(RichText::new(text).size(16.0));
                    }
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        let label = match l {
                            Lang::En => format!("Clean up {}", l.size(total)),
                            Lang::Hu => format!("{} felszabadítása", l.size(total)),
                        };
                        if ui.add_enabled(total > 0, theme::primary(p, label)).clicked() {
                            self.dialog = Some(Dialog::ConfirmClean);
                        }
                    });
                });
            });
        ui.label(
            RichText::new(
                l.t("Leftovers you can clear without missing them", "Maradványok, amik nem fognak hiányozni"),
            )
            .font(theme::semi(20.0)),
        );
        ui.add_space(4.0);
        ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
            theme::sheet(p).show(ui, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                for (n, spot) in Spot::ALL.into_iter().enumerate() {
                    let (name, about) = l.spot(spot);
                    let size = self.spots.get(&spot).copied();
                    let on = self.ticked.contains(&spot);
                    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 74.0), Sense::click());
                    if r.hovered() {
                        ui.painter().rect_filled(rect, CornerRadius::same(6), p.floor.gamma_multiply(0.5));
                    }
                    if n > 0 {
                        ui.painter().hline(rect.x_range(), rect.top(), Stroke::new(1.0, p.line.gamma_multiply(0.6)));
                    }
                    tick(ui, p, Rect::from_min_size(rect.min, vec2(52.0, rect.height())), on, &r);
                    focus_ring(ui, p, &r, rect);
                    let x = rect.left() + 56.0;
                    ui.painter().text(
                        pos2(x, rect.center().y - 2.0),
                        Align2::LEFT_BOTTOM,
                        name,
                        theme::semi(17.0),
                        p.ink,
                    );
                    ui.painter().text(
                        pos2(x, rect.center().y + 3.0),
                        Align2::LEFT_TOP,
                        about,
                        theme::text(14.0),
                        p.quiet,
                    );
                    let (text, colour) = match size {
                        None => (l.t("Checking…", "Mérem…").to_string(), p.quiet),
                        Some(0) => (l.t("Already clean", "Már tiszta").to_string(), p.quiet),
                        Some(s) => (l.size(s), p.ink),
                    };
                    ui.painter().text(
                        rect.right_center() - vec2(22.0, 0.0),
                        Align2::RIGHT_CENTER,
                        text,
                        theme::semi(18.0),
                        colour,
                    );
                    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, name));
                    if r.clicked() {
                        if on {
                            self.ticked.remove(&spot)
                        } else {
                            self.ticked.insert(spot)
                        };
                    }
                }
            });
        });
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else { return };
        let p = Palette::of(ctx);
        let l = self.settings.lang;
        let modal = Modal::new(egui::Id::unique("dialog")).frame(
            egui::Frame::new()
                .fill(p.sheet)
                .stroke(Stroke::new(1.0, p.line))
                .corner_radius(8)
                .inner_margin(24)
                .shadow(ctx.global_style().visuals.window_shadow),
        );
        let title = |ui: &mut Ui, s: String| ui.label(RichText::new(s).font(theme::bold(22.0)));
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        let cancel = |ui: &mut Ui| ui.add(Button::new(l.t("Cancel", "Mégse")).min_size(vec2(0.0, 38.0))).clicked();
        match dialog {
            Dialog::Confirm => {
                let picked = self.picked();
                let (files, installed): (Vec<_>, Vec<_>) = picked.iter().partition(|i| i.removal.is_trash());
                let total: u64 = picked.iter().map(|i| i.size).sum();
                let (mut go, mut close) = (false, escape || picked.is_empty());
                modal.show(ctx, |ui| {
                    ui.set_width(540.0);
                    title(ui, match l {
                        Lang::En => format!("Remove {} and get back {}?", l.things(picked.len()), l.size(total)),
                        Lang::Hu => format!("Eltávolítasz {} elemet, és visszakapsz {} helyet?", picked.len(), l.size(total)),
                    });
                    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        if !files.is_empty() {
                            ui.add_space(6.0);
                            ui.label(l.t("These go to the Recycle Bin, where you can still get them back:", "Ezek a Lomtárba kerülnek, ahonnan még visszahozhatók:"));
                            files.iter().for_each(|i| brief(ui, p, l, i));
                        }
                        if !installed.is_empty() {
                            ui.add_space(6.0);
                            ui.label(l.t("These are installed. The next step opens the uninstaller for each one:", "Ezek telepítve vannak. A következő lépésben mindegyiknek megnyithatod az eltávolítóját:"));
                            installed.iter().for_each(|i| brief(ui, p, l, i));
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        let label = match (files.is_empty(), installed.is_empty()) {
                            (false, true) => l.t("Move to the Recycle Bin", "Áthelyezés a Lomtárba"),
                            (true, _) => l.t("Go to uninstalling", "Tovább az eltávolításhoz"),
                            _ => l.t("Move files, then uninstall", "Fájlok a Lomtárba, aztán eltávolítás"),
                        };
                        go = ui.add(theme::primary(p, label)).clicked();
                        close |= cancel(ui);
                    });
                });
                if go {
                    self.carry_out(ctx);
                } else if !close {
                    self.dialog = Some(Dialog::Confirm);
                }
            }
            Dialog::Working(text) => {
                modal.show(ctx, |ui| {
                    ui.horizontal(|ui| {
                        ui.spinner();
                        ui.label(RichText::new(text).size(16.0));
                    });
                });
                self.dialog = Some(Dialog::Working(text));
            }
            Dialog::EmptyBin => {
                let size = if self.demo { demo::spot_size(Spot::RecycleBin) } else { self.bin_size(ctx) };
                let (mut go, mut close) = (false, escape);
                modal.show(ctx, |ui| {
                    ui.set_width(440.0);
                    title(ui, l.t("Empty the Recycle Bin?", "Kiürítsem a Lomtárat?").into());
                    ui.label(match l {
                        Lang::En => {
                            format!("{} goes for good, including anything that was already in there.", l.size(size))
                        }
                        Lang::Hu => {
                            format!("{} végleg törlődik, azzal együtt, ami már korábban benne volt.", l.size(size))
                        }
                    });
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        go = ui
                            .add(
                                theme::destructive(p, l.t("Empty it for good", "Végleges ürítés"))
                                    .min_size(vec2(0.0, 38.0)),
                            )
                            .clicked();
                        close |= cancel(ui);
                    });
                });
                if go {
                    if self.demo {
                        self.settle(ctx, Outcome::Emptied(size));
                    } else {
                        self.dialog = Some(Dialog::Working(l.t("Emptying the Recycle Bin…", "Lomtár ürítése…")));
                        self.job(ctx, || Outcome::Emptied(Spot::RecycleBin.clean()));
                    }
                } else if !close {
                    self.dialog = Some(Dialog::EmptyBin);
                }
            }
            Dialog::ConfirmClean => {
                let spots: Vec<Spot> = Spot::ALL
                    .into_iter()
                    .filter(|s| self.ticked.contains(s) && self.spots.get(s).copied().unwrap_or(0) > 0)
                    .collect();
                let total: u64 = spots.iter().filter_map(|s| self.spots.get(s)).sum();
                let (mut go, mut close) = (false, escape || spots.is_empty());
                modal.show(ctx, |ui| {
                    ui.set_width(460.0);
                    title(
                        ui,
                        match l {
                            Lang::En => format!("Clean up {}?", l.size(total)),
                            Lang::Hu => format!("Felszabadítasz {} helyet?", l.size(total)),
                        },
                    );
                    ui.label(l.t(
                        "This is deleted for good, not moved to the Recycle Bin. Files in use are skipped.",
                        "Ez végleges törlés, nem a Lomtárba kerül. A használatban lévő fájlok kimaradnak.",
                    ));
                    ui.add_space(4.0);
                    for s in &spots {
                        ui.horizontal(|ui| {
                            ui.label(RichText::new(l.spot(*s).0).font(theme::semi(15.0)));
                            ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                ui.label(l.size(self.spots.get(s).copied().unwrap_or(0)));
                            });
                        });
                    }
                    ui.add_space(10.0);
                    ui.horizontal(|ui| {
                        go = ui
                            .add(
                                theme::destructive(p, l.t("Clean up for good", "Végleges törlés"))
                                    .min_size(vec2(0.0, 38.0)),
                            )
                            .clicked();
                        close |= cancel(ui);
                    });
                });
                if go {
                    if self.demo {
                        self.settle(ctx, Outcome::Cleaned(total));
                    } else {
                        self.dialog = Some(Dialog::Working(l.t("Cleaning up…", "Takarítás…")));
                        self.job(ctx, move || Outcome::Cleaned(spots.into_iter().map(Spot::clean).sum()));
                    }
                } else if !close {
                    self.dialog = Some(Dialog::ConfirmClean);
                }
            }
            Dialog::After(mut after) => {
                let mut close = escape;
                let mut delete: Option<Item> = None;
                modal.show(ctx, |ui| {
                    ui.set_width(560.0);
                    if !after.failed.is_empty() {
                        title(ui, l.t("Some things stayed", "Néhány elem megmaradt").into());
                        ScrollArea::vertical().id_salt("failed").max_height(220.0).show(ui, |ui| {
                            for (item, why, sure) in &mut after.failed {
                                ui.add_space(4.0);
                                ui.label(RichText::new(shorten(&item.name, 56)).font(theme::semi(16.0)));
                                match why {
                                    Failure::TooBig => {
                                        ui.label(l.t("Too big for the Recycle Bin. It can only be deleted for good.", "Nem fér el a Lomtárban. Csak véglegesen törölhető."));
                                        let size = l.size(item.size);
                                        let label = match (l, *sure) {
                                            (Lang::En, false) => format!("Delete {size} for good"),
                                            (Lang::En, true) => "Yes, delete it. It can't come back".into(),
                                            (Lang::Hu, false) => format!("{size} végleges törlése"),
                                            (Lang::Hu, true) => "Igen, törlöm. Nem hozható vissza".into(),
                                        };
                                        if ui.add(theme::destructive(p, label)).clicked() {
                                            if *sure { delete = Some(item.clone()) } else { *sure = true }
                                        }
                                    }
                                    Failure::Protected => {
                                        ui.label(l.t("Dusty doesn't remove this folder, because Windows or your own files depend on it.", "Ezt a mappát a Dusty nem törli, mert a Windows vagy a saját fájljaid függnek tőle."));
                                    }
                                    Failure::Other(e) => {
                                        ui.label(l.t("Windows wouldn't move it. Close any program that's using it, then try again.", "A Windows nem engedte áthelyezni. Zárd be, ami használja, és próbáld újra."));
                                        ui.label(RichText::new(e.as_str()).small().color(p.quiet));
                                    }
                                }
                            }
                        });
                        ui.add_space(8.0);
                    }
                    if !after.uninstall.is_empty() {
                        title(ui, l.t("Now uninstall these", "Most ezeket távolítsd el").into());
                        ui.label(l.t("Do one at a time. Each disappears from here once it's gone.", "Egyszerre csak egyet. Amelyik elkészült, az eltűnik innen."));
                        ScrollArea::vertical().id_salt("uninstall").max_height(300.0).show(ui, |ui| {
                            for (item, state) in &mut after.uninstall {
                                ui.add_space(4.0);
                                ui.horizontal(|ui| {
                                    ui.vertical(|ui| {
                                        ui.set_width(300.0);
                                        ui.spacing_mut().item_spacing.y = 1.0;
                                        ui.label(RichText::new(shorten(&item.name, 40)).font(theme::semi(16.0)));
                                        let (text, colour) = match state {
                                            None => (l.size(item.size), p.quiet),
                                            Some(Ok(())) if matches!(item.removal, crate::model::Removal::Open(_)) => (
                                                l.t("Opened. Find it there and uninstall it.", "Megnyitva. Keresd meg ott, és távolítsd el.").into(),
                                                p.quiet,
                                            ),
                                            Some(Ok(())) => (l.t("Opened. Follow its steps.", "Megnyitva. Kövesd a lépéseit.").into(), p.quiet),
                                            Some(Err(_)) => (
                                                l.t("Couldn't open it. Uninstall it from Windows settings.", "Nem nyílt meg. Távolítsd el a Windows-beállításokban.").into(),
                                                p.forgotten,
                                            ),
                                        };
                                        ui.label(RichText::new(text).size(14.0).color(colour));
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.button(l.uninstall_label(item)).clicked() {
                                            *state = Some(if self.demo { Ok(()) } else { remove::open_uninstaller(item) });
                                        }
                                    });
                                });
                            }
                        });
                    }
                    ui.add_space(10.0);
                    close |= ui.add(theme::primary(p, l.t("Done", "Kész"))).clicked();
                });
                if !self.demo && self.last_check.elapsed() > Duration::from_secs(2) {
                    self.last_check = Instant::now();
                    let gone: Vec<Item> =
                        after.uninstall.iter().map(|(i, _)| i).filter(|i| remove::is_gone(i)).cloned().collect();
                    for item in &gone {
                        after.uninstall.retain(|(i, _)| i.path != item.path);
                        self.forget(item);
                        self.notice = Some((freed(l, item.size), false));
                    }
                    if !gone.is_empty() {
                        self.refresh_drives();
                    }
                }
                ctx.request_repaint_after(Duration::from_secs(2));
                if let Some(item) = delete {
                    self.job(ctx, move || {
                        let r = remove::delete_for_good(&item, &Guard::system());
                        Outcome::Deleted(Box::new(item), r)
                    });
                    for (_, _, sure) in &mut after.failed {
                        *sure = false;
                    }
                }
                let empty = after.failed.is_empty() && after.uninstall.is_empty();
                if close || empty {
                    self.selected.clear();
                } else {
                    self.dialog = Some(Dialog::After(after));
                }
            }
        }
    }

    /// Asks for the bin's size once per second at most: it's a call to the shell.
    fn bin_size(&mut self, ctx: &egui::Context) -> u64 {
        if self.last_check.elapsed() > Duration::from_secs(1) || !self.spots.contains_key(&Spot::RecycleBin) {
            self.last_check = Instant::now();
            self.spots.insert(Spot::RecycleBin, platform::recycle_bin_size());
            ctx.request_repaint_after(Duration::from_secs(1));
        }
        self.spots[&Spot::RecycleBin]
    }
}

impl eframe::App for Dusty {
    fn ui(&mut self, ui: &mut Ui, _frame: &mut eframe::Frame) {
        let ctx = ui.ctx().clone();
        self.receive(&ctx);
        let p = Palette::of(&ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.floor).inner_margin(Margin { left: 22, right: 22, top: 14, bottom: 14 }))
            .show(ui, |ui| {
                self.header(ui);
                ui.add_space(8.0);
                let rest = ui.available_rect_before_wrap();
                ui.scope_builder(UiBuilder::new().max_rect(rest), |ui| match self.view {
                    View::Find => self.find_view(ui),
                    View::Clean => self.clean_view(ui),
                });
            });
        self.dialogs(&ctx);

        self.settings.min_size = self.limits.size;
        self.settings.min_days = self.limits.days;
        let settled = !ctx.input(|i| i.pointer.any_down());
        if !self.demo && settled && self.settings != self.saved {
            self.settings.save();
            self.saved = self.settings.clone();
        }
    }
}

struct Columns {
    tick: Rect,
    name: Rect,
    kind: Rect,
    used: Rect,
    size: Rect,
    open: Rect,
}

impl Columns {
    fn of(row: Rect) -> Columns {
        let at = |x0: f32, x1: f32| Rect::from_min_max(pos2(x0, row.top()), pos2(x1, row.bottom()));
        let right = row.right();
        let (open, size, used, kind) = (right - 52.0, right - 150.0, right - 390.0, right - 570.0);
        Columns {
            tick: at(row.left(), row.left() + 48.0),
            name: at(row.left() + 50.0, kind - 16.0),
            kind: at(kind, used - 12.0),
            used: at(used, size - 8.0),
            size: at(size, open - 8.0),
            open: at(open, right - 8.0),
        }
    }
}

fn freed(l: Lang, bytes: u64) -> String {
    let size = l.size(bytes);
    match l {
        Lang::En => format!("{size} freed."),
        Lang::Hu => format!("{size} felszabadult."),
    }
}

/// One line in a confirmation.
fn brief(ui: &mut Ui, p: &Palette, l: Lang, item: &Item) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(shorten(&item.name, 46)).font(theme::semi(15.0)))
            .on_hover_text(item.path.display().to_string());
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.add_space(12.0);
            ui.label(l.size(item.size));
            ui.label(RichText::new(l.ago(item.idle_days(now()))).color(p.quiet));
        });
    });
}

/// Keeps both ends of a long path.
fn middle(s: &str, max: usize) -> String {
    let n = s.chars().count();
    if n <= max || max < 12 {
        return s.to_string();
    }
    let head = max / 3;
    let tail = max - head - 1;
    format!("{}…{}", s.chars().take(head).collect::<String>(), s.chars().skip(n - tail).collect::<String>())
}

fn tick(ui: &Ui, p: &Palette, cell: Rect, on: bool, r: &egui::Response) {
    let rect = Rect::from_center_size(cell.center(), vec2(18.0, 18.0));
    let round = CornerRadius::same(4);
    if on {
        ui.painter().rect_filled(rect, round, p.action);
        let c = rect.center();
        ui.painter()
            .line(vec![c + vec2(-4.5, 0.5), c + vec2(-1.2, 3.8), c + vec2(4.8, -3.4)], Stroke::new(2.2, p.on_action));
    } else {
        let colour = if r.hovered() { p.action } else { p.quiet };
        ui.painter().rect_stroke(rect, round, Stroke::new(1.5, colour), StrokeKind::Inside);
    }
}

fn focus_ring(ui: &Ui, p: &Palette, r: &egui::Response, rect: Rect) {
    if r.has_focus() {
        ui.painter().rect_stroke(
            rect.shrink(2.0),
            CornerRadius::same(4),
            Stroke::new(2.0, p.action),
            StrokeKind::Inside,
        );
    }
}

fn arrow(ui: &Ui, c: egui::Pos2, down: bool, p: &Palette) {
    let d = if down { 2.0 } else { -2.0 };
    ui.painter().line(vec![c + vec2(-4.0, -d), c + vec2(0.0, d), c + vec2(4.0, -d)], Stroke::new(1.8, p.ink));
}

fn folder_icon(ui: &Ui, c: egui::Pos2, colour: egui::Color32) {
    let s = Stroke::new(1.5, colour);
    let pts = [(-8.0, 6.0), (-8.0, -6.0), (-2.5, -6.0), (-0.5, -3.5), (8.0, -3.5), (8.0, 6.0), (-8.0, 6.0)];
    ui.painter().line(pts.iter().map(|(x, y)| c + vec2(*x, *y)).collect(), s);
}

fn chip(ui: &mut Ui, p: &Palette, label: &str, on: bool) -> bool {
    let text = RichText::new(label).font(theme::semi(14.0)).color(if on { p.on_action } else { p.ink });
    let r = ui.add(Button::new(text).fill(if on { p.action } else { p.sheet }));
    r.widget_info(|| WidgetInfo::selected(Role::Button, true, on, label));
    r.clicked()
}

/// A drive to look in, drawn as a wide bar that shows how full it is.
fn drive_row(ui: &mut Ui, p: &Palette, l: Lang, d: &Drive, on: bool) -> bool {
    let (rect, r) = ui.allocate_exact_size(vec2(ui.available_width(), 66.0), Sense::click());
    ui.painter().rect_filled(rect, CornerRadius::same(6), p.sheet);
    let edge = if on { Stroke::new(2.0, p.action) } else { Stroke::new(1.0, p.line) };
    ui.painter().rect_stroke(rect, CornerRadius::same(6), edge, StrokeKind::Inside);
    tick(ui, p, Rect::from_min_size(rect.min, vec2(48.0, rect.height())), on, &r);
    let name = if d.label.is_empty() { d.short() } else { format!("{}  {}", d.short(), d.label) };
    ui.painter().text(rect.min + vec2(52.0, 25.0), Align2::LEFT_CENTER, &name, theme::semi(17.0), p.ink);
    let room = match l {
        Lang::En => format!("{} free of {}", l.size(d.free), l.size(d.total)),
        Lang::Hu => format!("{} szabad, összesen {}", l.size(d.free), l.size(d.total)),
    };
    ui.painter().text(
        pos2(rect.right() - 18.0, rect.top() + 25.0),
        Align2::RIGHT_CENTER,
        room,
        theme::text(15.0),
        p.quiet,
    );
    let bar = Rect::from_min_max(
        pos2(rect.left() + 52.0, rect.bottom() - 24.0),
        pos2(rect.right() - 18.0, rect.bottom() - 14.0),
    );
    theme::gauge(ui.painter(), bar, 1.0 - d.free as f32 / d.total.max(1) as f32, p, p.floor);
    focus_ring(ui, p, &r, rect);
    r.widget_info(|| WidgetInfo::selected(Role::CheckBox, true, on, &name));
    r.clicked()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_paths_keep_both_ends() {
        let s = middle(r"C:\Users\someone\very\long\folder\name\that\goes\on\file.iso", 30);
        assert_eq!(s.chars().count(), 30);
        assert!(s.starts_with(r"C:\Users") && s.ends_with("file.iso"));
        assert_eq!(middle("short", 30), "short");
    }
}
