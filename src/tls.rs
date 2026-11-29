use anyhow::{Context, Result};
use reqwest::{Certificate, Client, ClientBuilder, Identity};
use rustls::{server::WebPkiClientVerifier, RootCertStore, ServerConfig};
use rustls_pemfile::{certs, private_key};
use std::{fs, io::BufReader, path::PathBuf, sync::Arc};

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
    let mut ca_reader = BufReader::new(identity.ca.as_slice());
    let ca_certs = certs(&mut ca_reader)
        .collect::<Result<Vec<_>, _>>()
        .context("parse CA certificates")?;
    let mut roots = RootCertStore::empty();
    for cert in ca_certs {
        roots.add(cert).context("add CA certificate")?;
    }
    let verifier = WebPkiClientVerifier::builder(Arc::new(roots))
        .build()
        .context("build client certificate verifier")?;
    let mut cert_reader = BufReader::new(identity.cert.as_slice());
    let certs = certs(&mut cert_reader)
        .collect::<Result<Vec<_>, _>>()
        .context("parse server certificates")?;
    let mut key_reader = BufReader::new(identity.key.as_slice());
    let key = private_key(&mut key_reader)
        .context("parse server private key")?
        .ok_or_else(|| anyhow::anyhow!("server private key missing"))?;
    let config = ServerConfig::builder()
        .with_client_cert_verifier(verifier)
        .with_single_cert(certs, key)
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
