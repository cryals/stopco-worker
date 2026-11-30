use crate::config::{
    Config, NodeDefinition, NodeServices, ServiceKind, ServiceSpec, TunnelDefinition,
};
use anyhow::{bail, Context, Result};
use fs2::FileExt;
use serde::Serialize;
use sha2::{Digest, Sha256};
#[cfg(unix)]
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
use std::{
    collections::{HashMap, HashSet},
    fs::{self, File, OpenOptions},
    io::{ErrorKind, Write},
    path::{Path, PathBuf},
    process::Command,
};

#[derive(Debug, Clone)]
pub struct AddNodeRequest {
    pub pki_dir: PathBuf,
    pub configs_dir: PathBuf,
    pub key: String,
    pub name: String,
    pub public_ip: String,
    pub wg_ip: String,
    pub priority: u8,
    pub flag: String,
    pub front_proxy_label: String,
    pub tunnels: Vec<TunnelDefinition>,
    pub telegram_token_file: Option<PathBuf>,
    pub output_dir: PathBuf,
}

#[derive(Debug, Serialize)]
struct NodeEnrollment {
    node: NodeDefinition,
}

#[derive(Debug)]
pub struct EnrollmentResult {
    pub config_path: PathBuf,
    pub bundle_dir: PathBuf,
    pub fingerprint: String,
}

pub fn add_node(request: &AddNodeRequest) -> Result<EnrollmentResult> {
    validate_request(request)?;

    let _config_lock = lock_directory(&request.configs_dir)?;
    let _pki_lock = lock_directory(&request.pki_dir)?;
    if request.output_dir.exists() {
        bail!(
            "output directory already exists: {}",
            request.output_dir.display()
        );
    }
    let configs = load_configs(&request.configs_dir, true)?;
    let reference = configs
        .first()
        .map(|(_, config)| config.clone())
        .context("no node configs found")?;
    ensure_identical_nodes(&configs)?;

    if reference.nodes.iter().any(|node| node.key == request.key) {
        bail!("node key already exists: {}", request.key);
    }
    if reference
        .nodes
        .iter()
        .any(|node| node.wg_ip == request.wg_ip)
    {
        bail!("WireGuard IP already exists: {}", request.wg_ip);
    }
    if reference
        .nodes
        .iter()
        .any(|node| node.ip == request.public_ip)
    {
        bail!("public IP already exists: {}", request.public_ip);
    }
    if reference
        .nodes
        .iter()
        .any(|node| node.priority == request.priority)
    {
        bail!("node priority already exists: {}", request.priority);
    }
    let new_config_path = request.configs_dir.join(format!("{}.toml", request.key));
    if new_config_path.exists() {
        bail!("node config already exists: {}", new_config_path.display());
    }

    let issued = issue_certificates(&request.pki_dir, &request.key, &request.wg_ip)?;
    let mut bundle_created = false;
    let result = (|| {
        if reference.nodes.iter().any(|node| {
            node.client_cert_sha256
                .eq_ignore_ascii_case(&issued.fingerprint)
        }) {
            bail!("client certificate fingerprint already exists");
        }

        let node = NodeDefinition {
            name: request.name.trim().to_string(),
            key: request.key.clone(),
            ip: request.public_ip.clone(),
            wg_ip: request.wg_ip.clone(),
            client_cert_sha256: issued.fingerprint.clone(),
            priority: request.priority,
            flag: request.flag.clone(),
            front_proxy_label: request.front_proxy_label.clone(),
            tunnels: request.tunnels.clone(),
            services: NodeServices {
                remnanode: ServiceSpec {
                    kind: ServiceKind::Process,
                    target: "rw-core".to_string(),
                },
                front_proxy: ServiceSpec {
                    kind: ServiceKind::Tcp,
                    target: "127.0.0.1:443".to_string(),
                },
            },
        };

        let mut updated = Vec::with_capacity(configs.len() + 1);
        for (path, mut config) in configs {
            config.nodes.push(node.clone());
            config.validate()?;
            updated.push((path, config));
        }

        let mut new_config = reference.clone();
        new_config.mode = crate::config::Mode::Worker;
        new_config.node_name = node.key.clone();
        new_config.node_ip = node.ip.clone();
        new_config.coordinator_url = format!("https://{}:8787", node.wg_ip);
        new_config.listen_addr = format!("{}:8787", node.wg_ip);
        new_config.nodes.push(node.clone());
        new_config.validate()?;
        create_bundle(request, &node, &issued, &new_config)?;
        bundle_created = true;
        updated.push((new_config_path.clone(), new_config));
        write_configs_transaction(&updated)?;

        Ok(EnrollmentResult {
            config_path: new_config_path,
            bundle_dir: request.output_dir.clone(),
            fingerprint: issued.fingerprint.clone(),
        })
    })();

    if result.is_err() {
        if bundle_created {
            let _ = fs::remove_dir_all(&request.output_dir);
        }
        let _ = fs::remove_dir_all(&issued.dir);
    }
    result
}

