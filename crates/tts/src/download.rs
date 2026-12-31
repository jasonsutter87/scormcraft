//! Fetching the speech models: Kokoro with its voices and the English
//! dictionaries, and Whisper in two sizes.
//!
//! Every file comes from a fixed commit of the project that publishes it and
//! must match the size and SHA-256 listed here or in `download.tsv`, so a changed or
//! damaged file is never used. A download that stops picks up where it was.

use std::fs::{File, OpenOptions};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

/// The model and voices: Kokoro-82M, Apache-2.0.
const MODEL_AT: &str = "https://huggingface.co/onnx-community/Kokoro-82M-v1.0-ONNX/resolve/1939ad2a8e416c0acfeecc08a694d14ef25f2231/";
/// The dictionaries: misaki, Apache-2.0.
const ENGLISH_AT: &str = "https://raw.githubusercontent.com/hexgrad/misaki/fba1236595f2d2bf21d414ba6e57d25256afada3/";

/// Whisper by OpenAI, Apache-2.0, as published for ONNX Runtime. The encoders
/// are the `q4` ones: the `quantized` ones hear nothing right in ONNX Runtime
/// on Apple silicon.
const BASE_AT: &str = "https://huggingface.co/onnx-community/whisper-base/resolve/27a07b4b52b3a4c5886134bb4320e93e1a4bbc7c/";
const SMALL_AT: &str = "https://huggingface.co/onnx-community/whisper-small/resolve/36050c46d777d46dc4b5f43f6d90574fc38f8732/";
const VOCAB: (&str, &str, u64, &str) = ("vocab.json", "vocab.json", 1036584, "50d6a919f0a0601d56a04eb583c780d18553aa388254ba3158eb6a00f13e2c1a");

/// What can be fetched, each into a folder of its own.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Pack {
    /// Kokoro, for [`crate::Kokoro::load`].
    Voices,
    /// Whisper base, for [`crate::Whisper::load`]: small and quick.
    ListenQuick,
    /// Whisper small: better, above all in other languages than English.
    ListenWell,
}

/// Fetched a piece at a time, so a stalled connection costs little.
const PIECE: u64 = 4 * 1024 * 1024;
const PIECE_TIMEOUT: Duration = Duration::from_secs(180);
const TRIES: usize = 4;

#[derive(Debug, thiserror::Error)]
pub enum DownloadError {
    #[error("the download was stopped")]
    Stopped,
    #[error("couldn't download {file}: {why}")]
    Network { file: String, why: String },
    #[error("{0} arrived damaged; try again")]
    Damaged(String),
    #[error("couldn't write to {}: {source}", path.display())]
    Disk { path: PathBuf, source: std::io::Error },
}

struct Item {
    path: &'static str,
    url: String,
    size: u64,
    sha256: &'static str,
}

/// The files, the model itself last: a folder without it isn't an install.
fn items(pack: Pack) -> Vec<Item> {
    let listen = |at: &str, files: [(&'static str, &str, u64, &'static str); 3]| files.into_iter().map(|(path, from, size, sha256)| Item { path, url: format!("{at}{from}"), size, sha256 }).collect();
    match pack {
        Pack::Voices => {}
        Pack::ListenQuick => {
            return listen(BASE_AT, [
                VOCAB,
                ("encoder.onnx", "onnx/encoder_model_q4.onnx", 18772451, "9d4e9c31e8559e71de3e0e49d60b830951484699ef53747a4a06261bbbc8cb88"),
                ("decoder.onnx", "onnx/decoder_model_merged_quantized.onnx", 53693315, "fa3ef9902734ce5ae6f9ef2bdb2ba9a6c4b5785b09f4f420ce036573dc9d090b"),
            ])
        }
        Pack::ListenWell => {
            return listen(SMALL_AT, [
                VOCAB,
                ("encoder.onnx", "onnx/encoder_model_q4.onnx", 66182104, "9f088ad0fe15ba2cf094c9fb22ac7fe1111fc9ef317c1e4d1f6a3bca38a931ba"),
                ("decoder.onnx", "onnx/decoder_model_merged_quantized.onnx", 156750845, "ec07c3cbb64172c39791e26ee870a65ac22b458c36722bfe2776b3dbf741e0c9"),
            ])
        }
    }
    include_str!("download.tsv")
        .lines()
        .filter_map(|line| {
            let mut f = line.split('\t');
            let (path, from, size, sha256) = (f.next()?, f.next()?, f.next()?.parse().ok()?, f.next()?);
            let at = if path.starts_with("english/") { ENGLISH_AT } else { MODEL_AT };
            Some(Item { path, url: format!("{at}{from}"), size, sha256 })
        })
        .collect()
}

