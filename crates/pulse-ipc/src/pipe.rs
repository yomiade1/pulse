//! The per-user named pipe `\\.\pipe\PulseWindows-<user SID>`: one UTF-8 JSON request line and one reply
//! line per connection. The pipe is restricted to the current user, rejects remote clients, and exists only
//! while integrations are enabled (S4).

/// Requests are limited to 64 KiB, replies to 4 MiB.
pub const REQUEST_LIMIT: usize = 65536;
pub const RESPONSE_LIMIT: usize = 4 * 1024 * 1024;
pub const LISTENERS: usize = 4;
/// Time allowed to receive one request line, then to compute and write the reply.
pub const READ_DEADLINE: std::time::Duration = std::time::Duration::from_secs(2);
pub const ANSWER_DEADLINE: std::time::Duration = std::time::Duration::from_secs(10);

/// Reads one `\n`-terminated line of at most `limit` bytes. `Ok(None)` when the peer sent nothing.
pub async fn read_line<R: tokio::io::AsyncRead + Unpin>(
    stream: &mut R,
    limit: usize,
) -> std::io::Result<Option<String>> {
    use tokio::io::AsyncReadExt;
    let mut data = Vec::new();
    let mut buffer = [0u8; 4096];
    loop {
        let n = stream.read(&mut buffer).await?;
        if n == 0 {
            return if data.is_empty() {
                Ok(None)
            } else {
                Err(std::io::Error::other("Incomplete IPC message"))
            };
        }
        let newline = buffer[..n].iter().position(|&b| b == b'\n');
        let count = newline.unwrap_or(n);
        if data.len() + count > limit {
            return Err(std::io::Error::other("Message exceeds resource limit"));
        }
        data.extend_from_slice(&buffer[..count]);
        if newline.is_some() {
            return Ok(Some(String::from_utf8_lossy(&data).into_owned()));
        }
    }
}

#[cfg(windows)]
pub use windows_pipe::*;

#[cfg(windows)]
mod windows_pipe {
    use super::*;
    use crate::answer::{self, Endpoints, Reply};
    use crate::host::EngineEndpoints;
    use pulse_engine::Engine;
    use std::os::windows::io::AsRawHandle;
    use std::sync::Arc;
    use std::time::{Duration, Instant};
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    use tokio::net::windows::named_pipe::{
        ClientOptions, NamedPipeServer, PipeMode, ServerOptions,
    };
    use tokio::sync::watch;
    use windows::Win32::Foundation::{HANDLE, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES};
    use windows::core::PCWSTR;

    const ERROR_FILE_NOT_FOUND: i32 = 2;
    const ERROR_PIPE_BUSY: i32 = 231;

    pub fn pipe_name() -> Result<String, String> {
        pulse_engine::platform::current_user_sid()
            .map(|sid| format!(r"\\.\pipe\PulseWindows-{sid}"))
            .ok_or_else(|| "Current user SID unavailable".to_owned())
    }

    /// Creates one pipe instance whose DACL grants access to the current user only.
    fn create(first: bool) -> std::io::Result<NamedPipeServer> {
        let name = pipe_name().map_err(std::io::Error::other)?;
        let sid = pulse_engine::platform::current_user_sid()
            .ok_or_else(|| std::io::Error::other("Current user SID unavailable"))?;
        let sddl: Vec<u16> = format!("D:P(A;;GA;;;{sid})")
            .encode_utf16()
            .chain(Some(0))
            .collect();
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        // SAFETY: sddl is NUL-terminated; the descriptor is freed below after the pipe is created.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(sddl.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
        }
        .map_err(|e| std::io::Error::other(e.message()))?;
        let mut attributes = SECURITY_ATTRIBUTES {
            nLength: std::mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let mut options = ServerOptions::new();
        options
            .first_pipe_instance(first)
            .reject_remote_clients(true)
            .in_buffer_size(4096)
            .out_buffer_size(4096)
            .pipe_mode(PipeMode::Byte);
        // SAFETY: attributes and its descriptor are valid for the duration of the call.
        let result = unsafe {
            options.create_with_security_attributes_raw(
                &name,
                &mut attributes as *mut _ as *mut std::ffi::c_void,
            )
        };
        // SAFETY: the descriptor was allocated by ConvertStringSecurityDescriptorToSecurityDescriptorW.
        unsafe {
            let _ = LocalFree(Some(HLOCAL(descriptor.0)));
        }
        result
    }

