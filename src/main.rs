//! Dusty finds the big games and files you forgot about, and helps you remove them safely.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

mod app;
mod art;
mod blocks;
mod clean;
mod demo;
mod dust;
mod filter;
mod folder;
mod guard;
mod i18n;
mod memory;
mod model;
mod platform;
mod remove;
mod scan;
mod settings;
mod sources;
mod theme;
mod usage;
mod vdf;
mod views;
mod widgets;

use eframe::egui;
use std::path::PathBuf;

fn main() -> eframe::Result {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let flag = |name: &str| args.iter().any(|a| a == name);
    let value = |name: &str| args.iter().position(|a| a == name).and_then(|i| args.get(i + 1)).cloned();

    if let Some(file) = value("--report") {
        std::process::exit(report(&file, value("--in").map(PathBuf::from)));
    }

    let shot = value("--shot");
    let demo = flag("--demo") || shot.is_some();
    let icon = eframe::icon_data::from_png_bytes(include_bytes!("../assets/icon.png")).unwrap_or_default();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Dusty")
            .with_inner_size([1240.0, 820.0])
            .with_min_inner_size([1000.0, 640.0])
            .with_icon(icon),
        ..Default::default()
    };
    eframe::run_native(
        "Dusty",
        options,
        Box::new(|cc| {
            let mut app = app::Dusty::new(cc, demo);
            if let Some(file) = &shot {
                let lang = if value("--lang").as_deref() == Some("hu") { i18n::Lang::Hu } else { i18n::Lang::En };
                app.stage(&cc.egui_ctx, &value("--scene").unwrap_or_default(), lang, flag("--dark"));
                photograph(&cc.egui_ctx, file.clone());
            }
            Ok(Box::new(app))
        }),
    )
}

/// Saves a picture of the window once it has settled, then quits.
fn photograph(ctx: &egui::Context, file: String) {
    let ctx = ctx.clone();
    std::thread::spawn(move || {
        for _ in 0..18 {
            std::thread::sleep(std::time::Duration::from_millis(120));
            ctx.request_repaint();
        }
        let done = ctx.clone();
        ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot(egui::ScreenshotCallback::new(move |image| {
            let [w, h] = image.resolution();
            let bytes: Vec<u8> = image.pixels().iter().flat_map(|p| p.to_array()).collect();
            if let Err(e) = image::save_buffer(&file, &bytes, w as u32, h as u32, image::ColorType::Rgba8) {
                eprintln!("{e}");
            }
            done.send_viewport_cmd(egui::ViewportCommand::Close);
            done.request_repaint();
        })));
        ctx.request_repaint();
    });
}

/// Scans without a window and writes what was found as tab-separated text.
fn report(file: &str, root: Option<PathBuf>) -> i32 {
    let roots = root.map(|r| vec![r]).unwrap_or_else(|| platform::drives().into_iter().map(|d| d.root).collect());
    let scan = scan::start(roots, || {});
    let lang = i18n::Lang::En;
    let mut items: Vec<model::Item> = Vec::new();
    for event in scan.events.iter() {
        match event {
            scan::Event::Found(item) => items.push(item),
            scan::Event::Done => break,
        }
    }
    items.sort_by_key(|i| std::cmp::Reverse(i.size));
    let mut out = String::from("size\tkind\tlast used\tevidence\tname\tpath\n");
    for i in &items {
        out.push_str(&format!(
            "{}\t{}\t{}\t{:?}\t{}\t{}\n",
            lang.size(i.size),
            lang.kind(i.kind),
            lang.date(i.last_used),
            i.evidence,
            i.name,
            i.path.display()
        ));
    }
    match std::fs::write(file, out) {
        Ok(()) => 0,
        Err(e) => {
            eprintln!("{file}: {e}");
            1
        }
    }
}
