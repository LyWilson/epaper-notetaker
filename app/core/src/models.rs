//! Models downloaded on first use. Every file is pinned to one version and checked by SHA-256.
use std::fs::File;
use std::io::{Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use anyhow::{bail, Context, Result};
use serde::Serialize;
use sha2::{Digest, Sha256};

#[derive(Clone, Copy)]
pub struct Item {
    pub path: &'static str,
    pub url: &'static str,
    pub size: u64,
    pub sha256: &'static str,
}

#[derive(Clone, Copy)]
pub struct Pack {
    pub id: &'static str,
    pub items: &'static [Item],
}

macro_rules! pk { ($f:literal) => { concat!("https://huggingface.co/csukuangfj/sherpa-onnx-nemo-parakeet-tdt-0.6b-v3-int8/resolve/1b9656b62082e659d631466eedad15e7fa75b2e0/", $f) } }
macro_rules! wh { ($f:literal) => { concat!("https://huggingface.co/csukuangfj/sherpa-onnx-whisper-turbo/resolve/2ca6ff69fc878651b770880507669577ac41c2ff/", $f) } }
macro_rules! llama {
    ($f:literal) => {
        concat!("https://github.com/ggml-org/llama.cpp/releases/download/b13741/llama-b13741-bin-", $f)
    };
}

const VAD: Item = Item {
    path: "vad/silero_vad.onnx",
    url: "https://github.com/k2-fsa/sherpa-onnx/releases/download/asr-models/silero_vad.onnx",
    size: 643_854,
    sha256: "9e2449e1087496d8d4caba907f23e0bd3f78d91fa552479bb9c23ac09cbb1fd6",
};

/// NVIDIA Parakeet TDT 0.6B v3 (CC-BY-4.0): 25 European languages.
pub const PARAKEET: Pack = Pack {
    id: "parakeet",
    items: &[
        VAD,
        Item {
            path: "parakeet/encoder.int8.onnx",
            url: pk!("encoder.int8.onnx"),
            size: 653_312_901,
            sha256: "75746d7d8c3c386eb12e4a853f97bc821c577f2635aba078777ed3466c5dfd2f",
        },
        Item {
            path: "parakeet/decoder.int8.onnx",
            url: pk!("decoder.int8.onnx"),
            size: 11_845_274,
            sha256: "0222a86147299d4dee90edf95b6d13827edb42ad8b7c9cf0b2582f030937c0b5",
        },
        Item {
            path: "parakeet/joiner.int8.onnx",
            url: pk!("joiner.int8.onnx"),
            size: 6_355_277,
            sha256: "cbd02f3696e9944970111fb439d9c3fd365a80374565f13f2b9c7007d253fc98",
        },
        Item {
            path: "parakeet/tokens.txt",
            url: pk!("tokens.txt"),
            size: 93_939,
            sha256: "d58544679ea4bc6ac563d1f545eb7d474bd6cfa467f0a6e2c1dc1c7d37e3c35d",
        },
    ],
};

/// OpenAI Whisper large-v3-turbo (MIT): about 100 languages, slower.
pub const WHISPER: Pack = Pack {
    id: "whisper",
    items: &[
        VAD,
        Item {
            path: "whisper/turbo-encoder.int8.onnx",
            url: wh!("turbo-encoder.int8.onnx"),
            size: 674_716_297,
            sha256: "b02dcdf54f348741e93fe732b67d933c8dcb6735655f710640143081db38878b",
        },
        Item {
            path: "whisper/turbo-decoder.int8.onnx",
            url: wh!("turbo-decoder.int8.onnx"),
            size: 361_080_764,
            sha256: "20accd02388482eb3a46bd615631adfdc85e1eb2c7db9ea3f02a40ffe6b81547",
        },
        Item {
            path: "whisper/turbo-tokens.txt",
            url: wh!("turbo-tokens.txt"),
            size: 816_730,
            sha256: "b34b360dbb493e781e479794586d661700670d65564001f23024971d1f2fa126",
        },
    ],
};

/// Mistral's Ministral 3 3B Instruct (Apache-2.0).
const LLM: Item = Item {
    path: "llm/ministral-3-3b-q4.gguf",
    url: "https://huggingface.co/mistralai/Ministral-3-3B-Instruct-2512-GGUF/resolve/eb599d408350ea2bb60452cb86be7c7b2fc28227/Ministral-3-3B-Instruct-2512-Q4_K_M.gguf",
    size: 2_147_023_008,
    sha256: "9ed150d4367e68df0ac8e1540f6ddc65b42d0ee26378329d1ecbca60f93fc5f8",
};

/// llama.cpp's server (MIT), which runs the model above.
#[cfg(all(windows, target_arch = "x86_64"))]
const LLAMA: Item = Item {
    path: "llm/llama.zip",
    url: llama!("win-cpu-x64.zip"),
    size: 27_794_963,
    sha256: "dd28a4ee4d7915d3b41505f4d7319091707874d8fdfe9d1420a238f465793b03",
};
#[cfg(all(windows, target_arch = "aarch64"))]
const LLAMA: Item = Item {
    path: "llm/llama.zip",
    url: llama!("win-cpu-arm64.zip"),
    size: 15_615_246,
    sha256: "8d52b7f97eb738ab038c5afd8a3887d1c0a283e9712022b9895d920c84e755c4",
};
#[cfg(target_os = "macos")]
const LLAMA: Item = Item {
    path: "llm/llama.tar.gz",
    url: llama!("macos-arm64.tar.gz"),
    size: 17_927_335,
    sha256: "b8925d2e3b7141f6ae73d07787c4e0cc6ec5634bad25f077845159291c2e32c1",
};
#[cfg(all(target_os = "linux", target_arch = "x86_64"))]
const LLAMA: Item = Item {
    path: "llm/llama.tar.gz",
    url: llama!("ubuntu-x64.tar.gz"),
    size: 24_846_340,
    sha256: "dda15a9f84e1ce4931411e67c59cda3fd79e599b293f6414f4fe41cd4bae6c00",
};
#[cfg(all(target_os = "linux", target_arch = "aarch64"))]
const LLAMA: Item = Item {
    path: "llm/llama.tar.gz",
    url: llama!("ubuntu-arm64.tar.gz"),
    size: 20_275_816,
    sha256: "f2786bb5a874f928e5a802a9bade56fcf72b08055f712bbc15a39420641bd07b",
};

pub const LOCAL_AI: Pack = Pack { id: "local-ai", items: &[LLAMA, LLM] };

pub const PACKS: [Pack; 3] = [PARAKEET, WHISPER, LOCAL_AI];

#[derive(Serialize, Clone)]
pub struct PackInfo {
    pub id: &'static str,
    pub size: u64,
    pub installed: bool,
}

impl Pack {
    pub fn size(&self) -> u64 {
        self.items.iter().map(|i| i.size).sum()
    }
    /// Files are only given their final name after the checksum passed, so size is enough here.
    pub fn installed(&self, root: &Path) -> bool {
        self.items.iter().all(|i| std::fs::metadata(root.join(i.path)).is_ok_and(|m| m.len() == i.size))
    }
    pub fn info(&self, root: &Path) -> PackInfo {
        PackInfo { id: self.id, size: self.size(), installed: self.installed(root) }
    }
}

pub fn pack(id: &str) -> Option<Pack> {
    PACKS.into_iter().find(|p| p.id == id)
}

/// Download what is missing, continuing where an earlier attempt stopped.
pub fn download(pack: Pack, root: &Path, progress: &mut dyn FnMut(u64, u64) -> bool) -> Result<()> {
    let total = pack.size();
    let mut before = 0;
    for it in pack.items {
        let dest = root.join(it.path);
        if !std::fs::metadata(&dest).is_ok_and(|m| m.len() == it.size) {
            fetch(it, &dest, &mut |n| progress(before + n, total))?;
        }
        before += it.size;
        progress(before, total);
    }
    Ok(())
}

fn fetch(it: &Item, dest: &Path, progress: &mut dyn FnMut(u64) -> bool) -> Result<()> {
    std::fs::create_dir_all(dest.parent().context("bad path")?)?;
    let mut part = dest.as_os_str().to_owned();
    part.push(".part");
    let part = PathBuf::from(part);
    let mut f = File::options().create(true).truncate(false).read(true).write(true).open(&part)?;
    let mut hash = Sha256::new();
    let mut have = 0u64;
    let mut buf = vec![0u8; 1 << 16];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hash.update(&buf[..n]);
        have += n as u64;
    }
    if have < it.size {
        let mut req = ureq::get(it.url);
        if have > 0 {
            req = req.header("Range", format!("bytes={have}-"));
        }
        let mut res = req.call().with_context(|| format!("cannot download {}", it.path))?;
        if have > 0 && res.status() != 206 {
            have = 0; // the server ignored the range and starts over
            hash = Sha256::new();
            f.set_len(0)?;
        }
        f.seek(SeekFrom::Start(have))?;
        let mut r = res.body_mut().with_config().limit(it.size + 1).reader();
        loop {
            let n = r.read(&mut buf).context("the download was interrupted")?;
            if n == 0 {
                break;
            }
            f.write_all(&buf[..n])?;
            hash.update(&buf[..n]);
            have += n as u64;
            if !progress(have) {
                bail!("stopped");
            }
        }
    }
    f.sync_all()?;
    drop(f);
    if have < it.size {
        bail!("the download was interrupted"); // keep the part file for next time
    }
    let got: String = hash.finalize().iter().map(|b| format!("{b:02x}")).collect();
    if got != it.sha256 {
        std::fs::remove_file(&part)?;
        bail!("{} failed its safety check and was discarded", it.path);
    }
    std::fs::rename(&part, dest)?;
    Ok(())
}

