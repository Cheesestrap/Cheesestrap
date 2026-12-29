//! The http client and the one file downloader.

use std::fs;
use std::io::{Read, Write};
use std::path::Path;
use std::sync::mpsc::Sender;

use sha2::{Digest, Sha256};

use crate::app::WorkerMsg;

pub fn client() -> &'static reqwest::blocking::Client {
    static C: std::sync::OnceLock<reqwest::blocking::Client> = std::sync::OnceLock::new();
    C.get_or_init(|| {
        reqwest::blocking::Client::builder()
            .user_agent(concat!("Cheesestrap/", env!("CARGO_PKG_VERSION")))
            // the default of 30 seconds stays on top of this. it counts for each
            // read and not for a whole download, so a slow line is fine and a
            // dead one is noticed
            .connect_timeout(std::time::Duration::from_secs(15))
            .build()
            .expect("http client")
    })
}

/// Streams `url` into `dest` and checks it on the way. A file that is cut short
/// or not the one that was promised does not stay behind.
pub fn download(
    url: &str,
    dest: &Path,
    size: u64,
    sha256: &str,
    tx: &Sender<WorkerMsg>,
) -> Result<(), String> {
    let res = stream(url, dest, size, tx).and_then(|(got, hash)| {
        if got != size {
            Err(format!("download was {got} bytes, expected {size}."))
        } else if hash != sha256 {
            Err("the download does not match its checksum.".to_string())
        } else {
            Ok(())
        }
    });
    if res.is_err() {
        let _ = fs::remove_file(dest);
    }
    res
}

fn stream(
    url: &str,
    dest: &Path,
    size: u64,
    tx: &Sender<WorkerMsg>,
) -> Result<(u64, String), String> {
    let mut res = client()
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let mut file = fs::File::create(dest).map_err(|e| e.to_string())?;
    let mut hash = Sha256::new();
    let mut buf = [0u8; 64 * 1024];
    let (mut done, mut last) = (0u64, None);
    loop {
        let n = res.read(&mut buf).map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        file.write_all(&buf[..n]).map_err(|e| e.to_string())?;
        hash.update(&buf[..n]);
        done += n as u64;
        // whole percent steps, the window cannot use more
        let pct = (done * 100 / size.max(1)).min(100) as u8;
        if last != Some(pct) {
            last = Some(pct);
            let _ = tx.send(WorkerMsg::Progress(pct));
        }
    }
    file.sync_all().map_err(|e| e.to_string())?;
    let hash = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    Ok((done, hash))
}
