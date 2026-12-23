//! Writes an MP4 file (ISO/IEC 14496-12 and -14) from pictures and sound
//! that are already encoded: one H.264 track, and one AAC or Opus track.
//!
//! The index comes first and the two tracks are woven together a second at a
//! time, so the video starts playing while it downloads.

use std::fs::File;
use std::io::{self, Read, Seek, SeekFrom, Write};

/// One picture or packet of sound, somewhere in its track's `data`.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Sample {
    pub len: u32,
    /// How long it lasts, in the track's timescale.
    pub duration: u32,
    /// It can be decoded without those before it.
    pub key: bool,
}

pub enum Kind {
    H264 {
        width: u16,
        height: u16,
        /// The `AVCDecoderConfigurationRecord`.
        config: Vec<u8>,
        /// Primaries, transfer and matrix (ISO/IEC 23091-2), and full range.
        color: Option<(u16, u16, u16, bool)>,
    },
    /// 48 kHz stereo, with its `AudioSpecificConfig`.
    Aac { config: Vec<u8> },
    /// 48 kHz stereo.
    Opus { pre_skip: u16 },
}

pub struct Track {
    pub kind: Kind,
    pub timescale: u32,
    pub samples: Vec<Sample>,
    /// The samples' bytes, one after another.
    pub data: File,
}

/// A run of samples kept together in the file.
struct Chunk {
    track: usize,
    count: u32,
    bytes: u64,
}

/// The movie's own timescale: milliseconds.
const MOVIE: u32 = 1000;

/// Write the movie to `out`.
pub fn write(out: &mut impl Write, tracks: &mut [Track]) -> io::Result<()> {
    let chunks = weave(tracks);
    let head = boxed(b"ftyp", |b| {
        b.extend(b"isom");
        b.extend(0x200u32.to_be_bytes());
        b.extend(b"isomiso2avc1mp41");
    });
    // The index says where every chunk is, which depends on how long the
    // index is, which doesn't depend on where they are.
    let index = moov(tracks, &chunks, 0).len();
    let total: u64 = chunks.iter().map(|c| c.bytes).sum();
    let start = (head.len() + index + 16) as u64;
    out.write_all(&head)?;
    out.write_all(&moov(tracks, &chunks, start))?;
    // A length of 1 says the real one follows, in 64 bits.
    out.write_all(&1u32.to_be_bytes())?;
    out.write_all(b"mdat")?;
    out.write_all(&(total + 16).to_be_bytes())?;
    for t in tracks.iter_mut() {
        t.data.seek(SeekFrom::Start(0))?;
    }
    for c in &chunks {
        let copied = io::copy(&mut (&mut tracks[c.track].data).take(c.bytes), out)?;
        if copied != c.bytes {
            return Err(io::ErrorKind::UnexpectedEof.into());
        }
    }
    out.flush()
}

/// The chunks in file order: a second of each track in turn.
fn weave(tracks: &[Track]) -> Vec<Chunk> {
    let mut at = vec![(0usize, 0u64); tracks.len()];
    let mut out = Vec::new();
    let mut second = 1u64;
    while at.iter().zip(tracks).any(|((i, _), t)| *i < t.samples.len()) {
        for (n, t) in tracks.iter().enumerate() {
            let (i, time) = &mut at[n];
            let mut c = Chunk { track: n, count: 0, bytes: 0 };
            while let Some(s) = t.samples.get(*i).filter(|_| *time < second * u64::from(t.timescale)) {
                c.count += 1;
                c.bytes += u64::from(s.len);
                *time += u64::from(s.duration);
                *i += 1;
            }
            if c.count > 0 {
                out.push(c);
            }
        }
        second += 1;
    }
    out
}

fn boxed(name: &[u8; 4], fill: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    let mut b = vec![0, 0, 0, 0];
    b.extend(name);
    fill(&mut b);
    let len = b.len() as u32;
    b[..4].copy_from_slice(&len.to_be_bytes());
    b
}