    async fn handle(mut pipe: NamedPipeServer, endpoints: Arc<dyn Endpoints>) {
        // A client must send its request promptly; an idle connection cannot hold a listener for the full answer budget (S4).
        let line =
            match tokio::time::timeout(READ_DEADLINE, read_line(&mut pipe, REQUEST_LIMIT)).await {
                Ok(Ok(Some(line))) => line,
                _ => return,
            };
        let started = Instant::now();
        let work = endpoints.clone();
        let computed = tokio::time::timeout(
            ANSWER_DEADLINE,
            tokio::task::spawn_blocking(move || answer::answer(&line, &*work)),
        )
        .await;
        let reply = match computed {
            Ok(Ok(r)) => r,
            Ok(Err(e)) => Reply::fail("", "internal_error", e.to_string()),
            Err(_) => return,
        };
        let mut payload = reply.to_line();
        if payload.len() + 1 > RESPONSE_LIMIT {
            payload = Reply::fail(
                &reply.operation,
                "capacity",
                "Response exceeds 4 MiB limit; use limit/filter or a narrower operation",
            )
            .to_line();
        }
        payload.push('\n');
        let left = ANSWER_DEADLINE.saturating_sub(started.elapsed());
        let _ = tokio::time::timeout(left, async {
            pipe.write_all(payload.as_bytes()).await?;
            pipe.flush().await?;
            // Wait for the client to read the reply and close its end, so closing ours cannot discard unread data.
            let mut rest = [0u8; 64];
            while pipe.read(&mut rest).await? > 0 {}
            Ok::<_, std::io::Error>(())
        })
        .await;
    }

    async fn listen(
        mut pipe: Option<NamedPipeServer>,
        endpoints: Arc<dyn Endpoints>,
        mut stop: watch::Receiver<bool>,
    ) {
        while !*stop.borrow() {
            let server = match pipe.take() {
                Some(p) => p,
                None => match create(false) {
                    Ok(p) => {
                        endpoints.recovered();
                        p
                    }
                    Err(e) => {
                        endpoints.report("IPC listener failed; retrying", &e.to_string());
                        tokio::select! {
                            _ = tokio::time::sleep(Duration::from_secs(1)) => {}
                            _ = stop.changed() => {}
                        }
                        continue;
                    }
                },
            };
            tokio::select! {
                connected = server.connect() => {
                    if connected.is_ok() {
                        handle(server, endpoints.clone()).await;
                    }
                }
                _ = stop.changed() => break,
            }
        }
    }

    /// Serves until `stop` becomes true. Failures are reported and retried; they never end the server.
    pub async fn serve(endpoints: Arc<dyn Endpoints>, mut stop: watch::Receiver<bool>) {
        let first = loop {
            match create(true) {
                Ok(p) => {
                    endpoints.recovered();
                    break p;
                }
                Err(e) => {
                    endpoints.report(
                        "IPC pipe is owned by another Pulse host; retrying",
                        &e.to_string(),
                    );
                    tokio::select! {
                        _ = tokio::time::sleep(Duration::from_secs(5)) => {}
                        _ = stop.changed() => {}
                    }
                    if *stop.borrow() {
                        return;
                    }
                }
            }
        };
        let mut tasks = Vec::with_capacity(LISTENERS);
        tasks.push(tokio::spawn(listen(
            Some(first),
            endpoints.clone(),
            stop.clone(),
        )));
        for _ in 1..LISTENERS {
            tasks.push(tokio::spawn(listen(None, endpoints.clone(), stop.clone())));
        }
        for t in tasks {
            let _ = t.await;
        }
    }