/// Path of llama-server, unpacking it the first time.
pub fn llama_server(root: &Path) -> Result<PathBuf> {
    let dir = root.join("llm").join("llama-b13741");
    let exe = if cfg!(windows) { "llama-server.exe" } else { "llama-server" };
    if let Some(p) = find(&dir, exe) {
        return Ok(p);
    }
    let tmp = root.join("llm").join("unpack");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp)?;
    let f = File::open(root.join(LLAMA.path)).context("the local AI is not installed")?;
    if LLAMA.path.ends_with(".zip") {
        zip::ZipArchive::new(f)?.extract(&tmp)?;
    } else {
        tar::Archive::new(flate2::read::GzDecoder::new(f)).unpack(&tmp)?;
    }
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::rename(&tmp, &dir)?;
    find(&dir, exe).context("llama-server is missing from its package")
}

pub fn llm_file(root: &Path) -> PathBuf {
    root.join(LLM.path)
}

fn find(dir: &Path, name: &str) -> Option<PathBuf> {
    let mut dirs = vec![dir.to_path_buf()];
    while let Some(d) = dirs.pop() {
        for e in std::fs::read_dir(d).ok()?.flatten() {
            let p = e.path();
            if p.is_dir() {
                dirs.push(p);
            } else if p.file_name().is_some_and(|n| n == name) {
                return Some(p);
            }
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::io::{BufRead, BufReader};
    use std::net::TcpListener;

    #[test]
    fn every_file_is_pinned() {
        for p in PACKS {
            for i in p.items {
                assert_eq!(i.sha256.len(), 64, "{}", i.path);
                assert!(i.url.starts_with("https://"));
                assert!(!i.url.contains("/main/"));
            }
        }
    }

    /// Serves `data`, honouring Range, once per connection.
    fn serve(data: &'static [u8], times: usize) -> &'static str {
        let l = TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/f", l.local_addr().unwrap());
        std::thread::spawn(move || {
            for c in l.incoming().take(times) {
                let mut c = c.unwrap();
                let mut from = 0;
                for line in BufReader::new(c.try_clone().unwrap()).lines() {
                    let line = line.unwrap().to_lowercase();
                    if let Some(r) = line.strip_prefix("range: bytes=") {
                        from = r.trim_end_matches('-').parse().unwrap();
                    }
                    if line.is_empty() {
                        break;
                    }
                }
                let code = if from > 0 { "206 Partial Content" } else { "200 OK" };
                write!(c, "HTTP/1.1 {code}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", data.len() - from)
                    .unwrap();
                c.write_all(&data[from..]).unwrap();
            }
        });
        Box::leak(url.into_boxed_str())
    }

    #[test]
    fn resumes_and_checks() {
        const DATA: &[u8] = b"hello model file";
        let sha: String = Sha256::digest(DATA).iter().map(|b| format!("{b:02x}")).collect();
        let it = Item {
            path: "a/b.bin",
            url: serve(DATA, 1),
            size: DATA.len() as u64,
            sha256: Box::leak(sha.into_boxed_str()),
        };
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join(it.path);
        std::fs::create_dir_all(dest.parent().unwrap()).unwrap();
        std::fs::write(dir.path().join("a/b.bin.part"), &DATA[..5]).unwrap();
        fetch(&it, &dest, &mut |_| true).unwrap();
        assert_eq!(std::fs::read(&dest).unwrap(), DATA);
    }

    #[test]
    fn a_wrong_file_is_thrown_away() {
        const DATA: &[u8] = b"tampered";
        let it = Item { path: "b.bin", url: serve(DATA, 1), size: 8, sha256: "00" };
        let dir = tempfile::tempdir().unwrap();
        let dest = dir.path().join("b.bin");
        assert!(fetch(&it, &dest, &mut |_| true).is_err());
        assert_eq!(std::fs::read_dir(dir.path()).unwrap().count(), 0);
    }
}
