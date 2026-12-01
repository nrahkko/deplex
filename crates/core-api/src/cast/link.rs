//! TLS-yhteys Cast-laitteeseen (portti 8009), viestien välitys ja pyyntöjen
//! vastaukset `requestId`:n perusteella.
//!
//! Cast-laitteilla on oma itse allekirjoitettu varmenne, jota ei voi tarkistaa
//! varmenneketjua vasten. Yhteys salataan silti, ja kättelyn allekirjoitukset
//! tarkistetaan laitteen omaa avainta vasten. Laitteen varmenteen tiiviste
//! kirjataan lokiin, jotta vaihtuminen näkyy.

use std::{
    collections::HashMap,
    sync::{
        Arc, Mutex,
        atomic::{AtomicBool, AtomicI64, Ordering},
    },
    time::Duration,
};

use anyhow::{Context, Result, anyhow, bail};
use rustls::{
    DigitallySignedStruct, SignatureScheme,
    client::danger::{HandshakeSignatureValid, ServerCertVerified, ServerCertVerifier},
    crypto::{CryptoProvider, verify_tls12_signature, verify_tls13_signature},
    pki_types::{CertificateDer, ServerName, UnixTime},
};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt, ReadHalf, WriteHalf},
    net::TcpStream,
    sync::{mpsc, oneshot},
    task::JoinHandle,
};
use tokio_rustls::{TlsConnector, client::TlsStream};

use super::proto::{self, CastMessage, MAX_MESSAGE, NS_CONNECTION, NS_HEARTBEAT};

pub const SENDER_ID: &str = "sender-media-ydin";
pub const PLATFORM_ID: &str = "receiver-0";

#[derive(Debug)]
struct DeviceCert {
    provider: Arc<CryptoProvider>,
    fingerprint: Mutex<Option<String>>,
}