pub fn sync_nodes(source: &Path, configs_dir: &Path) -> Result<Vec<PathBuf>> {
    let _config_lock = lock_directory(configs_dir)?;
    let source_config = Config::load(source)?;
    let configs = load_configs(configs_dir, false)?;
    if !configs.iter().any(|(path, _)| path == source) {
        bail!("source config must be inside configs directory");
    }
    let source_keys = source_config
        .nodes
        .iter()
        .map(|node| node.key.clone())
        .collect::<HashSet<_>>();
    let config_keys = configs
        .iter()
        .map(|(_, config)| config.node_name.clone())
        .collect::<HashSet<_>>();
    if source_keys != config_keys {
        bail!("node sync cannot add or remove nodes; use node add or restore a backup");
    }
    let reference_nodes = configs
        .iter()
        .find(|(path, _)| path != source)
        .map(|(_, config)| &config.nodes)
        .context("sync requires at least one other node config")?;
    for (path, config) in configs.iter().filter(|(path, _)| path != source) {
        if !same_nodes(reference_nodes, &config.nodes) {
            bail!("non-source node definitions differ in {}", path.display());
        }
    }

    let mut updated = Vec::with_capacity(configs.len());
    for (path, mut config) in configs {
        config.nodes = source_config.nodes.clone();
        config.validate()?;
        updated.push((path, config));
    }
    write_configs_transaction(&updated)?;
    Ok(updated.into_iter().map(|(path, _)| path).collect())
}

fn validate_request(request: &AddNodeRequest) -> Result<()> {
    if request.key.len() < 2
        || request.key.len() > 32
        || !request
            .key
            .bytes()
            .all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        || request.key.starts_with('-')
    {
        bail!("node key must be 2-32 ASCII letters, digits, '-' or '_'");
    }
    if request.name.trim().is_empty() || request.name.trim().len() > 64 {
        bail!("node name must be 1-64 characters");
    }
    request
        .public_ip
        .parse::<std::net::Ipv4Addr>()
        .with_context(|| "public IP must be IPv4")?;
    request
        .wg_ip
        .parse::<std::net::Ipv4Addr>()
        .with_context(|| "WireGuard IP must be IPv4")?;
    if request.flag.trim().is_empty() || request.flag.len() > 16 {
        bail!("flag must be 1-16 characters");
    }
    if request.front_proxy_label.trim().is_empty() || request.front_proxy_label.trim().len() > 32 {
        bail!("front proxy label must be 1-32 characters");
    }
    let mut labels = HashSet::new();
    for tunnel in &request.tunnels {
        if tunnel.label.trim().is_empty()
            || tunnel.label.trim().len() > 32
            || tunnel.proxy_contains.trim().is_empty()
            || tunnel.proxy_contains.trim().len() > 128
            || !labels.insert(tunnel.label.trim().to_string())
        {
            bail!("invalid or duplicate tunnel definition");
        }
    }
    ensure_real_directory(&request.pki_dir)?;
    ensure_real_directory(&request.configs_dir)?;
    Ok(())
}

fn ensure_real_directory(path: &Path) -> Result<()> {
    let metadata = fs::symlink_metadata(path)
        .with_context(|| format!("inspect directory {}", path.display()))?;
    if !metadata.file_type().is_dir() {
        bail!("expected a real directory: {}", path.display());
    }
    Ok(())
}

