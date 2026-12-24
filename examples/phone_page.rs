//! The phone's page on 127.0.0.1 only, for looking at it in a browser of this
//! PC: `cargo run --example phone_page <folder for received files> <files...>`.
//! Prints the address with its key and runs until its input ends.

fn main() {
    let mut a = std::env::args_os().skip(1).map(std::path::PathBuf::from);
    let folder = a.next().expect("a folder for received files");
    let hub = sendforge::selftest::quiet_hub(folder, false);
    let port = std::env::var("PORT").ok().and_then(|p| p.parse().ok()).unwrap_or(0);
    let s = sendforge::server::Server::start(hub.clone(), std::net::Ipv4Addr::LOCALHOST, port).expect("a port");
    let mut files: Vec<std::path::PathBuf> = a.collect();
    if files.is_empty() {
        // Invented ones, for pictures.
        let d = std::env::temp_dir().join(format!("sendforge-page-{}", std::process::id()));
        let trip = d.join("Summer trip");
        std::fs::create_dir_all(&trip).expect("a folder");
        files = vec![
            d.join("Boarding pass.pdf"),
            d.join("Sunset.jpg"),
            trip.clone(),
            d.join("Lake.jpg"),
        ];
        std::fs::write(&files[0], vec![0; 341_000]).expect("a file");
        sendforge::ui::landscape(&files[1], [240, 130, 90], [90, 70, 120]);
        sendforge::ui::landscape(&files[3], [70, 130, 220], [60, 130, 90]);
        for n in 1..=12 {
            std::fs::write(trip.join(format!("{n}.jpg")), vec![0; 2_400_000]).expect("a file");
        }
    }
    hub.share(files);
    hub.share_text("سڵاو! ئەمە دەقێکە لە کۆمپیوتەرەوە.");
    hub.share_text("https://zheer.dev");
    let look = hub.look(&Default::default()).unwrap_or_default();
    println!(
        "{} {}",
        sendforge::server::link("127.0.0.1", s.port, &look.key),
        look.code
    );
    let _ = std::io::read_to_string(std::io::stdin());
    hub.close();
}
