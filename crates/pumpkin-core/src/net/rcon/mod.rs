//! RCON server, following vanilla `RconThread` and `RconClient`.

use std::{
    net::SocketAddr,
    sync::{Arc, PoisonError},
    time::Duration,
};

use pumpkin_config::networking::rcon::RconConfig;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::{TcpListener, TcpStream},
    select,
    sync::{Mutex, Semaphore},
    time::{sleep, timeout},
};
use tracing::{debug, info, warn};

use crate::command::CommandSender;
use crate::plugin::server::server_command::ServerCommandEvent;
use crate::server::Server;

mod guard;
mod packet;

use packet::{PacketError, Request};

/// Upper bound on simultaneously open RCON connections, so idle sockets cannot pile up.
const MAX_CONNECTIONS: usize = 64;
/// How long a client may take to accept a response before it is dropped.
const WRITE_TIMEOUT: Duration = Duration::from_secs(10);
/// How long a connection may wait before it has sent the right password, so idle ones cannot keep every slot.
const AUTH_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Debug, thiserror::Error)]
enum ConnectionError {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    #[error(transparent)]
    Packet(#[from] PacketError),
    #[error("timed out writing a response")]
    WriteTimeout,
    #[error("no password in time")]
    AuthTimeout,
    #[error("too many wrong passwords")]
    TooManyFailures,
}

pub struct RconServer;

impl RconServer {
    /// Accepts RCON clients until the server stops.
    pub async fn run(config: RconConfig, server: Arc<Server>) {
        if config.password.is_empty() {
            warn!("No rcon password set in [networking.rcon], rcon disabled!");
            return;
        }

        let listener = match TcpListener::bind(config.address).await {
            Ok(listener) => listener,
            Err(e) => {
                warn!("Unable to initialise RCON on {}: {e}", config.address);
                return;
            }
        };
        info!(
            "RCON running on {}",
            listener.local_addr().unwrap_or(config.address)
        );

        let password: Arc<str> = config.password.into();
        let connections = Arc::new(Semaphore::new(MAX_CONNECTIONS));
        // Vanilla runs RCON commands one at a time on the server thread.
        let command_lock = Arc::new(Mutex::new(()));
        let auth_guard = Arc::new(std::sync::Mutex::new(guard::AuthGuard::default()));

        loop {
            let accepted = select! {
                () = server.stop_token.cancelled() => break,
                accepted = listener.accept() => accepted,
            };
            let (stream, address) = match accepted {
                Ok(connection) => connection,
                Err(e) => {
                    info!("RCON IO exception: {e}");
                    sleep(Duration::from_millis(50)).await;
                    continue;
                }
            };
            let Ok(permit) = connections.clone().try_acquire_owned() else {
                warn!("RCON connection from {address} rejected: too many open connections");
                continue;
            };
            if auth_guard
                .lock()
                .unwrap_or_else(PoisonError::into_inner)
                .is_locked(address.ip(), std::time::Instant::now())
            {
                debug!("RCON connection from {address} rejected: too many wrong passwords");
                continue;
            }

            let mut client = RconClient {
                stream,
                address,
                authed: false,
                failures: 0,
                auth_guard: auth_guard.clone(),
                password: password.clone(),
                server: server.clone(),
                command_lock: command_lock.clone(),
            };
            server.spawn_task(async move {
                if let Err(e) = client.run().await {
                    debug!("RCON connection with {} ended: {e}", client.address);
                }
                drop(permit);
            });
        }
        debug!("Stopped RCON listener");
    }
}

/// Compares digests, so neither the content nor the length of the password leaks through timing.
fn password_matches(supplied: &str, configured: &str) -> bool {
    let supplied_digest = Sha256::digest(supplied.as_bytes());
    let configured_digest = Sha256::digest(configured.as_bytes());
    let equal: bool = supplied_digest
        .as_slice()
        .ct_eq(configured_digest.as_slice())
        .into();
    equal && !supplied.is_empty()
}

struct RconClient {
    stream: TcpStream,
    address: SocketAddr,
    authed: bool,
    /// Wrong passwords sent on this connection.
    failures: u32,
    auth_guard: Arc<std::sync::Mutex<guard::AuthGuard>>,
    password: Arc<str>,
    server: Arc<Server>,
    command_lock: Arc<Mutex<()>>,
}

impl RconClient {
    async fn run(&mut self) -> Result<(), ConnectionError> {
        let stop = self.server.stop_token.clone();
        loop {
            // Only waiting for a request is interrupted by a stop: a request that was read is
            // still answered, so the client of `/stop` gets its feedback.
            let authed = self.authed;
            let stream = &mut self.stream;
            let read = async {
                if authed {
                    read_request(stream).await
                } else {
                    timeout(AUTH_TIMEOUT, read_request(stream))
                        .await
                        .map_err(|_| ConnectionError::AuthTimeout)?
                }
            };
            let request = select! {
                () = stop.cancelled() => return Ok(()),
                request = read => request?,
            };
            self.handle(request).await?;
        }
    }