/// How many bytes everything takes.
pub fn total_bytes(pack: Pack) -> u64 {
    items(pack).iter().map(|i| i.size).sum()
}

/// Put `pack` in `dir`, keeping what is already there and right.
/// `progress` is told how many bytes are done; set `stop` to stop early.
pub fn download(pack: Pack, dir: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(u64)) -> Result<(), DownloadError> {
    fetch_all(&items(pack), dir, stop, progress, &https)
}

/// Take `pack` out of `dir`: only the files [`download`] puts there, and
/// its folders if nothing else is in them.
pub fn remove(pack: Pack, dir: &Path) -> std::io::Result<()> {
    // The model first, so a removal that fails halfway isn't an install.
    for item in items(pack).iter().rev() {
        let path = dir.join(item.path);
        for p in [part(&path), path] {
            match std::fs::remove_file(&p) {
                Err(e) if e.kind() != std::io::ErrorKind::NotFound => return Err(e),
                _ => {}
            }
        }
    }
    for d in [dir.join("voices"), dir.join("english"), dir.to_owned()] {
        let _ = std::fs::remove_dir(d);
    }
    Ok(())
}

/// A request for `url`'s bytes `from..=to`.
type Fetch<'a> = &'a dyn Fn(&str, u64, u64) -> Result<Box<dyn Read>, String>;

fn fetch_all(items: &[Item], dir: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(u64), fetch: Fetch) -> Result<(), DownloadError> {
    let mut done = 0;
    for item in items {
        let path = dir.join(item.path);
        if !matches(&path, item) {
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent).map_err(|source| DownloadError::Disk { path: parent.to_owned(), source })?;
            }
            fetch_one(item, &path, stop, &mut |n| progress(done + n), fetch)?;
        }
        done += item.size;
        progress(done);
    }
    Ok(())
}

fn part(path: &Path) -> PathBuf {
    let mut name = path.as_os_str().to_owned();
    name.push(".part");
    name.into()
}

fn fetch_one(item: &Item, path: &Path, stop: &AtomicBool, progress: &mut dyn FnMut(u64), fetch: Fetch) -> Result<(), DownloadError> {
    let part = part(path);
    let disk = |source| DownloadError::Disk { path: part.clone(), source };
    let mut file = OpenOptions::new().create(true).append(true).open(&part).map_err(disk)?;
    let mut have = file.metadata().map_err(disk)?.len();
    if have > item.size {
        file.set_len(0).map_err(disk)?;
        have = 0;
    }
    let mut failed = 0;
    let mut buf = vec![0u8; 64 * 1024];
    while have < item.size {
        if stop.load(Ordering::Relaxed) {
            return Err(DownloadError::Stopped);
        }
        let before = have;
        let end = (have + PIECE).min(item.size);
        let result = fetch(&item.url, have, end - 1).and_then(|body| {
            let mut body = body.take(end - before);
            loop {
                if stop.load(Ordering::Relaxed) {
                    return Ok(Ok(()));
                }
                let n = body.read(&mut buf).map_err(|e| e.to_string())?;
                if n == 0 {
                    return if have == end { Ok(Ok(())) } else { Err("the connection broke off".into()) };
                }
                if let Err(e) = file.write_all(&buf[..n]) {
                    return Ok(Err(e));
                }
                have += n as u64;
                progress(have);
            }
        });
        match result {
            Ok(written) => written.map_err(disk)?,
            Err(why) => {
                // Only tries in a row that bring nothing count.
                failed = if have > before { 1 } else { failed + 1 };
                if failed >= TRIES {
                    return Err(DownloadError::Network { file: item.path.into(), why });
                }
                std::thread::sleep(Duration::from_millis(if cfg!(test) { 1 } else { 1000 * failed as u64 }));
            }
        }
    }
    file.sync_all().map_err(disk)?;
    drop(file);
    if !matches(&part, item) {
        let _ = std::fs::remove_file(&part);
        return Err(DownloadError::Damaged(item.path.into()));
    }
    std::fs::rename(&part, path).map_err(|source| DownloadError::Disk { path: path.to_owned(), source })
}

