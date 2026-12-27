//! Finds each game's official art once, and saves small copies sized for the screen.
use crate::scan::{key, Copy};
use image::{codecs::jpeg::JpegEncoder, imageops::{self, FilterType}, DynamicImage, RgbImage};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{error::Error, fs, path::Path, sync::LazyLock, time::Duration};
use ureq::{tls::{RootCerts, TlsConfig, TlsProvider}, Agent};

type Res<T> = Result<T, Box<dyn Error + Send + Sync>>;

/// Goes up when the saved pictures change shape, so older ones are fetched again.
const VERSION: u32 = 2;

/// Saved as meta.json next to the pictures. Its presence means "already looked up".
#[derive(Clone, Default, Serialize, Deserialize)]
#[serde(default)]
pub struct Meta {
    version: u32,
    /// Changes with every new picture, so the window does not show the old one.
    stamp: u64,
    pub about: String,
    pub tint: String,
    pub cover: bool,
    pub hero: bool,
    pub logo: bool,
    /// Where the subject of the banner is, from 0 (left) to 100.
    focus: u32,
    /// The art is very light, so the text over it needs help.
    bright: bool,
    dark_logo: bool,
    /// Steam says this is a tool, not a game.
    pub software: bool,
}

/// Games a name search cannot find: (name key, Steam or Microsoft Store id, own description).
const KNOWN: [(&str, &str, &str); 3] = [
    ("fifa23", "1811260", ""), // no longer sold on Steam
    ("minecraft", "9PGW18NPBZV5", "Build, explore and survive in an endless world made of blocks."),
    ("roblox", "9NBLGGGZM6WM", "Millions of worlds and games made by the people who play them."),
];

static WEB: LazyLock<Agent> = LazyLock::new(|| {
    let tls = TlsConfig::builder().provider(TlsProvider::NativeTls).root_certs(RootCerts::PlatformVerifier).build();
    Agent::config_builder().tls_config(tls).https_only(true).timeout_global(Some(Duration::from_secs(25))).build().into()
});

fn get(url: &str, query: &[(&str, &str)]) -> Res<Vec<u8>> {
    let mut reply = WEB.get(url).query_pairs(query.iter().copied()).call()?;
    Ok(reply.body_mut().with_config().limit(40 << 20).read_to_vec()?)
}

fn get_json(url: &str, query: &[(&str, &str)]) -> Res<Value> {
    Ok(serde_json::from_slice(&get(url, query)?)?)
}

fn picture(url: &str) -> Option<DynamicImage> {
    image::load_from_memory(&get(url, &[]).ok()?).ok()
}

fn encode(s: &str) -> String {
    s.bytes().map(|b| if b.is_ascii_alphanumeric() { (b as char).to_string() } else { format!("%{b:02X}") }).collect()
}

pub fn load(dir: &Path) -> Option<Meta> {
    serde_json::from_slice(&fs::read(dir.join("meta.json")).ok()?).ok()
}

impl Meta {
    /// Older pictures stay in use until better ones are downloaded.
    pub fn old(&self) -> bool { self.version < VERSION }
}

fn keep(dir: &Path, meta: &mut Meta) -> Res<()> {
    meta.version = VERSION;
    meta.stamp = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)?.as_millis() as u64;
    fs::create_dir_all(dir)?;
    Ok(fs::write(dir.join("meta.json"), serde_json::to_vec(meta)?)?)
}

/// Uses a picture you chose as the cover or the banner.
pub fn replace(dir: &Path, mut meta: Meta, banner: bool, file: &Path) -> Res<Meta> {
    // by content, because a downloaded picture often has the wrong ending
    let img = image::ImageReader::open(file)?.with_guessed_format()?.decode()?;
    fs::create_dir_all(dir)?;
    if banner { put_banner(dir, &img, &mut meta)? } else { put_cover(dir, &img, &mut meta)? }
    keep(dir, &mut meta)?;
    Ok(meta)
}