    async fn handle(&mut self, request: Request) -> Result<(), ConnectionError> {
        match request.kind {
            packet::TYPE_AUTH => {
                // The password is compared and a wrong one counted under one lock, so connections
                // trying at the same moment cannot get past the count together.
                let attempt = {
                    let mut auth_guard = self
                        .auth_guard
                        .lock()
                        .unwrap_or_else(PoisonError::into_inner);
                    let correct = password_matches(&request.body, &self.password);
                    auth_guard.attempt(self.address.ip(), std::time::Instant::now(), correct)
                };
                self.authed = attempt == guard::Attempt::Accepted;
                if self.authed {
                    return self.send(request.id, packet::TYPE_AUTH_RESPONSE, "").await;
                }
                info!("RCON ({}): Client tried the wrong password", self.address);
                self.failures += 1;
                // the answer is held back; this connection reads nothing else meanwhile
                select! {
                    () = sleep(guard::FAILURE_DELAY) => {}
                    () = self.server.stop_token.cancelled() => {}
                }
                self.send_auth_failure().await?;
                if attempt != guard::Attempt::Refused
                    || self.failures >= guard::MAX_FAILURES_PER_CONNECTION
                {
                    return Err(ConnectionError::TooManyFailures);
                }
                Ok(())
            }
            packet::TYPE_EXEC_COMMAND => {
                if self.authed {
                    let response = self.run_command(request.body).await;
                    self.send_response(request.id, &response).await
                } else {
                    self.send_auth_failure().await
                }
            }
            kind => {
                // Java `Integer.toHexString`: the unsigned value
                let response = format!("Unknown request {:x}", kind.cast_unsigned());
                self.send_response(request.id, &response).await
            }
        }
    }

    /// Runs a command the same way the console does and returns what it printed.
    async fn run_command(&self, command: String) -> String {
        let _guard = self.command_lock.lock().await;
        let server = &self.server;

        let mut event = ServerCommandEvent::new(command.clone());
        server.plugin_manager.fire(server, &mut event).await;
        if event.cancelled {
            return String::new();
        }

        let output = Arc::new(std::sync::Mutex::new(String::new()));
        let source = CommandSender::Rcon(output.clone()).into_source(server);
        server
            .command_dispatcher
            .load()
            .handle_command(&source, &command);

        let mut output = output.lock().unwrap_or_else(PoisonError::into_inner);
        std::mem::take(&mut *output)
    }

    async fn send_auth_failure(&mut self) -> Result<(), ConnectionError> {
        self.send(packet::AUTH_FAILURE_ID, packet::TYPE_AUTH_RESPONSE, "")
            .await
    }

    async fn send_response(&mut self, id: i32, response: &str) -> Result<(), ConnectionError> {
        for fragment in packet::fragments(response) {
            self.send(id, packet::TYPE_RESPONSE_VALUE, fragment).await?;
        }
        Ok(())
    }

    async fn send(&mut self, id: i32, kind: i32, body: &str) -> Result<(), ConnectionError> {
        let frame = packet::encode(id, kind, body)?;
        match timeout(WRITE_TIMEOUT, self.stream.write_all(&frame)).await {
            Ok(result) => Ok(result?),
            Err(_) => Err(ConnectionError::WriteTimeout),
        }
    }
}

async fn read_request(stream: &mut TcpStream) -> Result<Request, ConnectionError> {
    let mut header = [0; 4];
    stream.read_exact(&mut header).await?;
    let mut payload = vec![0; packet::decode_length(header)?];
    stream.read_exact(&mut payload).await?;
    Ok(packet::decode_payload(&payload)?)
}

#[cfg(test)]
mod tests {
    use super::password_matches;

    #[test]
    fn password_comparison() {
        assert!(password_matches("hunter2", "hunter2"));
        assert!(!password_matches("hunter3", "hunter2"));
        assert!(!password_matches("hunter22", "hunter2"));
        assert!(!password_matches("", "hunter2"));
        assert!(!password_matches("", ""));
    }
}
