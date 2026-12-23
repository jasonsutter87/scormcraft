use super::*;

#[test]
fn sizes_keep_the_slides_shape_and_are_even() {
    assert_eq!(Size::Hd1080.fit((1280.0, 720.0)), (1920, 1080));
    assert_eq!(Size::Hd720.fit((1280.0, 720.0)), (1280, 720));
    assert_eq!(Size::Hd720.fit((960.0, 720.0)), (960, 720));
    assert_eq!(Size::Hd1080.fit((720.0, 1280.0)), (1080, 1920));
    // Very wide slides are held to the longer side.
    assert_eq!(Size::Hd720.fit((2000.0, 333.0)), (1280, 214));
}

#[test]
fn part_of_a_file_is_what_was_asked_for() {
    assert_eq!(part("bytes=0-", 10), Some((0, 10)));
    assert_eq!(part("bytes=2-4", 10), Some((2, 5)));
    assert_eq!(part("bytes=2-400", 10), Some((2, 10)));
    assert_eq!(part("bytes=0-", PART * 3), Some((0, PART)));
    assert_eq!(part("bytes=10-", 10), None);
    assert_eq!(part("bytes=-5", 10), None);
    assert_eq!(part("bytes=0-18446744073709551615", 10), Some((0, 10)));
}

#[test]
fn only_the_courses_files_are_served() {
    let files = Files::from([("index.html".to_owned(), b"hi".to_vec()), ("a b.png".to_owned(), vec![1])]);
    let ask = |url: &str| answer(&files, &json!({ "requestId": "1", "request": { "url": url, "headers": {} } }));
    assert_eq!(ask(SITE).1["responseCode"], 200);
    assert_eq!(ask(&format!("{SITE}a%20b.png?x")).1["responseCode"], 200);
    assert_eq!(ask(&format!("{SITE}nope")).1["responseCode"], 404);
    for outside in ["https://example.com/", "file:///etc/passwd", "http://course.scormcraft.invalid/index.html"] {
        assert_eq!(ask(outside).0, "Fetch.failRequest", "{outside}");
    }
}

#[test]
fn a_slide_that_comes_to_rest_is_sent_whole() {
    assert!(whole(true, false, 1));
    assert!(!whole(true, true, 1) && !whole(false, false, 1) && !whole(false, true, 1));
    assert!(whole(true, true, KEY_MOVING) && whole(false, false, KEY_STILL));
}

#[test]
fn times_are_written_as_subrip_has_them() {
    assert_eq!(stamp(0.0), "00:00:00,000");
    assert_eq!(stamp(3_723_456.4), "01:02:03,456");
}

#[test]
fn captions_someone_corrected_are_kept() {
    let dir = std::env::temp_dir().join(format!("scormcraft-captions-{}", Id::new()));
    std::fs::create_dir(&dir).unwrap();
    let out = dir.join("a.mp4");
    let name = |text: &str| save_captions(&out, text).unwrap().file_name().unwrap().to_str().unwrap().to_owned();
    assert_eq!(name("one"), "a.srt");
    assert_eq!(name("one"), "a.srt");
    assert_eq!(name("two"), "a-2.srt");
    assert_eq!(std::fs::read_to_string(dir.join("a.srt")).unwrap(), "one");
    std::fs::remove_dir_all(&dir).unwrap();
}

/// A folder from someone else can hold a link under the captions' name.
#[cfg(unix)]
#[test]
fn captions_are_never_written_through_a_link() {
    let dir = std::env::temp_dir().join(format!("scormcraft-captions-{}", Id::new()));
    std::fs::create_dir(&dir).unwrap();
    let elsewhere = dir.join("elsewhere");
    std::os::unix::fs::symlink(&elsewhere, dir.join("a.srt")).unwrap();
    let path = save_captions(&dir.join("a.mp4"), "one").unwrap();
    assert_eq!(path, dir.join("a-2.srt"));
    assert!(!elsewhere.exists());
    // Nor read through one, or from a pipe nobody writes to.
    std::fs::remove_file(dir.join("a-2.srt")).unwrap();
    std::os::unix::fs::symlink("/dev/zero", dir.join("a-2.srt")).unwrap();
    assert!(std::process::Command::new("mkfifo").arg(dir.join("a-3.srt")).status().unwrap().success());
    assert_eq!(save_captions(&dir.join("a.mp4"), "one").unwrap(), dir.join("a-4.srt"));
    std::fs::remove_dir_all(&dir).unwrap();
}

fn id(n: u8) -> String {
    format!("00000000-0000-4000-8000-0000000000{n:02}")
}

/// A tone of `hz` for `seconds`, as a WAV file.
fn tone(hz: f64, seconds: f64) -> Vec<u8> {
    let rate = 24_000u32;
    let n = (seconds * f64::from(rate)) as u32;
    let mut b = b"RIFF".to_vec();
    b.extend((36 + n * 2).to_le_bytes());
    b.extend(b"WAVEfmt \x10\0\0\0\x01\0\x01\0");
    b.extend(rate.to_le_bytes());
    b.extend((rate * 2).to_le_bytes());
    b.extend(b"\x02\0\x10\0data");
    b.extend((n * 2).to_le_bytes());
    for i in 0..n {
        let v = (f64::from(i) / f64::from(rate) * hz * std::f64::consts::TAU).sin() * 12_000.0;
        b.extend((v as i16).to_le_bytes());
    }
    b
}

