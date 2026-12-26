//! How fast drives are, measured with files of its own that it deletes again,
//! and how long a sync will take at that speed.

use crate::engine::Compared;
use crate::exec::{LARGE, LARGE_AT_ONCE, SMALL_AT_ONCE};
use crate::fs::{CHUNK, SectorBuf, tmp_name};
use crate::model::{PerSide, Side};
use crate::paths::long_path;
use crate::plan::OpKind;
use crate::platform::{self, Location};
use crate::selection::Selection;
use crate::summary::Summary;
use std::fs::File;
use std::io::{self, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::thread;
use std::time::{Duration, Instant};

/// How much each part of a test may write or read, and how long it may take.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    pub bytes: u64,
    pub time: Duration,
}

/// For a drive someone wants to know about.
pub const THOROUGH: Limits = Limits {
    bytes: 1024 * 1024 * 1024,
    time: Duration::from_millis(2_500),
};
/// For the time a sync will take, while the user waits for that.
pub const SHORT: Limits = Limits {
    bytes: 256 * 1024 * 1024,
    time: Duration::from_millis(1_000),
};

/// Never more than this part of what is free.
const PART_OF_FREE: u64 = 10;
/// Less than this says nothing.
const LEAST_BYTES: u64 = 8 * CHUNK as u64;
const SMALL_FILES: u64 = 256;
const DELETE_TRIES: u32 = 20;
const DELETE_WAIT: Duration = Duration::from_millis(50);
const SMALL_BYTES: usize = 16 * 1024;
const SMALL_WORKERS: usize = LARGE_AT_ONCE * SMALL_AT_ONCE;

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct DriveSpeed {
    /// Bytes per second.
    pub write: f64,
    pub read: f64,
    /// Small files written per second, as a sync writes them.
    pub small_files: f64,
}

/// A temporary file that is deleted however the test ends.
struct Doomed {
    path: PathBuf,
    /// Windows deletes the file when this is closed, a crash included.
    held: Option<File>,
}

impl Doomed {
    fn new(dir: &Path) -> io::Result<Doomed> {
        let path = long_path(&dir.join(tmp_name()));
        let held = Some(platform::create_doomed(&path)?);
        Ok(Doomed { path, held })
    }
}

impl Drop for Doomed {
    fn drop(&mut self) {
        self.held = None;
        let _ = std::fs::remove_file(&self.path);
    }
}

fn stopped() -> io::Error {
    io::Error::new(io::ErrorKind::Interrupted, "speed test stopped")
}

fn per_second(amount: u64, took: Duration) -> f64 {
    // Never infinite, whatever the clock says.
    amount as f64 / took.as_secs_f64().max(1e-6)
}

/// Runs `work` for 0, 1, 2… below `count` on several threads until the time
/// is over. Returns how many were done, and in what time.
fn in_parallel(
    workers: usize,
    count: u64,
    time: Duration,
    stop: &AtomicBool,
    work: &(dyn Fn(u64) -> io::Result<()> + Sync),
) -> io::Result<(u64, Duration)> {
    let (next, done) = (AtomicU64::new(0), AtomicU64::new(0));
    let failed = AtomicBool::new(false);
    let start = Instant::now();
    let result: io::Result<()> = thread::scope(|s| {
        let threads: Vec<_> = (0..workers)
            .map(|_| {
                s.spawn(|| {
                    while start.elapsed() < time && !failed.load(Ordering::Relaxed) {
                        if stop.load(Ordering::Relaxed) {
                            return Err(stopped());
                        }
                        let i = next.fetch_add(1, Ordering::Relaxed);
                        if i >= count {
                            break;
                        }
                        work(i).inspect_err(|_| failed.store(true, Ordering::Relaxed))?;
                        done.fetch_add(1, Ordering::Relaxed);
                    }
                    Ok(())
                })
            })
            .collect();
        threads.into_iter().try_for_each(|t| {
            t.join()
                .unwrap_or_else(|_| Err(io::Error::other("the speed test broke off")))
        })
    });
    result?;
    Ok((done.load(Ordering::Relaxed), start.elapsed()))
}

/// Contents that a drive can't press together, different for each `i`.
fn noise(i: u64) -> Vec<u8> {
    let mut rng = fastrand::Rng::with_seed(i);
    let mut bytes = vec![0u8; CHUNK];
    rng.fill(&mut bytes);
    bytes
}

