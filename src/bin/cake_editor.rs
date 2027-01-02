#![cfg_attr(not(test), windows_subsystem = "windows")]

use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex};
use std::thread;

use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::{FindWindowW, PostMessageW, SW_SHOWNORMAL};

use cake_cursor::anim_store::{CustomAnimPack, CustomClip, pose_from_json, pose_to_json};
use cake_cursor::canvas::{Canvas2d, Rgba};
use cake_cursor::character::{Accessory, CharacterId, OutlineStyle, ToyKind, WingStyle};
use cake_cursor::clips::{ALL_CLIPS, BuddyClips, ClipId, HERO, REACH_Z};
use cake_cursor::controller::BuddyController;
use cake_cursor::json_lite::{JsonVal, base64_encode, parse_json};
use cake_cursor::rig::{BipedRig, DrawOpts, ce, project_bone_handles, se};
use cake_cursor::yarn::YarnBall;

const EDITOR_HTML: &str = include_str!("../../assets/editor.html");
const WM_APP_LIVE_TRIGGER: u32 = 0x8000 + 45;

fn wide_null(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn is_cakecursor_running() -> bool {
    let cls = wide_null("CakeCursorMsgWnd");
    // SAFETY: Read-only window existence check for running CakeCursor instance.
    unsafe { !FindWindowW(cls.as_ptr(), null()).is_null() }
}

fn trigger_live_cakecursor(clip: ClipId) -> bool {
    let cls = wide_null("CakeCursorMsgWnd");
    // SAFETY: Posts custom live preview trigger message to running `CakeCursorMsgWnd`.
    unsafe {
        let hwnd = FindWindowW(cls.as_ptr(), null());
        if hwnd.is_null() {
            return false;
        }
        let _ = PostMessageW(hwnd, WM_APP_LIVE_TRIGGER, clip as usize, 0);
        true
    }
}

struct EditorState {
    pack: CustomAnimPack,
    clips: BuddyClips,
    rig: BipedRig,
}

impl EditorState {
    fn new() -> Self {
        let pack = CustomAnimPack::load_default_location();
        let mut clips = BuddyClips::new();
        clips.apply_custom_pack(&pack);
        Self {
            pack,
            clips,
            rig: BipedRig::new(),
        }
    }

    fn sync_clips(&mut self) {
        self.clips.apply_custom_pack(&self.pack);
    }

    fn render_pose_json(&mut self, body: &JsonVal) -> Result<JsonVal, String> {
        let mut pose = body
            .get("pose")
            .map(pose_from_json)
            .ok_or_else(|| "Missing pose".to_string())?;
        let ch = body
            .get("character")
            .and_then(|v| v.as_str())
            .and_then(CharacterId::from_key)
            .unwrap_or(CharacterId::Gaetteok);
        let wings = body
            .get("wings")
            .map(|v| {
                if let Some(b) = v.as_bool() {
                    if b { WingStyle::White } else { WingStyle::None }
                } else if let Some(s) = v.as_str() {
                    WingStyle::from_key(s)
                } else {
                    WingStyle::None
                }
            })
            .unwrap_or(WingStyle::None);
        let accessory = body
            .get("accessory")
            .and_then(|v| v.as_str())
            .map(Accessory::from_key)
            .unwrap_or(Accessory::None);
        let outline_style = body
            .get("outline_style")
            .and_then(|v| v.as_str())
            .map(OutlineStyle::from_key)
            .unwrap_or(OutlineStyle::White);
        if outline_style == OutlineStyle::WindowTheme {
            cake_cursor::character::refresh_window_theme_bg_hex();
        }
        let view_yaw = body
            .get("view_yaw")
            .and_then(|v| v.as_f64())
            .unwrap_or(HERO);
        let scale = body
            .get("scale")
            .and_then(|v| v.as_f64())
            .unwrap_or(2.15)
            .clamp(0.5, 4.0);
        let width = body
            .get("width")
            .and_then(|v| v.as_f64())
            .unwrap_or(520.0)
            .clamp(128.0, 1024.0) as u32;
        let height = body
            .get("height")
            .and_then(|v| v.as_f64())
            .unwrap_or(430.0)
            .clamp(128.0, 1024.0) as u32;

        pose.root.yaw += view_yaw;
        let cx = width as f64 * 0.5;
        let cy = height as f64 * 0.68;

        let mut cv = Canvas2d::new(width, height);
        cv.clear();

        let mut toy_prop_json = JsonVal::Null;
        let mut prepared_toy: Option<(YarnBall, bool)> = None;
        if let Some(tp) = body.get("toy_prop") {
            let enabled = tp.get("enabled").and_then(|v| v.as_bool()).unwrap_or(false);
            if enabled {
                let kind = tp
                    .get("kind")
                    .and_then(|v| v.as_str())
                    .and_then(ToyKind::from_key)
                    .unwrap_or(ToyKind::Yarn);
                let local_x = tp.get("x").and_then(|v| v.as_f64()).unwrap_or(4.5).clamp(-90.0, 90.0);
                let local_z = tp.get("z").and_then(|v| v.as_f64()).unwrap_or(46.0).clamp(-90.0, 140.0);
                let nudge = tp.get("nudge").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 120.0);
                let hop = tp.get("hop").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 60.0);

                let (syw, cyw) = view_yaw.sin_cos();
                let eff_z = local_z + nudge;
                let wx = local_x * cyw + eff_z * syw;
                let wz = -local_x * syw + eff_z * cyw;
                let se_v = se();
                let ce_v = ce();
                let screen_x = cx + wx * scale;
                let screen_y = cy + wz * se_v * scale;

                let mut ball = YarnBall::new_with_kind(kind);
                let sticker_col = outline_style.resolve_hex().map(Rgba::from_hex);
                ball.set_sticker_color(sticker_col);
                ball.set_bounds(
                    -2000.0,
                    width as f64 + 4000.0,
                    -2000.0,
                    height as f64 + 4000.0,
                    scale,
                    true,
                );
                ball.summon_to(screen_x, screen_y);
                ball.y = hop * scale;
                if nudge > 0.05 {
                    ball.roll(nudge * syw * scale, nudge * cyw * scale);
                }
                let (tsx, tsy) = ball.center();

                let ref_s = 1.16_f64;
                let toy_r_ref = 17.0 * ref_s;
                let toy_outer = toy_r_ref + 3.6;
                let front_y_ref = REACH_Z * se_v * ref_s;
                let tc_x_ref = local_x * ref_s;
                let tc_y_ref = local_z * se_v * ref_s - toy_r_ref * ce_v;
                let d_front = tc_x_ref.hypot(front_y_ref - tc_y_ref) - toy_outer;
                let d_body = tc_x_ref.hypot(tc_y_ref) - (toy_outer + 26.0 * ref_s);
                let edge_gap_px = d_front.min(d_body);

                toy_prop_json = JsonVal::obj(vec![
                    ("sx", JsonVal::Num(tsx)),
                    ("sy", JsonVal::Num(tsy)),
                    ("r", JsonVal::Num(ball.r)),
                    ("edge_gap_px", JsonVal::Num(edge_gap_px)),
                    ("dx", JsonVal::Arr(vec![JsonVal::Num(cyw * scale), JsonVal::Num(-syw * se_v * scale)])),
                    ("dz", JsonVal::Arr(vec![JsonVal::Num(syw * scale), JsonVal::Num(cyw * se_v * scale)])),
                ]);
                prepared_toy = Some((ball, wz >= 0.0));
            }
        }

        if let Some((ref ball, in_front)) = prepared_toy {
            if !in_front {
                ball.draw(&mut cv, 0.0, 0.0);
            }
        }
        self.rig.draw(
            &mut cv,
            &pose,
            DrawOpts {
                x: cx,
                y: cy,
                scale,
                character: ch,
                wings,
                shadow: true,
                outline: true,
                rim: true,
                fx: true,
                view: Some([0.0, 0.0, width as f64, height as f64]),
                accessory,
                hat_sway: [0.0; 3],
                outline_style,
                bell_style: ch.profile().collar_bell,
            },
        );
        if let Some((ref ball, in_front)) = prepared_toy {
            if in_front {
                ball.draw(&mut cv, 0.0, 0.0);
            }
        }
        let png = encode_pixmap_png_stored(&cv.pixmap);
        let bones = project_bone_handles(&pose, ch, cx, cy, scale);
        let bones_json = bones
            .into_iter()
            .map(|b| {
                JsonVal::obj(vec![
                    ("id", JsonVal::Str(b.id.to_string())),
                    ("label", JsonVal::Str(b.label.to_string())),
                    ("sx", JsonVal::Num(b.sx)),
                    ("sy", JsonVal::Num(b.sy)),
                    ("depth", JsonVal::Num(b.depth)),
                    (
                        "parent",
                        match b.parent {
                            Some(p) => JsonVal::Str(p.to_string()),
                            None => JsonVal::Null,
                        },
                    ),
                    ("dx", JsonVal::Arr(vec![JsonVal::Num(b.dx[0]), JsonVal::Num(b.dx[1])])),
                    ("dy", JsonVal::Arr(vec![JsonVal::Num(b.dy[0]), JsonVal::Num(b.dy[1])])),
                    ("dz", JsonVal::Arr(vec![JsonVal::Num(b.dz[0]), JsonVal::Num(b.dz[1])])),
                ])
            })
            .collect();

        Ok(JsonVal::obj(vec![
            ("png_base64", JsonVal::Str(base64_encode(&png))),
            ("bones", JsonVal::Arr(bones_json)),
            ("toy_prop", toy_prop_json),
        ]))
    }

    fn state_json(&self) -> JsonVal {
        let clips_meta: Vec<JsonVal> = ALL_CLIPS
            .iter()
            .map(|&id| {
                let m = id.meta();
                JsonVal::obj(vec![
                    ("name", JsonVal::Str(id.name().to_string())),
                    ("label", JsonVal::Str(id.display_label().to_string())),
                    ("default_duration", JsonVal::Num(m.duration)),
                    ("default_looped", JsonVal::Bool(m.looped)),
                    ("customized", JsonVal::Bool(self.clips.has_override(id))),
                ])
            })
            .collect();
        let characters: Vec<JsonVal> = CharacterId::ALL
            .iter()
            .map(|&c| {
                JsonVal::obj(vec![
                    ("key", JsonVal::Str(c.as_key().to_string())),
                    ("label", JsonVal::Str(c.display_name().to_string())),
                ])
            })
            .collect();
        let accessories: Vec<JsonVal> = Accessory::ALL
            .iter()
            .map(|&a| {
                let lbl = match a {
                    Accessory::None => "액세서리 없음",
                    Accessory::SantaHat => "산타 모자",
                    Accessory::LeafSprout => "머리 위 새싹",
                    Accessory::Teeth => "이빨 장식",
                    Accessory::Eyeball => "빨간 눈알",
                };
                JsonVal::obj(vec![
                    ("key", JsonVal::Str(a.as_key().to_string())),
                    ("label", JsonVal::Str(lbl.to_string())),
                ])
            })
            .collect();
        let outlines: Vec<JsonVal> = OutlineStyle::ALL
            .iter()
            .map(|&o| {
                JsonVal::obj(vec![
                    ("key", JsonVal::Str(o.as_key().to_string())),
                    ("label", JsonVal::Str(o.label().to_string())),
                ])
            })
            .collect();
        let toys: Vec<JsonVal> = ToyKind::ALL
            .iter()
            .map(|&tk| {
                JsonVal::obj(vec![
                    ("key", JsonVal::Str(tk.as_key().to_string())),
                    ("label", JsonVal::Str(tk.label().to_string())),
                ])
            })
            .collect();
        JsonVal::obj(vec![
            ("cakecursor_running", JsonVal::Bool(is_cakecursor_running())),
            (
                "store_path",
                JsonVal::Str(
                    CustomAnimPack::store_path()
                        .map(|p| p.to_string_lossy().to_string())
                        .unwrap_or_default(),
                ),
            ),
            ("pack", self.pack.to_json()),
            ("clips_meta", JsonVal::Arr(clips_meta)),
            ("characters", JsonVal::Arr(characters)),
            ("accessories", JsonVal::Arr(accessories)),
            ("outlines", JsonVal::Arr(outlines)),
            ("toys", JsonVal::Arr(toys)),
        ])
    }
}

