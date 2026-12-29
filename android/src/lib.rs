mod app;
mod flags;
mod phone;
mod store;
mod theme;
mod ui;
mod update;

use phone::Phone;

#[cfg(target_os = "android")]
#[no_mangle]
fn android_main(android: android_activity::AndroidApp) {
    let options = eframe::NativeOptions {
        android_app: Some(android.clone()),
        ..Default::default()
    };
    let _ = run(options, Phone(android));
    // the window library only starts once per process, so the next one is new
    std::process::exit(0);
}

#[cfg(not(target_os = "android"))]
pub fn preview() -> eframe::Result<()> {
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_inner_size([411.0, 860.0]),
        ..Default::default()
    };
    run(options, Phone::default())
}

fn run(options: eframe::NativeOptions, phone: Phone) -> eframe::Result<()> {
    eframe::run_native(
        "Cheesestrap",
        options,
        Box::new(|cc| {
            ui::style(&cc.egui_ctx);
            Ok(Box::new(app::App::new(phone)))
        }),
    )
}
