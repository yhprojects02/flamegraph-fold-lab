mod engine;
mod json;
mod presets;

use std::env;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::thread;

use crate::engine::{analyze, AnalyzeOptions};
use crate::json::{escape_json_str, parse_json};
use crate::presets::all_presets;

const INDEX_HTML: &str = include_str!("../web/index.html");
const STYLES_CSS: &str = include_str!("../web/styles.css");
const APP_JS: &str = include_str!("../web/app.js");

fn main() {
    let port: u16 = env::var("PORT")
        .ok()
        .and_then(|v| v.parse().ok())
        .unwrap_or(8080);
    let addr = format!("0.0.0.0:{}", port);
    let listener = TcpListener::bind(&addr).expect("Failed to bind TCP listener");
    println!("flamegraph-fold-lab listening on http://{}", addr);

    for stream in listener.incoming() {
        match stream {
            Ok(s) => {
                thread::spawn(move || {
                    handle_client(s);
                });
            }
            Err(e) => eprintln!("Accept error: {}", e),
        }
    }
}

struct HttpRequest {
    method: String,
    path: String,
    content_type: String,
    body: Vec<u8>,
}

fn read_http_request(stream: &mut TcpStream) -> Result<HttpRequest, String> {
    let mut buf = Vec::with_capacity(4096);
    let mut chunk = [0u8; 4096];
    let header_end;

    loop {
        let n = stream.read(&mut chunk).map_err(|e| e.to_string())?;
        if n == 0 {
            return Err("Connection closed".to_string());
        }
        buf.extend_from_slice(&chunk[..n]);
        if let Some(pos) = find_subsequence(&buf, b"\r\n\r\n") {
            header_end = pos + 4;
            break;
        }
        if buf.len() > 64 * 1024 {
            return Err("Headers too large".to_string());
        }
    }

    let header_str = std::str::from_utf8(&buf[..header_end]).map_err(|e| e.to_string())?;
    let mut lines = header_str.lines();
    let req_line = lines.next().ok_or("Empty request")?;
    let mut parts = req_line.split_whitespace();
    let method = parts.next().unwrap_or("GET").to_string();
    let full_path = parts.next().unwrap_or("/");
    let path = full_path.split('?').next().unwrap_or("/").to_string();

    let mut content_length: usize = 0;
    let mut content_type = String::new();
    for line in lines {
        if let Some(colon) = line.find(':') {
            let k = line[..colon].trim().to_ascii_lowercase();
            let v = line[colon + 1..].trim();
            if k == "content-length" {
                content_length = v.parse().unwrap_or(0);
            } else if k == "content-type" {
                content_type = v.to_string();
            }
        }
    }

    if content_length > 10 * 1024 * 1024 {
        return Err("Payload exceeds 10 MB limit".to_string());
    }

    let mut body = buf[header_end..].to_vec();
    while body.len() < content_length {
        let to_read = (content_length - body.len()).min(chunk.len());
        let n = stream
            .read(&mut chunk[..to_read])
            .map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        body.extend_from_slice(&chunk[..n]);
    }
    body.truncate(content_length);

    Ok(HttpRequest {
        method,
        path,
        content_type,
        body,
    })
}

fn find_subsequence(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    if needle.is_empty() || haystack.len() < needle.len() {
        return None;
    }
    haystack
        .windows(needle.len())
        .position(|window| window == needle)
}

fn send_response(stream: &mut TcpStream, status: &str, content_type: &str, body: &[u8]) {
    let header = format!(
        "HTTP/1.1 {}\r\nContent-Type: {}\r\nContent-Length: {}\r\nCache-Control: no-store\r\nConnection: close\r\n\r\n",
        status,
        content_type,
        body.len()
    );
    let _ = stream.write_all(header.as_bytes());
    let _ = stream.write_all(body);
    let _ = stream.flush();
}