fn read_http_request(stream: &mut TcpStream) -> Option<(String, String, String)> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end;
    loop {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            return None;
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 256 * 1024 {
            return None;
        }
    }
    let header_str = std::str::from_utf8(&buf[..header_end]).ok()?;
    let mut lines = header_str.lines();
    let req_line = lines.next()?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next()?.to_string();
    let path = parts.next()?.to_string();
    let mut content_len = 0usize;
    for line in lines {
        if let Some((k, v)) = line.split_once(':') {
            if k.trim().eq_ignore_ascii_case("content-length") {
                content_len = v.trim().parse::<usize>().unwrap_or(0);
            }
        }
    }
    if content_len > 4 * 1024 * 1024 {
        return None;
    }
    while buf.len() < header_end + content_len {
        let n = stream.read(&mut chunk).ok()?;
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
    }
    let body_bytes = &buf[header_end..(header_end + content_len).min(buf.len())];
    Some((method, path, String::from_utf8_lossy(body_bytes).to_string()))
}

fn write_http_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let hdr = format!(
        "HTTP/1.1 {status}\r\nContent-Type: {content_type}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        body.len()
    );
    let _ = stream.write_all(hdr.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_client(mut stream: TcpStream, shared: Arc<Mutex<EditorState>>) {
    let Some((method, target, body)) = read_http_request(&mut stream) else {
        return;
    };
    let (path, query) = target.split_once('?').unwrap_or((target.as_str(), ""));

    if method == "GET" && path == "/" {
        write_http_response(
            &mut stream,
            "200 OK",
            "text/html; charset=utf-8",
            EDITOR_HTML.as_bytes(),
        );
        return;
    }

    let json_resp: Result<JsonVal, String> = match (method.as_str(), path) {
        ("GET", "/api/state") => {
            let st = shared.lock().unwrap();
            Ok(st.state_json())
        }
        ("GET", "/api/clip-default") => {
            let clip_name = query
                .split('&')
                .find_map(|kv| kv.strip_prefix("clip="))
                .unwrap_or("idle");
            let id = ClipId::from_name(clip_name).unwrap_or(ClipId::Idle);
            let st = shared.lock().unwrap();
            Ok(st.clips.export_builtin_clip(id).to_json())
        }
        ("POST", "/api/render") => match parse_json(&body) {
            Ok(val) => {
                let mut st = shared.lock().unwrap();
                st.render_pose_json(&val)
            }
            Err(e) => Err(e),
        },
        ("POST", "/api/eval-seq") => match parse_json(&body) {
            Ok(val) => {
                let t = val.get("t").and_then(|v| v.as_f64()).unwrap_or(0.0).clamp(0.0, 1.0);
                if let Some(clip) = val.get("clip").and_then(CustomClip::from_json) {
                    let pose = BuddyClips::eval_custom_clip(&clip, t);
                    Ok(JsonVal::obj(vec![("pose", pose_to_json(&pose))]))
                } else {
                    Err("Invalid clip payload".into())
                }
            }
            Err(e) => Err(e),
        },
        ("POST", "/api/save") => match parse_json(&body) {
            Ok(val) => {
                let pack = CustomAnimPack::from_json(&val);
                let mut st = shared.lock().unwrap();
                match pack.save_default_location() {
                    Ok(_) => {
                        st.pack = pack;
                        st.sync_clips();
                        Ok(JsonVal::obj(vec![
                            ("ok", JsonVal::Bool(true)),
                            ("cakecursor_running", JsonVal::Bool(is_cakecursor_running())),
                            ("pack", st.pack.to_json()),
                        ]))
                    }
                    Err(e) => Err(e),
                }
            }
            Err(e) => Err(e),
        },
        ("POST", "/api/reset-clip") => match parse_json(&body) {
            Ok(val) => {
                let clip_name = val.get("clip").and_then(|v| v.as_str()).unwrap_or("");
                let Some(id) = ClipId::from_name(clip_name) else {
                    write_http_response(
                        &mut stream,
                        "400 Bad Request",
                        "application/json",
                        br#"{"ok":false,"error":"unknown clip"}"#,
                    );
                    return;
                };
                let mut st = shared.lock().unwrap();
                st.pack.remove_clip(id);
                st.sync_clips();
                let _ = st.pack.save_default_location();
                let def = st.clips.export_builtin_clip(id).to_json();
                Ok(JsonVal::obj(vec![
                    ("ok", JsonVal::Bool(true)),
                    ("default_clip", def),
                    ("pack", st.pack.to_json()),
                ]))
            }
            Err(e) => Err(e),
        },
        ("POST", "/api/reset-all") => {
            let mut st = shared.lock().unwrap();
            st.pack = CustomAnimPack::embedded_default();
            st.sync_clips();
            let _ = st.pack.save_default_location();
            Ok(JsonVal::obj(vec![
                ("ok", JsonVal::Bool(true)),
                ("pack", st.pack.to_json()),
            ]))
        }
        ("POST", "/api/trigger-live") => match parse_json(&body) {
            Ok(val) => {
                let clip_name = val.get("clip").and_then(|v| v.as_str()).unwrap_or("idle");
                let id = ClipId::from_name(clip_name).unwrap_or(ClipId::Idle);
                let ok = trigger_live_cakecursor(id);
                Ok(JsonVal::obj(vec![
                    ("ok", JsonVal::Bool(ok)),
                    ("cakecursor_running", JsonVal::Bool(ok)),
                ]))
            }
            Err(e) => Err(e),
        },
        _ => {
            write_http_response(
                &mut stream,
                "404 Not Found",
                "application/json",
                br#"{"ok":false,"error":"not found"}"#,
            );
            return;
        }
    };

    match json_resp {
        Ok(v) => {
            let s = v.to_json_string();
            write_http_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                s.as_bytes(),
            );
        }
        Err(e) => {
            let err = JsonVal::obj(vec![
                ("ok", JsonVal::Bool(false)),
                ("error", JsonVal::Str(e)),
            ])
            .to_json_string();
            write_http_response(
                &mut stream,
                "400 Bad Request",
                "application/json; charset=utf-8",
                err.as_bytes(),
            );
        }
    }
}