fn lock_directory(dir: &Path) -> Result<File> {
    let path = dir.join(".enroll.lock");
    let mut create_options = OpenOptions::new();
    create_options.read(true).write(true).create_new(true);
    #[cfg(unix)]
    create_options.mode(0o600);
    let file = match create_options.open(&path) {
        Ok(file) => file,
        Err(error) if error.kind() == ErrorKind::AlreadyExists => {
            let metadata = fs::symlink_metadata(&path)
                .with_context(|| format!("inspect enrollment lock {}", path.display()))?;
            if !metadata.file_type().is_file() {
                bail!("enrollment lock is not a regular file: {}", path.display());
            }
            OpenOptions::new()
                .read(true)
                .write(true)
                .open(&path)
                .with_context(|| format!("open enrollment lock {}", path.display()))?
        }
        Err(error) => {
            return Err(error).with_context(|| format!("create enrollment lock {}", path.display()))
        }
    };
    #[cfg(unix)]
    set_mode(&path, 0o600)?;
    file.lock_exclusive()
        .with_context(|| format!("lock enrollment directory {}", dir.display()))?;
    Ok(file)
}

fn create_private_dir(path: &Path) -> Result<()> {
    #[cfg(unix)]
    {
        fs::DirBuilder::new()
            .mode(0o700)
            .create(path)
            .with_context(|| format!("create private directory {}", path.display()))
    }
    #[cfg(not(unix))]
    {
        fs::create_dir(path).with_context(|| format!("create private directory {}", path.display()))
    }
}

fn load_configs(dir: &Path, require_identical_nodes: bool) -> Result<Vec<(PathBuf, Config)>> {
    let mut paths = fs::read_dir(dir)
        .with_context(|| format!("read configs directory {}", dir.display()))?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext == "toml"))
        .collect::<Vec<_>>();
    paths.sort();
    if paths.is_empty() {
        bail!("no TOML configs found in {}", dir.display());
    }
    let configs = paths
        .into_iter()
        .map(|path| {
            let config = Config::load(&path)?;
            Ok((path, config))
        })
        .collect::<Result<Vec<_>>>()?;
    let expected = configs
        .first()
        .context("no configs")?
        .1
        .nodes
        .iter()
        .map(|node| node.key.clone())
        .collect::<HashSet<_>>();
    let mut local_nodes = HashSet::new();
    for (path, config) in &configs {
        let file_key = path
            .file_stem()
            .and_then(|stem| stem.to_str())
            .unwrap_or_default();
        if file_key != config.node_name {
            bail!(
                "config filename/local node mismatch: {} has node_name {}",
                path.display(),
                config.node_name
            );
        }
        if !local_nodes.insert(config.node_name.clone()) {
            bail!("duplicate local node config for {}", config.node_name);
        }
        if require_identical_nodes
            && !same_nodes(&configs.first().expect("checked").1.nodes, &config.nodes)
        {
            bail!("node definitions differ in {}", path.display());
        }
    }
    if local_nodes != expected {
        bail!("incomplete per-node config set; expected {expected:?}, found {local_nodes:?}");
    }
    Ok(configs)
}

fn ensure_identical_nodes(configs: &[(PathBuf, Config)]) -> Result<()> {
    let Some((_, reference)) = configs.first() else {
        bail!("no configs");
    };
    for (path, config) in configs.iter().skip(1) {
        if !same_nodes(&reference.nodes, &config.nodes) {
            bail!("node definitions differ in {}", path.display());
        }
    }
    Ok(())
}

fn same_nodes(left: &[NodeDefinition], right: &[NodeDefinition]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    let right_by_key = right
        .iter()
        .map(|node| (node.key.as_str(), node))
        .collect::<HashMap<_, _>>();
    left.iter().all(|node| {
        right_by_key
            .get(node.key.as_str())
            .is_some_and(|other| *other == node)
    })
}

#[derive(Debug)]
struct IssuedCertificates {
    dir: PathBuf,
    fingerprint: String,
}

