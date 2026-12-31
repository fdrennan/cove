//! Profile pictures (operator, 2026-12-31: "a users selected profile picture
//! ... first from google but updatable through cove.ndexr.io settings").
//!
//! A person's picture is the one they chose in Cove, else Google's from their
//! sign-in, else none, and Cove draws their initials. Kept as files under the
//! server's state, one per person, so the seat replicas share them and no two
//! people's writes meet:
//!   <key>.jpg      what they chose; an empty file is "my initials, please"
//!   <key>.google   Google's address on the first line, then its picture
//! `key` is the account's email in hex, not its username: a username given up
//! and taken by someone else must not bring a face with it.
//!
//! Every picture is decoded, turned upright, cut square and written again as
//! a small JPEG before it is kept: nothing a person sent is ever served as
//! sent, and where a photo was taken does not travel with it.

use std::collections::HashMap;
use std::io::Cursor;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

use image::ImageDecoder;

use crate::api::messenger::{Done, Picture, PictureFrom, PICTURE_MAX, PICTURES_MAX};

/// The side of a kept picture: sharp at 64 points on a 4x screen.
const SIDE: u32 = 256;
/// The widest or tallest picture taken: a 48-megapixel phone photo fits.
const WIDEST: u32 = 12_000;
/// A kept Google picture is asked for again after this long.
const FRESH: Duration = Duration::from_secs(7 * 86_400);
/// After Google did not answer, how long before it is asked again.
const AGAIN: Duration = Duration::from_secs(600);

fn dir() -> PathBuf {
    PathBuf::from(std::env::var("COVE_STATE_DIR").unwrap_or_else(|_| "/var/lib/cove".into())).join("avatars")
}

fn key(email: &str) -> String {
    email.to_lowercase().bytes().map(|b| format!("{b:02x}")).collect()
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt;
    std::fs::DirBuilder::new().recursive(true).mode(0o700).create(dir).map_err(|e| format!("the picture was not stored: {e}"))?;
    // One name per write, so two at once cannot mix their bytes.
    static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let tmp = dir.join(format!("{name}.{}.{}", std::process::id(), N.fetch_add(1, std::sync::atomic::Ordering::Relaxed)));
    std::fs::write(&tmp, bytes).and_then(|_| std::fs::rename(&tmp, dir.join(name))).map_err(|e| {
        let _ = std::fs::remove_file(&tmp);
        format!("the picture was not stored: {e}")
    })
}

/// Any picture as Cove keeps it: upright, square from the middle, small.
fn square(bytes: &[u8]) -> Result<Vec<u8>, String> {
    const NOT: &str = "that file is not a picture Cove can read - use a PNG, JPEG, WebP, GIF or BMP";
    // One at a time: a large photo is 150 MB while it is open.
    static ONE: Mutex<()> = Mutex::new(());
    let _one = ONE.lock().unwrap_or_else(|p| p.into_inner());
    let mut r = image::ImageReader::new(Cursor::new(bytes)).with_guessed_format().map_err(|_| NOT)?;
    let mut limits = image::Limits::default();
    limits.max_image_width = Some(WIDEST);
    limits.max_image_height = Some(WIDEST);
    limits.max_alloc = Some(256 << 20);
    r.limits(limits);
    let too_big = |e: image::ImageError| match e {
        image::ImageError::Limits(_) => format!("that picture is too large - up to {WIDEST} pixels a side"),
        _ => NOT.to_owned(),
    };
    let mut d = r.into_decoder().map_err(too_big)?;
    let turn = d.orientation().unwrap_or(image::metadata::Orientation::NoTransforms);
    let img = image::DynamicImage::from_decoder(d).map_err(too_big)?;
    let side = img.width().min(img.height());
    if side == 0 {
        return Err(NOT.into());
    }
    let mut img = img
        .crop_imm((img.width() - side) / 2, (img.height() - side) / 2, side, side)
        .resize_exact(SIDE, SIDE, image::imageops::FilterType::Triangle);
    img.apply_orientation(turn);
    // JPEG has no transparency: what shows through is white.
    let rgba = img.to_rgba8();
    let mut rgb = image::RgbImage::new(SIDE, SIDE);
    for (o, p) in rgb.pixels_mut().zip(rgba.pixels()) {
        let a = p[3] as u32;
        *o = image::Rgb([0, 1, 2].map(|i| ((p[i] as u32 * a + 255 * (255 - a)) / 255) as u8));
    }
    let mut out = Vec::new();
    image::codecs::jpeg::JpegEncoder::new_with_quality(&mut out, 88).encode_image(&rgb).map_err(|e| e.to_string())?;
    Ok(out)
}

