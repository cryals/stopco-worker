use std::{
    fs,
    path::{Path, PathBuf},
    process::{Command, Output},
    time::{SystemTime, UNIX_EPOCH},
};

struct TempDir(PathBuf);

impl TempDir {
    fn new(label: &str) -> Self {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .expect("clock")
            .as_nanos();
        let path =
            std::env::temp_dir().join(format!("stopco-cli-{label}-{}-{stamp}", std::process::id()));
        fs::create_dir_all(&path).expect("create temp dir");
        Self(path)
    }

    fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for TempDir {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn binary() -> PathBuf {
    PathBuf::from(env!("CARGO_BIN_EXE_stopco-worker"))
}

fn openssl() -> PathBuf {
    if let Ok(path) = std::env::var("OPENSSL") {
        return PathBuf::from(path);
    }
    let git = PathBuf::from(r"C:\Program Files\Git\usr\bin\openssl.exe");
    if git.is_file() {
        git
    } else {
        PathBuf::from("openssl")
    }
}

fn run(command: &mut Command) -> Output {
    command.output().expect("run command")
}

fn assert_success(output: &Output) {
    assert!(
        output.status.success(),
        "stdout: {}\nstderr: {}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
}

fn write_config_set(dir: &Path) {
    let base = include_str!("../deploy/config.example.toml");
    for (key, public_ip, wg_ip) in [
        ("RU-1", "203.0.113.11", "10.8.0.6"),
        ("RU-2", "203.0.113.12", "10.8.0.5"),
        ("PL-1", "203.0.113.13", "10.8.0.3"),
        ("DE-1", "203.0.113.14", "10.8.0.1"),
        ("SE-1", "203.0.113.15", "10.8.0.7"),
    ] {
        let text = base
            .replace("node_name = \"DE-1\"", &format!("node_name = \"{key}\""))
            .replace(
                "node_ip = \"203.0.113.14\"",
                &format!("node_ip = \"{public_ip}\""),
            )
            .replace(
                "coordinator_url = \"https://10.8.0.1:8787\"",
                &format!("coordinator_url = \"https://{wg_ip}:8787\""),
            )
            .replace(
                "listen_addr = \"10.8.0.1:8787\"",
                &format!("listen_addr = \"{wg_ip}:8787\""),
            );
        fs::write(dir.join(format!("{key}.toml")), text).expect("write node config");
    }
}

fn create_ca(dir: &Path) {
    let openssl = openssl();
    let output = run(Command::new(&openssl).current_dir(dir).args([
        "req",
        "-x509",
        "-newkey",
        "rsa:2048",
        "-nodes",
        "-keyout",
        "ca.key",
        "-out",
        "ca.pem",
        "-days",
        "365",
        "-subj",
        "/CN=Stopco CLI Test CA",
    ]));
    assert_success(&output);
}

fn command_with_openssl() -> Command {
    let mut command = Command::new(binary());
    if let Some(parent) = openssl().parent() {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut paths = vec![parent.to_path_buf()];
        paths.extend(std::env::split_paths(&path));
        command.env("PATH", std::env::join_paths(paths).expect("PATH"));
    }
    command
}

#[test]
fn help_and_version_are_available() {
    let help = run(command_with_openssl().arg("--help"));
    assert_success(&help);
    assert!(String::from_utf8_lossy(&help.stdout).contains("node"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("update"));
    assert!(String::from_utf8_lossy(&help.stdout).contains("check"));
    assert!(String::from_utf8_lossy(&help.stderr).is_empty());

    let version = run(command_with_openssl().arg("--version"));
    assert_success(&version);
    assert!(String::from_utf8_lossy(&version.stdout).contains(env!("CARGO_PKG_VERSION")));
}

#[test]
fn check_accepts_minimal_config_and_prints_derived_listener() {
    let temp = TempDir::new("check-minimal");
    let config = temp.path().join("config.toml");
    fs::write(&config, include_str!("../deploy/config.minimal.toml")).expect("write config");
    let output = run(command_with_openssl()
        .args(["check", "--config"])
        .arg(&config));
    assert_success(&output);
    let text = String::from_utf8_lossy(&output.stdout);
    assert!(text.contains("Configuration OK"));
    assert!(text.contains("Node: HOME-1"));
    assert!(text.contains("Mesh nodes: 1"));

    let listen = run(command_with_openssl()
        .args(["check", "--config"])
        .arg(&config)
        .arg("--print-listen-addr"));
    assert_success(&listen);
    assert_eq!(
        String::from_utf8_lossy(&listen.stdout).trim(),
        "10.8.0.1:8787"
    );
}

#[test]
fn check_reports_an_actionable_config_problem() {
    let temp = TempDir::new("check-invalid");
    let config = temp.path().join("config.toml");
    let text = include_str!("../deploy/config.minimal.toml").replace(
        "authorized_user_ids = [123456789]",
        "authorized_user_ids = []",
    );
    fs::write(&config, text).expect("write config");
    let output = run(command_with_openssl()
        .args(["check", "--config"])
        .arg(&config));
    assert_eq!(output.status.code(), Some(1));
    let error = String::from_utf8_lossy(&output.stderr);
    assert!(error.contains("authorized_user_ids is empty"));
    assert!(error.contains("/status and /speedtest"));
}

#[test]
fn disabled_updater_exits_without_network_access() {
    let temp = TempDir::new("updates-disabled");
    let config = temp.path().join("config.toml");
    let text = include_str!("../deploy/config.example.toml")
        .replace("[updates]\nenabled = true", "[updates]\nenabled = false");
    fs::write(&config, text).expect("write config");
    let output = run(command_with_openssl()
        .args(["update", "--config"])
        .arg(&config));
    assert_success(&output);
    let text = format!(
        "{}{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );
    assert!(text.contains("automatic updates disabled"));
}

#[test]
fn unknown_option_returns_usage_error() {
    let output = run(command_with_openssl().arg("--does-not-exist"));
    assert_eq!(output.status.code(), Some(2));
    assert!(String::from_utf8_lossy(&output.stderr).contains("unexpected argument"));
}

#[test]
fn enrolls_a_node_and_syncs_edited_definitions() {
    let temp = TempDir::new("enroll");
    let pki = temp.path().join("pki");
    let configs = temp.path().join("configs");
    let bundle = temp.path().join("join-RU-3");
    fs::create_dir_all(&pki).expect("pki dir");
    fs::create_dir_all(&configs).expect("configs dir");
    create_ca(&pki);
    write_config_set(&configs);

    let output = run(command_with_openssl().args([
        "node",
        "add",
        "--pki-dir",
        pki.to_str().expect("pki path"),
        "--configs-dir",
        configs.to_str().expect("configs path"),
        "--key",
        "RU-3",
        "--name",
        "SPB-3",
        "--public-ip",
        "203.0.113.16",
        "--wg-ip",
        "10.8.0.8",
        "--priority",
        "60",
        "--tunnel",
        "XHTTP=SPB3-XHTTP",
        "--output-dir",
        bundle.to_str().expect("bundle path"),
    ]));
    assert_success(&output);
    assert!(String::from_utf8_lossy(&output.stdout).contains("fingerprint:"));
    assert!(configs.join("RU-3.toml").is_file());
    assert!(bundle.join("config.toml").is_file());
    assert!(bundle.join("node.json").is_file());
    assert!(bundle.join("credentials/client-key.pem").is_file());
    assert!(bundle.join("credentials/server-cert.pem").is_file());
    assert!(!bundle.join("credentials/ca.key").exists());
    assert!(!bundle.join("ca.key").exists());

    let verify = run(Command::new(openssl())
        .current_dir(bundle.join("credentials"))
        .args([
            "verify",
            "-CAfile",
            "ca.pem",
            "client-cert.pem",
            "server-cert.pem",
        ]));
    assert_success(&verify);
    let san = run(Command::new(openssl())
        .current_dir(bundle.join("credentials"))
        .args([
            "x509",
            "-in",
            "server-cert.pem",
            "-noout",
            "-ext",
            "subjectAltName",
        ]));
    assert_success(&san);
    assert!(String::from_utf8_lossy(&san.stdout).contains("10.8.0.8"));

    let updated = fs::read_to_string(configs.join("DE-1.toml")).expect("updated config");
    assert!(updated.contains("RU-3"));
    assert!(updated.contains("SPB3-XHTTP"));

    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = fs::metadata(bundle.join("credentials/client-key.pem"))
            .expect("key metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(mode, 0o600);
        let pki_key_mode = fs::metadata(pki.join("clients/RU-3/client-key.pem"))
            .expect("PKI key metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(pki_key_mode, 0o600);
        let bundle_mode = fs::metadata(&bundle)
            .expect("bundle metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(bundle_mode, 0o700);
        let config_mode = fs::metadata(configs.join("RU-3.toml"))
            .expect("config metadata")
            .permissions()
            .mode()
            & 0o777;
        assert_eq!(config_mode, 0o600);
    }

    let source = configs.join("RU-3.toml");
    let edited = fs::read_to_string(&source)
        .expect("new config")
        .replace("SPB3-XHTTP", "SPB3-XHTTP-EDITED");
    fs::write(&source, edited).expect("edit source");
    let sync = run(command_with_openssl().args([
        "node",
        "sync",
        "--source",
        source.to_str().expect("source path"),
        "--configs-dir",
        configs.to_str().expect("configs path"),
    ]));
    assert_success(&sync);
    let synced = fs::read_to_string(configs.join("DE-1.toml")).expect("synced config");
    assert!(synced.contains("SPB3-XHTTP-EDITED"));
    assert!(synced.contains("node_name = \"DE-1\""));
    assert!(synced.contains("listen_addr = \"10.8.0.1:8787\""));
}

#[test]
fn concurrent_enrollments_are_serialized() {
    let temp = TempDir::new("concurrent");
    let pki = temp.path().join("pki");
    let configs = temp.path().join("configs");
    fs::create_dir_all(&pki).expect("pki dir");
    fs::create_dir_all(&configs).expect("configs dir");
    create_ca(&pki);
    write_config_set(&configs);

    let enroll = |key: &'static str,
                  name: &'static str,
                  public_ip: &'static str,
                  wg_ip: &'static str,
                  priority: &'static str,
                  bundle: &'static str| {
        let pki = pki.clone();
        let configs = configs.clone();
        let bundle = temp.path().join(bundle);
        std::thread::spawn(move || {
            run(command_with_openssl().args([
                "node",
                "add",
                "--pki-dir",
                pki.to_str().expect("pki path"),
                "--configs-dir",
                configs.to_str().expect("configs path"),
                "--key",
                key,
                "--name",
                name,
                "--public-ip",
                public_ip,
                "--wg-ip",
                wg_ip,
                "--priority",
                priority,
                "--output-dir",
                bundle.to_str().expect("bundle path"),
            ]))
        })
    };
    let first = enroll(
        "RU-3",
        "SPB-3",
        "203.0.113.16",
        "10.8.0.8",
        "60",
        "join-RU-3",
    );
    let second = enroll(
        "RU-4",
        "SPB-4",
        "203.0.113.17",
        "10.8.0.9",
        "70",
        "join-RU-4",
    );
    assert_success(&first.join().expect("first enrollment"));
    assert_success(&second.join().expect("second enrollment"));

    let updated = fs::read_to_string(configs.join("DE-1.toml")).expect("updated config");
    assert!(updated.contains("RU-3"));
    assert!(updated.contains("RU-4"));
    assert_eq!(fs::read_dir(&configs).expect("config dir").count(), 8);
}

#[test]
fn concurrent_same_output_does_not_delete_the_winner_bundle() {
    let temp = TempDir::new("same-output");
    let pki = temp.path().join("pki");
    let configs_a = temp.path().join("configs-a");
    let configs_b = temp.path().join("configs-b");
    let bundle = temp.path().join("join-shared");
    fs::create_dir_all(&pki).expect("pki dir");
    fs::create_dir_all(&configs_a).expect("configs a");
    fs::create_dir_all(&configs_b).expect("configs b");
    create_ca(&pki);
    write_config_set(&configs_a);
    write_config_set(&configs_b);
    let barrier = std::sync::Arc::new(std::sync::Barrier::new(2));

    let enroll = |key: &'static str,
                  name: &'static str,
                  public_ip: &'static str,
                  wg_ip: &'static str,
                  priority: &'static str,
                  configs: PathBuf| {
        let pki = pki.clone();
        let bundle = bundle.clone();
        let barrier = barrier.clone();
        std::thread::spawn(move || {
            barrier.wait();
            run(command_with_openssl().args([
                "node",
                "add",
                "--pki-dir",
                pki.to_str().expect("pki path"),
                "--configs-dir",
                configs.to_str().expect("configs path"),
                "--key",
                key,
                "--name",
                name,
                "--public-ip",
                public_ip,
                "--wg-ip",
                wg_ip,
                "--priority",
                priority,
                "--output-dir",
                bundle.to_str().expect("bundle path"),
            ]))
        })
    };
    let first = enroll("RU-3", "SPB-3", "203.0.113.16", "10.8.0.8", "60", configs_a);
    let second = enroll("RU-4", "SPB-4", "203.0.113.17", "10.8.0.9", "70", configs_b);
    let first = first.join().expect("first enrollment");
    let second = second.join().expect("second enrollment");
    assert_eq!(
        i32::from(first.status.success()) + i32::from(second.status.success()),
        1
    );
    assert!(bundle.join("config.toml").is_file());
    assert!(bundle.join("credentials/client-key.pem").is_file());
}

#[test]
fn ipv6_enrollment_is_rejected_before_writing_files() {
    let temp = TempDir::new("ipv6");
    let output = run(command_with_openssl().args([
        "node",
        "add",
        "--pki-dir",
        temp.path().to_str().expect("temp path"),
        "--configs-dir",
        temp.path().to_str().expect("temp path"),
        "--key",
        "RU-3",
        "--name",
        "SPB-3",
        "--public-ip",
        "203.0.113.16",
        "--wg-ip",
        "fd00::8",
        "--priority",
        "60",
        "--output-dir",
        temp.path().join("join").to_str().expect("bundle path"),
    ]));
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("must be IPv4"));
    assert!(!temp.path().join("join").exists());
}

#[test]
fn incomplete_config_set_is_rejected_before_issuing_certificates() {
    let temp = TempDir::new("incomplete");
    let pki = temp.path().join("pki");
    let configs = temp.path().join("configs");
    let bundle = temp.path().join("join-RU-3");
    fs::create_dir_all(&pki).expect("pki dir");
    fs::create_dir_all(&configs).expect("configs dir");
    write_config_set(&configs);
    fs::remove_file(configs.join("RU-2.toml")).expect("remove config");

    let output = run(command_with_openssl().args([
        "node",
        "add",
        "--pki-dir",
        pki.to_str().expect("pki path"),
        "--configs-dir",
        configs.to_str().expect("configs path"),
        "--key",
        "RU-3",
        "--name",
        "SPB-3",
        "--public-ip",
        "203.0.113.16",
        "--wg-ip",
        "10.8.0.8",
        "--priority",
        "60",
        "--output-dir",
        bundle.to_str().expect("bundle path"),
    ]));
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("incomplete per-node config set"));
    assert!(!bundle.exists());
    assert!(!pki.join("clients/RU-3").exists());
}

#[cfg(unix)]
#[test]
fn insecure_ca_key_is_rejected_before_issuing_certificates() {
    use std::os::unix::fs::PermissionsExt;
    let temp = TempDir::new("insecure-ca");
    let pki = temp.path().join("pki");
    let configs = temp.path().join("configs");
    let bundle = temp.path().join("join-RU-3");
    fs::create_dir_all(&pki).expect("pki dir");
    fs::create_dir_all(&configs).expect("configs dir");
    create_ca(&pki);
    write_config_set(&configs);
    fs::set_permissions(pki.join("ca.key"), fs::Permissions::from_mode(0o644))
        .expect("chmod ca key");
    let output = run(command_with_openssl().args([
        "node",
        "add",
        "--pki-dir",
        pki.to_str().expect("pki path"),
        "--configs-dir",
        configs.to_str().expect("configs path"),
        "--key",
        "RU-3",
        "--name",
        "SPB-3",
        "--public-ip",
        "203.0.113.16",
        "--wg-ip",
        "10.8.0.8",
        "--priority",
        "60",
        "--output-dir",
        bundle.to_str().expect("bundle path"),
    ]));
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("group or world accessible"));
    assert!(!bundle.exists());
    assert!(!pki.join("clients/RU-3").exists());
}

#[test]
fn duplicate_node_key_fails_without_creating_bundle() {
    let temp = TempDir::new("duplicate");
    let pki = temp.path().join("pki");
    let configs = temp.path().join("configs");
    let bundle = temp.path().join("join-DUPLICATE");
    fs::create_dir_all(&pki).expect("pki dir");
    fs::create_dir_all(&configs).expect("configs dir");
    create_ca(&pki);
    write_config_set(&configs);

    let output = run(command_with_openssl().args([
        "node",
        "add",
        "--pki-dir",
        pki.to_str().expect("pki path"),
        "--configs-dir",
        configs.to_str().expect("configs path"),
        "--key",
        "RU-1",
        "--name",
        "Duplicate",
        "--public-ip",
        "203.0.113.99",
        "--wg-ip",
        "10.8.0.99",
        "--priority",
        "99",
        "--output-dir",
        bundle.to_str().expect("bundle path"),
    ]));
    assert_eq!(output.status.code(), Some(1));
    assert!(String::from_utf8_lossy(&output.stderr).contains("already exists"));
    assert!(!bundle.exists());
}