/// Whether `path` is exactly the file listed.
fn matches(path: &Path, item: &Item) -> bool {
    let Ok(mut file) = File::open(path) else { return false };
    if file.metadata().map_or(true, |m| m.len() != item.size) {
        return false;
    }
    let mut hash = ring::digest::Context::new(&ring::digest::SHA256);
    let mut buf = vec![0u8; 256 * 1024];
    loop {
        match file.read(&mut buf) {
            Ok(0) => break,
            Ok(n) => hash.update(&buf[..n]),
            Err(_) => return false,
        }
    }
    hash.finish().as_ref().iter().map(|b| format!("{b:02x}")).collect::<String>() == item.sha256
}

/// Whether a file may come from here: the two sites above, and where Hugging
/// Face sends its large files.
fn allowed(url: &str) -> bool {
    let Ok(uri) = url.parse::<ureq::http::Uri>() else { return false };
    let host = uri.host().unwrap_or_default();
    uri.scheme_str() == Some("https")
        && uri.authority().is_some_and(|a| a.as_str() == host)
        && (host == "huggingface.co" || host.ends_with(".hf.co") || host == "raw.githubusercontent.com")
}

fn https(url: &str, from: u64, to: u64) -> Result<Box<dyn Read>, String> {
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .https_only(true)
        .max_redirects(0)
        .max_redirects_will_error(false)
        .http_status_as_error(false)
        .timeout_global(Some(PIECE_TIMEOUT))
        .user_agent("SCORMCraft")
        .build()
        .into();
    let mut url = url.to_owned();
    for _ in 0..6 {
        if !allowed(&url) {
            return Err("refusing to download from another site".into());
        }
        let resp = agent.get(&url).header("range", format!("bytes={from}-{to}")).header("accept-encoding", "identity").call().map_err(|e| e.to_string())?;
        match resp.status().as_u16() {
            301 | 302 | 303 | 307 | 308 => {
                let next = resp.headers().get("location").and_then(|v| v.to_str().ok()).ok_or("a redirect without an address")?;
                url = match next.strip_prefix('/') {
                    Some(path) if !path.starts_with('/') => {
                        let host = url.parse::<ureq::http::Uri>().ok().and_then(|u| u.host().map(str::to_owned)).ok_or("a bad address")?;
                        format!("https://{host}/{path}")
                    }
                    _ => next.to_owned(),
                };
            }
            206 if resp.headers().get("content-range").and_then(|v| v.to_str().ok()).is_some_and(|r| r.starts_with(&format!("bytes {from}-"))) => {
                return Ok(Box::new(resp.into_body().into_reader()));
            }
            // The whole file, from a site that ignores the range.
            200 => {
                let mut body = resp.into_body().into_reader();
                std::io::copy(&mut (&mut body).take(from), &mut std::io::sink()).map_err(|e| e.to_string())?;
                return Ok(Box::new(body));
            }
            status => return Err(format!("the site answered {status}")),
        }
    }
    Err("too many redirects".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::cell::{Cell, RefCell};

    const HELLO: &str = "2cf24dba5fb0a30e26e83b2ac5b9e29e1b161e5c1fa7425e73043362938b9824";

    fn dir(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("scormcraft-download-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        d
    }

    fn hello() -> Vec<Item> {
        vec![Item { path: "voices/a.bin", url: "x".into(), size: 5, sha256: HELLO }]
    }

    fn serve(body: &'static [u8]) -> impl Fn(&str, u64, u64) -> Result<Box<dyn Read>, String> {
        move |_, from, to| Ok(Box::new(&body[from as usize..=to as usize]) as Box<dyn Read>)
    }

    fn run(d: &Path, fetch: Fetch) -> Result<(), DownloadError> {
        fetch_all(&hello(), d, &AtomicBool::new(false), &mut |_| {}, fetch)
    }

    #[test]
    fn the_list_is_complete_and_safe() {
        let items = items(Pack::Voices);
        assert_eq!(items.len(), include_str!("download.tsv").lines().count());
        assert_eq!(items.last().unwrap().path, "model.onnx");
        assert_eq!(total_bytes(Pack::Voices), items.iter().map(|i| i.size).sum::<u64>());
        let listen = [Pack::ListenQuick, Pack::ListenWell].map(super::items);
        for l in &listen {
            assert_eq!(l.iter().map(|i| i.path).collect::<Vec<_>>(), ["vocab.json", "encoder.onnx", "decoder.onnx"]);
        }
        for i in items.iter().chain(listen.iter().flatten()) {
            assert!(allowed(&i.url), "{}", i.url);
            assert!(i.sha256.len() == 64 && i.size > 0, "{}", i.path);
            assert!(!i.path.contains("..") && !i.path.starts_with('/') && !i.path.contains('\\'), "{}", i.path);
        }
        for want in ["tokenizer.json", "voices/af_heart.bin", "english/us_gold.json", "english/us_silver.json", "english/gb_gold.json", "english/gb_silver.json"] {
            assert!(items.iter().any(|i| i.path == want), "{want}");
        }
    }

    #[test]
    fn only_the_two_sites_are_asked() {
        for ok in ["https://huggingface.co/x", "https://us.aws.cdn.hf.co/x?y=1", "https://raw.githubusercontent.com/x"] {
            assert!(allowed(ok), "{ok}");
        }
        for bad in ["http://huggingface.co/x", "https://evil.com/huggingface.co", "https://huggingface.co.evil.com/x", "https://a@huggingface.co/x", "https://evilhf.co/x", "https://huggingface.co:8443/x", "file:///etc/passwd", ""] {
            assert!(!allowed(bad), "{bad}");
        }
    }

    #[test]
    fn a_good_file_is_kept_and_not_fetched_again() {
        let d = dir("good");
        run(&d, &serve(b"hello")).unwrap();
        assert_eq!(std::fs::read(d.join("voices/a.bin")).unwrap(), b"hello");
        assert!(!d.join("voices/a.bin.part").exists());
        run(&d, &|_, _, _| Err("should not be asked".into())).unwrap();
        // A file that was changed is fetched anew.
        std::fs::write(d.join("voices/a.bin"), "jello").unwrap();
        run(&d, &serve(b"hello")).unwrap();
        assert_eq!(std::fs::read(d.join("voices/a.bin")).unwrap(), b"hello");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_damaged_file_is_never_kept() {
        let d = dir("damaged");
        assert!(matches!(run(&d, &serve(b"jello")), Err(DownloadError::Damaged(_))));
        assert!(!d.join("voices/a.bin").exists() && !d.join("voices/a.bin.part").exists());
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn a_broken_download_goes_on_where_it_stopped() {
        let d = dir("resume");
        let froms = RefCell::new(Vec::new());
        // Two bytes, then nothing.
        let broken = |_: &str, from: u64, _: u64| {
            froms.borrow_mut().push(from);
            if from == 0 { Ok(Box::new(&b"he"[..]) as Box<dyn Read>) } else { Err("offline".into()) }
        };
        assert!(matches!(run(&d, &broken), Err(DownloadError::Network { .. })));
        assert_eq!(std::fs::read(d.join("voices/a.bin.part")).unwrap(), b"he");
        assert_eq!(froms.borrow()[..2], [0, 2]);
        let first = Cell::new(None);
        run(&d, &|u, from, to| {
            first.set(first.get().or(Some(from)));
            serve(b"hello")(u, from, to)
        })
        .unwrap();
        assert_eq!(first.get(), Some(2));
        assert_eq!(std::fs::read(d.join("voices/a.bin")).unwrap(), b"hello");
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn stopping_is_not_an_error_in_the_file() {
        let d = dir("stop");
        let r = fetch_all(&hello(), &d, &AtomicBool::new(true), &mut |_| {}, &serve(b"hello"));
        assert!(matches!(r, Err(DownloadError::Stopped)));
        std::fs::remove_dir_all(&d).unwrap();
    }

    #[test]
    fn removing_leaves_other_files_alone() {
        let d = dir("remove");
        std::fs::create_dir_all(d.join("voices")).unwrap();
        for f in ["model.onnx", "model.onnx.part", "voices/af_heart.bin", "voices/mine.bin"] {
            std::fs::write(d.join(f), "x").unwrap();
        }
        remove(Pack::Voices, &d).unwrap();
        assert!(d.join("voices/mine.bin").exists());
        assert!(!d.join("model.onnx").exists() && !d.join("model.onnx.part").exists() && !d.join("voices/af_heart.bin").exists());
        remove(Pack::Voices, &d).unwrap();
        std::fs::remove_dir_all(&d).unwrap();
    }

    /// Needs the internet and 350 MB: `cargo test -p scormcraft-tts --features download -- --ignored`.
    #[test]
    #[ignore]
    fn the_real_files_arrive_whole() {
        let d = dir("real");
        let mut last = 0;
        download(Pack::Voices, &d, &AtomicBool::new(false), &mut |n| last = n).unwrap();
        assert_eq!(last, total_bytes(Pack::Voices));
        assert!(!crate::installed_voices(&d).unwrap().is_empty());
        std::fs::remove_dir_all(&d).unwrap();
    }
}
