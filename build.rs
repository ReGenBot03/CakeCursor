use std::env;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

// Standard Intel/DVI 4-bit IMA-ADPCM tables (zero external dependencies)
const IMA_STEP_TABLE: [i32; 89] = [
    7, 8, 9, 10, 11, 12, 13, 14, 16, 17, 19, 21, 23, 25, 28, 31, 34, 37, 41, 45, 50, 55, 60, 66,
    73, 80, 88, 97, 107, 118, 130, 143, 157, 173, 190, 209, 230, 253, 279, 307, 337, 371, 408, 449,
    494, 544, 598, 658, 724, 796, 876, 963, 1060, 1166, 1282, 1411, 1552, 1707, 1878, 2066, 2272,
    2499, 2749, 3024, 3327, 3660, 4026, 4428, 4871, 5358, 5894, 6484, 7132, 7845, 8630, 9493,
    10442, 11487, 12635, 13899, 15289, 16818, 18500, 20350, 22385, 24623, 27086, 29794, 32767,
];
const IMA_INDEX_TABLE: [i32; 16] = [-1, -1, -1, -1, 2, 4, 6, 8, -1, -1, -1, -1, 2, 4, 6, 8];

fn decode_wav_mono_i16(bytes: &[u8]) -> (u32, Vec<i16>) {
    assert!(
        bytes.len() >= 44 && &bytes[0..4] == b"RIFF" && &bytes[8..12] == b"WAVE",
        "invalid WAV header"
    );
    let mut pos = 12usize;
    let mut sample_rate = 0u32;
    let mut channels = 0usize;
    let mut bits_per_sample = 0u16;
    let mut audio_format = 0u16;
    let mut data_slice: Option<&[u8]> = None;

    while pos + 8 <= bytes.len() {
        let id = &bytes[pos..pos + 4];
        let sz = u32::from_le_bytes([
            bytes[pos + 4],
            bytes[pos + 5],
            bytes[pos + 6],
            bytes[pos + 7],
        ]) as usize;
        pos += 8;
        let end = pos.saturating_add(sz).min(bytes.len());
        let chunk = &bytes[pos..end];
        if id == b"fmt " && chunk.len() >= 16 {
            audio_format = u16::from_le_bytes([chunk[0], chunk[1]]);
            channels = u16::from_le_bytes([chunk[2], chunk[3]]) as usize;
            sample_rate = u32::from_le_bytes([chunk[4], chunk[5], chunk[6], chunk[7]]);
            bits_per_sample = u16::from_le_bytes([chunk[14], chunk[15]]);
        } else if id == b"data" {
            data_slice = Some(chunk);
        }
        pos = end + (sz & 1);
    }

    assert!(
        audio_format == 1 && bits_per_sample == 16 && channels > 0 && sample_rate > 0,
        "unsupported WAV format"
    );
    let data = data_slice.expect("missing WAV data chunk");
    let frame_bytes = channels * 2;
    let frame_count = data.len() / frame_bytes;
    let mut mono = Vec::with_capacity(frame_count);
    for frame in data.chunks_exact(frame_bytes) {
        let mut sum = 0i32;
        for ch in frame.chunks_exact(2) {
            sum += i16::from_le_bytes([ch[0], ch[1]]) as i32;
        }
        mono.push((sum / channels as i32).clamp(-32768, 32767) as i16);
    }
    (sample_rate, mono)
}