// ── Google's ──────────────────────────────────────────────────────────────────

/// The address to fetch, larger than the thumbnail Google names, or None for
/// one that is not Google's picture server: the server fetches nothing else.
fn google_url(u: &str) -> Option<String> {
    let path = u.strip_prefix("https://lh3.googleusercontent.com/")?;
    if path.is_empty() || !path.bytes().all(|b| b.is_ascii_alphanumeric() || b"-_/=.~%".contains(&b)) {
        return None;
    }
    let base = match path.rsplit_once("=s") {
        Some((b, size)) if size.strip_suffix("-c").unwrap_or(size).bytes().all(|b| b.is_ascii_digit()) => b,
        _ => return Some(u.to_owned()),
    };
    Some(format!("https://lh3.googleusercontent.com/{base}=s{SIDE}-c"))
}

fn fetch(url: &str) -> Result<Vec<u8>, String> {
    let a: ureq::Agent = ureq::Agent::config_builder().timeout_global(Some(Duration::from_secs(5))).max_redirects(0).http_status_as_error(false).build().into();
    let mut r = a.get(url).call().map_err(|e| e.to_string())?;
    if r.status().as_u16() != 200 {
        return Err(format!("HTTP {}", r.status().as_u16()));
    }
    let b = r.body_mut().with_config().limit(2 << 20).read_to_vec().map_err(|e| e.to_string())?;
    square(&b)
}

/// Google's picture for `email`: the kept one while its address is the same
/// and it is fresh, else asked for; the old one when Google does not answer.
fn google(dir: &Path, email: &str, url: &str, get: impl Fn(&str) -> Result<Vec<u8>, String>) -> Option<Vec<u8>> {
    static FAILED: Mutex<Option<HashMap<String, Instant>>> = Mutex::new(None);
    let ask = google_url(url)?;
    let name = format!("{}.google", key(email));
    let path = dir.join(&name);
    let kept = std::fs::read(&path).ok().and_then(|b| {
        let nl = b.iter().position(|c| *c == b'\n')?;
        Some((b[..nl] == *ask.as_bytes(), b[nl + 1..].to_vec()))
    });
    let fresh = std::fs::metadata(&path).and_then(|m| m.modified()).is_ok_and(|t| t.elapsed().unwrap_or_default() < FRESH);
    if let Some((true, pic)) = &kept {
        if fresh {
            return Some(pic.clone());
        }
    }
    let old = kept.map(|k| k.1);
    let lately = |g: &Option<HashMap<String, Instant>>| g.as_ref().and_then(|m| m.get(&ask)).is_some_and(|t| t.elapsed() < AGAIN);
    if lately(&FAILED.lock().unwrap_or_else(|p| p.into_inner())) {
        return old;
    }
    match get(&ask) {
        Ok(pic) => {
            let mut b = format!("{ask}\n").into_bytes();
            b.extend_from_slice(&pic);
            if let Err(e) = write(dir, &name, &b) {
                eprintln!("a Google profile picture: {e}");
            }
            Some(pic)
        }
        Err(e) => {
            eprintln!("a Google profile picture could not be read: {e}");
            FAILED.lock().unwrap_or_else(|p| p.into_inner()).get_or_insert_with(HashMap::new).insert(ask, Instant::now());
            old
        }
    }
}

// ── Asked ─────────────────────────────────────────────────────────────────────

fn one(dir: &Path, email: &str, url: &str, get: impl Fn(&str) -> Result<Vec<u8>, String>) -> (PictureFrom, Vec<u8>) {
    match std::fs::read(dir.join(format!("{}.jpg", key(email)))) {
        Ok(b) if b.is_empty() => (PictureFrom::Initials, b),
        Ok(b) => (PictureFrom::Chosen, b),
        Err(_) => google(dir, email, url, get).map_or((PictureFrom::Initials, Vec::new()), |b| (PictureFrom::Google, b)),
    }
}

