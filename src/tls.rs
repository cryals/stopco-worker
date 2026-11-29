use anyhow::{Context, Result};
use reqwest::{Certificate, Client, ClientBuilder, Identity};
use rustls::{
    pki_types::{pem::PemObject, CertificateDer, PrivateKeyDer},
    server::WebPkiClientVerifier,
    RootCertStore, ServerConfig,
};
use std::{fs, path::PathBuf, sync::Arc};

#[derive(Clone)]
pub struct AgentIdentity {
    pub cert: Vec<u8>,
    pub key: Vec<u8>,
    pub ca: Vec<u8>,
}

#[derive(Clone)]
pub struct ServerIdentity {
    pub cert: Vec<u8>,
    pub key: Vec<u8>,
    pub ca: Vec<u8>,
}

pub fn load_agent_identity() -> Result<AgentIdentity> {
    Ok(AgentIdentity {
        cert: read_credential("client-cert.pem")?,
        key: read_credential("client-key.pem")?,
        ca: read_credential("ca.pem")?,
    })
}

pub fn load_server_identity() -> Result<ServerIdentity> {
    Ok(ServerIdentity {
        cert: read_credential("server-cert.pem")?,
        key: read_credential("server-key.pem")?,
        ca: read_credential("ca.pem")?,
    })
}

pub fn build_agent_client(builder: ClientBuilder, identity: AgentIdentity) -> Result<Client> {
    let mut pem = identity.cert.clone();
    pem.extend_from_slice(&identity.key);
    builder
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .identity(Identity::from_pem(&pem)?)
        .add_root_certificate(Certificate::from_pem(&identity.ca)?)
        .build()
        .context("build mTLS client")
}

pub fn build_server_config(identity: ServerIdentity) -> Result<Arc<ServerConfig>> {
    let ca_cert = CertificateDer::from_pem_slice(&identity.ca).context("parse CA certificate")?;
    let mut roots = RootCertStore::empty();
    roots.add(ca_cert).context("add CA certificate")?;
    let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
        .build()
        .context("build client certificate verifier")?;
    let cert =
        CertificateDer::from_pem_slice(&identity.cert).context("parse server certificate")?;
    let key = PrivateKeyDer::from_pem_slice(&identity.key).context("parse server private key")?;
    let config = ServerConfig::builder()
        .with_client_cert_verifier(verifier)
        .with_single_cert(vec![cert], key)
        .context("build mTLS server config")?;
    Ok(Arc::new(config))
}

fn read_credential(name: &str) -> Result<Vec<u8>> {
    let env_name = format!(
        "STOPCO_{}",
        name.to_ascii_uppercase().replace(['-', '.'], "_")
    );
    if let Ok(value) = std::env::var(&env_name) {
        return Ok(value.into_bytes());
    }
    let dir = std::env::var("CREDENTIALS_DIRECTORY").context("CREDENTIALS_DIRECTORY is not set")?;
    let path = PathBuf::from(dir).join(name);
    fs::read(&path).with_context(|| format!("read credential {}", path.display()))
}
