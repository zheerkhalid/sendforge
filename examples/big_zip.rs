//! Writes the ZIP of a folder to a file, the way a phone gets it:
//! `cargo run --example big_zip <folder> <file.zip>`.

fn main() -> std::io::Result<()> {
    let a: Vec<std::path::PathBuf> = std::env::args_os().skip(1).map(Into::into).collect();
    let e = sendforge::zipper::collect(&a[..1])?;
    let mut f = std::io::BufWriter::with_capacity(1 << 20, std::fs::File::create(&a[1])?);
    sendforge::zipper::write(&e, &mut f)?;
    std::io::Write::flush(&mut f)?;
    let is = f.get_ref().metadata()?.len();
    println!("announced {}, written {is}", sendforge::zipper::length(&e));
    assert_eq!(is, sendforge::zipper::length(&e));
    Ok(())
}