fn run_editor_smoke_test() -> Result<(), String> {
    let mut st = EditorState::new();
    let mut clip = st.clips.export_builtin_clip(ClipId::PunchBoth);
    clip.keyframes[2].pose.eyes.squint = 0.92;
    clip.keyframes[2].pose.mouth.grin = 0.95;

    // Idle loop normalization invariant
    let mut idle_clip = st.clips.export_builtin_clip(ClipId::IdleHugKnees);
    idle_clip.keyframes[0].pose.head.roll = 0.35;
    let last_i = idle_clip.keyframes.len() - 1;
    idle_clip.keyframes[last_i].pose.head.roll = -0.40;
    let idle_norm = idle_clip.normalized();
    if (idle_norm.keyframes[0].pose.head.roll - idle_norm.keyframes[last_i].pose.head.roll).abs() > 1e-6 {
        return Err("Idle loop normalization failed to sync first and last keyframe".into());
    }

    let mut pack = CustomAnimPack::default();
    pack.branch_rules.rest_after = 240.0;
    pack.upsert_clip(clip);
    pack.upsert_clip(idle_norm);

    let json_text = pack.to_json().to_json_string();
    let parsed_val = parse_json(&json_text)?;
    let reloaded = CustomAnimPack::from_json(&parsed_val);
    if reloaded.clips.len() != 2 {
        return Err("CustomAnimPack JSON round-trip mismatch".into());
    }

    let mut ctrl = BuddyController::new(640.0, 480.0, 1.16);
    ctrl.apply_custom_pack(&reloaded);
    if !ctrl.clips.has_override(ClipId::PunchBoth) {
        return Err("BuddyController did not register PunchBoth override".into());
    }

    let pose = ctrl.clips.pose(ClipId::ToyKick, 0.44, HERO);
    let req = JsonVal::obj(vec![
        ("pose", pose_to_json(&pose)),
        ("character", JsonVal::Str("doknyang".into())),
        ("wings", JsonVal::Bool(true)),
        ("width", JsonVal::Num(500.0)),
        ("height", JsonVal::Num(410.0)),
        (
            "toy_prop",
            JsonVal::obj(vec![
                ("enabled", JsonVal::Bool(true)),
                ("kind", JsonVal::Str("yarn".into())),
                ("x", JsonVal::Num(4.5)),
                ("z", JsonVal::Num(46.0)),
                ("nudge", JsonVal::Num(0.0)),
                ("hop", JsonVal::Num(0.0)),
            ]),
        ),
    ]);
    let resp = st.render_pose_json(&req)?;
    let png_b64 = resp.get("png_base64").and_then(|v| v.as_str()).unwrap_or("");
    let bones_len = resp.get("bones").and_then(|v| v.as_arr()).map(|a| a.len()).unwrap_or(0);
    if png_b64.len() < 200 || bones_len != 10 {
        return Err(format!(
            "CakeEditor render check failed (png_b64={}, bones={})",
            png_b64.len(),
            bones_len
        ));
    }
    Ok(())
}

