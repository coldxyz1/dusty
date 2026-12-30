//! The window's state, its dialogs, and everything that happens in the background.

use crate::blocks::Blocks;
use crate::clean::Spot;
use crate::demo;
use crate::dust::Dust;
use crate::filter::{Limits, shorten};
use crate::guard::Guard;
use crate::i18n::Lang;
use crate::memory::{self, Remembered};
use crate::model::{Item, Kind, now};
use crate::platform::{self, Drive};
use crate::remove::{self, Failure};
use crate::scan::{self, Event, Scan};
use crate::settings::Settings;
use crate::theme::{self, Palette};
use crate::views::{brief, cancel};
use eframe::egui::{
    self, Align, Key, Layout, Margin, Modal, RichText, ScrollArea, ThemePreference, Ui, UiBuilder, vec2,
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
pub enum Sort {
    Size,
    Used,
    Name,
}

/// Work done on another thread reports back with one of these.
enum Outcome {
    Recycled(Vec<(Item, Result<(), Failure>)>),
    Deleted(Box<Item>, Result<(), Failure>),
    Remembered(Option<Remembered>),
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

/// What just happened.
#[derive(Clone)]
pub struct Notice {
    pub bytes: u64,
    pub text: String,
    /// Whether to offer emptying the Recycle Bin.
    pub bin: bool,
    /// When it first showed.
    pub since: Option<f64>,
}

pub struct Dusty {
    pub settings: Settings,
    saved: Settings,
    pub demo: bool,
    pub drives: Vec<Drive>,
    pub chosen: HashSet<PathBuf>,
    pub extra: Vec<PathBuf>,
    pub view: View,
    pub limits: Limits,
    pub items: Vec<Item>,
    pub now: i64,
    pub scan: Option<Scan>,
    pub scanned: bool,
    pub stopped: bool,
    pub kinds: HashSet<Kind>,
    pub search: String,
    pub sort: Sort,
    pub selected: HashSet<PathBuf>,
    pub scroll_to: Option<PathBuf>,
    dialog: Option<Dialog>,
    jobs: Vec<Receiver<Outcome>>,
    pub notice: Option<Notice>,
    pub spots: HashMap<Spot, u64>,
    pub ticked: HashSet<Spot>,
    pub asked_spots: bool,
    last_check: Instant,
    pub dust: Dust,
    pub blocks: Blocks,
    /// Pointed at in the blocks, and in the list.
    pub over: Option<usize>,
    pub pointed: Option<usize>,
    /// When the app, and the open view, appeared.
    pub opened: f64,
    pub view_since: f64,
    scan_since: Instant,
    /// Files checked and seconds taken by the last complete scan.
    pub took: Option<(u64, f32)>,
    /// When what's shown was found, if that was in an earlier run.
    pub from: Option<i64>,
    /// Collects a repeated scan, while the earlier results stay on show.
    fresh: Option<Vec<Item>>,
}

impl Dusty {
    pub fn new(cc: &eframe::CreationContext<'_>, demo: bool) -> Self {
        theme::install(&cc.egui_ctx);
        let settings = Settings::load();
        let drives = if demo { demo::drives() } else { platform::drives() };
        let mut app = Dusty {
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
            selected: HashSet::new(),
            scroll_to: None,
            dialog: None,
            jobs: Vec::new(),
            notice: None,
            spots: HashMap::new(),
            ticked: Spot::ALL.into_iter().filter(|s| s.on_by_default()).collect(),
            asked_spots: false,
            last_check: Instant::now(),
            dust: Dust::new(&cc.egui_ctx),
            blocks: Blocks::default(),
            over: None,
            pointed: None,
            opened: 0.0,
            view_since: -1.0,
            scan_since: Instant::now(),
            took: None,
            from: None,
            fresh: None,
        };
        app.apply_theme(&cc.egui_ctx);
        if !demo && memory::exists() {
            // Goes straight to the results. They land in a moment.
            app.scanned = true;
            app.job(&cc.egui_ctx, || Outcome::Remembered(memory::load()));
        }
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
            "crowd" => self.items = demo::crowd(),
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

    pub fn apply_theme(&self, ctx: &egui::Context) {
        ctx.set_theme(match self.settings.dark {
            None => ThemePreference::System,
            Some(true) => ThemePreference::Dark,
            Some(false) => ThemePreference::Light,
        });
    }

    pub fn start_scan(&mut self, ctx: &egui::Context) {
        self.now = now();
        self.items.clear();
        self.selected.clear();
        self.notice = None;
        self.from = None;
        self.fresh = None;
        self.scanned = true;
        self.stopped = false;
        self.took = None;
        self.scan_since = Instant::now();
        if self.demo {
            self.items = demo::items();
            return;
        }
        let roots = self.roots();
        let ctx = ctx.clone();
        self.scan = Some(scan::start(roots, move || ctx.request_repaint()));
    }

    /// Looks again in the background, leaving everything on show as it is until that's done.
    fn refresh(&mut self, ctx: &egui::Context) {
        self.fresh = Some(Vec::new());
        self.scan_since = Instant::now();
        let waker = ctx.clone();
        self.scan = Some(scan::start(self.roots(), move || waker.request_repaint()));
    }

    fn finish_scan(&mut self, files: u64) {
        self.scan = None;
        let fresh = self.fresh.take();
        if self.stopped {
            return;
        }
        self.took = Some((files, self.scan_since.elapsed().as_secs_f32()));
        if let Some(fresh) = fresh {
            self.items = fresh;
            self.now = now();
            self.from = None;
            let there: HashSet<&PathBuf> = self.items.iter().map(|i| &i.path).collect();
            self.selected.retain(|p| there.contains(p));
        }
        memory::save(self.now, &self.roots(), &self.items);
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
                    Event::Found(item) => self.fresh.as_mut().unwrap_or(&mut self.items).push(item),
                    Event::Done => done = true,
                }
            }
            let files = scan.progress.files.load(Relaxed);
            let title = if done {
                self.finish_scan(files);
                "Dusty".to_string()
            } else {
                ctx.request_repaint_after(Duration::from_millis(100));
                format!("Dusty: {}", self.settings.lang.count(files))
            };
            // Shows in the taskbar, for anyone who does something else meanwhile.
            ctx.send_viewport_cmd(egui::ViewportCommand::Title(title));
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
                    let text = l.t(
                        "moved to the Recycle Bin. Empty it to get the space back",
                        "a Lomtárba került. Ürítsd ki, hogy a hely felszabaduljon",
                    );
                    self.tell(after.recycled, text, true);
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
                    self.tell_freed(item.size);
                }
                self.refresh_drives();
            }
            Outcome::Remembered(None) => self.scanned = false,
            Outcome::Remembered(Some(last)) => {
                self.now = now();
                self.from = Some(last.when);
                self.items = last.items;
                let drives: HashSet<&PathBuf> = self.drives.iter().map(|d| &d.root).collect();
                let roots: Vec<PathBuf> = last.roots.into_iter().filter(|r| r.is_dir()).collect();
                self.extra = roots.iter().filter(|r| !drives.contains(r)).cloned().collect();
                self.chosen = roots.into_iter().collect();
                if self.chosen.is_empty() {
                    self.scanned = false;
                } else {
                    self.refresh(ctx);
                }
            }
            Outcome::Measured(spot, size) => {
                self.spots.insert(spot, size);
            }
            Outcome::Cleaned(bytes) | Outcome::Emptied(bytes) => {
                self.dialog = None;
                self.tell_freed(bytes);
                self.refresh_drives();
                self.measure_spots(ctx);
            }
        }
    }

    fn forget(&mut self, item: &Item) {
        if let Some(rect) = self.blocks.place_of(&item.path).filter(|_| !self.dust.still) {
            self.blocks.specks.puff(rect, theme::paint(item.kind));
        }
        self.items.retain(|i| i.path != item.path);
        if let Some(fresh) = &mut self.fresh {
            fresh.retain(|i| i.path != item.path);
        }
        self.selected.remove(&item.path);
    }

    fn refresh_drives(&mut self) {
        if !self.demo {
            self.drives = platform::drives();
        }
    }

    pub fn measure_spots(&mut self, ctx: &egui::Context) {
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

    pub fn passes(&self, item: &Item) -> bool {
        let needle = self.search.trim().to_lowercase();
        (self.kinds.is_empty() || self.kinds.contains(&item.kind))
            && (needle.is_empty()
                || item.name.to_lowercase().contains(&needle)
                || item.path.to_string_lossy().to_lowercase().contains(&needle))
    }

    /// Indices of everything the filters let through, biggest first.
    pub fn found(&self) -> Vec<usize> {
        let mut v: Vec<usize> = (0..self.items.len())
            .filter(|&i| self.limits.admits(&self.items[i], self.now) && self.passes(&self.items[i]))
            .collect();
        v.sort_by(|&a, &b| {
            let (a, b) = (&self.items[a], &self.items[b]);
            b.size.cmp(&a.size).then_with(|| a.path.cmp(&b.path))
        });
        v
    }

    /// The same, in the order picked for the list.
    pub fn sorted(&self, found: &[usize]) -> Vec<usize> {
        let mut v = found.to_vec();
        match self.sort {
            Sort::Size => {}
            Sort::Used => v.sort_by_key(|&i| self.items[i].last_used),
            Sort::Name => v.sort_by_cached_key(|&i| self.items[i].name.to_lowercase()),
        }
        v
    }

    pub fn stop_scan(&mut self) {
        self.stopped = true;
        if let Some(s) = &self.scan {
            s.progress.stop.store(true, Relaxed);
        }
    }

    pub fn ask_to_remove(&mut self) {
        self.dialog = Some(Dialog::Confirm);
    }

    pub fn ask_to_empty_bin(&mut self) {
        self.dialog = Some(Dialog::EmptyBin);
    }

    pub fn ask_to_clean(&mut self) {
        self.dialog = Some(Dialog::ConfirmClean);
    }

    fn tell(&mut self, bytes: u64, text: &str, bin: bool) {
        self.notice = Some(Notice { bytes, text: text.into(), bin, since: None });
    }

    fn tell_freed(&mut self, bytes: u64) {
        self.tell(bytes, self.settings.lang.t("freed", "felszabadult"), false);
    }

    pub fn toggle(&mut self, path: &PathBuf) {
        if !self.selected.remove(path) {
            self.selected.insert(path.clone());
        }
    }

    fn dialogs(&mut self, ctx: &egui::Context) {
        let Some(dialog) = self.dialog.take() else { return };
        let p = Palette::of(ctx);
        let l = self.settings.lang;
        let modal = Modal::new(egui::Id::unique("dialog")).frame(
            egui::Frame::new()
                .fill(p.panel)
                .corner_radius(18)
                .stroke(egui::Stroke::new(1., p.line))
                .inner_margin(26)
                .shadow(ctx.global_style().visuals.window_shadow),
        );
        let title = |ui: &mut Ui, s: String| ui.label(RichText::new(s).font(theme::bold(24.0)));
        let escape = ctx.input(|i| i.key_pressed(Key::Escape));
        match dialog {
            Dialog::Confirm => {
                let picked = self.picked();
                let (files, installed): (Vec<_>, Vec<_>) = picked.iter().partition(|i| i.removal.is_trash());
                let total: u64 = picked.iter().map(|i| i.size).sum();
                let (mut go, mut close) = (false, escape || picked.is_empty());
                modal.show(ctx, |ui| {
                    ui.set_width(540.0);
                    title(ui, match l {
                        Lang::En => format!("Review removal  ·  {}  /  {}", l.things(picked.len()), l.size(total)),
                        Lang::Hu => format!("Eltávolítás  ·  {} elem  /  {}", picked.len(), l.size(total)),
                    });
                    ScrollArea::vertical().max_height(320.0).show(ui, |ui| {
                        if !files.is_empty() {
                            ui.add_space(6.0);
                            ui.label(l.t("These go to the Recycle Bin, where you can still get them back:", "Ezek a Lomtárba kerülnek, ahonnan még visszahozhatók:"));
                            files.iter().for_each(|i| brief(ui, l, i, self.now));
                        }
                        if !installed.is_empty() {
                            ui.add_space(6.0);
                            ui.label(l.t("These are installed. The next step opens the uninstaller for each one:", "Ezek telepítve vannak. A következő lépésben mindegyiknek megnyithatod az eltávolítóját:"));
                            installed.iter().for_each(|i| brief(ui, l, i, self.now));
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
                        close |= cancel(ui, l);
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
                                    .min_size(vec2(0.0, 44.0)),
                            )
                            .clicked();
                        close |= cancel(ui, l);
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
                            let (mark, color) = crate::art::category(*s);
                            let (area, _) = ui.allocate_exact_size(vec2(26., 26.), egui::Sense::hover());
                            ui.painter().rect_filled(area, 7, color.gamma_multiply(0.18));
                            crate::art::icon(ui.painter(), area.center(), mark, p.ink, 0.78);
                            ui.label(RichText::new(l.spot(*s).0).font(theme::bold(15.0)));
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
                                    .min_size(vec2(0.0, 44.0)),
                            )
                            .clicked();
                        close |= cancel(ui, l);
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
                                ui.label(RichText::new(shorten(&item.name, 56)).font(theme::bold(16.0)));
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
                                        ui.label(RichText::new(shorten(&item.name, 40)).font(theme::bold(16.0)));
                                        let (text, colour) = match state {
                                            None => (l.size(item.size), p.quiet),
                                            Some(Ok(())) if matches!(item.removal, crate::model::Removal::Open(_)) => (
                                                l.t("Opened. Find it there and uninstall it.", "Megnyitva. Keresd meg ott, és távolítsd el.").into(),
                                                p.quiet,
                                            ),
                                            Some(Ok(())) => (l.t("Opened. Follow its steps.", "Megnyitva. Kövesd a lépéseit.").into(), p.quiet),
                                            Some(Err(_)) => (
                                                l.t("Couldn't open it. Uninstall it from Windows settings.", "Nem nyílt meg. Távolítsd el a Windows-beállításokban.").into(),
                                                p.danger,
                                            ),
                                        };
                                        ui.label(RichText::new(text).size(14.0).color(colour));
                                    });
                                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                                        if ui.add(egui::Button::new(l.uninstall_label(item)).fill(p.room)).clicked() {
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
                        self.tell_freed(item.size);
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
        let time = ctx.input(|i| i.time);
        if self.opened == 0.0 {
            self.opened = time;
        }
        self.receive(&ctx);
        if let Some(notice) = &mut self.notice {
            notice.since.get_or_insert(time);
        }
        let p = Palette::of(&ctx);
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(p.room).inner_margin(Margin { left: 22, right: 22, top: 14, bottom: 14 }))
            .show(ui, |ui| {
                self.header(ui);
                let top = ui.available_rect_before_wrap();
                ui.painter().hline(top.x_range().expand(22.), top.top() + 4., egui::Stroke::new(1., p.line));
                ui.add_space(20.);
                // A view that has just been opened settles into place.
                let t = if self.dust.still { 1.0 } else { ((time - self.view_since) / 0.2).clamp(0.0, 1.0) as f32 };
                let mut rest = ui.available_rect_before_wrap();
                if t < 1.0 {
                    rest = rest.translate(vec2(0.0, 10.0 * (1.0 - crate::blocks::arrive(t))));
                    ctx.request_repaint();
                }
                ui.scope_builder(UiBuilder::new().max_rect(rest), |ui| {
                    ui.set_opacity(t * t * (3. - 2. * t));
                    match self.view {
                        View::Find => self.find_view(ui),
                        View::Clean => self.clean_view(ui),
                    }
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