/// Encodes mono 16-bit PCM into a compact 4-bit IMA-ADPCM blob (`12-byte header + packed nibbles`).
fn encode_ima_adpcm(sample_rate: u32, samples: &[i16]) -> Vec<u8> {
    assert!(!samples.is_empty());
    let frame_count = samples.len() as u32;
    let init_pred = samples[0];
    let init_idx = 0u8;
    let nibble_count = samples.len() - 1;
    let mut out = Vec::with_capacity(12 + (nibble_count + 1) / 2);
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&frame_count.to_le_bytes());
    out.extend_from_slice(&init_pred.to_le_bytes());
    out.push(init_idx);
    out.push(0u8);

    let mut pred = init_pred as i32;
    let mut idx = init_idx as i32;
    let mut cur_byte = 0u8;
    let mut high = false;

    for &s_i16 in &samples[1..] {
        let step = IMA_STEP_TABLE[idx as usize];
        let mut diff = (s_i16 as i32) - pred;
        let mut nibble = 0u8;
        if diff < 0 {
            nibble = 8;
            diff = -diff;
        }
        let mut vpdiff = step >> 3;
        if diff >= step {
            nibble |= 4;
            diff -= step;
            vpdiff += step;
        }
        if diff >= (step >> 1) {
            nibble |= 2;
            diff -= step >> 1;
            vpdiff += step >> 1;
        }
        if diff >= (step >> 2) {
            nibble |= 1;
            vpdiff += step >> 2;
        }
        pred = if (nibble & 8) != 0 {
            (pred - vpdiff).clamp(-32768, 32767)
        } else {
            (pred + vpdiff).clamp(-32768, 32767)
        };
        idx = (idx + IMA_INDEX_TABLE[nibble as usize]).clamp(0, 88);

        if !high {
            cur_byte = nibble;
            high = true;
        } else {
            cur_byte |= nibble << 4;
            out.push(cur_byte);
            cur_byte = 0;
            high = false;
        }
    }
    if high {
        out.push(cur_byte);
    }
    out
}

/// Lossless LZSS (`CKLZ`) compressor matching `src/lzss.rs` byte-for-byte.
fn compress_lzss(src: &[u8]) -> Vec<u8> {
    let n = src.len();
    let mut out = Vec::with_capacity(n / 2 + 16);
    out.extend_from_slice(b"CKLZ");
    out.extend_from_slice(&(n as u32).to_le_bytes());

    let mut head = [-1i32; 4096];
    let mut prev = vec![-1i32; n];
    let hash3 = |p: usize| -> usize {
        (((src[p] as usize) << 4) ^ ((src[p + 1] as usize) << 2) ^ (src[p + 2] as usize)) & 4095
    };
    let insert = |p: usize, head: &mut [i32; 4096], prev: &mut [i32]| {
        if p + 2 < n {
            let h = hash3(p);
            prev[p] = head[h];
            head[h] = p as i32;
        }
    };

    let mut pos = 0usize;
    while pos < n {
        let flag_idx = out.len();
        out.push(0u8);
        let mut flags = 0u8;

        for bit in 0..8 {
            if pos >= n {
                break;
            }
            let mut best_len = 0usize;
            let mut best_dist = 0usize;
            if pos + 2 < n {
                let h = hash3(pos);
                let mut cand = head[h];
                let mut steps = 0usize;
                let max_len = (n - pos).min(18);
                while cand >= 0 && steps < 64 {
                    let c = cand as usize;
                    let dist = pos - c;
                    if dist > 4096 {
                        break;
                    }
                    if src[c] == src[pos]
                        && src[c + 1] == src[pos + 1]
                        && src[c + 2] == src[pos + 2]
                    {
                        let mut l = 3usize;
                        while l < max_len && src[c + l] == src[pos + l] {
                            l += 1;
                        }
                        if l > best_len {
                            best_len = l;
                            best_dist = dist;
                            if l == max_len {
                                break;
                            }
                        }
                    }
                    cand = prev[c];
                    steps += 1;
                }
            }
            if best_len >= 3 {
                flags |= 1u8 << bit;
                let d = best_dist - 1;
                let b0 = (d & 0xFF) as u8;
                let b1 = (((d >> 4) & 0xF0) | ((best_len - 3) & 0x0F)) as u8;
                out.push(b0);
                out.push(b1);
                for k in 0..best_len {
                    insert(pos + k, &mut head, &mut prev);
                }
                pos += best_len;
            } else {
                out.push(src[pos]);
                insert(pos, &mut head, &mut prev);
                pos += 1;
            }
        }
        out[flag_idx] = flags;
    }
    out
}