/// The cover as a Windows icon, for shortcuts to games that have no .exe of their own.
pub fn icon(dir: &Path) -> Res<std::path::PathBuf> {
    let img = image::open(dir.join("poster.jpg")).or_else(|_| image::open(dir.join("cover.jpg")))?;
    let mut png = vec![];
    img.resize_to_fill(256, 256, FilterType::Lanczos3).to_rgba8().write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png)?;
    // one picture, 256 pixels wide (written as 0), 32 bits, 22 bytes in
    let mut ico = vec![0, 0, 1, 0, 1, 0, 0, 0, 0, 0, 1, 0, 32, 0];
    ico.extend((png.len() as u32).to_le_bytes());
    ico.extend(22u32.to_le_bytes());
    ico.extend(png);
    let file = dir.join("shortcut.ico");
    fs::write(&file, ico)?;
    Ok(file)
}

fn put_cover(dir: &Path, img: &DynamicImage, meta: &mut Meta) -> Res<()> {
    jpeg(&img.resize_to_fill(300, 450, FilterType::Lanczos3), &dir.join("cover.jpg"))?;
    // the big tiles show the same cover sharper
    let (w, h) = if img.width() >= 600 { (600, 900) } else { (300, 450) };
    jpeg(&img.resize_to_fill(w, h, FilterType::Lanczos3), &dir.join("poster.jpg"))?;
    meta.cover = true;
    Ok(())
}

/// The banner is kept whole; only a picture taller than the screen is cut to 16:9.
fn put_banner(dir: &Path, img: &DynamicImage, meta: &mut Meta) -> Res<()> {
    let at = focus(&img.resize(480, 480, FilterType::Triangle).to_rgb8());
    meta.focus = (at * 100.0) as u32;
    let wide = crop(img, at);
    let whole = if img.width() * 9 >= img.height() * 16 { img } else { &wide };
    // never store a picture bigger than its original
    let fit = |i: &DynamicImage, w: u32, f| if i.width() > w { i.resize(w, u32::MAX, f) } else { i.clone() };
    jpeg(&fit(whole, 2560, FilterType::Lanczos3), &dir.join("hero.jpg"))?;
    let scene = fit(&wide, 1280, FilterType::Lanczos3);
    jpeg(&scene, &dir.join("scene.jpg"))?;
    let rgb = scene.resize(480, 270, FilterType::Triangle).to_rgb8();
    jpeg(&DynamicImage::ImageRgb8(imageops::blur(&scene.resize_exact(128, 72, FilterType::Triangle).to_rgb8(), 6.0)), &dir.join("blur.jpg"))?;
    meta.hero = true;
    meta.tint = tint(&rgb);
    meta.bright = rgb.pixels().map(|p| luma(p.0) as u64).sum::<u64>() / (rgb.pixels().len() as u64) > 165;
    Ok(())
}

/// Looks the game up and saves its art. An error means "try again next time"; no match is not an error.
pub fn fetch(name: &str, copies: &[Copy], dir: &Path) -> Res<Meta> {
    let known = KNOWN.iter().find(|k| k.0 == key(name));
    let steam_copy = copies.iter().find(|c| c.source == "Steam").and_then(|c| c.store.clone());
    let id = match (steam_copy, known) {
        (Some(id), _) => Some(id),
        (_, Some(k)) => Some(k.1.to_string()),
        _ => search(name)?.or_else(|| copies.iter().find_map(|c| c.store.clone())),
    };
    let mut meta = match id {
        Some(id) if id.bytes().all(|b| b.is_ascii_digit()) => steam(&id, dir)?,
        Some(id) => microsoft(&id, dir)?,
        None => Meta::default(),
    };
    if let Some(k) = known.filter(|k| !k.2.is_empty()) { meta.about = k.2.into() }
    keep(dir, &mut meta)?;
    Ok(meta)
}

/// Only an exact name counts, so a game never gets another game's art.
fn search(name: &str) -> Res<Option<String>> {
    let hits = get_json(&format!("https://steamcommunity.com/actions/SearchApps/{}", encode(name)), &[])?;
    let same = hits.as_array().into_iter().flatten().find(|h| h["name"].as_str().is_some_and(|n| key(n) == key(name)));
    Ok(same.and_then(|h| h["appid"].as_str().map(str::to_string)))
}