/// A box with a version and flags.
fn full(name: &[u8; 4], version: u8, flags: u32, fill: impl FnOnce(&mut Vec<u8>)) -> Vec<u8> {
    boxed(name, |b| {
        b.extend(((u32::from(version) << 24) | flags).to_be_bytes());
        fill(b);
    })
}

fn u16s(b: &mut Vec<u8>, v: &[u16]) {
    v.iter().for_each(|x| b.extend(x.to_be_bytes()));
}

fn u32s(b: &mut Vec<u8>, v: &[u32]) {
    v.iter().for_each(|x| b.extend(x.to_be_bytes()));
}

/// No turning, no scaling.
const UPRIGHT: [u32; 9] = [0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x4000_0000];

fn length(t: &Track) -> u64 {
    t.samples.iter().map(|s| u64::from(s.duration)).sum()
}

fn in_movie(t: &Track) -> u64 {
    (length(t) * u64::from(MOVIE)).div_ceil(u64::from(t.timescale))
}

fn moov(tracks: &[Track], chunks: &[Chunk], start: u64) -> Vec<u8> {
    let mut offsets = vec![Vec::new(); tracks.len()];
    let mut at = start;
    for c in chunks {
        offsets[c.track].push((at, c.count));
        at += c.bytes;
    }
    boxed(b"moov", |b| {
        b.extend(full(b"mvhd", 1, 0, |b| {
            b.extend([0; 16]);
            b.extend(MOVIE.to_be_bytes());
            b.extend(tracks.iter().map(in_movie).max().unwrap_or(0).to_be_bytes());
            u32s(b, &[0x10000]);
            u16s(b, &[0x100, 0]);
            b.extend([0; 8]);
            u32s(b, &UPRIGHT);
            b.extend([0; 24]);
            u32s(b, &[tracks.len() as u32 + 1]);
        }));
        for (n, t) in tracks.iter().enumerate() {
            b.extend(trak(t, n as u32 + 1, &offsets[n]));
        }
    })
}

fn trak(t: &Track, id: u32, chunks: &[(u64, u32)]) -> Vec<u8> {
    let (width, height) = match t.kind {
        Kind::H264 { width, height, .. } => (u32::from(width), u32::from(height)),
        _ => (0, 0),
    };
    let video = width > 0;
    boxed(b"trak", |b| {
        b.extend(full(b"tkhd", 1, 3, |b| {
            b.extend([0; 16]);
            u32s(b, &[id, 0]);
            b.extend(in_movie(t).to_be_bytes());
            b.extend([0; 8]);
            u16s(b, &[0, 0, if video { 0 } else { 0x100 }, 0]);
            u32s(b, &UPRIGHT);
            u32s(b, &[width << 16, height << 16]);
        }));
        b.extend(boxed(b"mdia", |b| {
            b.extend(full(b"mdhd", 1, 0, |b| {
                b.extend([0; 16]);
                b.extend(t.timescale.to_be_bytes());
                b.extend(length(t).to_be_bytes());
                // "und", undetermined, in five bits a letter.
                u16s(b, &[0x55c4, 0]);
            }));
            b.extend(full(b"hdlr", 0, 0, |b| {
                b.extend([0; 4]);
                b.extend(if video { b"vide" } else { b"soun" });
                b.extend([0; 12]);
                b.extend(if video { b"Video\0" } else { b"Sound\0" });
            }));
            b.extend(boxed(b"minf", |b| {
                b.extend(if video { full(b"vmhd", 0, 1, |b| b.extend([0; 8])) } else { full(b"smhd", 0, 0, |b| b.extend([0; 4])) });
                b.extend(boxed(b"dinf", |b| {
                    b.extend(full(b"dref", 0, 0, |b| {
                        u32s(b, &[1]);
                        // In this file.
                        b.extend(full(b"url ", 0, 1, |_| {}));
                    }))
                }));
                b.extend(stbl(t, chunks));
            }));
        }));
    })
}