/// Measures the drive with the folder `dir`, of whose space `free` bytes are
/// free. Whatever it writes there has the name of a temporary copy, and is
/// deleted before it returns.
pub fn test_drive(
    dir: &Path,
    free: u64,
    limits: Limits,
    stop: &AtomicBool,
) -> io::Result<DriveSpeed> {
    let bytes = limits.bytes.min(free / PART_OF_FREE);
    if bytes < LEAST_BYTES {
        return Err(io::ErrorKind::StorageFull.into());
    }
    let chunk = CHUNK as u64;
    let file = Doomed::new(dir)?;
    let contents = noise(fastrand::u64(..));
    let write = |i: u64| {
        let mut buf = SectorBuf::new(CHUNK);
        buf.as_mut().copy_from_slice(&contents);
        buf.as_mut()[..8].copy_from_slice(&i.to_le_bytes());
        let out = platform::open_uncached_to_write(&file.path)?;
        platform::write_at(&out, buf.as_mut(), i * chunk)
    };
    let start = Instant::now();
    let (chunks, _) = in_parallel(LARGE_AT_ONCE, bytes / chunk, limits.time, stop, &write)?;
    if let Some(held) = &file.held {
        held.sync_all()?;
    }
    let write = per_second(chunks * chunk, start.elapsed());
    let read = |i: u64| read_chunk(&file.path, i * chunk).map(drop);
    let (read_chunks, took) = in_parallel(LARGE_AT_ONCE, chunks, limits.time, stop, &read)?;
    let read = per_second(read_chunks * chunk, took);
    drop(file);
    Ok(DriveSpeed {
        write,
        read,
        small_files: small_files(dir, limits.time / 2, stop)?,
    })
}

fn read_chunk(path: &Path, at: u64) -> io::Result<u64> {
    let f = platform::open_uncached(path)?;
    let mut buf = SectorBuf::new(CHUNK);
    platform::read_at(&f, buf.as_mut(), at)
}

/// A virus scanner may still hold a file that was just written.
fn delete(path: &Path) {
    for tries_left in (0..DELETE_TRIES).rev() {
        match std::fs::remove_file(path) {
            Err(e) if e.kind() != io::ErrorKind::NotFound && tries_left > 0 => {
                thread::sleep(DELETE_WAIT);
            }
            _ => return,
        }
    }
}

/// How many small files a second can be written, each safely on the drive
/// before it gets its name.
fn small_files(dir: &Path, time: Duration, stop: &AtomicBool) -> io::Result<f64> {
    let made = std::sync::Mutex::new(Vec::new());
    let contents = &noise(1)[..SMALL_BYTES];
    let write = |_| {
        let path = long_path(&dir.join(tmp_name()));
        let mut out = File::options().write(true).create_new(true).open(&path)?;
        let name = long_path(&dir.join(tmp_name()));
        made.lock().unwrap().extend([path.clone(), name.clone()]);
        out.write_all(contents)?;
        out.sync_all()?;
        drop(out);
        platform::rename_no_replace(&path, &name)
    };
    let result = in_parallel(SMALL_WORKERS, SMALL_FILES, time, stop, &write);
    // One of the two names of each is there.
    let made = made.into_inner().unwrap_or_else(|e| e.into_inner());
    thread::scope(|s| {
        for part in made.chunks(made.len().div_ceil(SMALL_AT_ONCE).max(1)) {
            s.spawn(|| part.iter().for_each(|p| delete(p)));
        }
    });
    result.map(|(files, took)| per_second(files, took))
}

/// How fast files are read; `None` for a kind of which there were too few.
#[derive(Debug, Clone, Copy, Default)]
struct SourceSpeed {
    bytes: Option<f64>,
    small_files: Option<f64>,
}