fn crc32_ieee(a: &[u8], b: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFFu32;
    for &byte in a.iter().chain(b.iter()) {
        crc ^= byte as u32;
        for _ in 0..8 {
            crc = if (crc & 1) != 0 {
                (crc >> 1) ^ 0xEDB8_8320
            } else {
                crc >> 1
            };
        }
    }
    !crc
}

fn adler32(data: &[u8]) -> u32 {
    let mut s1 = 1u32;
    let mut s2 = 0u32;
    for &b in data {
        s1 = (s1 + b as u32) % 65521;
        s2 = (s2 + s1) % 65521;
    }
    (s2 << 16) | s1
}

/// Zero-dependency stored-DEFLATE RGBA PNG encoder for instant localhost `CakeEditor` previews.
fn encode_pixmap_png_stored(pm: &tiny_skia::Pixmap) -> Vec<u8> {
    let w = pm.width() as usize;
    let h = pm.height() as usize;
    let src = pm.data();
    let row_bytes = 1 + w * 4;
    let mut raw = Vec::with_capacity(h * row_bytes);
    for y in 0..h {
        raw.push(0u8); // PNG filter type 0 (None)
        let row = &src[y * w * 4..(y + 1) * w * 4];
        for px in row.chunks_exact(4) {
            let a = px[3];
            if a == 0 {
                raw.extend_from_slice(&[0, 0, 0, 0]);
            } else if a == 255 {
                raw.extend_from_slice(px);
            } else {
                let a32 = a as u32;
                let half = a32 / 2;
                let r = ((px[0] as u32 * 255 + half) / a32).min(255) as u8;
                let g = ((px[1] as u32 * 255 + half) / a32).min(255) as u8;
                let b = ((px[2] as u32 * 255 + half) / a32).min(255) as u8;
                raw.extend_from_slice(&[r, g, b, a]);
            }
        }
    }

    let mut zlib = Vec::with_capacity(raw.len() + 64);
    zlib.push(0x78);
    zlib.push(0x01);
    let mut pos = 0usize;
    while pos < raw.len() {
        let chunk_len = (raw.len() - pos).min(65535);
        let is_last = pos + chunk_len >= raw.len();
        zlib.push(if is_last { 0x01 } else { 0x00 });
        let len16 = chunk_len as u16;
        zlib.extend_from_slice(&len16.to_le_bytes());
        zlib.extend_from_slice(&(!len16).to_le_bytes());
        zlib.extend_from_slice(&raw[pos..pos + chunk_len]);
        pos += chunk_len;
    }
    zlib.extend_from_slice(&adler32(&raw).to_be_bytes());

    let write_chunk = |out: &mut Vec<u8>, typ: &[u8; 4], data: &[u8]| {
        out.extend_from_slice(&(data.len() as u32).to_be_bytes());
        out.extend_from_slice(typ);
        out.extend_from_slice(data);
        out.extend_from_slice(&crc32_ieee(typ, data).to_be_bytes());
    };

    let mut out = Vec::with_capacity(zlib.len() + 64);
    out.extend_from_slice(&[137, 80, 78, 71, 13, 10, 26, 10]);
    let mut ihdr = [0u8; 13];
    ihdr[0..4].copy_from_slice(&(w as u32).to_be_bytes());
    ihdr[4..8].copy_from_slice(&(h as u32).to_be_bytes());
    ihdr[8] = 8; // 8-bit depth
    ihdr[9] = 6; // RGBA
    write_chunk(&mut out, b"IHDR", &ihdr);
    write_chunk(&mut out, b"IDAT", &zlib);
    write_chunk(&mut out, b"IEND", &[]);
    out
}

