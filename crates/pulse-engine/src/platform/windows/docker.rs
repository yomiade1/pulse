//! Opt-in Docker Desktop container inventory over the local `docker_engine` pipe.

use super::handle_owner_sid;
use crate::model::{ContainerInventory, ContainerRow};
use crate::text;
use crate::time::Timestamp;
use std::os::windows::io::AsRawHandle;
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::ClientOptions;
use windows::Win32::Foundation::HANDLE;

const LIMIT: usize = 4 * 1024 * 1024;
const PIPE: &str = r"\\.\pipe\docker_engine";

/// Another local account could create the pipe while Docker is stopped. Accept only pipes owned by this user
/// (Docker Desktop backend), LocalSystem or Administrators (service-hosted engines).
fn verify_owner(handle: HANDLE) -> Result<(), String> {
    if super::owned_by_current_user(handle) {
        return Ok(());
    }
    match handle_owner_sid(handle) {
        Some(o) if o == "S-1-5-18" || o == "S-1-5-32-544" => Ok(()),
        _ => {
            Err("docker_engine pipe is owned by an unexpected account; refusing to read it".into())
        }
    }
}

fn decode_chunked(mut body: &[u8]) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    loop {
        let line_end = body
            .windows(2)
            .position(|w| w == b"\r\n")
            .ok_or("Malformed chunked response")?;
        let size_text =
            std::str::from_utf8(&body[..line_end]).map_err(|_| "Malformed chunk size")?;
        let size = usize::from_str_radix(size_text.split(';').next().unwrap_or("").trim(), 16)
            .map_err(|_| "Malformed chunk size")?;
        body = &body[line_end + 2..];
        if size == 0 {
            return Ok(out);
        }
        if body.len() < size || out.len() + size > LIMIT {
            return Err("Docker response exceeds 4 MiB limit or is truncated".into());
        }
        out.extend_from_slice(&body[..size]);
        body = body.get(size + 2..).ok_or("Malformed chunked response")?;
    }
}

/// One HTTP/1.1 GET over a fresh pipe connection, returning the JSON body.
async fn get(path: &str) -> Result<serde_json::Value, String> {
    get_owned(path.to_owned()).await
}

async fn get_owned(path: String) -> Result<serde_json::Value, String> {
    let path = path.as_str();
    let mut pipe = ClientOptions::new().open(PIPE).map_err(|e| e.to_string())?;
    verify_owner(HANDLE(pipe.as_raw_handle()))?;
    pipe.write_all(format!("GET {path} HTTP/1.1\r\nHost: docker\r\nAccept: application/json\r\nConnection: close\r\n\r\n").as_bytes()).await.map_err(|e| e.to_string())?;
    let mut data = Vec::new();
    let mut buffer = vec![0u8; 8192];
    loop {
        let n = pipe.read(&mut buffer).await.map_err(|e| e.to_string())?;
        if n == 0 {
            break;
        }
        if data.len() + n > LIMIT + 64 * 1024 {
            return Err("Docker response exceeds 4 MiB limit".into());
        }
        data.extend_from_slice(&buffer[..n]);
        if let Some(end) = data.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&data[..end]).to_ascii_lowercase();
            if let Some(length) = head
                .lines()
                .find_map(|l| l.strip_prefix("content-length:"))
                .and_then(|v| v.trim().parse::<usize>().ok())
                && data.len() >= end + 4 + length
            {
                break;
            }
        }
    }
    let end = data
        .windows(4)
        .position(|w| w == b"\r\n\r\n")
        .ok_or("Malformed Docker response")?;
    let head = String::from_utf8_lossy(&data[..end]).into_owned();
    let status = head
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or("Malformed Docker response")?;
    if !(200..300).contains(&status) {
        return Err(format!(
            "Response status code does not indicate success: {status}"
        ));
    }
    let lower = head.to_ascii_lowercase();
    let mut body = data[end + 4..].to_vec();
    if lower
        .lines()
        .any(|l| l.starts_with("transfer-encoding:") && l.contains("chunked"))
    {
        body = decode_chunked(&body)?;
    } else if let Some(length) = lower
        .lines()
        .find_map(|l| l.strip_prefix("content-length:"))
        .and_then(|v| v.trim().parse::<usize>().ok())
    {
        if length > LIMIT {
            return Err("Docker response exceeds 4 MiB limit".into());
        }
        body.truncate(length);
    }
    if body.len() > LIMIT {
        return Err("Docker response exceeds 4 MiB limit".into());
    }
    serde_json::from_slice(&body).map_err(|e| e.to_string())
}