/// Reads some of `files`, or parts of them, past the system's cache.
fn read_some(
    files: &[(PathBuf, u64)],
    limits: Limits,
    stop: &AtomicBool,
) -> io::Result<SourceSpeed> {
    let (large, small): (Vec<_>, Vec<_>) = files.iter().partition(|(_, size)| *size >= LARGE);
    let chunk = CHUNK as u64;
    let parts: Vec<(&Path, u64)> = large
        .iter()
        .flat_map(|(path, size)| (0..size / chunk).map(move |i| (path.as_path(), i * chunk)))
        .take((limits.bytes / chunk) as usize)
        .collect();
    let mut speed = SourceSpeed::default();
    if parts.len() as u64 * chunk >= LEAST_BYTES {
        let read = |i: u64| read_chunk(parts[i as usize].0, parts[i as usize].1).map(drop);
        let count = parts.len() as u64;
        let (done, took) = in_parallel(LARGE_AT_ONCE, count, limits.time, stop, &read)?;
        speed.bytes = Some(per_second(done * chunk, took));
    }
    if small.len() >= SMALL_AT_ONCE {
        let read = |i: u64| read_chunk(&small[i as usize].0, 0).map(drop);
        let count = small.len() as u64;
        let (done, took) = in_parallel(SMALL_WORKERS, count, limits.time / 2, stop, &read)?;
        speed.small_files = Some(per_second(done, took));
    }
    Ok(speed)
}

/// How fast a sync writes into one side.
#[derive(Debug, Clone, Copy, PartialEq)]
struct Rates {
    seconds_per_byte: f64,
    seconds_per_file: f64,
    /// Reading a copy back.
    seconds_per_checked_byte: f64,
}

/// What a short test found for one compare. It holds for any choice of its
/// files.
#[derive(Debug, Clone, PartialEq)]
pub struct Measured {
    into: PerSide<Option<Rates>>,
}

impl Measured {
    /// How long the copying in `sum` takes. `None` when it writes into a side
    /// that wasn't measured.
    pub fn seconds(&self, sum: &Summary, check_copies: bool) -> Option<f64> {
        let mut seconds = 0.0;
        for side in [Side::Left, Side::Right] {
            let (bytes, files) = (*sum.write_bytes.get(side), *sum.write_files.get(side));
            if files == 0 {
                continue;
            }
            let rates = (*self.into.get(side))?;
            seconds += bytes as f64 * rates.seconds_per_byte;
            seconds += files as f64 * rates.seconds_per_file;
            if check_copies {
                seconds += bytes as f64 * rates.seconds_per_checked_byte;
            }
        }
        Some(seconds)
    }
}

/// How long two steps take that go on at the same time, or take turns when
/// they are on one drive.
fn together(a: f64, b: f64, one_drive: bool) -> f64 {
    if one_drive { a + b } else { a.max(b) }
}

fn on_one_drive(a: &Location, b: &Location) -> bool {
    match (a, b) {
        (Location::Volume { serial: a, .. }, Location::Volume { serial: b, .. }) => a == b,
        (Location::Network { server: a, .. }, Location::Network { server: b, .. }) => {
            a.eq_ignore_ascii_case(b)
        }
        _ => false,
    }
}

/// A few of the files that go into `side`: the largest, and some small ones
/// from all over the folder.
fn samples(c: &Compared, sel: &Selection, side: Side) -> Vec<(PathBuf, u64)> {
    let root = &c.sides.get(side.other()).path;
    let (mut large, mut small) = (Vec::new(), Vec::new());
    for op in c.plan(sel).ops {
        if let OpKind::Copy {
            from, path, expect, ..
        } = op.kind
            && from == side.other()
        {
            match expect.size >= LARGE {
                true => large.push((path, expect.size)),
                false => small.push((path, expect.size)),
            }
        }
    }
    large.sort_by_key(|(_, size)| std::cmp::Reverse(*size));
    large.truncate(LARGE_AT_ONCE);
    let step = small.len().div_ceil(SMALL_WORKERS * 2).max(1);
    large
        .into_iter()
        .chain(small.into_iter().step_by(step))
        .map(|(path, size)| (path.to_os(root), size))
        .collect()
}

