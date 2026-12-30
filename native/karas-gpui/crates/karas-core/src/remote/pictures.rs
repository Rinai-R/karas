//! The pictures of conversations, for phones.
//!
//! A phone is told of the pictures an item shows, each with an id, and can only ask for one by
//! that, within the session it was told of. So it never names a file. What it gets is drawn anew
//! from what the picture shows: nothing else that is in a file ever leaves this computer.

use std::collections::{HashMap, VecDeque};
use std::fs::{self, File};
use std::io::{BufRead, BufReader, Cursor, Seek};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::UNIX_EPOCH;

use anyhow::{Result, ensure};
use image::codecs::jpeg::JpegEncoder;
use image::metadata::Orientation;
use image::{DynamicImage, ImageDecoder, ImageFormat, ImageReader, RgbImage, RgbaImage};
use parking_lot::Mutex;
use serde_json::{Value, json};
use sha2::{Digest, Sha256};

use crate::blobs::resolve_blob_path;
use crate::embed::{is_web, pictures_in, pictures_in_letter};
use crate::i18n::Trouble;
use crate::openui::resolve_image_path;
use crate::transcript::{ChatItem, ChatItemKind};
use crate::workspace::decode_data_url;

/// The largest file that is read, and the largest picture that is drawn.
const LARGEST_FILE: u64 = 64 * 1024 * 1024;
const MOST_PIXELS: u64 = 100_000_000;
/// How long the longer side of what the phone gets is at most, within a conversation and when it
/// is opened, and how many bytes that may be.
const SMALL: (u32, usize) = (1080, 768 * 1024);
const FULL: (u32, usize) = (3000, 6 * 1024 * 1024);
/// Of how many sessions it is known what was told.
const SESSIONS: usize = 16;

const NOT_TOLD: Trouble = Trouble("this picture isn't in the conversation", "这个对话里没有这张图");
const GONE: Trouble = Trouble("the picture isn't there anymore", "图片已经不在了");
const NO_PICTURE: Trouble = Trouble("this file isn't a picture that can be shown", "这个文件不是能显示的图片");
const TOO_LARGE: Trouble =
    Trouble("the picture is too large, 64 MB or 100 megapixels is the most", "图片太大，最多 64 MB 或一亿像素");
const ELSEWHERE: Trouble =
    Trouble("the picture is on another computer than Karas", "图片在另一台电脑上，读不到");

/// The session a conversation belongs to.
pub struct Place<'a> {
    pub address: &'a str,
    /// The agent's own name for it: a terminal may get another one.
    pub session: &'a str,
    pub folder: &'a str,
    /// Whether it runs on this computer. The files of another one aren't here, though some of
    /// the same name may be.
    pub is_here: bool,
}

#[derive(Clone)]
struct Known {
    /// A data URL, the name of a blob or a path.
    image: Arc<str>,
    folder: String,
    is_here: bool,
    size: Option<(u32, u32)>,
}

type Told = HashMap<String, Known>;

/// Which pictures phones were told of, by session. The one used last is the last.
#[derive(Default)]
pub struct Pictures {
    told: Mutex<VecDeque<(String, Told)>>,
    looks_again: Mutex<()>,
}

pub struct Drawn {
    pub kind: &'static str,
    pub bytes: Vec<u8>,
}

impl Pictures {
    /// What the phone is told of an item's pictures.
    pub fn of(&self, place: &Place<'_>, item: &ChatItem) -> Vec<Value> {
        let refs = refs_of(&item.kind).into_iter().enumerate();
        refs.map(|(n, (image, src))| {
            let mut known =
                Known { image, folder: place.folder.into(), is_here: place.is_here, size: None };
            // It gets another id once its file is written anew, so the phone asks for it again.
            let is = [&key_of(place), &item.id, &n.to_string(), &short(&known.image), &known.version()];
            let id = id_of(&is.map(String::as_str));
            let had = self.with(place, |told| told.get(&id).map(|known| known.size));
            let size = had.unwrap_or_else(|| {
                known.size = known.measure();
                let size = known.size;
                self.with(place, |told| told.insert(id.clone(), known));
                size
            });
            json!({
                "id": id,
                "src": src,
                "width": size.map(|(width, _)| width),
                "height": size.map(|(_, height)| height),
            })
        })
        .collect()
    }