fn issue_certificates(pki_dir: &Path, key: &str, wg_ip: &str) -> Result<IssuedCertificates> {
    let ca_cert = pki_dir.join("ca.pem");
    let ca_key = pki_dir.join("ca.key");
    if !ca_cert.is_file() || !ca_key.is_file() {
        bail!("existing PKI must contain ca.pem and ca.key");
    }
    validate_private_key(&ca_key)?;
    let clients = pki_dir.join("clients");
    if clients.exists() {
        ensure_real_directory(&clients)?;
    }
    fs::create_dir_all(&clients).with_context(|| "create PKI clients directory")?;
    #[cfg(unix)]
    set_mode(&clients, 0o700)?;
    let dir = clients.join(key);
    create_private_dir(&dir)
        .with_context(|| format!("node PKI directory already exists: {}", dir.display()))?;

    let result = (|| {
        let dns = format!("{key}.stopco-worker.internal");
        let client_ext = dir.join("client.ext");
        let server_ext = dir.join("server.ext");
        fs::write(
            &client_ext,
            format!(
                "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature\nextendedKeyUsage=clientAuth\nsubjectAltName=DNS:{dns}\n"
            ),
        )?;
        fs::write(
            &server_ext,
            format!(
                "basicConstraints=critical,CA:FALSE\nkeyUsage=critical,digitalSignature,keyEncipherment\nextendedKeyUsage=serverAuth\nsubjectAltName=IP:{wg_ip},DNS:{dns}\n"
            ),
        )?;

        for kind in ["client", "server"] {
            let key_path = dir.join(format!("{kind}-key.pem"));
            let mut key_options = OpenOptions::new();
            key_options.write(true).create_new(true);
            #[cfg(unix)]
            key_options.mode(0o600);
            let _key_file = key_options
                .open(&key_path)
                .with_context(|| format!("create private key {}", key_path.display()))?;
            run_openssl(
                &dir,
                &[
                    "genpkey".to_string(),
                    "-algorithm".to_string(),
                    "EC".to_string(),
                    "-pkeyopt".to_string(),
                    "ec_paramgen_curve:P-256".to_string(),
                    "-out".to_string(),
                    format!("{kind}-key.pem"),
                ],
            )?;
            run_openssl(
                &dir,
                &[
                    "req".to_string(),
                    "-new".to_string(),
                    "-key".to_string(),
                    format!("{kind}-key.pem"),
                    "-out".to_string(),
                    format!("{kind}.csr"),
                    "-subj".to_string(),
                    format!("/CN={dns}"),
                ],
            )?;
            run_openssl(
                &dir,
                &[
                    "x509".to_string(),
                    "-req".to_string(),
                    "-in".to_string(),
                    format!("{kind}.csr"),
                    "-CA".to_string(),
                    ca_cert.to_string_lossy().into_owned(),
                    "-CAkey".to_string(),
                    ca_key.to_string_lossy().into_owned(),
                    "-CAcreateserial".to_string(),
                    "-out".to_string(),
                    format!("{kind}-cert.pem"),
                    "-days".to_string(),
                    "825".to_string(),
                    "-extfile".to_string(),
                    format!("{kind}.ext"),
                ],
            )?;
        }

        let output = Command::new("openssl")
            .current_dir(&dir)
            .args(["x509", "-in", "client-cert.pem", "-outform", "DER"])
            .output()
            .context("read client certificate DER")?;
        if !output.status.success() {
            bail!("OpenSSL failed to export client certificate");
        }
        let fingerprint = hex::encode(Sha256::digest(&output.stdout));
        for file in ["client.csr", "client.ext", "server.csr", "server.ext"] {
            let _ = fs::remove_file(dir.join(file));
        }
        for file in ["client-key.pem", "server-key.pem"] {
            set_mode(&dir.join(file), private_mode())?;
        }
        for file in ["client-cert.pem", "server-cert.pem"] {
            set_mode(&dir.join(file), public_mode())?;
        }
        Ok(IssuedCertificates {
            dir: dir.clone(),
            fingerprint,
        })
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&dir);
    }
    result
}

fn run_openssl(dir: &Path, args: &[String]) -> Result<()> {
    let output = Command::new("openssl")
        .current_dir(dir)
        .args(args)
        .output()
        .context("run OpenSSL")?;
    if !output.status.success() {
        bail!(
            "OpenSSL failed: {}",
            String::from_utf8_lossy(&output.stderr).trim()
        );
    }
    Ok(())
}