/// Measures both drives for the sync of `c` with `sel`. `free` is the free
/// space of each side.
pub(crate) fn measure(
    c: &Compared,
    sel: &Selection,
    sum: &Summary,
    free: PerSide<u64>,
    limits: Limits,
    stop: &AtomicBool,
) -> io::Result<Measured> {
    let one_drive = on_one_drive(&c.sides.left.location, &c.sides.right.location);
    let into = |side: Side| -> io::Result<Option<Rates>> {
        if *sum.write_files.get(side) == 0 {
            return Ok(None);
        }
        let from = read_some(&samples(c, sel, side), limits, stop)?;
        let to = test_drive(&c.sides.get(side).path, *free.get(side), limits, stop)?;
        let each = |per_second: Option<f64>| per_second.map_or(0.0, |x| 1.0 / x);
        Ok(Some(Rates {
            seconds_per_byte: together(each(from.bytes), 1.0 / to.write, one_drive),
            seconds_per_file: together(each(from.small_files), 1.0 / to.small_files, one_drive),
            seconds_per_checked_byte: 1.0 / to.read,
        }))
    };
    Ok(Measured {
        into: PerSide::new(into(Side::Left)?, into(Side::Right)?),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::summary::summarize;

    const QUICK: Limits = Limits {
        bytes: 16 * 1024 * 1024,
        time: Duration::from_millis(400),
    };
    static GO: AtomicBool = AtomicBool::new(false);

    fn names(dir: &Path) -> Vec<String> {
        std::fs::read_dir(dir)
            .unwrap()
            .map(|e| e.unwrap().file_name().into_string().unwrap())
            .collect()
    }

    #[test]
    fn a_test_gives_speeds_and_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("mine.txt"), "mine").unwrap();
        let speed = test_drive(dir.path(), u64::MAX, QUICK, &GO).unwrap();
        for value in [speed.write, speed.read, speed.small_files] {
            assert!(value.is_finite() && value > 0.0, "{speed:?}");
        }
        assert_eq!(names(dir.path()), ["mine.txt"]);
    }

    #[test]
    fn a_stopped_test_leaves_nothing() {
        let dir = tempfile::tempdir().unwrap();
        let e = test_drive(dir.path(), u64::MAX, QUICK, &AtomicBool::new(true)).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::Interrupted);
        assert!(names(dir.path()).is_empty());
    }

    #[test]
    fn a_nearly_full_drive_is_not_written_to() {
        let dir = tempfile::tempdir().unwrap();
        let free = LEAST_BYTES * PART_OF_FREE - 1;
        let e = test_drive(dir.path(), free, QUICK, &GO).unwrap_err();
        assert_eq!(e.kind(), io::ErrorKind::StorageFull);
        assert!(names(dir.path()).is_empty());
    }

    #[test]
    fn a_folder_that_is_gone_is_an_error() {
        let dir = tempfile::tempdir().unwrap();
        assert!(test_drive(&dir.path().join("gone"), u64::MAX, QUICK, &GO).is_err());
    }

    /// The names are those a sync cleans up, should the power go.
    #[test]
    fn a_file_left_behind_would_be_cleaned_up() {
        assert!(crate::excludes::Excludes::is_tmp(&tmp_name()));
    }

    #[test]
    fn drives_that_take_turns_need_the_sum() {
        assert_eq!(together(2.0, 3.0, false), 3.0);
        assert_eq!(together(2.0, 3.0, true), 5.0);
        let vol = |serial| Location::Volume {
            serial,
            rel: String::new(),
        };
        let net = |server: &str| Location::Network {
            server: server.into(),
            share: "s".into(),
            rel: String::new(),
        };
        assert!(on_one_drive(&vol(1), &vol(1)) && !on_one_drive(&vol(1), &vol(2)));
        assert!(on_one_drive(&net("NAS"), &net("nas")) && !on_one_drive(&net("NAS"), &vol(1)));
    }

    #[test]
    fn the_time_follows_the_work() {
        use crate::testutil::tree;
        let c = crate::compare::compare(
            crate::model::Mode::Mirror,
            tree(&[("a", 1_000, 1), ("b", 3_000, 1)]),
            tree(&[]),
            None,
        );
        let sum = summarize(&c, &Selection::default());
        let rates = Rates {
            seconds_per_byte: 0.01,
            seconds_per_file: 1.0,
            seconds_per_checked_byte: 0.001,
        };
        let m = Measured {
            into: PerSide::new(None, Some(rates)),
        };
        assert_eq!(m.seconds(&sum, false), Some(42.0));
        assert_eq!(m.seconds(&sum, true), Some(46.0));
        let other = Measured {
            into: PerSide::new(Some(rates), None),
        };
        assert_eq!(other.seconds(&sum, false), None);
    }
}