fn verify_lzss(compressed: &[u8], expected: &[u8]) {
    assert!(compressed.len() >= 8 && &compressed[0..4] == b"CKLZ");
    let orig_len = u32::from_le_bytes([
        compressed[4],
        compressed[5],
        compressed[6],
        compressed[7],
    ]) as usize;
    assert_eq!(orig_len, expected.len());
    let mut out = Vec::with_capacity(orig_len);
    let mut pos = 8usize;
    while out.len() < orig_len {
        let flags = compressed[pos];
        pos += 1;
        for bit in 0..8 {
            if out.len() >= orig_len {
                break;
            }
            if (flags & (1u8 << bit)) == 0 {
                out.push(compressed[pos]);
                pos += 1;
            } else {
                let b0 = compressed[pos] as usize;
                let b1 = compressed[pos + 1] as usize;
                pos += 2;
                let dist = (b0 | ((b1 & 0xF0) << 4)) + 1;
                let len = (b1 & 0x0F) + 3;
                for _ in 0..len {
                    if out.len() >= orig_len {
                        break;
                    }
                    let v = out[out.len() - dist];
                    out.push(v);
                }
            }
        }
    }
    assert_eq!(out, expected, "LZSS round-trip verification failed!");
}

fn build_compressed_assets(assets_dir: &Path, out_dir: &Path) {
    // 1) Encode all 12 sound effects to 4-bit IMA-ADPCM (~683 KB -> ~171 KB, 4:1 ratio!)
    let sound_names = [
        "meow1", "meow2", "meow3", "meow4", "yawn", "pat", "pats", "rub", "drop", "fall", "purr",
        "scratch",
    ];
    for name in sound_names {
        let wav_path = assets_dir.join("sounds").join(format!("{name}.wav"));
        println!("cargo:rerun-if-changed=assets/sounds/{name}.wav");
        let wav_bytes = fs::read(&wav_path)
            .unwrap_or_else(|e| panic!("failed to read {}: {e}", wav_path.display()));
        let (sr, mono) = decode_wav_mono_i16(&wav_bytes);
        let adpcm = encode_ima_adpcm(sr, &mono);
        let out_path = out_dir.join(format!("{name}.adpcm"));
        fs::write(&out_path, &adpcm)
            .unwrap_or_else(|e| panic!("failed to write {}: {e}", out_path.display()));
    }

    // 2) Losslessly LZSS-compress `default_custom_anim.json` (~183 KB -> ~22 KB!)
    println!("cargo:rerun-if-changed=assets/default_custom_anim.json");
    let anim_json = fs::read(assets_dir.join("default_custom_anim.json"))
        .expect("failed to read assets/default_custom_anim.json");
    let anim_lz = compress_lzss(&anim_json);
    verify_lzss(&anim_lz, &anim_json);
    fs::write(out_dir.join("default_custom_anim.json.lz"), &anim_lz)
        .expect("failed to write default_custom_anim.json.lz");

    // 3) Losslessly LZSS-compress `eyeball_iris.rgba` (~26 KB -> ~12 KB, removes png/zlib crate dependency!)
    println!("cargo:rerun-if-changed=assets/eyeball_iris.rgba");
    let iris_raw = fs::read(assets_dir.join("eyeball_iris.rgba"))
        .expect("failed to read assets/eyeball_iris.rgba");
    let iris_lz = compress_lzss(&iris_raw);
    verify_lzss(&iris_lz, &iris_raw);
    fs::write(out_dir.join("eyeball_iris.rgba.lz"), &iris_lz)
        .expect("failed to write eyeball_iris.rgba.lz");
}