fn steam(id: &str, dir: &Path) -> Res<Meta> {
    let ask = json!({ "ids": [{ "appid": id.parse::<u64>()? }], "context": { "language": "english", "country_code": "US" }, "data_request": { "include_assets": true, "include_basic_info": true } });
    let reply = get_json("https://api.steampowered.com/IStoreBrowseService/GetItems/v1", &[("input_json", &ask.to_string())])?;
    let item = &reply["response"]["store_items"][0];
    let assets = &item["assets"];
    let base = "https://shared.steamstatic.com/store_item_assets/";
    let one = |names: &[&str]| names.iter().find_map(|n| picture(&format!("{base}{}", assets["asset_url_format"].as_str()?.replace("${FILENAME}", assets[*n].as_str()?))));
    let logo = ["logo_2x.png", "logo.png"].iter().find_map(|f| picture(&format!("{base}steam/apps/{id}/{f}")));
    let about = item["basic_info"]["short_description"].as_str().unwrap_or_default();
    save(dir, about, one(&["library_capsule_2x", "library_capsule"]), one(&["library_hero_2x", "library_hero"]), logo, item["type"] == 6)
}

fn microsoft(id: &str, dir: &Path) -> Res<Meta> {
    let reply = get_json("https://displaycatalog.mp.microsoft.com/v7.0/products", &[("bigIds", id), ("market", "US"), ("languages", "en-us")])?;
    let p = &reply["Products"][0]["LocalizedProperties"][0];
    let one = |kind: &str, size: &str| {
        let uri = p["Images"].as_array()?.iter().find(|i| i["ImagePurpose"] == kind)?["Uri"].as_str()?;
        picture(&format!("https:{uri}?{size}&format=jpg"))
    };
    save(dir, p["ShortDescription"].as_str().unwrap_or_default(), one("Poster", "w=600"), one("SuperHeroArt", "w=2560"), None, false)
}

fn save(dir: &Path, about: &str, cover: Option<DynamicImage>, hero: Option<DynamicImage>, logo: Option<DynamicImage>, software: bool) -> Res<Meta> {
    let mut meta = Meta { about: about.split_whitespace().collect::<Vec<_>>().join(" "), software, logo: logo.is_some(), ..Default::default() };
    if software { return Ok(meta) }
    fs::create_dir_all(dir)?;
    if let Some(c) = &cover { put_cover(dir, c, &mut meta)? }
    if let Some(h) = hero.as_ref().or(cover.as_ref()) { put_banner(dir, h, &mut meta)? }
    if let Some(l) = logo {
        let l = l.thumbnail(640, 300).to_rgba8();
        let solid: Vec<u32> = l.pixels().filter(|p| p[3] > 128).map(|p| luma([p[0], p[1], p[2]])).collect();
        meta.dark_logo = !solid.is_empty() && solid.iter().sum::<u32>() / (solid.len() as u32) < 110;
        l.save(dir.join("logo.png"))?;
    }
    Ok(meta)
}

fn jpeg(img: &DynamicImage, path: &Path) -> Res<()> {
    Ok(img.to_rgb8().write_with_encoder(JpegEncoder::new_with_quality(fs::File::create(path)?, 88))?)
}

fn luma([r, g, b]: [u8; 3]) -> u32 { (r as u32 * 54 + g as u32 * 183 + b as u32 * 19) >> 8 }

/// Where the detail is, from 0 (left) to 1 (right). That is usually the character.
fn focus(img: &RgbImage) -> f32 {
    let (w, h) = img.dimensions();
    let edge: Vec<f32> = (1..w).map(|x| (0..h).map(|y| (luma(img.get_pixel(x, y).0) as f32 - luma(img.get_pixel(x - 1, y).0) as f32).abs()).sum()).collect();
    let mean = edge.iter().sum::<f32>() / edge.len() as f32;
    let (sum, at) = edge.iter().enumerate().map(|(x, e)| (x, (e - mean).max(0.0))).fold((0.0, 0.0), |(s, a), (x, e)| (s + e, a + e * x as f32));
    if sum > 0.0 { at / sum / w as f32 } else { 0.5 }
}