    /// Draws a picture that was told of at `place`. `tell_again` has all of them told once more.
    pub fn draw(&self, place: &Place<'_>, id: &str, full: bool, tell_again: impl FnOnce()) -> Result<Drawn> {
        let find = || self.with(place, |told| told.get(id).cloned());
        let known = find().or_else(|| {
            let _one = self.looks_again.lock();
            find().or_else(|| {
                tell_again();
                find()
            })
        });
        let bytes = known.ok_or(NOT_TOLD)?.read()?;
        draw(&bytes, if full { FULL } else { SMALL })
    }

    fn with<T>(&self, place: &Place<'_>, look: impl FnOnce(&mut Told) -> T) -> T {
        let key = key_of(place);
        let mut all = self.told.lock();
        let at = all.iter().position(|(of, _)| *of == key);
        let (_, mut told) = at.and_then(|at| all.remove(at)).unwrap_or_default();
        let found = look(&mut told);
        all.push_back((key, told));
        if all.len() > SESSIONS {
            all.pop_front();
        }
        found
    }
}

fn key_of(place: &Place<'_>) -> String {
    format!("{} {}", place.address, place.session)
}

fn id_of(parts: &[&str]) -> String {
    let mut hasher = Sha256::new();
    for part in parts {
        hasher.update((part.len() as u64).to_le_bytes());
        hasher.update(part.as_bytes());
    }
    hasher.finalize()[..16].iter().map(|byte| format!("{byte:02x}")).collect()
}

/// The pictures of an item, each with what stands for it in the text, if something does.
fn refs_of(kind: &ChatItemKind) -> Vec<(Arc<str>, Option<String>)> {
    let not_on_the_web = |(image, _): &(Arc<str>, _)| !is_web(image);
    let named = |src: String| (src.as_str().into(), Some(short(&src)));
    match kind {
        ChatItemKind::User { text, images, sender, .. } => {
            let images = images.iter().map(|image| (image.as_str().into(), None));
            // What the user writes is shown as it is.
            let within = if sender.is_some() { pictures_in_letter(text) } else { Vec::new() };
            let within = within.into_iter().map(named);
            images.chain(attached(text)).filter(not_on_the_web).chain(within).collect()
        }
        ChatItemKind::Tool(call) => {
            call.images.iter().map(|image| (image.clone(), None)).filter(not_on_the_web).collect()
        }
        ChatItemKind::Assistant { text } => pictures_in(text).into_iter().map(named).collect(),
        _ => Vec::new(),
    }
}

/// Files that went with a message stand before it, each as `@` and its path, as `message.rs` puts
/// them there.
fn attached(text: &str) -> impl Iterator<Item = (Arc<str>, Option<String>)> {
    let path = |line: &str| {
        let path = line.strip_prefix('@').filter(|path| path.starts_with('/'))?;
        let folder = path.rsplit('/').nth(2)?;
        (folder == "files").then(|| path.to_string())
    };
    let paths = text.lines().map_while(path).filter(|path| ImageFormat::from_path(path).is_ok());
    paths.map(|path| (path.as_str().into(), Some(path))).collect::<Vec<_>>().into_iter()
}

/// The phone has the text, so a picture within it needn't be sent once more to be told apart. As
/// `keyOf` in the phone's `embed.ts`.
fn short(src: &str) -> String {
    if !src.starts_with("data:") {
        return src.to_string();
    }
    let part = |bytes: &[u8]| String::from_utf8_lossy(bytes).into_owned();
    let (bytes, len) = (src.as_bytes(), src.len());
    format!("data#{len}:{}:{}", part(&bytes[..len.min(64)]), part(&bytes[len.saturating_sub(96)..]))
}