/// The pictures of `who`, for those `email` may see (db.rs `faces`). A name
/// with no picture, or not theirs to see, comes back empty either way.
pub fn pictures(email: &str, who: &[String]) -> Result<Vec<Picture>, String> {
    let who: Vec<String> = who.iter().take(PICTURES_MAX).map(|w| w.trim().to_lowercase()).collect();
    let faces = super::db::faces(email, &who)?;
    let dir = dir();
    Ok(std::thread::scope(|s| {
        let asked: Vec<_> = faces
            .iter()
            .map(|f| {
                let dir = &dir;
                s.spawn(move || {
                    let (from, b) = one(dir, &f.email, &f.google, fetch);
                    Picture { who: f.username.clone(), data: crate::api::b64_encode(&b), from, google: f.email == email && google_url(&f.google).is_some() }
                })
            })
            .collect();
        asked.into_iter().filter_map(|h| h.join().ok()).collect()
    }))
}

/// The person's own picture from `data` (base64, or a data URL's).
pub fn choose(email: &str, data: &str) -> Result<Done, String> {
    choose_in(&dir(), email, data)
}

fn choose_in(dir: &Path, email: &str, data: &str) -> Result<Done, String> {
    let bytes = crate::api::b64_decode(data.split_once(";base64,").map_or(data, |(_, b)| b)).filter(|b| !b.is_empty()).ok_or("that picture did not arrive whole - choose it again")?;
    if bytes.len() > PICTURE_MAX {
        return Err(format!("that picture is over {} MB", PICTURE_MAX >> 20));
    }
    write(dir, &format!("{}.jpg", key(email)), &square(&bytes)?)?;
    Ok(Done::ok("Your picture is changed."))
}

/// Back to Google's picture (`google`), or to initials.
pub fn drop_choice(email: &str, google: bool) -> Result<Done, String> {
    drop_in(&dir(), email, google)
}