impl ServerCertVerifier for DeviceCert {
    fn verify_server_cert(
        &self,
        end_entity: &CertificateDer<'_>,
        _intermediates: &[CertificateDer<'_>],
        _server_name: &ServerName<'_>,
        _ocsp: &[u8],
        _now: UnixTime,
    ) -> Result<ServerCertVerified, rustls::Error> {
        let fp = Sha256::digest(end_entity.as_ref());
        let hex: String = fp.iter().take(8).map(|b| format!("{b:02x}")).collect();
        *self.fingerprint.lock().expect("lukko") = Some(hex);
        Ok(ServerCertVerified::assertion())
    }

    fn verify_tls12_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls12_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn verify_tls13_signature(
        &self,
        message: &[u8],
        cert: &CertificateDer<'_>,
        dss: &DigitallySignedStruct,
    ) -> Result<HandshakeSignatureValid, rustls::Error> {
        verify_tls13_signature(message, cert, dss, &self.provider.signature_verification_algorithms)
    }

    fn supported_verify_schemes(&self) -> Vec<SignatureScheme> {
        self.provider.signature_verification_algorithms.supported_schemes()
    }
}

/// Laitteelta tullut viesti, joka ei ollut vastaus omaan pyyntöön.
#[derive(Debug, Clone)]
pub struct Broadcast {
    pub namespace: String,
    pub source_id: String,
    pub payload: Value,
}

type Pending = Arc<Mutex<HashMap<i64, oneshot::Sender<Value>>>>;

pub struct Link {
    writer: Arc<tokio::sync::Mutex<WriteHalf<TlsStream<TcpStream>>>>,
    pending: Pending,
    next_id: AtomicI64,
    alive: Arc<AtomicBool>,
    tasks: Vec<JoinHandle<()>>,
    pub fingerprint: Option<String>,
}

impl Drop for Link {
    fn drop(&mut self) {
        self.alive.store(false, Ordering::SeqCst);
        for t in &self.tasks {
            t.abort();
        }
    }
}

async fn write_frame(w: &tokio::sync::Mutex<WriteHalf<TlsStream<TcpStream>>>, m: &CastMessage) -> Result<()> {
    let frame = proto::encode(m);
    let mut w = w.lock().await;
    tokio::time::timeout(Duration::from_secs(5), async {
        w.write_all(&frame).await?;
        w.flush().await
    })
    .await
    .context("Cast-viestin kirjoitus aikakatkaistiin")??;
    Ok(())
}

async fn read_frame(r: &mut ReadHalf<TlsStream<TcpStream>>) -> Result<CastMessage> {
    let mut len = [0u8; 4];
    r.read_exact(&mut len).await?;
    let n = u32::from_be_bytes(len) as usize;
    if n > MAX_MESSAGE {
        bail!("liian suuri Cast-viesti ({n} tavua)");
    }
    let mut buf = vec![0u8; n];
    r.read_exact(&mut buf).await?;
    proto::decode(&buf)
}

impl Link {
    /// Avaa yhteyden ja virtuaalisen yhteyden laitteen alustaan (receiver-0).
    /// Muut kuin vastausviestit välitetään kanavaan `events`.
    pub async fn connect(host: &str, port: u16, events: mpsc::UnboundedSender<Broadcast>) -> Result<Self> {
        let provider = Arc::new(rustls::crypto::ring::default_provider());
        let verifier = Arc::new(DeviceCert { provider: provider.clone(), fingerprint: Mutex::new(None) });
        let config = rustls::ClientConfig::builder_with_provider(provider)
            .with_safe_default_protocol_versions()
            .map_err(|e| anyhow!("TLS-asetukset: {e}"))?
            .dangerous()
            .with_custom_certificate_verifier(verifier.clone())
            .with_no_client_auth();
        let connector = TlsConnector::from(Arc::new(config));
        let tcp = tokio::time::timeout(Duration::from_secs(4), TcpStream::connect((host, port)))
            .await
            .context("televisio ei vastannut (aikakatkaisu)")?
            .context("televisioon ei saatu yhteyttä")?;
        tcp.set_nodelay(true).ok();
        let name = ServerName::try_from(host.to_string()).map_err(|_| anyhow!("virheellinen osoite {host}"))?;
        let tls = tokio::time::timeout(Duration::from_secs(6), connector.connect(name, tcp))
            .await
            .context("TLS-kättely aikakatkaistiin")?
            .context("TLS-kättely epäonnistui")?;
        let fingerprint = verifier.fingerprint.lock().expect("lukko").clone();
        let (mut reader, writer) = tokio::io::split(tls);
        let writer = Arc::new(tokio::sync::Mutex::new(writer));
        let pending: Pending = Arc::new(Mutex::new(HashMap::new()));
        let alive = Arc::new(AtomicBool::new(true));

        // Lukija: vastaukset odottajille, PING:iin PONG, muut tapahtumiksi.
        let read_task = {
            let pending = pending.clone();
            let writer = writer.clone();
            let alive = alive.clone();
            tokio::spawn(async move {
                loop {
                    let msg = match read_frame(&mut reader).await {
                        Ok(m) => m,
                        Err(e) => {
                            tracing::debug!(virhe = %e, "Cast-yhteys sulkeutui");
                            break;
                        }
                    };
                    let payload: Value = serde_json::from_str(&msg.payload).unwrap_or(Value::Null);
                    if msg.namespace == NS_HEARTBEAT && payload["type"] == "PING" {
                        let pong = CastMessage {
                            source_id: msg.destination_id.clone(),
                            destination_id: msg.source_id.clone(),
                            namespace: NS_HEARTBEAT.into(),
                            payload: r#"{"type":"PONG"}"#.into(),
                        };
                        let _ = write_frame(&writer, &pong).await;
                        continue;
                    }
                    if msg.namespace == NS_HEARTBEAT {
                        continue;
                    }
                    if msg.namespace == NS_CONNECTION && payload["type"] == "CLOSE" {
                        let _ = events.send(Broadcast { namespace: msg.namespace, source_id: msg.source_id, payload });
                        continue;
                    }
                    let request_id = payload.get("requestId").and_then(Value::as_i64).filter(|id| *id > 0);
                    if let Some(id) = request_id {
                        if let Some(tx) = pending.lock().expect("lukko").remove(&id) {
                            // Vastaus omaan pyyntöön; tilaviestit menevät myös tapahtumiksi.
                            let _ = events.send(Broadcast {
                                namespace: msg.namespace.clone(),
                                source_id: msg.source_id.clone(),
                                payload: payload.clone(),
                            });
                            let _ = tx.send(payload);
                            continue;
                        }
                    }
                    let _ = events.send(Broadcast { namespace: msg.namespace, source_id: msg.source_id, payload });
                }
                alive.store(false, Ordering::SeqCst);
            })
        };

        // Sydämenlyönti: laite sulkee yhteyden, jos PING-viestejä ei tule.
        let beat_task = {
            let writer = writer.clone();
            let alive = alive.clone();
            tokio::spawn(async move {
                loop {
                    tokio::time::sleep(Duration::from_secs(5)).await;
                    let ping = CastMessage {
                        source_id: SENDER_ID.into(),
                        destination_id: PLATFORM_ID.into(),
                        namespace: NS_HEARTBEAT.into(),
                        payload: r#"{"type":"PING"}"#.into(),
                    };
                    if write_frame(&writer, &ping).await.is_err() {
                        alive.store(false, Ordering::SeqCst);
                        break;
                    }
                }
            })
        };

        let link = Self {
            writer,
            pending,
            next_id: AtomicI64::new(1),
            alive,
            tasks: vec![read_task, beat_task],
            fingerprint,
        };
        link.connect_to(PLATFORM_ID).await?;
        Ok(link)
    }