/// Two slides: a narrated one with a subtitle and something moving, and one
/// to read, then a score.
fn course() -> Course {
    let rect = |n: u8, x: u32| json!({ "id": id(n), "type": "shape", "shape": "rectangle", "position": { "x": x, "y": 100 }, "size": { "width": 200, "height": 200 }, "fill": "#e04020" });
    let c = json!({
        "id": id(90), "metadata": { "title": { "en": "T" }, "language": "en" }, "stageSize": { "width": 1280, "height": 720 },
        "scenes": [{ "id": id(91), "name": "S", "slides": [
            { "id": id(1), "name": "One", "type": "content", "blocks": [rect(10, 100)],
              "audio": { "src": { "en": "media/a.wav" }, "captions": { "en": [{ "id": id(20), "start": 200, "end": 1500, "text": "Hello there" }] } },
              "timeline": { "entries": [{ "id": id(21), "objectId": id(10), "animation": "fadeIn", "startTime": 0, "duration": 1000 }] } },
            { "id": id(2), "name": "Two", "type": "content", "blocks": [rect(11, 700)], "transition": { "type": "fade", "duration": 300 } },
            { "id": id(3), "name": "Score", "type": "results" }
        ] }]
    });
    Course::from_json(&c.to_string()).unwrap()
}

/// The whole way through, with a browser and a built player if they are here.
#[test]
fn a_course_becomes_a_video() {
    let player = std::env::var_os("SCORMCRAFT_PLAYER_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/dx/scormcraft-player-web/release/web/public"));
    if picture::browser().is_none() || !player.join("index.html").is_file() {
        eprintln!("skipping: needs a Chromium browser and a built web player");
        return;
    }
    let player = folder::read_player(&player).unwrap();
    let dir = std::env::temp_dir().join(format!("scormcraft-video-{}", Id::new()));
    std::fs::create_dir(&dir).unwrap();
    let out = dir.join("course.mp4");
    let media = vec![(MediaSrc::try_from("media/a.wav").unwrap(), tone(440.0, 2.0))];
    let options = Options { size: Size::Hd720, seconds: Some(2.0), ..Options::default() };
    let mut seen = Vec::new();
    let made = make(&course(), media.clone(), &player, &options, &out, &mut |p| {
        seen.push(p.done);
        true
    })
    .unwrap();
    // 2 s of narration, a breath, and 2 s to read. The score takes no time.
    assert!((made.seconds - 4.8).abs() < 0.2, "{}", made.seconds);
    assert_eq!((made.width, made.height), (1280, 720));
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
    assert!(seen.windows(2).all(|w| w[0] <= w[1]) && seen.last() == Some(&1.0));
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(&bytes[4..8], b"ftyp");
    assert!(bytes.windows(4).any(|w| w == b"avc1") && bytes.windows(4).any(|w| w == b"mp4a" || w == b"Opus"));
    let captions = std::fs::read_to_string(made.captions.unwrap()).unwrap();
    assert_eq!(captions, "1\n00:00:00,200 --> 00:00:01,500\nHello there\n\n");

    // Told to stop, it leaves nothing behind.
    let stopped = dir.join("stopped.mp4");
    assert_eq!(make(&course(), media, &player, &options, &stopped, &mut |_| false).unwrap_err(), CANCELLED);
    let left: Vec<_> = std::fs::read_dir(&dir).unwrap().filter_map(|e| Some(e.ok()?.file_name())).collect();
    assert_eq!(left.len(), 2, "{left:?}");
    if std::env::var_os("SCORMCRAFT_KEEP_VIDEO").is_none() {
        std::fs::remove_dir_all(&dir).unwrap();
    } else {
        eprintln!("kept {}", out.display());
    }
}