/// A 16:9 piece with the subject right of the middle, because the title sits on the left.
fn crop(img: &DynamicImage, focus: f32) -> DynamicImage {
    let (w, h) = (img.width() as f32, img.height() as f32);
    let (cw, ch) = if w / h > 16.0 / 9.0 { (h * 16.0 / 9.0, h) } else { (w, w * 9.0 / 16.0) };
    img.crop_imm((focus * w - 0.62 * cw).clamp(0.0, w - cw) as u32, ((h - ch) / 2.0) as u32, cw as u32, ch as u32)
}

/// The art's strongest color, made light enough for dark text to read on it.
fn tint(img: &RgbImage) -> String {
    let mut hues = [(0f32, 0f32, 0f32); 24]; // weight, hue, saturation
    for p in img.pixels() {
        let [r, g, b] = p.0.map(|c| c as f32 / 255.0);
        let (max, min) = (r.max(g).max(b), r.min(g).min(b));
        let d = max - min;
        if d < 0.08 { continue }
        let hue = if max == r { ((g - b) / d).rem_euclid(6.0) } else if max == g { (b - r) / d + 2.0 } else { (r - g) / d + 4.0 };
        let weight = d * max;
        let slot = &mut hues[(hue * 4.0) as usize % 24];
        *slot = (slot.0 + weight, slot.1 + weight * hue, slot.2 + weight * d / max);
    }
    let best = hues.iter().copied().max_by(|a, b| a.0.total_cmp(&b.0)).unwrap();
    if best.0 < img.pixels().len() as f32 * 0.002 { return "#FFFFFF".into() }
    let (hue, sat) = (best.1 / best.0, (best.2 / best.0).clamp(0.3, 0.5));
    let at = |n: f32| { let k = (n + hue) % 6.0; (255.0 * 0.96 * (1.0 - sat * k.min(4.0 - k).clamp(0.0, 1.0))) as u8 };
    format!("#{:02X}{:02X}{:02X}", at(5.0), at(3.0), at(1.0))
}

#[cfg(test)]
mod tests {
    use super::*;
    use image::Rgb;

    #[test]
    fn colors() {
        let of = |c| tint(&RgbImage::from_pixel(20, 20, Rgb(c)));
        assert_eq!(of([120, 120, 120]), "#FFFFFF");
        assert_eq!(of([200, 0, 0]), "#F47A7A");
        assert_eq!(of([0, 0, 90]), "#7A7AF4");
        assert_eq!(of([0, 150, 0]), "#7AF47A");
    }

    #[test]
    fn finds_the_subject() {
        let img = RgbImage::from_fn(400, 100, |x, y| if (300..340).contains(&x) && (x + y) % 4 < 2 { Rgb([255; 3]) } else { Rgb([0; 3]) });
        assert!((0.78..0.83).contains(&focus(&img)), "{}", focus(&img));
        assert_eq!(focus(&RgbImage::new(50, 50)), 0.5);
        let c = crop(&DynamicImage::ImageRgb8(img), 0.8);
        assert_eq!((c.width(), c.height()), (177, 100));
    }

    #[test]
    fn own_pictures() {
        let dir = std::env::temp_dir().join(format!("my-games-art-{}", std::process::id()));
        fs::create_dir_all(&dir).unwrap();
        let size = |f: &str| { let i = image::open(dir.join(f)).unwrap(); (i.width(), i.height()) };
        let file = dir.join("wrong ending.jpg");
        RgbImage::from_pixel(3000, 1000, Rgb([200, 0, 0])).write_with_encoder(image::codecs::png::PngEncoder::new(fs::File::create(&file).unwrap())).unwrap();
        let m = replace(&dir, Meta::default(), true, &file).unwrap();
        assert!(m.hero && !m.cover && load(&dir).is_some());
        assert_eq!((size("hero.jpg"), size("scene.jpg")), ((2560, 853), (1280, 720))); // whole, not cut
        RgbImage::new(500, 500).save(dir.join("small.webp")).unwrap();
        let m = replace(&dir, m, false, &dir.join("small.webp")).unwrap();
        assert!(m.hero && m.cover);
        assert_eq!((size("cover.jpg"), size("poster.jpg")), ((300, 450), (300, 450)));
        fs::write(dir.join("text.png"), "not a picture").unwrap();
        assert!(replace(&dir, m, false, &dir.join("text.png")).is_err());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn web_names() { assert_eq!(encode("A: b's"), "A%3A%20b%27s") }
}