    pub fn is_alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// Virtuaalinen yhteys alustaan tai sovellukseen (transportId).
    pub async fn connect_to(&self, destination: &str) -> Result<()> {
        self.send(destination, NS_CONNECTION, json!({ "type": "CONNECT", "origin": {} })).await
    }

    /// Viesti ilman vastauksen odotusta.
    pub async fn send(&self, destination: &str, namespace: &str, payload: Value) -> Result<()> {
        if !self.is_alive() {
            bail!("yhteys televisioon on katkennut");
        }
        let m = CastMessage {
            source_id: SENDER_ID.into(),
            destination_id: destination.into(),
            namespace: namespace.into(),
            payload: payload.to_string(),
        };
        write_frame(&self.writer, &m).await
    }

    /// Viesti pyyntötunnisteella, vastausta odottamatta (vastaus tulee tapahtumana).
    pub async fn send_request(&self, destination: &str, namespace: &str, mut payload: Value) -> Result<i64> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        payload["requestId"] = json!(id);
        self.send(destination, namespace, payload).await?;
        Ok(id)
    }

    /// Pyyntö, jonka vastaus tunnistetaan `requestId`:stä.
    pub async fn request(&self, destination: &str, namespace: &str, mut payload: Value, wait: Duration) -> Result<Value> {
        let id = self.next_id.fetch_add(1, Ordering::SeqCst);
        payload["requestId"] = json!(id);
        let (tx, rx) = oneshot::channel();
        self.pending.lock().expect("lukko").insert(id, tx);
        if let Err(e) = self.send(destination, namespace, payload).await {
            self.pending.lock().expect("lukko").remove(&id);
            return Err(e);
        }
        match tokio::time::timeout(wait, rx).await {
            Ok(Ok(v)) => Ok(v),
            Ok(Err(_)) => bail!("yhteys televisioon katkesi"),
            Err(_) => {
                self.pending.lock().expect("lukko").remove(&id);
                bail!("televisio ei vastannut ajoissa")
            }
        }
    }
}