/// Equal neighbours as (how many, what).
fn runs<T: PartialEq + Copy>(items: impl Iterator<Item = T>) -> Vec<(u32, T)> {
    let mut out: Vec<(u32, T)> = Vec::new();
    for x in items {
        match out.last_mut() {
            Some((n, y)) if *y == x => *n += 1,
            _ => out.push((1, x)),
        }
    }
    out
}

fn stbl(t: &Track, chunks: &[(u64, u32)]) -> Vec<u8> {
    boxed(b"stbl", |b| {
        b.extend(full(b"stsd", 0, 0, |b| {
            u32s(b, &[1]);
            b.extend(entry(&t.kind));
        }));
        b.extend(full(b"stts", 0, 0, |b| {
            let runs = runs(t.samples.iter().map(|s| s.duration));
            u32s(b, &[runs.len() as u32]);
            runs.iter().for_each(|(n, d)| u32s(b, &[*n, *d]));
        }));
        if t.samples.iter().any(|s| !s.key) {
            b.extend(full(b"stss", 0, 0, |b| {
                let keys: Vec<u32> = t.samples.iter().enumerate().filter(|(_, s)| s.key).map(|(i, _)| i as u32 + 1).collect();
                u32s(b, &[keys.len() as u32]);
                u32s(b, &keys);
            }));
        }
        b.extend(full(b"stsc", 0, 0, |b| {
            let runs = runs(chunks.iter().map(|(_, n)| *n));
            u32s(b, &[runs.len() as u32]);
            let mut first = 1;
            for (n, samples) in runs {
                u32s(b, &[first, samples, 1]);
                first += n;
            }
        }));
        b.extend(full(b"stsz", 0, 0, |b| {
            u32s(b, &[0, t.samples.len() as u32]);
            t.samples.iter().for_each(|s| u32s(b, &[s.len]));
        }));
        b.extend(full(b"co64", 0, 0, |b| {
            u32s(b, &[chunks.len() as u32]);
            chunks.iter().for_each(|(at, _)| b.extend(at.to_be_bytes()));
        }));
    })
}

