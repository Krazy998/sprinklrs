//! Pure-Rust HTTPS / TLS server and self-signed / custom PEM certificate management.
//!
//! Uses `rcgen` (ECDSA P-256 self-signed certs), `rustls` + `tokio-rustls` (unified `aws-lc-rs`
//! crypto provider with post-quantum TLS key exchange support), and `hyper` HTTP/1.1 with
//! WebSocket upgrades (`wss://`).

use std::future::Future;
use std::net::IpAddr;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use anyhow::Context;
use axum::Router;
use hyper::server::conn::http1;
use hyper_util::rt::TokioIo;
use hyper_util::service::TowerToHyperService;
use rcgen::{CertificateParams, DnType, KeyPair, SanType};
use rustls::pki_types::pem::PemObject;
use rustls::pki_types::{CertificateDer, PrivateKeyDer};
use sprinklrs_core::model::{TlsMode, TlsSettings};
use tokio::net::TcpListener;
use tokio_rustls::TlsAcceptor;
use tracing::{debug, info, warn};

const SELF_SIGNED_CERT_FILE: &str = "selfsigned.crt";
const SELF_SIGNED_KEY_FILE: &str = "selfsigned.key";

/// Returns the unified `aws-lc-rs` crypto provider for `rustls` builders.
pub fn crypto_provider() -> Arc<rustls::crypto::CryptoProvider> {
    Arc::new(rustls::crypto::aws_lc_rs::default_provider())
}

/// Installs the unified `aws-lc-rs` crypto provider for `rustls` (shared by HTTPS, `reqwest`, and MQTTS).
pub fn install_crypto_provider() {
    let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();
}

pub fn tls_dir(data_dir: &Path) -> PathBuf {
    data_dir.join("tls")
}

/// Reads the host's short hostname (for self-signed SAN generation).
pub fn detect_hostname() -> String {
    std::fs::read_to_string("/etc/hostname")
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| "sprinklrs".to_string())
}

/// Generates a new ECDSA P-256 self-signed certificate and private key in PEM format.
pub fn generate_self_signed_pem(hostname: &str) -> anyhow::Result<(String, String)> {
    let mut params = CertificateParams::default();
    params
        .distinguished_name
        .push(DnType::CommonName, format!("sprinklrs ({hostname})"));
    params
        .distinguished_name
        .push(DnType::OrganizationName, "sprinklrs");

    let mut sans: Vec<SanType> = vec![
        SanType::DnsName("localhost".try_into()?),
        SanType::DnsName("sprinklrs.local".try_into()?),
        SanType::IpAddress(IpAddr::from([127, 0, 0, 1])),
        SanType::IpAddress(IpAddr::from([0, 0, 0, 0, 0, 0, 0, 1])),
    ];

    let clean_host = hostname.trim();
    if !clean_host.is_empty() && clean_host != "localhost" {
        if let Ok(dns) = clean_host.try_into() {
            sans.push(SanType::DnsName(dns));
        }
        let local_name = if clean_host.ends_with(".local") {
            clean_host.to_string()
        } else {
            format!("{clean_host}.local")
        };
        if local_name != "sprinklrs.local" {
            if let Ok(dns) = local_name.try_into() {
                sans.push(SanType::DnsName(dns));
            }
        }
    }
    params.subject_alt_names = sans;

    let key_pair = KeyPair::generate().context("failed to generate ECDSA key pair")?;
    let cert = params
        .self_signed(&key_pair)
        .context("failed to self-sign TLS certificate")?;
    Ok((cert.pem(), key_pair.serialize_pem()))
}

/// Ensures a persistent self-signed cert/key pair exists under `{data_dir}/tls/` and returns `(cert_pem, key_pem)`.
pub fn ensure_self_signed_cert(
    data_dir: &Path,
    hostname: &str,
) -> anyhow::Result<(String, String)> {
    let dir = tls_dir(data_dir);
    let cert_path = dir.join(SELF_SIGNED_CERT_FILE);
    let key_path = dir.join(SELF_SIGNED_KEY_FILE);

    if cert_path.exists() && key_path.exists() {
        let cert_pem = std::fs::read_to_string(&cert_path)
            .with_context(|| format!("failed to read {}", cert_path.display()))?;
        let key_pem = std::fs::read_to_string(&key_path)
            .with_context(|| format!("failed to read {}", key_path.display()))?;
        if validate_pem_pair(&cert_pem, &key_pem).is_ok() {
            return Ok((cert_pem, key_pem));
        }
        warn!("existing self-signed certificate failed validation; regenerating");
    }

    std::fs::create_dir_all(&dir)
        .with_context(|| format!("failed to create TLS directory {}", dir.display()))?;
    let (cert_pem, key_pem) = generate_self_signed_pem(hostname)?;

    std::fs::write(&cert_path, &cert_pem)
        .with_context(|| format!("failed to write {}", cert_path.display()))?;
    std::fs::write(&key_path, &key_pem)
        .with_context(|| format!("failed to write {}", key_path.display()))?;

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let _ = std::fs::set_permissions(&key_path, std::fs::Permissions::from_mode(0o600));
    }

    info!(
        cert = %cert_path.display(),
        hostname,
        "generated persistent self-signed HTTPS certificate"
    );
    Ok((cert_pem, key_pem))
}