fn create_bundle(
    request: &AddNodeRequest,
    node: &NodeDefinition,
    issued: &IssuedCertificates,
    config: &Config,
) -> Result<()> {
    create_private_dir(&request.output_dir)
        .with_context(|| format!("create join bundle {}", request.output_dir.display()))?;
    let credentials = request.output_dir.join("credentials");

    let result = (|| {
        create_private_dir(&credentials)?;
        write_atomic(
            &request.output_dir.join("config.toml"),
            toml::to_string_pretty(config)?.as_bytes(),
            private_mode(),
        )?;
        for file in [
            "ca.pem",
            "client-cert.pem",
            "client-key.pem",
            "server-cert.pem",
            "server-key.pem",
        ] {
            let source = if file == "ca.pem" {
                request.pki_dir.join(file)
            } else {
                issued.dir.join(file)
            };
            let bytes = fs::read(&source)
                .with_context(|| format!("read credential source {}", source.display()))?;
            let mode = if file.ends_with("-key.pem") {
                private_mode()
            } else {
                public_mode()
            };
            write_atomic(&credentials.join(file), &bytes, mode)?;
        }
        if let Some(token_path) = &request.telegram_token_file {
            let token = fs::read(token_path)
                .with_context(|| format!("read Telegram token file {}", token_path.display()))?;
            if token.iter().all(u8::is_ascii_whitespace) {
                bail!("Telegram token file is empty");
            }
            write_atomic(&credentials.join("telegram-token"), &token, private_mode())?;
        }
        let metadata = serde_json::to_vec_pretty(&NodeEnrollment { node: node.clone() })?;
        write_atomic(
            &request.output_dir.join("node.json"),
            &metadata,
            public_mode(),
        )?;
        let guide = join_guide(node);
        write_atomic(
            &request.output_dir.join("README.md"),
            guide.as_bytes(),
            public_mode(),
        )?;
        Ok(())
    })();

    if result.is_err() {
        let _ = fs::remove_dir_all(&request.output_dir);
    }
    result
}

fn join_guide(node: &NodeDefinition) -> String {
    format!(
        "# Join {wg} to Stopco Worker\n\n\
         1. Configure WireGuard address `{wg}` on the new host and add peers to every existing node.\n\
         2. Copy this bundle to the new host. `config.toml` already uses the local WireGuard address.\n\
         3. Ensure `credentials/telegram-token` exists; it is optional during offline enrollment but required by the worker installer.\n\
         4. Install the signed binary with `deploy/install.sh worker stopco-worker config.toml credentials stopco-worker.sig`.\n\
         5. Copy the updated per-node configs from the operator config directory to every existing node.\n\
         6. Restart all workers, then verify mTLS `/health` from every node.\n\n\
         Certificate fingerprint: `{fp}`.\n\
         Do not copy the CA private key or commit this bundle.\n",
        wg = node.wg_ip,
        fp = node.client_cert_sha256,
    )
}

fn write_configs_transaction(configs: &[(PathBuf, Config)]) -> Result<()> {
    let mut staged = Vec::with_capacity(configs.len());
    let staging_result = (|| {
        for (path, config) in configs {
            config.validate()?;
            let bytes = toml::to_string_pretty(config)
                .context("serialize node config")?
                .into_bytes();
            let temp = stage_file(path, &bytes, private_mode())?;
            let backup = if path.exists() {
                Some(fs::read(path).with_context(|| format!("backup {}", path.display()))?)
            } else {
                None
            };
            staged.push((path.clone(), temp, backup));
        }
        Ok::<(), anyhow::Error>(())
    })();
    if let Err(error) = staging_result {
        for (_, temp, _) in staged {
            let _ = fs::remove_file(temp);
        }
        return Err(error);
    }

    let mut committed = Vec::<(PathBuf, Option<Vec<u8>>)>::new();
    let mut staged = staged.into_iter();
    while let Some((target, temp, backup)) = staged.next() {
        if let Err(error) = fs::rename(&temp, &target) {
            let mut rollback_errors = Vec::new();
            for (path, previous) in committed.into_iter().rev() {
                let result = if let Some(bytes) = previous {
                    write_atomic(&path, &bytes, private_mode())
                } else {
                    fs::remove_file(&path).with_context(|| format!("remove {}", path.display()))
                };
                if let Err(error) = result {
                    rollback_errors.push(format!("{}: {error}", path.display()));
                }
            }
            let _ = fs::remove_file(&temp);
            for (_, remaining, _) in staged {
                let _ = fs::remove_file(remaining);
            }
            if rollback_errors.is_empty() {
                return Err(error).with_context(|| format!("replace {}", target.display()));
            }
            bail!(
                "replace {} failed: {error}; rollback failed: {}",
                target.display(),
                rollback_errors.join("; ")
            );
        }
        committed.push((target, backup));
    }
    Ok(())
}

