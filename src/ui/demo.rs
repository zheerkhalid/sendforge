//! Invented phones and files, for trying SendForge out and for pictures.

use super::app::{App, Dialog};
use crate::clock;
use crate::config::Got;
use crate::firewall::Verdict;
use crate::hub::{demo_device, Item, Share, State, What};
use crate::nets::{Kind, Net};
use crate::secret;
use crate::store::TempDir;
use crate::wifi::Wifi;
use std::path::{Path, PathBuf};

/// A small landscape, so that lists show pictures without anybody's photo.
pub fn landscape(p: &Path, sky: [u8; 3], hill: [u8; 3]) {
    let img = image::RgbImage::from_fn(480, 360, |x, y| {
        let (fx, fy) = (x as f32 / 480.0, y as f32 / 360.0);
        let far = 0.55 + 0.10 * (fx * 7.0).sin() + 0.04 * (fx * 17.0).cos();
        let near = 0.75 + 0.08 * (fx * 5.0 + 1.0).cos();
        let sun = (fx - 0.72).powi(2) + ((fy - 0.27) * 0.75).powi(2) < 0.0045;
        let mix =
            |a: [u8; 3], b: [u8; 3], t: f32| [0, 1, 2].map(|i| (a[i] as f32 + (b[i] as f32 - a[i] as f32) * t) as u8);
        image::Rgb(if fy > near {
            mix(hill, [10, 20, 30], 0.45)
        } else if fy > far {
            hill
        } else if sun {
            [255, 244, 200]
        } else {
            mix(sky, [255, 235, 215], fy)
        })
    });
    let _ = img.save(p);
}

pub fn wifi() -> Dialog {
    Dialog::Wifi(Some(Ok(Wifi {
        name: "Home Wi-Fi".into(),
        code: "WIFI:T:WPA;S:Home Wi-Fi;P:only-a-demo;;".into(),
    })))
}

pub fn faster(on: bool) -> Dialog {
    Dialog::Faster(Some(Ok(crate::hotspot::Hotspot {
        join: on.then(|| crate::wifi::with_password("Home PC", "only-a-demo")),
        fast: on,
        can_fast: true,
    })))
}

pub fn fill(app: &mut App, view: &str) -> Option<TempDir> {
    let t = TempDir::new("demo");
    let at = |n: &str| t.0.join(n);
    landscape(&at("IMG_2041.jpg"), [70, 130, 220], [60, 130, 90]);
    landscape(&at("IMG_2042.jpg"), [240, 130, 90], [90, 70, 120]);
    landscape(&at("Wallpaper.jpg"), [90, 80, 200], [40, 110, 130]);
    app.settings.folder = Some(PathBuf::from("C:\\Users\\You\\Downloads\\SendForge"));
    app.nets = vec![Net {
        name: "Wi-Fi".into(),
        ip: "192.168.1.24".parse().unwrap(),
        kind: Kind::Wifi,
        gateway: true,
        made_up: false,
        guid: String::new(),
    }];
    let fire = matches!(view, "firewall");
    app.fire = Some((if fire { Verdict::NoRule } else { Verdict::Open }, false));
    app.dialog = match view {
        "help" => Dialog::Help,
        "faster" => faster(false),
        "hotspot" => faster(true),
        "settings" => Dialog::Settings,
        "wifi" => wifi(),
        "firewall" => Dialog::Firewall,
        "text" => Dialog::Text("https://zheer.dev".into()),
        "risky" => Dialog::OpenRisky("setup.exe".into()),
        _ => Dialog::None,
    };
    if view == "start" {
        return Some(t);
    }
    let share = |name: &str, size, what, taken: &[&str], going| Share {
        id: secret::id(),
        name: name.into(),
        size,
        what,
        taken: taken.iter().map(|s| s.to_string()).collect(),
        going,
    };
    let now = clock::now();
    let item = |name: &str, path: Option<PathBuf>, size: u64, text: Option<&str>, from: &str, state, done| Item {
        device: String::new(),
        id: secret::id(),
        got: Got {
            from: from.into(),
            name: name.into(),
            path,
            size,
            text: text.map(Into::into),
            when: now,
        },
        state,
        done,
        speed: 38.4 * 1048576.0,
    };
    const MB: u64 = 1024 * 1024;
    app.hub.demo(|d, s, i| {
        d.push(demo_device("Sara's iPhone", "demo"));
        d.push(demo_device("Galaxy S24", "demo2"));
        if view == "ask" {
            let mut n = demo_device("Pixel 9", "demo3");
            n.allowed = false;
            d.push(n);
        }
        s.push(share(
            "Wallpaper.jpg",
            3 * MB,
            What::File(at("Wallpaper.jpg")),
            &["Sara's iPhone"],
            None,
        ));
        s.push(share(
            "Summer trip",
            412 * MB,
            What::Folder("Summer trip".into(), Some((86, 412 * MB))),
            &[],
            None,
        ));
        s.push(share(
            "Boarding pass.pdf",
            MB / 3,
            What::File("Boarding pass.pdf".into()),
            &[],
            Some((MB / 5, MB / 3)),
        ));
        i.push(item(
            "https://zheer.dev",
            None,
            17,
            Some("https://zheer.dev"),
            "Galaxy S24",
            State::Done,
            17,
        ));
        i.push(item(
            "وێنەی گەشتەکە.jpg",
            Some(at("IMG_2041.jpg")),
            4 * MB,
            None,
            "Sara's iPhone",
            State::Done,
            4 * MB,
        ));
        i.push(item(
            "IMG_2042.jpg",
            Some(at("IMG_2042.jpg")),
            5 * MB,
            None,
            "Sara's iPhone",
            State::Done,
            5 * MB,
        ));
        i.push(item(
            "Birthday.mov",
            None,
            1840 * MB,
            None,
            "Sara's iPhone",
            State::Coming,
            1190 * MB,
        ));
    });
    Some(t)
}