impl Known {
    fn is_inline(&self) -> bool {
        self.image.starts_with("data:")
    }

    /// The file itself, with links followed. A folder or a device is none.
    fn file(&self) -> Result<PathBuf, Trouble> {
        if !self.is_here {
            return Err(ELSEWHERE);
        }
        let path = match self.image.starts_with("blob:") {
            true => resolve_blob_path(&self.image),
            false => resolve_image_path(&self.image, &self.folder),
        };
        let path = path.and_then(|path| fs::canonicalize(path).ok()).ok_or(GONE)?;
        let about = fs::metadata(&path).map_err(|_| GONE)?;
        match () {
            _ if !about.is_file() => Err(NO_PICTURE),
            _ if about.len() > LARGEST_FILE => Err(TOO_LARGE),
            _ => Ok(path),
        }
    }

    /// Changes when its file does.
    fn version(&self) -> String {
        let about = || {
            let about = fs::metadata(self.file().ok()?).ok()?;
            let at = about.modified().ok()?.duration_since(UNIX_EPOCH).ok()?;
            Some(format!("{} {}", about.len(), at.as_nanos()))
        };
        if self.is_inline() { String::new() } else { about().unwrap_or_default() }
    }

    fn measure(&self) -> Option<(u32, u32)> {
        if self.is_inline() {
            return measure(Cursor::new(decode_data_url(&self.image)?));
        }
        measure(BufReader::new(File::open(self.file().ok()?).ok()?))
    }

    fn read(&self) -> Result<Vec<u8>> {
        if self.is_inline() {
            return Ok(decode_data_url(&self.image).ok_or(NO_PICTURE)?);
        }
        Ok(fs::read(self.file()?).map_err(|_| GONE)?)
    }
}

/// How large a picture is, the way up it is meant to be. Only reads how it begins.
fn measure(from: impl BufRead + Seek) -> Option<(u32, u32)> {
    let mut decoder = ImageReader::new(from).with_guessed_format().ok()?.into_decoder().ok()?;
    let (width, height) = decoder.dimensions();
    let lies = matches!(
        decoder.orientation(),
        Ok(Orientation::Rotate90
            | Orientation::Rotate270
            | Orientation::Rotate90FlipH
            | Orientation::Rotate270FlipH)
    );
    Some(if lies { (height, width) } else { (width, height) })
}

fn draw(bytes: &[u8], (side, most): (u32, usize)) -> Result<Drawn> {
    let reader = ImageReader::new(Cursor::new(bytes)).with_guessed_format()?;
    let mut decoder = reader.into_decoder().map_err(|_| NO_PICTURE)?;
    let (width, height) = decoder.dimensions();
    ensure!(u64::from(width) * u64::from(height) <= MOST_PIXELS, TOO_LARGE);
    let turned = decoder.orientation().unwrap_or(Orientation::NoTransforms);
    let mut picture = DynamicImage::from_decoder(decoder).map_err(|_| NO_PICTURE)?;
    let mut side = side.min(width.max(height));
    if width.max(height) > side {
        picture = picture.thumbnail(side, side);
    }
    picture.apply_orientation(turned);
    loop {
        let drawn = encode(&picture, most)?;
        if drawn.bytes.len() <= most {
            return Ok(drawn);
        }
        side = side * 3 / 4;
        picture = picture.thumbnail(side, side);
    }
}

fn encode(picture: &DynamicImage, most: usize) -> Result<Drawn> {
    let mut bytes = Vec::new();
    let clear = picture.color().has_alpha().then(|| picture.to_rgba8());
    let clear = clear.filter(|picture| picture.pixels().any(|pixel| pixel[3] < 255));
    if let Some(clear) = &clear {
        clear.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png)?;
        if bytes.len() <= most {
            return Ok(Drawn { kind: "image/png", bytes });
        }
        bytes.clear();
    }
    let solid = clear.map_or_else(|| picture.to_rgb8(), |clear| on_white(&clear));
    JpegEncoder::new_with_quality(&mut bytes, 84).encode_image(&solid)?;
    Ok(Drawn { kind: "image/jpeg", bytes })
}