fn open_browser(url: &str) {
    let op = wide_null("open");
    let target = wide_null(url);
    // SAFETY: Opens local HTTP editor URL in the user's default web browser via `ShellExecuteW`.
    unsafe {
        let _ = ShellExecuteW(
            null_mut(),
            op.as_ptr(),
            target.as_ptr(),
            null(),
            null(),
            SW_SHOWNORMAL,
        );
    }
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.iter().any(|a| a == "--smoke-test") {
        match run_editor_smoke_test() {
            Ok(()) => {
                eprintln!("CAKE_EDITOR_SMOKE_OK");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!("CAKE_EDITOR_SMOKE_FAILED: {e}");
                std::process::exit(1);
            }
        }
    }

    let no_browser = args.iter().any(|a| a == "--no-browser");
    let listener = TcpListener::bind("127.0.0.1:17843")
        .or_else(|_| TcpListener::bind("127.0.0.1:0"))
        .expect("bind localhost cake editor server");
    let port = listener.local_addr().map(|a| a.port()).unwrap_or(17843);
    let url = format!("http://127.0.0.1:{port}/");

    let shared = Arc::new(Mutex::new(EditorState::new()));
    if !no_browser {
        open_browser(&url);
    }

    for stream in listener.incoming().flatten() {
        let st = Arc::clone(&shared);
        let _ = thread::spawn(move || handle_client(stream, st));
    }
}