fn handle_client(mut stream: TcpStream) {
    let req = match read_http_request(&mut stream) {
        Ok(r) => r,
        Err(_) => return,
    };

    match (req.method.as_str(), req.path.as_str()) {
        ("GET", "/") | ("GET", "/index.html") => {
            send_response(
                &mut stream,
                "200 OK",
                "text/html; charset=utf-8",
                INDEX_HTML.as_bytes(),
            );
        }
        ("GET", "/styles.css") => {
            send_response(
                &mut stream,
                "200 OK",
                "text/css; charset=utf-8",
                STYLES_CSS.as_bytes(),
            );
        }
        ("GET", "/app.js") => {
            send_response(
                &mut stream,
                "200 OK",
                "application/javascript; charset=utf-8",
                APP_JS.as_bytes(),
            );
        }
        ("GET", "/api/health") => {
            let body = r#"{"status":"ok","storageMode":"stateless-memory","schema":"none","engine":"rust-flamegraph-fold-lab","rustEdition":"2021"}"#;
            send_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                body.as_bytes(),
            );
        }
        ("GET", "/api/presets") => {
            let list = all_presets();
            let mut out = String::from("{\"presets\":[");
            for (i, p) in list.iter().enumerate() {
                if i > 0 {
                    out.push(',');
                }
                out.push_str(&format!(
                    "{{\"id\":{},\"name\":{},\"subtitle\":{},\"filename\":{},\"baselineFilename\":{},\"formatHint\":{},\"content\":{},\"baselineContent\":{}}}",
                    escape_json_str(p.id),
                    escape_json_str(p.name),
                    escape_json_str(p.subtitle),
                    escape_json_str(p.filename),
                    escape_json_str(p.baseline_filename),
                    escape_json_str(p.format_hint),
                    escape_json_str(p.content),
                    escape_json_str(p.baseline_content)
                ));
            }
            out.push_str("]}");
            send_response(
                &mut stream,
                "200 OK",
                "application/json; charset=utf-8",
                out.as_bytes(),
            );
        }
        ("POST", "/api/analyze") => {
            handle_analyze(&mut stream, &req);
        }
        _ => {
            let body = r#"{"error":"Not Found"}"#;
            send_response(
                &mut stream,
                "404 Not Found",
                "application/json; charset=utf-8",
                body.as_bytes(),
            );
        }
    }
}

fn handle_analyze(stream: &mut TcpStream, req: &HttpRequest) {
    let mut primary_content = String::new();
    let mut baseline_content = String::new();
    let mut opts = AnalyzeOptions::default();

    if req.content_type.to_ascii_lowercase().contains("multipart/form-data") {
        let boundary = extract_boundary(&req.content_type);
        if boundary.is_empty() {
            let err = r#"{"error":"Missing multipart boundary"}"#;
            send_response(stream, "400 Bad Request", "application/json; charset=utf-8", err.as_bytes());
            return;
        }
        let parts = parse_multipart(&req.body, &boundary);
        for (name, filename, data) in parts {
            let text = String::from_utf8_lossy(&data).to_string();
            match name.as_str() {
                "file" | "content" => {
                    primary_content = text;
                    if !filename.is_empty() {
                        opts.filename = filename;
                    }
                }
                "baseline" | "baselineContent" => {
                    baseline_content = text;
                    if !filename.is_empty() {
                        opts.baseline_filename = filename;
                    }
                }
                "filename" => {
                    if !text.trim().is_empty() {
                        opts.filename = text.trim().to_string();
                    }
                }
                "baselineFilename" => {
                    if !text.trim().is_empty() {
                        opts.baseline_filename = text.trim().to_string();
                    }
                }
                "collapseRecursion" => {
                    opts.collapse_recursion = text.trim() != "false" && text.trim() != "0";
                }
                "stripAddresses" => {
                    opts.strip_addresses = text.trim() != "false" && text.trim() != "0";
                }
                "minSamplePct" => {
                    if let Ok(v) = text.trim().parse::<f64>() {
                        opts.min_sample_pct = v.clamp(0.0, 25.0);
                    }
                }
                _ => {}
            }
        }
    } else {
        let body_str = String::from_utf8_lossy(&req.body);
        match parse_json(&body_str) {
            Ok(val) => {
                if let Some(c) = val.get("content").and_then(|v| v.as_str()) {
                    primary_content = c.to_string();
                }
                if let Some(b) = val.get("baselineContent").and_then(|v| v.as_str()) {
                    baseline_content = b.to_string();
                }
                if let Some(f) = val.get("filename").and_then(|v| v.as_str()) {
                    if !f.trim().is_empty() {
                        opts.filename = f.trim().to_string();
                    }
                }
                if let Some(bf) = val.get("baselineFilename").and_then(|v| v.as_str()) {
                    opts.baseline_filename = bf.trim().to_string();
                }
                if let Some(cr) = val.get("collapseRecursion").and_then(|v| v.as_bool()) {
                    opts.collapse_recursion = cr;
                }
                if let Some(sa) = val.get("stripAddresses").and_then(|v| v.as_bool()) {
                    opts.strip_addresses = sa;
                }
                if let Some(ms) = val.get("minSamplePct").and_then(|v| v.as_f64()) {
                    opts.min_sample_pct = ms.clamp(0.0, 25.0);
                }
            }
            Err(e) => {
                let err = format!("{{\"error\":{}}}", escape_json_str(&e));
                send_response(stream, "400 Bad Request", "application/json; charset=utf-8", err.as_bytes());
                return;
            }
        }
    }

    let base_opt = if baseline_content.trim().is_empty() {
        None
    } else {
        Some(baseline_content.as_str())
    };

    match analyze(&primary_content, base_opt, &opts) {
        Ok(result) => {
            let json_out = result.to_json();
            send_response(
                stream,
                "200 OK",
                "application/json; charset=utf-8",
                json_out.as_bytes(),
            );
        }
        Err(e) => {
            let err = format!("{{\"error\":{}}}", escape_json_str(&e));
            send_response(
                stream,
                "400 Bad Request",
                "application/json; charset=utf-8",
                err.as_bytes(),
            );
        }
    }
}