fn on_white(clear: &RgbaImage) -> RgbImage {
    RgbImage::from_fn(clear.width(), clear.height(), |x, y| {
        let [r, g, b, a] = clear.get_pixel(x, y).0.map(u32::from);
        image::Rgb([r, g, b].map(|c| ((c * a + 255 * (255 - a)) / 255) as u8))
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::transcript::{SentBy, ToolCall};
    use std::os::unix::fs::symlink;

    struct Folder(PathBuf);

    impl Folder {
        fn new() -> Self {
            let folder = std::env::temp_dir().join(format!("karas-pictures-{}", uuid::Uuid::new_v4()));
            fs::create_dir_all(&folder).unwrap();
            Self(folder)
        }

        fn save(&self, name: &str, (width, height): (u32, u32)) -> PathBuf {
            let path = self.0.join(name);
            RgbImage::from_fn(width, height, |x, y| image::Rgb([x as u8, y as u8, 90])).save(&path).unwrap();
            path
        }

        fn place<'a>(&'a self, address: &'a str) -> Place<'a> {
            Place { address, session: "s", folder: self.0.to_str().unwrap(), is_here: true }
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn says(text: &str) -> ChatItem {
        let kind = ChatItemKind::Assistant { text: text.into() };
        ChatItem { id: "a".into(), time: String::new(), kind }
    }

    fn id(told: &Value) -> &str {
        told["id"].as_str().unwrap()
    }

    fn refused(drawn: Result<Drawn>) -> Trouble {
        *drawn.err().expect("it was drawn").downcast_ref().expect("a reason the phone can tell")
    }

    fn sides(drawn: &Drawn) -> (u32, u32) {
        let picture = image::load_from_memory(&drawn.bytes).unwrap();
        (picture.width(), picture.height())
    }

    #[test]
    fn a_phone_gets_what_steps_messages_and_answers_show() {
        let folder = Folder::new();
        folder.save("wide.png", (4000, 1000));
        let mut inline = Vec::new();
        RgbImage::new(20, 10).write_to(&mut Cursor::new(&mut inline), ImageFormat::Png).unwrap();
        use base64::Engine;
        let data = base64::engine::general_purpose::STANDARD.encode(inline);
        let data = format!("data:image/png;base64,{data}");
        fs::create_dir_all(folder.0.join("files/t1")).unwrap();
        let sent = folder.save("files/t1/photo.jpg", (40, 30));

        let pictures = Pictures::default();
        let place = folder.place("t1");
        let of = |kind: ChatItemKind| {
            pictures.of(&place, &ChatItem { id: "x".into(), time: String::new(), kind })
        };
        let call = ToolCall { images: vec![data.as_str().into()], ..Default::default() };
        let step = of(ChatItemKind::Tool(call));
        let text = format!("@{}\\n@/tmp/files/t1/notes.txt\\nLook", sent.display()).replace("\\n", "\n");
        let user = of(ChatItemKind::User {
            text,
            images: vec![data.clone(), "https://x.dev/a.png".into()],
            sender: None,
            review: None,
        });
        let answer = format!("![a](wide.png) ![b](https://x.dev/b.png) ![c]({data}) `![d](d.png)`");
        let answer = pictures.of(&place, &says(&answer));

        let sizes = |told: &[Value]| -> Vec<(u64, u64)> {
            told.iter().map(|t| (t["width"].as_u64().unwrap(), t["height"].as_u64().unwrap())).collect()
        };
        let letter = |sender: Option<SentBy>| {
            let text = "Look:\n<img src=\"wide.png\">\nwarn: <img src=\"b.png\">".to_string();
            of(ChatItemKind::User { text, images: vec![], sender, review: None })
        };
        let from_other = letter(Some(SentBy { terminal: "t2".into(), is_task: false }));
        assert_eq!((sizes(&from_other), &from_other[0]["src"]), (vec![(4000, 1000)], &json!("wide.png")));
        assert_eq!(letter(None), Vec::<Value>::new());

        assert_eq!(sizes(&step), [(20, 10)]);
        assert_eq!(sizes(&user), [(20, 10), (40, 30)]);
        assert_eq!(user[1]["src"], sent.to_str().unwrap());
        assert_eq!(sizes(&answer), [(4000, 1000), (20, 10)]);
        assert_eq!(answer[0]["src"], "wide.png");
        assert!(answer[1]["src"].as_str().unwrap().starts_with("data#"));

        let draw = |told: &Value, full| pictures.draw(&place, id(told), full, || ()).unwrap();
        assert_eq!(sides(&draw(&answer[0], false)), (1080, 270));
        assert_eq!(sides(&draw(&answer[0], true)), (3000, 750));
        for told in [&step[0], &user[0], &user[1], &answer[1]] {
            // A small one stays as it is.
            assert_eq!(sides(&draw(told, true)).0 as u64, told["width"].as_u64().unwrap());
        }
    }

    #[test]
    fn a_phone_only_gets_pictures_of_the_session_it_was_told_of() {
        let folder = Folder::new();
        let path = folder.save("a.png", (8, 8));
        folder.save("b.png", (8, 8));
        let pictures = Pictures::default();
        let (one, other) = (folder.place("t1"), folder.place("t2"));
        let told = pictures.of(&one, &says("![](a.png)"));
        pictures.of(&other, &says("![](b.png)"));
        assert!(pictures.draw(&one, id(&told[0]), false, || ()).is_ok());

        // Of another session, or of the one whose terminal it was before.
        assert_eq!(refused(pictures.draw(&other, id(&told[0]), false, || ())), NOT_TOLD);
        let later = Place { session: "later", ..folder.place("t1") };
        assert_eq!(refused(pictures.draw(&later, id(&told[0]), false, || ())), NOT_TOLD);
        // Guessed, or a path in its place.
        let mut near = id(&told[0]).to_string();
        let last = if near.pop() == Some('0') { '1' } else { '0' };
        near.push(last);
        for guess in ["", "0", &near, path.to_str().unwrap(), "a.png", "../a.png", "b.png"] {
            assert_eq!(refused(pictures.draw(&one, guess, false, || ())), NOT_TOLD, "{guess}");
        }
        // After a restart, only the conversation itself brings it back.
        let restarted = Pictures::default();
        let again = || drop(restarted.of(&one, &says("![](a.png)")));
        assert!(restarted.draw(&one, id(&told[0]), false, again).is_ok());
        let without = || drop(restarted.of(&other, &says("no picture")));
        assert_eq!(refused(restarted.draw(&other, id(&told[0]), false, without)), NOT_TOLD);
    }

    #[test]
    fn only_what_a_picture_shows_leaves_the_computer() {
        let folder = Folder::new();
        let at = |name: &str| folder.0.join(name);
        let secret = "-----BEGIN PRIVATE KEY-----";
        fs::write(at("key"), secret).unwrap();
        fs::write(at("fake.png"), secret).unwrap();
        symlink(at("key"), at("link.png")).unwrap();
        fs::create_dir(at("folder.png")).unwrap();
        // More than a picture, and one by another name.
        let real = folder.save("real.png", (8, 8));
        fs::write(&real, [fs::read(&real).unwrap(), secret.into()].concat()).unwrap();
        symlink(&real, at("picture")).unwrap();
        // It says that it is huge, which would fill the memory.
        let mut huge = Vec::new();
        RgbImage::new(8, 8).write_to(&mut Cursor::new(&mut huge), ImageFormat::Bmp).unwrap();
        huge[18..26].copy_from_slice(&[0, 0x80, 0, 0, 0, 0x80, 0, 0]);
        fs::write(at("huge.bmp"), &huge).unwrap();
        File::create(at("long.png")).unwrap().set_len(LARGEST_FILE + 1).unwrap();

        let pictures = Pictures::default();
        let place = folder.place("t1");
        let draw = |name: &str| {
            let told = pictures.of(&place, &says(&format!("![]({name})")));
            pictures.draw(&place, id(&told[0]), true, || ())
        };
        for (name, why) in [
            ("fake.png", NO_PICTURE),
            ("link.png", NO_PICTURE),
            ("key", NO_PICTURE),
            ("folder.png", NO_PICTURE),
            ("/dev/zero", NO_PICTURE),
            ("missing.png", GONE),
            ("huge.bmp", TOO_LARGE),
            ("long.png", TOO_LARGE),
        ] {
            assert_eq!(refused(draw(name)), why, "{name}");
        }
        for name in ["real.png", "picture"] {
            let bytes = draw(name).unwrap().bytes;
            assert!(!bytes.windows(secret.len()).any(|part| part == secret.as_bytes()), "{name}");
        }
        // The session's computer has another file of that name.
        let far = Place { is_here: false, ..folder.place("box/t1") };
        let told = pictures.of(&far, &says("![](real.png)"));
        assert_eq!(told[0]["width"], Value::Null);
        assert_eq!(refused(pictures.draw(&far, id(&told[0]), true, || ())), ELSEWHERE);
    }

    #[test]
    fn a_picture_that_was_made_anew_is_told_of_as_another() {
        let folder = Folder::new();
        let pictures = Pictures::default();
        let place = folder.place("t1");
        let tell = || pictures.of(&place, &says("![](a.png)")).remove(0);
        let before = tell();
        folder.save("a.png", (8, 8));
        let first = tell();
        assert_eq!((&before["width"], &first["width"]), (&Value::Null, &json!(8)));
        assert_eq!(tell(), first);
        folder.save("a.png", (16, 8));
        assert_ne!(id(&tell()), id(&first));
        assert_eq!(tell()["width"], 16);
    }

    #[test]
    fn a_large_picture_is_made_to_fit_and_a_clear_one_stays_clear() {
        // Noise, which doesn't get small.
        let noise = |x: u32, y: u32| (x.wrapping_mul(2654435761) ^ y.wrapping_mul(2246822519)).wrapping_mul(3266489917);
        let mut clear = RgbaImage::from_fn(1200, 1200, |x, y| image::Rgba(noise(x, y).to_le_bytes()));
        let file = |picture: &RgbaImage| {
            let mut bytes = Vec::new();
            picture.write_to(&mut Cursor::new(&mut bytes), ImageFormat::Png).unwrap();
            bytes
        };
        let drawn = draw(&file(&clear), (1000, 100 * 1024)).unwrap();
        assert!(drawn.bytes.len() <= 100 * 1024 && drawn.kind == "image/jpeg");
        clear = RgbaImage::from_pixel(40, 40, image::Rgba([200, 0, 0, 0]));
        let drawn = draw(&file(&clear), SMALL).unwrap();
        assert_eq!(drawn.kind, "image/png");
        assert_eq!(image::load_from_memory(&drawn.bytes).unwrap().to_rgba8().get_pixel(5, 5)[3], 0);
        assert_eq!(on_white(&clear).get_pixel(5, 5).0, [255; 3]);
    }

    #[test]
    fn a_photo_is_told_and_drawn_the_way_up_it_was_taken() {
        let mut photo = Vec::new();
        JpegEncoder::new(&mut photo).encode_image(&RgbImage::new(40, 20)).unwrap();
        // An EXIF part that says it lies on its side.
        let exif = b"\xff\xe1\x00\x22Exif\0\0MM\0\x2a\0\0\0\x08\0\x01\x01\x12\0\x03\0\0\0\x01\0\x06\0\0\0\0\0\0";
        photo.splice(2..2, exif.iter().copied());
        assert_eq!(measure(Cursor::new(&photo)), Some((20, 40)));
        assert_eq!(sides(&draw(&photo, FULL).unwrap()), (20, 40));
    }
}
