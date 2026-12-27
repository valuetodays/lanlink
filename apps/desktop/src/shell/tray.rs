//! Native tray, attached once on the event loop thread. No message data.
use super::{Actions, EXIT, MINIMIZE, SHOW};
use eframe::egui;
use std::sync::Arc;
use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

fn pixels() -> Vec<u8> {
    let mut rgba = Vec::with_capacity(32 * 32 * 4);
    for y in 0..32 {
        for x in 0..32 {
            let dx = (x - 6_i32).min(25 - x).min(0);
            let dy = (y - 6_i32).min(25 - y).min(0);
            let corner = dx * dx + dy * dy;
            let color = if corner > 36 {
                [0, 0, 0, 0]
            } else if (7..=11).contains(&x) && (7..=24).contains(&y)
                || (7..=24).contains(&x) && (20..=24).contains(&y)
            {
                [255, 255, 255, 255]
            } else if (18..=24).contains(&x) && (7..=13).contains(&y) {
                [105, 240, 195, 255]
            } else {
                [23, 74, 145, 255]
            };
            rgba.extend(color);
        }
    }
    rgba
}

pub(super) fn install(ctx: &egui::Context, actions: &Actions) -> Option<TrayIcon> {
    let show = MenuItem::new("Show LanLink", true, None);
    let minimize = MenuItem::new("Minimize", true, None);
    let exit = MenuItem::new("Exit Desktop...", true, None);
    let menu = Menu::with_items(&[&show, &minimize, &exit]).ok()?;
    let ids = [
        (show.id().clone(), SHOW),
        (minimize.id().clone(), MINIMIZE),
        (exit.id().clone(), EXIT),
    ];
    let icon = Icon::from_rgba(pixels(), 32, 32).ok()?;
    let tray = TrayIconBuilder::new()
        .with_tooltip("LanLink")
        .with_menu(Box::new(menu))
        .with_menu_on_left_click(false)
        .with_icon(icon)
        .build()
        .ok()?;

    let context = ctx.clone();
    let queue = actions.clone();
    let _ = MenuEvent::set_event_handler(Some(Arc::new(move |event: MenuEvent| {
        if let Some((_, action)) = ids.iter().find(|(id, _)| id == &event.id) {
            queue.post(&context, *action);
        }
    })));
    let context = ctx.clone();
    let queue = actions.clone();
    TrayIconEvent::set_event_handler(Some(move |event| {
        if matches!(
            event,
            TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } | TrayIconEvent::DoubleClick {
                button: MouseButton::Left,
                ..
            }
        ) {
            queue.post(&context, SHOW);
        }
    }));
    Some(tray)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn icon_has_an_opaque_mark_and_transparent_corners() {
        let rgba = pixels();
        assert_eq!(rgba.len(), 32 * 32 * 4);
        assert_eq!(rgba[3], 0);
        assert_eq!(rgba[4 * (10 * 32 + 8) + 3], 255);
        assert!(Icon::from_rgba(rgba, 32, 32).is_ok());
    }

    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "requires the private StatusNotifier watcher"]
    fn private_menu() {
        use std::sync::atomic::Ordering;
        use std::time::{Duration, Instant};
        assert_eq!(std::env::var("LANLINK_TEST_TRAY").as_deref(), Ok("private"));
        let ctx = egui::Context::default();
        let actions = Actions::default();
        let _tray = install(&ctx, &actions).expect("tray registration failed");
        let deadline = Instant::now() + Duration::from_secs(10);
        for flag in [SHOW, MINIMIZE, EXIT] {
            while actions.0.load(Ordering::Relaxed) == 0 {
                assert!(Instant::now() < deadline, "tray event timed out");
                std::thread::sleep(Duration::from_millis(10));
            }
            assert_eq!(actions.0.swap(0, Ordering::Relaxed), flag);
            println!("TRAY_ACTION_{flag}");
        }
    }
}