fn string(value: &serde_json::Value, key: &str) -> Result<String, String> {
    value
        .get(key)
        .and_then(|v| v.as_str())
        .map(str::to_owned)
        .ok_or_else(|| format!("The given key '{key}' was not present"))
}

async fn read() -> Result<ContainerInventory, String> {
    let version = get("/version").await?;
    let api = string(&version, "ApiVersion")?;
    let valid = api.split_once('.').is_some_and(|(major, minor)| {
        major == "1" && (1..=3).contains(&minor.len()) && minor.bytes().all(|b| b.is_ascii_digit())
    });
    if !valid {
        return Ok(ContainerInventory {
            at: Timestamp::now(),
            rows: vec![],
            status: "Unsupported Docker API version".into(),
            total: None,
            omitted: None,
        });
    }
    let data = get(&format!("/v{api}/containers/json?all=1")).await?;
    let all = data.as_array().ok_or("Expected a JSON array")?;
    let mut rows = Vec::new();
    for c in all.iter().take(1000) {
        let names = c
            .get("Names")
            .and_then(|n| n.as_array())
            .ok_or("The given key 'Names' was not present")?;
        rows.push(ContainerRow {
            id: text::field(&string(c, "Id")?),
            name: text::field(
                &names
                    .iter()
                    .filter_map(|n| n.as_str())
                    .collect::<Vec<_>>()
                    .join(", "),
            ),
            image: text::field(&string(c, "Image")?),
            state: text::field(&string(c, "State")?),
            status: text::field(&string(c, "Status")?),
            ports: text::clean(
                &c.get("Ports")
                    .ok_or("The given key 'Ports' was not present")?
                    .to_string(),
                text::RAW_JSON_LIMIT,
            ),
            compose_project: crate::containers::compose(c).0,
            compose_service: crate::containers::compose(c).1,
            cpu: None,
            memory: None,
            memory_limit: None,
        });
    }
    stats(&api, &mut rows).await;
    let total = all.len() as i32;
    Ok(ContainerInventory {
        at: Timestamp::now(),
        status: if total > 1000 {
            "partial: row limit reached"
        } else {
            "available"
        }
        .into(),
        omitted: Some((total - rows.len() as i32).max(0)),
        total: Some(total),
        rows,
    })
}

/// At most this many running containers get a stats sample per pass.
const STATS_LIMIT: usize = 32;

/// One stats sample per running container, concurrently, within 3 seconds; missing figures stay `null`.
async fn stats(api: &str, rows: &mut [ContainerRow]) {
    let mut set = tokio::task::JoinSet::new();
    for (i, r) in rows
        .iter()
        .enumerate()
        .filter(|(_, r)| r.state == "running")
        .take(STATS_LIMIT)
    {
        // Ids are hexadecimal; anything else is not queried.
        if !r.id.bytes().all(|b| b.is_ascii_hexdigit()) {
            continue;
        }
        let path = format!("/v{api}/containers/{}/stats?stream=false", r.id);
        set.spawn(async move { (i, get_owned(path).await) });
    }
    let deadline = tokio::time::sleep(Duration::from_secs(3));
    tokio::pin!(deadline);
    loop {
        tokio::select! {
            next = set.join_next() => match next {
                Some(Ok((i, Ok(v)))) => {
                    let (memory, limit) = crate::containers::memory(&v);
                    rows[i].cpu = crate::containers::cpu_percent(&v);
                    rows[i].memory = memory;
                    rows[i].memory_limit = limit;
                }
                Some(_) => {}
                None => break,
            },
            _ = &mut deadline => {
                set.abort_all();
                break;
            }
        }
    }
}

pub async fn read_containers() -> ContainerInventory {
    match tokio::time::timeout(Duration::from_secs(8), read()).await {
        Ok(Ok(inventory)) => inventory,
        Ok(Err(e)) => ContainerInventory {
            at: Timestamp::now(),
            rows: vec![],
            status: format!("Unavailable: {e}"),
            total: None,
            omitted: None,
        },
        Err(_) => ContainerInventory {
            at: Timestamp::now(),
            rows: vec![],
            status: "Unavailable: The operation was canceled.".into(),
            total: None,
            omitted: None,
        },
    }
}