/// What the samples are, and what a decoder needs to know first.
fn entry(kind: &Kind) -> Vec<u8> {
    let sound = |name: &[u8; 4], more: Vec<u8>| {
        boxed(name, |b| {
            u16s(b, &[0, 0, 0, 1]);
            b.extend([0; 8]);
            u16s(b, &[2, 16, 0, 0]);
            u32s(b, &[48_000 << 16]);
            b.extend(more);
        })
    };
    match kind {
        Kind::H264 { width, height, config, color } => boxed(b"avc1", |b| {
            u16s(b, &[0, 0, 0, 1]);
            b.extend([0; 16]);
            u16s(b, &[*width, *height]);
            u32s(b, &[0x48_0000, 0x48_0000, 0]);
            u16s(b, &[1]);
            b.extend([0; 32]);
            u16s(b, &[0x18, 0xffff]);
            b.extend(boxed(b"avcC", |b| b.extend(config)));
            if let Some((primaries, transfer, matrix, full)) = color {
                b.extend(boxed(b"colr", |b| {
                    b.extend(b"nclx");
                    u16s(b, &[*primaries, *transfer, *matrix]);
                    b.push(if *full { 0x80 } else { 0 });
                }));
            }
        }),
        Kind::Aac { config } => {
            // Descriptors: a tag, a length and what is inside.
            let tagged = |tag: u8, inside: &[u8]| {
                let mut d = vec![tag, inside.len() as u8];
                d.extend(inside);
                d
            };
            // AAC, sound stream, no buffer size, then peak and average rate.
            let mut decoder = vec![0x40, 0x15, 0, 0, 0];
            u32s(&mut decoder, &[128_000, 128_000]);
            decoder.extend(tagged(5, config));
            let mut stream = vec![0, 0, 0];
            stream.extend(tagged(4, &decoder));
            stream.extend(tagged(6, &[2]));
            sound(b"mp4a", full(b"esds", 0, 0, |b| b.extend(tagged(3, &stream))))
        }
        Kind::Opus { pre_skip } => sound(
            b"Opus",
            boxed(b"dOps", |b| {
                b.extend([0, 2]);
                u16s(b, &[*pre_skip]);
                u32s(b, &[48_000]);
                b.extend([0, 0, 0]);
            }),
        ),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn data(bytes: &[u8]) -> File {
        let path = std::env::temp_dir().join(format!("scormcraft-mp4-{}", scormcraft_core::Id::new()));
        let mut f = File::options().read(true).write(true).create_new(true).open(&path).unwrap();
        f.write_all(bytes).unwrap();
        let _ = std::fs::remove_file(path);
        f
    }

    /// The box at the end of `path`, going in from the top; and where it is.
    fn find<'a>(mut b: &'a [u8], path: &[&[u8; 4]]) -> &'a [u8] {
        for name in path {
            loop {
                let len = u32::from_be_bytes(b[..4].try_into().unwrap()) as usize;
                if &b[4..8] == *name {
                    b = &b[8..if len == 1 { b.len() } else { len }];
                    break;
                }
                b = &b[len..];
            }
        }
        b
    }

    fn movie() -> Vec<u8> {
        // Pictures of 1, 2, 3 and 4 bytes, the third held for a second and a
        // half; sound of a packet every half second.
        let picture = |len, duration, key| Sample { len, duration, key };
        let video = Track {
            kind: Kind::H264 { width: 1280, height: 720, config: vec![1, 2, 3], color: Some((1, 1, 1, false)) },
            timescale: 30,
            samples: vec![picture(1, 1, true), picture(2, 1, false), picture(3, 45, false), picture(4, 13, true)],
            data: data(b"abbcccdddd"),
        };
        let sound = Track { kind: Kind::Aac { config: vec![0x11, 0x90] }, timescale: 48_000, samples: vec![Sample { len: 2, duration: 24_000, key: true }; 4], data: data(b"11223344") };
        let mut out = Vec::new();
        write(&mut out, &mut [video, sound]).unwrap();
        out
    }

    #[test]
    fn the_index_points_at_the_samples() {
        let out = movie();
        assert_eq!(&out[4..8], b"ftyp");
        // A second of pictures, a second of sound, and so on.
        assert!(out.ends_with(b"abbccc1122dddd3344"));
        let moov = find(&out, &[b"moov"]);
        let first = find(moov, &[b"trak", b"mdia", b"minf", b"stbl"]);
        let offsets = find(first, &[b"co64"]);
        assert_eq!(u32::from_be_bytes(offsets[4..8].try_into().unwrap()), 2);
        let at = |i: usize| u64::from_be_bytes(offsets[8 + 8 * i..16 + 8 * i].try_into().unwrap()) as usize;
        assert_eq!(&out[at(0)..at(0) + 6], b"abbccc");
        assert_eq!(&out[at(1)..at(1) + 4], b"dddd");
        // Keys are the first and the fourth.
        assert_eq!(find(first, &[b"stss"])[4..], [0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 4]);
        // Durations: two of 1, one of 45, one of 13.
        assert_eq!(find(first, &[b"stts"])[4..], [0, 0, 0, 3, 0, 0, 0, 2, 0, 0, 0, 1, 0, 0, 0, 1, 0, 0, 0, 45, 0, 0, 0, 1, 0, 0, 0, 13]);
    }

    #[test]
    fn the_movie_is_as_long_as_its_longest_track() {
        let out = movie();
        let mvhd = find(&out, &[b"moov", b"mvhd"]);
        assert_eq!(u64::from_be_bytes(mvhd[24..32].try_into().unwrap()), 2000);
    }

    #[test]
    fn cut_short_data_is_an_error() {
        let mut t = [Track { kind: Kind::Opus { pre_skip: 312 }, timescale: 48_000, samples: vec![Sample { len: 9, duration: 960, key: true }], data: data(b"1234") }];
        assert!(write(&mut Vec::new(), &mut t).is_err());
    }
}