fn stage_file(target: &Path, bytes: &[u8], mode: u32) -> Result<PathBuf> {
    let parent = target.parent().context("config path has no parent")?;
    let file_name = target.file_name().context("config path has no file name")?;
    let nonce = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let temp = parent.join(format!(
        ".{}.{}.{nonce}.tmp",
        file_name.to_string_lossy(),
        std::process::id()
    ));
    let mut options = OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    options.mode(mode);
    let mut file = options
        .open(&temp)
        .with_context(|| format!("stage {}", temp.display()))?;
    file.write_all(bytes)?;
    file.sync_all()
        .with_context(|| format!("sync {}", temp.display()))?;
    drop(file);
    set_mode(&temp, mode)?;
    Ok(temp)
}

fn write_atomic(path: &Path, bytes: &[u8], mode: u32) -> Result<()> {
    let temp = stage_file(path, bytes, mode)?;
    #[cfg(windows)]
    if path.exists() {
        fs::remove_file(path).with_context(|| format!("remove previous {}", path.display()))?;
    }
    fs::rename(&temp, path).with_context(|| format!("replace {}", path.display()))?;
    Ok(())
}

#[cfg(unix)]
fn private_mode() -> u32 {
    0o600
}

#[cfg(unix)]
fn public_mode() -> u32 {
    0o644
}

#[cfg(windows)]
fn private_mode() -> u32 {
    0o600
}

#[cfg(windows)]
fn public_mode() -> u32 {
    0o666
}

#[cfg(unix)]
fn validate_private_key(path: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    let metadata = fs::symlink_metadata(path)
        .with_context(|| format!("inspect private key {}", path.display()))?;
    if !metadata.file_type().is_file() {
        bail!("private key must be a regular file: {}", path.display());
    }
    if metadata.permissions().mode() & 0o077 != 0 {
        bail!(
            "private key must not be group or world accessible: {}",
            path.display()
        );
    }
    Ok(())
}

#[cfg(not(unix))]
fn validate_private_key(_path: &Path) -> Result<()> {
    Ok(())
}

#[cfg(unix)]
fn set_mode(path: &Path, mode: u32) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(path, fs::Permissions::from_mode(mode))
        .with_context(|| format!("set permissions on {}", path.display()))
}

#[cfg(windows)]
fn set_mode(_path: &Path, _mode: u32) -> Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn config() -> Config {
        toml::from_str(include_str!("../deploy/config.example.toml")).expect("example config")
    }

    fn write_config_set(dir: &Path) {
        let base = config();
        for node in &base.nodes {
            let mut local = base.clone();
            local.node_name = node.key.clone();
            local.node_ip = node.ip.clone();
            local.coordinator_url = format!("https://{}:8787", node.wg_ip);
            local.listen_addr = format!("{}:8787", node.wg_ip);
            fs::write(
                dir.join(format!("{}.toml", node.key)),
                toml::to_string_pretty(&local).expect("serialize config"),
            )
            .expect("write config");
        }
    }

    #[test]
    fn duplicate_key_is_rejected() {
        let mut request = AddNodeRequest {
            pki_dir: PathBuf::from("."),
            configs_dir: PathBuf::from("."),
            key: "RU-1".to_string(),
            name: "Duplicate".to_string(),
            public_ip: "203.0.113.99".to_string(),
            wg_ip: "10.8.0.99".to_string(),
            priority: 99,
            flag: "x".to_string(),
            front_proxy_label: "NGINX".to_string(),
            tunnels: vec![],
            telegram_token_file: None,
            output_dir: PathBuf::from("unused"),
        };
        let dir = std::env::temp_dir().join(format!("stopco-enroll-test-{}", std::process::id()));
        let configs_dir = dir.join("configs");
        let pki_dir = dir.join("pki");
        fs::create_dir_all(&configs_dir).expect("configs dir");
        fs::create_dir_all(&pki_dir).expect("pki dir");
        write_config_set(&configs_dir);
        request.pki_dir = pki_dir.clone();
        request.configs_dir = configs_dir;
        fs::write(pki_dir.join("ca.pem"), b"ca").expect("ca");
        fs::write(pki_dir.join("ca.key"), b"key").expect("key");
        let error = add_node(&request).expect_err("duplicate must fail");
        assert!(error.to_string().contains("already exists"), "{error:#}");
        let _ = fs::remove_dir_all(dir);
    }

    #[test]
    fn node_lists_compare_independently_of_order() {
        let mut config = config();
        let mut reordered = config.nodes.clone();
        reordered.reverse();
        assert!(same_nodes(&config.nodes, &reordered));
        config.nodes.pop();
        assert!(!same_nodes(&config.nodes, &reordered));
    }
}