fn find_windres() -> Option<PathBuf> {
    if Command::new("windres.exe")
        .arg("--version")
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
    {
        return Some(PathBuf::from("windres.exe"));
    }
    for cand in [
        r"C:\QMK_MSYS\mingw64\bin\windres.exe",
        r"C:\msys64\mingw64\bin\windres.exe",
        r"C:\mingw64\bin\windres.exe",
    ] {
        let p = Path::new(cand);
        if p.is_file() {
            return Some(p.to_path_buf());
        }
    }
    None
}

fn find_msvc_rc() -> Option<PathBuf> {
    if Command::new("rc.exe").arg("/?").output().is_ok() {
        return Some(PathBuf::from("rc.exe"));
    }
    let kits = Path::new(r"C:\Program Files (x86)\Windows Kits\10\bin");
    if let Ok(entries) = fs::read_dir(kits) {
        let mut versions: Vec<PathBuf> = entries
            .filter_map(|e| e.ok().map(|x| x.path()))
            .filter(|p| p.is_dir())
            .collect();
        versions.sort();
        for dir in versions.into_iter().rev() {
            let cand = dir.join("x64").join("rc.exe");
            if cand.is_file() {
                return Some(cand);
            }
        }
    }
    None
}

fn main() {
    println!("cargo:rerun-if-changed=assets/cake_cursor.rc");
    println!("cargo:rerun-if-changed=assets/cake_cursor.ico");
    println!("cargo:rerun-if-changed=assets/cake_cursor.manifest");

    let manifest_dir = PathBuf::from(env::var("CARGO_MANIFEST_DIR").unwrap());
    let assets_dir = manifest_dir.join("assets");
    let out_dir = PathBuf::from(env::var("OUT_DIR").unwrap());

    build_compressed_assets(&assets_dir, &out_dir);

    let target_os = env::var("CARGO_CFG_TARGET_OS").unwrap_or_default();
    if target_os != "windows" {
        return;
    }

    let rc_path = assets_dir.join("cake_cursor.rc");
    let ico_path = assets_dir.join("cake_cursor.ico");
    if !rc_path.is_file() || !ico_path.is_file() {
        return;
    }

    let target_env = env::var("CARGO_CFG_TARGET_ENV").unwrap_or_default();

    if target_env == "msvc" {
        let Some(rc_exe) = find_msvc_rc() else {
            println!("cargo:warning=rc.exe not found; skipping Windows resource embedding");
            return;
        };
        let res_file = out_dir.join("cake_cursor.res");
        let status = Command::new(&rc_exe)
            .arg("/nologo")
            .arg("/I")
            .arg(&assets_dir)
            .arg("/fo")
            .arg(&res_file)
            .arg(&rc_path)
            .status();
        match status {
            Ok(s) if s.success() && res_file.is_file() => {
                println!("cargo:rustc-link-arg-bin=CakeCursor={}", res_file.display());
                println!("cargo:rustc-link-arg-bin=CakeEditor={}", res_file.display());
            }
            Ok(s) => panic!("rc.exe failed with status {s}"),
            Err(e) => panic!("failed to execute rc.exe ({}): {e}", rc_exe.display()),
        }
        return;
    }

    let Some(windres) = find_windres() else {
        println!("cargo:warning=windres.exe not found; skipping Windows icon embedding");
        return;
    };

    let res_obj = out_dir.join("cake_cursor_res.o");
    let status = Command::new(&windres)
        .arg("-I")
        .arg(&assets_dir)
        .arg(&rc_path)
        .arg("-O")
        .arg("coff")
        .arg("-o")
        .arg(&res_obj)
        .status();

    match status {
        Ok(s) if s.success() && res_obj.is_file() => {
            println!("cargo:rustc-link-arg-bin=CakeCursor={}", res_obj.display());
            println!("cargo:rustc-link-arg-bin=CakeEditor={}", res_obj.display());
        }
        Ok(s) => {
            panic!("windres failed with status {s}");
        }
        Err(e) => {
            panic!("failed to execute windres ({}): {e}", windres.display());
        }
    }
}