fn drop_in(dir: &Path, email: &str, google: bool) -> Result<Done, String> {
    let name = format!("{}.jpg", key(email));
    if !google {
        write(dir, &name, b"")?;
        return Ok(Done::ok("Cove shows your initials."));
    }
    match std::fs::remove_file(dir.join(name)) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => Err(format!("your picture was not removed: {e}")),
        _ => Ok(Done::ok("Cove shows your Google picture.")),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ME: &str = "someone@example.invalid";
    const G: &str = "https://lh3.googleusercontent.com/a/ABC-d_e=s96-c";

    fn tmp(n: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("cove-avatars-{n}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }
    fn png(w: u32, h: u32, f: impl Fn(u32, u32) -> [u8; 4]) -> Vec<u8> {
        let mut out = Cursor::new(Vec::new());
        image::RgbaImage::from_fn(w, h, |x, y| image::Rgba(f(x, y))).write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }
    fn near(p: &image::Rgb<u8>, want: [u8; 3]) -> bool {
        p.0.iter().zip(want).all(|(a, b)| a.abs_diff(b) < 12)
    }

    #[test]
    fn a_picture_is_cut_square_from_its_middle_and_kept_small() {
        // Red edges, a blue middle third: only the middle stays.
        let j = square(&png(900, 300, |x, _| if (300..600).contains(&x) { [0, 0, 255, 255] } else { [255, 0, 0, 255] })).unwrap();
        let i = image::load_from_memory(&j).unwrap().to_rgb8();
        assert_eq!((i.width(), i.height()), (SIDE, SIDE));
        assert!(near(i.get_pixel(12, 128), [0, 0, 255]) && near(i.get_pixel(243, 128), [0, 0, 255]));
        // What was clear is white, not black.
        let c = image::load_from_memory(&square(&png(40, 40, |_, _| [0, 0, 0, 0])).unwrap()).unwrap().to_rgb8();
        assert!(near(c.get_pixel(128, 128), [255, 255, 255]));
        assert!(square(b"<svg onload=alert(1)>").unwrap_err().contains("not a picture"));
        assert!(square(&png(WIDEST + 1, 1, |_, _| [0; 4])).unwrap_err().contains("too large"));
    }

    /// A phone writes the photo sideways and says so beside it (EXIF).
    #[test]
    fn a_phones_photo_is_turned_upright() {
        let mut jpg = Vec::new();
        let img = image::RgbImage::from_fn(64, 64, |x, _| image::Rgb(if x < 32 { [255, 0, 0] } else { [0, 0, 255] }));
        image::codecs::jpeg::JpegEncoder::new_with_quality(&mut jpg, 95).encode_image(&img).unwrap();
        // Orientation 6: turn a quarter clockwise to see it upright.
        let exif: &[u8] = b"Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        let mut with = jpg[..2].to_vec();
        with.extend([0xff, 0xe1]);
        with.extend(((exif.len() + 2) as u16).to_be_bytes());
        with.extend(exif);
        with.extend(&jpg[2..]);
        let i = image::load_from_memory(&square(&with).unwrap()).unwrap().to_rgb8();
        assert!(near(i.get_pixel(128, 30), [255, 0, 0]) && near(i.get_pixel(128, 225), [0, 0, 255]), "left becomes top");
    }

    #[test]
    fn only_googles_picture_server_is_asked() {
        assert_eq!(google_url(G).as_deref(), Some("https://lh3.googleusercontent.com/a/ABC-d_e=s256-c"));
        assert_eq!(google_url("https://lh3.googleusercontent.com/a/ABC").as_deref(), Some("https://lh3.googleusercontent.com/a/ABC"));
        for bad in ["", "http://lh3.googleusercontent.com/a", "https://lh3.googleusercontent.com/", "https://lh3.googleusercontent.com.evil.example/a", "https://lh3.googleusercontent.com@127.0.0.1/a", "https://127.0.0.1/", "file:///etc/passwd", "https://lh3.googleusercontent.com/a b", "https://lh3.googleusercontent.com/a\nb"] {
            assert_eq!(google_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn googles_first_then_the_one_chosen_then_back() {
        let d = tmp("order");
        let g = |_: &str| Ok(b"google".to_vec());
        let down = |_: &str| -> Result<Vec<u8>, String> { panic!("asked again") };
        assert_eq!(one(&d, ME, G, g), (PictureFrom::Google, b"google".to_vec()));
        assert_eq!(one(&d, ME, G, down), (PictureFrom::Google, b"google".to_vec()), "kept, not asked again");
        let mine = crate::api::b64_encode(&png(10, 10, |_, _| [0, 255, 0, 255]));
        choose_in(&d, ME, &format!("data:image/png;base64,{mine}")).unwrap();
        let (from, b) = one(&d, "Someone@Example.invalid", G, down);
        assert!(from == PictureFrom::Chosen && image::load_from_memory(&b).is_ok());
        // A bad file leaves the picture as it was.
        assert!(choose_in(&d, ME, &crate::api::b64_encode(b"hello")).is_err());
        assert!(choose_in(&d, ME, "").is_err());
        assert_eq!(one(&d, ME, G, down).1, b);
        drop_in(&d, ME, false).unwrap();
        assert_eq!(one(&d, ME, G, down), (PictureFrom::Initials, vec![]));
        drop_in(&d, ME, true).unwrap();
        drop_in(&d, ME, true).unwrap();
        assert_eq!(one(&d, ME, G, down).0, PictureFrom::Google);
        // Someone else has none of it.
        assert_eq!(one(&d, "other@example.invalid", "", down).0, PictureFrom::Initials);
        assert_eq!(std::fs::read_dir(&d).unwrap().count(), 1, "no leftovers");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn google_not_answering_keeps_the_old_one_and_is_not_asked_at_once() {
        let d = tmp("down");
        let n = std::cell::Cell::new(0);
        let fail = |_: &str| { n.set(n.get() + 1); Err::<Vec<u8>, _>("down".to_owned()) };
        let a = "https://lh3.googleusercontent.com/a/one=s96-c";
        let b = "https://lh3.googleusercontent.com/a/two=s96-c";
        assert_eq!(google(&d, ME, a, |_| Ok(b"one".to_vec())).unwrap(), b"one");
        assert_eq!(google(&d, ME, b, fail).unwrap(), b"one");
        assert_eq!(google(&d, ME, b, fail).unwrap(), b"one");
        assert_eq!(n.get(), 1);
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Who sees whom, and Google's own server, for real; reads only, its
    /// pictures kept in a throwaway folder. PICTURE_TEST_USER=<username>
    #[test]
    #[ignore]
    fn pictures_live() {
        let d = tmp("live");
        std::env::set_var("COVE_STATE_DIR", &d);
        let who = std::env::var("PICTURE_TEST_USER").expect("PICTURE_TEST_USER");
        let me = crate::host::messenger::db::email_for(&who).unwrap();
        let mine = pictures(&me, &[who.clone(), "no-such-user-xyz".into()]).unwrap();
        let _ = std::fs::remove_dir_all(&d);
        assert_eq!(mine.len(), 1);
        eprintln!("{:?}, google {}, {} characters", mine[0].from, mine[0].google, mine[0].data.len());
        // An address with no account may still see those whom everyone may find, but nothing of a stranger's own.
        assert!(pictures("nobody@example.invalid", &[who]).unwrap().iter().all(|p| !p.google));
        let _ = std::fs::remove_dir_all(&d);
    }
}
