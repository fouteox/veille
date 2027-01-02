//! In Kubernetes, gives the relays their access without anyone copying it. Veille fills an empty secret of its
//! manifest, the only one that its account can change. The relays wait for it.
use crate::network::direct_client;
use anyhow::{Result, ensure};
use reqwest::{Certificate, RequestBuilder, StatusCode, header::CONTENT_TYPE};
use secrecy::{ExposeSecret, SecretString};
use serde_json::{Map, json};
use std::{fs, path::Path, time::Duration};
use tokio::time::sleep;
use tracing::warn;

/// Mounted by Kubernetes: the identity of this pod, and the certificate authority of the API.
const ACCOUNT: &str = "/var/run/secrets/kubernetes.io/serviceaccount";
const RETRY: Duration = Duration::from_secs(5);
/// A tool that puts the manifest back, such as Argo CD, can empty the secret.
const REPEAT: Duration = Duration::from_secs(60);

/// Keeps the secret filled. Kubernetes changes nothing when it already is.
pub async fn share_access(secret: String, access: [(&str, SecretString); 2]) {
    repeat(|| write(&secret, &access)).await;
}

async fn repeat<F: Future<Output = Result<()>>>(write: impl Fn() -> F) {
    loop {
        let pause = if let Err(error) = write().await {
            warn!("VEILLE_RELAY_SECRET: {error:#}");
            RETRY
        } else {
            REPEAT
        };
        sleep(pause).await;
    }
}

async fn write(secret: &str, access: &[(&str, SecretString)]) -> Result<()> {
    let account = |name| fs::read_to_string(Path::new(ACCOUNT).join(name));
    let authority = Certificate::from_pem_bundle(account("ca.crt")?.as_bytes())?;
    let client = direct_client(authority).build()?;
    let address = format!(
        "https://kubernetes.default.svc/api/v1/namespaces/{}/secrets/{secret}",
        account("namespace")?
    );
    let request = client.patch(address).bearer_auth(account("token")?);
    let answer = fill(request, access).send().await?;
    let status = answer.status();
    ensure!(status == StatusCode::OK, "Kubernetes answered {status}");
    Ok(())
}

fn fill(request: RequestBuilder, access: &[(&str, SecretString)]) -> RequestBuilder {
    let values = access
        .iter()
        .map(|(name, value)| ((*name).to_owned(), value.expose_secret().into()));
    // The type first: `json` only gives its own when there is none.
    request
        .header(CONTENT_TYPE, "application/merge-patch+json")
        .json(&json!({ "stringData": values.collect::<Map<_, _>>() }))
}

#[cfg(test)]
mod tests {
    use super::*;
    use anyhow::bail;
    use serde_json::Value;
    use std::cell::RefCell;
    use tokio::time::{Instant, timeout};

    #[tokio::test(start_paused = true)]
    async fn the_secret_is_filled_again_for_as_long_as_veille_runs() {
        let start = Instant::now();
        let writes = RefCell::new(Vec::new());
        let write = async || {
            let mut writes = writes.borrow_mut();
            writes.push(start.elapsed().as_secs());
            if writes.len() == 2 {
                bail!("Kubernetes answered 500");
            }
            Ok(())
        };
        let ended = timeout(Duration::from_secs(130), repeat(write)).await;
        assert!(ended.is_err());
        assert_eq!(*writes.borrow(), [0, 60, 65, 125]);
    }

    #[test]
    fn a_patch_only_names_the_access_of_the_relays() {
        let request = direct_client([]).build().unwrap().patch("https://api.test");
        let access = [("VEILLE_KEY", "a\"b".into()), ("VEILLE_CA", "c".into())];
        let request = fill(request, &access).build().unwrap();
        let types = request.headers().get_all(CONTENT_TYPE).iter();
        assert!(types.eq(["application/merge-patch+json"]));
        let body = request.body().unwrap().as_bytes().unwrap();
        assert_eq!(
            serde_json::from_slice::<Value>(body).unwrap(),
            json!({"stringData": {"VEILLE_CA": "c", "VEILLE_KEY": "a\"b"}})
        );
    }
}