    /// Runs the pipe server for an engine, creating it while integrations are enabled and removing it when they
    /// are turned off. Returns when the engine stops.
    pub fn serve_while_enabled(engine: Arc<Engine>) -> std::io::Result<()> {
        let runtime = tokio::runtime::Builder::new_multi_thread()
            .worker_threads(1)
            .max_blocking_threads(8)
            .thread_name("pulse-ipc")
            .enable_all()
            .build()?;
        let endpoints: Arc<dyn Endpoints> = Arc::new(EngineEndpoints {
            engine: engine.clone(),
        });
        while !engine.stopping() {
            if !engine.settings().integrations {
                engine.report_recovered("ipc");
                engine.wait_for_settings(Duration::from_secs(2));
                continue;
            }
            let (tx, rx) = watch::channel(false);
            let server = runtime.spawn(serve(endpoints.clone(), rx));
            while !engine.stopping() && engine.settings().integrations && !server.is_finished() {
                engine.wait_for_settings(Duration::from_secs(2));
            }
            let _ = tx.send(true);
            let _ = runtime
                .block_on(async { tokio::time::timeout(Duration::from_secs(2), server).await });
        }
        runtime.shutdown_timeout(Duration::from_secs(1));
        Ok(())
    }

    /// Sends one request and returns the reply line. Connection takes at most 2 s and the whole call 5 s; the
    /// pipe must be owned by the current user (another account cannot impersonate the host).
    pub fn query(operation: &str, arguments: Option<&serde_json::Value>) -> Result<String, String> {
        query_raw(&answer::request_line(operation, arguments))
    }

    /// Sends one raw request line (without its newline) and returns the reply line.
    pub fn query_raw(request: &str) -> Result<String, String> {
        let runtime = tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .map_err(|e| e.to_string())?;
        let line = format!("{request}\n");
        runtime.block_on(async move {
            tokio::time::timeout(Duration::from_secs(5), async move {
                let name = pipe_name()?;
                let deadline = Instant::now() + Duration::from_secs(2);
                let mut client = loop {
                    match ClientOptions::new().open(&name) {
                        Ok(c) => break c,
                        Err(e)
                            if matches!(
                                e.raw_os_error(),
                                Some(ERROR_PIPE_BUSY) | Some(ERROR_FILE_NOT_FOUND)
                            ) && Instant::now() < deadline =>
                        {
                            tokio::time::sleep(Duration::from_millis(50)).await
                        }
                        Err(e)
                            if matches!(
                                e.raw_os_error(),
                                Some(ERROR_PIPE_BUSY) | Some(ERROR_FILE_NOT_FOUND)
                            ) =>
                        {
                            return Err("The operation has timed out.".to_owned());
                        }
                        Err(e) => return Err(e.to_string()),
                    }
                };
                if !pulse_engine::platform::owned_by_current_user(HANDLE(client.as_raw_handle())) {
                    return Err("The pipe is not owned by the current user".to_owned());
                }
                client
                    .write_all(line.as_bytes())
                    .await
                    .map_err(|e| e.to_string())?;
                read_line(&mut client, RESPONSE_LIMIT)
                    .await
                    .map_err(|e| e.to_string())?
                    .ok_or_else(|| "Host disconnected".to_owned())
            })
            .await
            .unwrap_or_else(|_| Err("The operation has timed out.".to_owned()))
        })
    }

    /// Connects and returns the raw client (tests use it to hold a connection open).
    pub fn connect_raw() -> std::io::Result<tokio::net::windows::named_pipe::NamedPipeClient> {
        ClientOptions::new().open(pipe_name().map_err(std::io::Error::other)?)
    }
}

/// Pipe client for platforms without named pipes: always fails, so callers report the host as unreachable.
#[cfg(not(windows))]
pub fn query(_operation: &str, _arguments: Option<&serde_json::Value>) -> Result<String, String> {
    Err("Pulse named pipes are only available on Windows".into())
}