fn extract_boundary(content_type: &str) -> String {
    for part in content_type.split(';') {
        let p = part.trim();
        if let Some(rest) = p.strip_prefix("boundary=") {
            return rest.trim_matches('"').to_string();
        }
    }
    String::new()
}

fn parse_multipart(body: &[u8], boundary: &str) -> Vec<(String, String, Vec<u8>)> {
    let mut results = Vec::new();
    let delim = format!("--{}", boundary);
    let delim_bytes = delim.as_bytes();
    let mut pos = 0usize;

    while let Some(rel) = find_subsequence(&body[pos..], delim_bytes) {
        let start = pos + rel + delim_bytes.len();
        if start + 2 <= body.len() && &body[start..start + 2] == b"--" {
            break;
        }
        let part_start = if start + 2 <= body.len() && &body[start..start + 2] == b"\r\n" {
            start + 2
        } else {
            start
        };
        let next_rel = match find_subsequence(&body[part_start..], delim_bytes) {
            Some(n) => n,
            None => break,
        };
        let mut part_end = part_start + next_rel;
        if part_end >= 2 && &body[part_end - 2..part_end] == b"\r\n" {
            part_end -= 2;
        }
        let part_slice = &body[part_start..part_end];
        if let Some(hdr_end) = find_subsequence(part_slice, b"\r\n\r\n") {
            let hdr_str = String::from_utf8_lossy(&part_slice[..hdr_end]);
            let data = part_slice[hdr_end + 4..].to_vec();
            let mut field_name = String::new();
            let mut filename = String::new();
            for line in hdr_str.lines() {
                if line.to_ascii_lowercase().starts_with("content-disposition:") {
                    for seg in line.split(';') {
                        let s = seg.trim();
                        if let Some(v) = s.strip_prefix("name=") {
                            field_name = v.trim_matches('"').to_string();
                        } else if let Some(v) = s.strip_prefix("filename=") {
                            filename = v.trim_matches('"').to_string();
                        }
                    }
                }
            }
            if !field_name.is_empty() {
                results.push((field_name, filename, data));
            }
        }
        pos = part_start + next_rel;
    }
    results
}