/// One question of every type, each before a slide seen only after a right
/// answer; then a fork, and the score.
fn quiz() -> Course {
    let t = |s: &str| json!({ "en": s });
    let kinds = [
        json!({ "type": "multiple-choice", "allowMultiple": true, "choices": [{ "id": id(1), "text": t("One"), "correct": true }, { "id": id(2), "text": t("Two"), "correct": true }, { "id": id(3), "text": t("Three") }] }),
        json!({ "type": "true-false", "correctAnswer": false }),
        json!({ "type": "fill-in-blank", "acceptedAnswers": [{ "value": "Paris" }] }),
        json!({ "type": "matching", "pairs": [{ "id": id(4), "prompt": t("Cat"), "match": t("Meow") }, { "id": id(5), "prompt": t("Dog"), "match": t("Woof") }] }),
        json!({ "type": "sequence", "steps": [{ "id": id(6), "text": t("Wash") }, { "id": id(7), "text": t("Rinse") }, { "id": id(8), "text": t("Dry") }] }),
        json!({ "type": "drag-drop", "items": [{ "id": id(9), "label": t("Apple"), "zone": "f" }, { "id": id(10), "label": t("Carrot"), "zone": "v" }], "zones": [{ "id": "f", "label": t("Fruit") }, { "id": "v", "label": t("Veg") }] }),
    ];
    let mut slides = Vec::new();
    for (n, kind) in (0u8..).zip(kinds) {
        let mut q = json!({ "id": id(20 + n), "prompt": t("Which?") });
        q.as_object_mut().unwrap().extend(kind.as_object().unwrap().clone());
        let after = if n == 5 { 60 } else { 31 + n };
        slides.push(json!({ "id": id(30 + n), "name": format!("Q{n}"), "type": "quiz", "question": q,
            "triggers": [{ "id": id(70 + n), "event": { "type": "quizFail" }, "actions": [{ "type": "goToSlide", "slideId": id(after) }] }] }));
        slides.push(json!({ "id": id(40 + n), "name": format!("Right {n}"), "type": "content" }));
    }
    let button = |n: u8, label: &str, to: u8| json!({ "id": id(n), "type": "button", "label": t(label), "action": { "type": "goToSlide", "target": id(to) }, "position": { "x": 100 + u32::from(n % 2) * 400, "y": 300 }, "size": { "width": 300, "height": 80 } });
    slides.push(json!({ "id": id(60), "name": "Fork", "type": "content", "blocks": [button(80, "Left", 61), button(81, "Right", 62)] }));
    slides.push(json!({ "id": id(61), "name": "Left", "type": "content" }));
    slides.push(json!({ "id": id(62), "name": "Right", "type": "content", "blocks": [
        { "id": id(82), "type": "audio", "src": "media/a.wav", "showOnCanvas": true, "captions": { "en": "media/a.vtt" }, "position": { "x": 100, "y": 100 }, "size": { "width": 400, "height": 60 } }
    ] }));
    slides.push(json!({ "id": id(63), "name": "Score", "type": "results" }));
    let c = json!({ "id": id(90), "metadata": { "title": t("T"), "language": "en" }, "stageSize": { "width": 1280, "height": 720 }, "scenes": [{ "id": id(91), "name": "S", "slides": slides }] });
    Course::from_json(&c.to_string()).unwrap()
}

/// Film [`quiz`] answered one way, taking the right-hand way at the fork.
fn film(answers: answers::Answers) -> Option<Made> {
    let player = std::env::var_os("SCORMCRAFT_PLAYER_DIR").map(PathBuf::from).unwrap_or_else(|| Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/dx/scormcraft-player-web/release/web/public"));
    if picture::browser().is_none() || !player.join("index.html").is_file() {
        eprintln!("skipping: needs a Chromium browser and a built web player");
        return None;
    }
    let player = folder::read_player(&player).unwrap();
    let dir = std::env::temp_dir().join(format!("scormcraft-video-{}", Id::new()));
    std::fs::create_dir(&dir).unwrap();
    let out = dir.join("course.mp4");
    let vtt = b"WEBVTT\n\n00:00.500 --> 00:01.000\nA tone\n".to_vec();
    let media = vec![(MediaSrc::try_from("media/a.wav").unwrap(), tone(440.0, 2.0)), (MediaSrc::try_from("media/a.vtt").unwrap(), vtt)];
    let picks = HashMap::from([(Id::try_from(id(60)).unwrap(), Id::try_from(id(81)).unwrap())]);
    let options = Options { size: Size::Hd720, seconds: Some(1.0), choices: Choices { answers, picks }, ..Options::default() };
    let mut made = make(&quiz(), media, &player, &options, &out, &mut |_| true).unwrap();
    let captions = std::fs::read_to_string(made.captions.as_ref().unwrap()).unwrap();
    assert!(captions.starts_with("1\n") && captions.contains("A tone") && !captions.contains("\n2\n"), "{captions}");
    if std::env::var_os("SCORMCRAFT_KEEP_VIDEO").is_none() {
        std::fs::remove_dir_all(&dir).unwrap();
    } else {
        eprintln!("kept {}", out.display());
    }
    made.warnings.retain(|w| !w.contains("only goes there when a learner chooses to"));
    assert!(made.warnings.is_empty(), "{:?}", made.warnings);
    Some(made)
}

fn ids(list: &[u8]) -> Vec<Id> {
    list.iter().map(|n| Id::try_from(id(*n)).unwrap()).collect()
}

#[test]
fn questions_are_answered_right_in_the_real_player() {
    let Some(made) = film(answers::Answers::Right) else { return };
    assert_eq!(made.slides, ids(&[30, 40, 31, 41, 32, 42, 33, 43, 34, 44, 35, 45, 60, 62, 63]));
}

#[test]
fn questions_are_answered_wrong_in_the_real_player() {
    let Some(made) = film(answers::Answers::Wrong) else { return };
    assert_eq!(made.slides, ids(&[30, 31, 32, 33, 34, 35, 60, 62, 63]));
}
