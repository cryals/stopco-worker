use crate::config::{ServiceKind, ServiceSpec};
use std::time::Duration;
use tokio::{net::TcpStream, process::Command, time::timeout};

pub async fn check(spec: &ServiceSpec) -> bool {
    match spec.kind {
        ServiceKind::Docker => check_docker(&spec.target).await,
        ServiceKind::Systemd => check_systemd(&spec.target).await,
        ServiceKind::Tcp => check_tcp(&spec.target).await,
    }
}

async fn check_docker(target: &str) -> bool {
    let result = timeout(
        Duration::from_secs(4),
        Command::new("docker")
            .args(["inspect", "--format", "{{.State.Running}}", target])
            .output(),
    )
    .await;
    match result {
        Ok(Ok(output)) if output.status.success() => {
            String::from_utf8_lossy(&output.stdout).trim() == "true"
        }
        _ => false,
    }
}

async fn check_systemd(target: &str) -> bool {
    let result = timeout(
        Duration::from_secs(4),
        Command::new("systemctl")
            .args(["is-active", "--quiet", target])
            .status(),
    )
    .await;
    matches!(result, Ok(Ok(status)) if status.success())
}

async fn check_tcp(target: &str) -> bool {
    let result = timeout(Duration::from_secs(3), TcpStream::connect(target)).await;
    matches!(result, Ok(Ok(_)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[tokio::test]
    async fn closed_tcp_port_is_down() {
        let spec = ServiceSpec {
            kind: ServiceKind::Tcp,
            target: "127.0.0.1:1".to_string(),
        };
        assert!(!check(&spec).await);
    }
}