/// Validates a PEM-encoded certificate chain and private key and constructs a `rustls::ServerConfig`.
pub fn validate_pem_pair(
    cert_pem: &str,
    key_pem: &str,
) -> Result<Arc<rustls::ServerConfig>, String> {
    let cert_trimmed = cert_pem.trim();
    let key_trimmed = key_pem.trim();
    if cert_trimmed.is_empty() {
        return Err("certificate PEM is empty".to_string());
    }
    if key_trimmed.is_empty() {
        return Err("private key PEM is empty".to_string());
    }

    let certs: Vec<CertificateDer<'static>> =
        CertificateDer::pem_slice_iter(cert_trimmed.as_bytes())
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| format!("invalid certificate PEM: {e}"))?;
    if certs.is_empty() {
        return Err("no PEM certificate blocks found".to_string());
    }

    let key = PrivateKeyDer::from_pem_slice(key_trimmed.as_bytes())
        .map_err(|e| format!("invalid private key PEM: {e}"))?;

    let mut cfg = rustls::ServerConfig::builder_with_provider(crypto_provider())
        .with_safe_default_protocol_versions()
        .map_err(|e| format!("failed to configure TLS protocol versions: {e}"))?
        .with_no_client_auth()
        .with_single_cert(certs, key)
        .map_err(|e| format!("certificate and private key mismatch or invalid: {e}"))?;

    // Advertise HTTP/1.1 so both REST and standard RFC 6455 `wss://` WebSocket upgrades work everywhere.
    cfg.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(Arc::new(cfg))
}

/// Resolves the active PEM certificate (for browser download / inspection) according to `TlsSettings`.
pub fn active_cert_pem(settings: &TlsSettings, data_dir: &Path) -> anyhow::Result<String> {
    match settings.mode {
        TlsMode::Custom => {
            if let Some(cert) = settings
                .custom_cert_pem
                .as_deref()
                .map(str::trim)
                .filter(|s| !s.is_empty())
            {
                return Ok(cert.to_string());
            }
            let (cert, _) = ensure_self_signed_cert(data_dir, &detect_hostname())?;
            Ok(cert)
        }
        TlsMode::SelfSigned => {
            let (cert, _) = ensure_self_signed_cert(data_dir, &detect_hostname())?;
            Ok(cert)
        }
    }
}

/// Builds a `TlsAcceptor` from `TlsSettings`, falling back to self-signed if custom cert is somehow missing.
pub fn build_tls_acceptor(settings: &TlsSettings, data_dir: &Path) -> anyhow::Result<TlsAcceptor> {
    let (cert_pem, key_pem) = match settings.mode {
        TlsMode::SelfSigned => ensure_self_signed_cert(data_dir, &detect_hostname())?,
        TlsMode::Custom => {
            let cert = settings.custom_cert_pem.as_deref().unwrap_or_default();
            let key = settings.custom_key_pem.as_deref().unwrap_or_default();
            match validate_pem_pair(cert, key) {
                Ok(cfg) => return Ok(TlsAcceptor::from(cfg)),
                Err(err) => {
                    warn!(%err, "custom TLS certificate invalid at startup; falling back to self-signed");
                    ensure_self_signed_cert(data_dir, &detect_hostname())?
                }
            }
        }
    };

    let cfg = validate_pem_pair(&cert_pem, &key_pem).map_err(|e| anyhow::anyhow!(e))?;
    Ok(TlsAcceptor::from(cfg))
}

/// Serves an Axum `Router` over HTTPS (TLS + HTTP/1.1 + `wss://` WebSocket upgrades) with graceful shutdown.
pub async fn serve_https(
    listener: TcpListener,
    app: Router,
    acceptor: TlsAcceptor,
    shutdown: impl Future<Output = ()>,
) -> anyhow::Result<()> {
    tokio::pin!(shutdown);

    loop {
        tokio::select! {
            _ = &mut shutdown => {
                break;
            }
            accepted = listener.accept() => {
                let (tcp_stream, peer) = match accepted {
                    Ok(pair) => pair,
                    Err(err) => {
                        warn!(%err, "HTTPS TCP accept error");
                        continue;
                    }
                };
                let acceptor = acceptor.clone();
                let service = TowerToHyperService::new(app.clone());

                tokio::spawn(async move {
                    let tls_stream = match acceptor.accept(tcp_stream).await {
                        Ok(s) => s,
                        Err(err) => {
                            debug!(%peer, %err, "TLS handshake failed");
                            return;
                        }
                    };
                    let io = TokioIo::new(tls_stream);
                    if let Err(err) = http1::Builder::new()
                        .serve_connection(io, service)
                        .with_upgrades()
                        .await
                    {
                        debug!(%peer, %err, "HTTPS connection closed");
                    }
                });
            }
        }
    }

    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_and_validates_self_signed_certificate() {
        install_crypto_provider();
        let (cert, key) = generate_self_signed_pem("sprinklrs-pi").expect("generate cert");
        assert!(cert.contains("BEGIN CERTIFICATE"));
        assert!(key.contains("BEGIN PRIVATE KEY"));
        validate_pem_pair(&cert, &key).expect("generated PEM pair must validate");
    }

    #[test]
    fn rejects_invalid_or_mismatched_pem_pair() {
        install_crypto_provider();
        assert!(validate_pem_pair("", "").is_err());
        assert!(validate_pem_pair("not a pem", "not a key").is_err());

        let (cert_a, _) = generate_self_signed_pem("host-a").unwrap();
        let (_, key_b) = generate_self_signed_pem("host-b").unwrap();
        assert!(validate_pem_pair(&cert_a, &key_b).is_err());
    }

    #[test]
    fn persists_and_reloads_self_signed_cert_on_disk() {
        install_crypto_provider();
        let tmp = std::env::temp_dir().join(format!("sprinklrs-tls-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&tmp);
        let (c1, k1) = ensure_self_signed_cert(&tmp, "pi4").expect("first generation");
        let (c2, k2) = ensure_self_signed_cert(&tmp, "pi4").expect("reload existing");
        assert_eq!(c1, c2);
        assert_eq!(k1, k2);
        let _ = std::fs::remove_dir_all(&tmp);
    }
}
