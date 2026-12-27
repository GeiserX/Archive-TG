//! Keep reqwest 0.12's ring provider, WebPKI roots and HTTP/1.1 ALPN.
use rustls::{
    ClientConfig, RootCertStore,
    crypto::ring,
    pki_types::{CertificateDer, pem::PemObject},
};
use std::{collections::HashSet, ffi::OsStr, path::Path};
/// Many servers refuse a request that names no client.
pub use ta_export::USER_AGENT;

fn roots(pem: Option<&[u8]>) -> Option<RootCertStore> {
    let Some(pem) = pem else {
        return Some(webpki_roots::TLS_SERVER_ROOTS.iter().cloned().collect());
    };
    // SSL_CERT_FILE replaces the bundled roots. Reject the entire bundle on error.
    let mut store = RootCertStore::empty();
    for cert in CertificateDer::pem_reader_iter(pem) {
        store.add(cert.ok()?).ok()?;
    }
    (!store.is_empty()).then_some(store)
}

/// Trust the certificates in the folders of SSL_CERT_DIR too. The variable can
/// name several, as in OpenSSL. They only add trust: web push needs the public
/// roots, also where the folder holds just a private authority. A system folder
/// also holds other files and links to one certificate, so skip what is no
/// usable certificate.
fn add_folders(store: &mut RootCertStore, folders: &OsStr) {
    let certs: HashSet<_> = std::env::split_paths(folders)
        .filter(|folder| !folder.as_os_str().is_empty())
        .filter_map(|folder| std::fs::read_dir(folder).ok())
        .flatten()
        .filter_map(|entry| Some(entry.ok()?.path()))
        // Reading a pipe would wait for ever.
        .filter(|path| path.is_file())
        .filter_map(|path| std::fs::read(path).ok())
        .flat_map(|pem| {
            CertificateDer::pem_slice_iter(&pem)
                .filter_map(Result::ok)
                .collect::<Vec<_>>()
        })
        .collect();
    store.add_parsable_certificates(certs);
}

/// The bundled roots or those of the file, and those of SSL_CERT_DIR.
fn trusted(ca: Option<&Path>) -> Option<RootCertStore> {
    let pem = ca.map(std::fs::read).transpose().ok()?;
    let mut store = roots(pem.as_deref())?;
    if let Some(folders) = std::env::var_os("SSL_CERT_DIR") {
        add_folders(&mut store, &folders);
    }
    Some(store)
}

/// Supply this config to reqwest before building the client, including for HTTPS proxies.
/// `ca` is the file of SSL_CERT_FILE. SSL_CERT_DIR is read here for every client.
pub fn tls_config(ca: Option<&Path>) -> Option<ClientConfig> {
    #[allow(deprecated, reason = "Keep the existing ring-only TLS provider")]
    let provider = ring::default_provider();
    let mut config = ClientConfig::builder_with_provider(provider.into())
        .with_safe_default_protocol_versions()
        .ok()?
        .with_root_certificates(trusted(ca)?)
        .with_no_client_auth();
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Some(config)
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::{Engine, engine::general_purpose::STANDARD};

    #[test]
    fn https_client_builds_with_ring() {
        let config = tls_config(None).unwrap();
        let groups = &config.crypto_provider().kx_groups;
        assert_eq!(groups.len(), ring::DEFAULT_KX_GROUPS.len());
        for (actual, expected) in groups.iter().zip(ring::DEFAULT_KX_GROUPS) {
            assert!(std::ptr::addr_eq(*actual, *expected));
        }
        assert_eq!(config.alpn_protocols, [b"http/1.1"]);
        let client = reqwest::Client::builder()
            .tls_backend_preconfigured(config)
            .https_only(true)
            .build()
            .unwrap();
        client.get("https://example.invalid/").build().unwrap();
    }

    #[test]
    fn custom_bundle_replaces_webpki_and_fails_closed() {
        assert_eq!(roots(None).unwrap().roots, webpki_roots::TLS_SERVER_ROOTS);
        let cert = STANDARD.encode(&webpki_root_certs::TLS_SERVER_ROOT_CERTS[0]);
        let pem = format!("-----BEGIN CERTIFICATE-----\n{cert}\n-----END CERTIFICATE-----\n");
        assert_eq!(roots(Some(pem.as_bytes())).unwrap().len(), 1);
        assert!(roots(Some(b"")).is_none());
        let bad = format!("{pem}-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n");
        assert!(roots(Some(bad.as_bytes())).is_none());
    }

    // Made for this test, valid until 2036. Nobody has the private keys.
    const AUTHORITY: &str = "-----BEGIN CERTIFICATE-----
MIIBbDCCARKgAwIBAgIUTfyikYVf7scwKb2bWYrWpbqs8d8wCgYIKoZIzj0EAwIw
HDEaMBgGA1UEAwwRU3ludGhldGljIHRlc3QgQ0EwHhcNMjYxMjI3MDAyNTE4WhcN
MzYxMjI0MDAyNTE4WjAcMRowGAYDVQQDDBFTeW50aGV0aWMgdGVzdCBDQTBZMBMG
ByqGSM49AgEGCCqGSM49AwEHA0IABNnbrtXCIKyUE1scgQzxR+SIVnn6kBnwA3lN
KXXI/p+HFinbLKOmKe2qkdEVwqgkewXxFuRB5mwWfRNGnAipy2yjMjAwMB0GA1Ud
DgQWBBQKLi0bQAC10n1n4w8G5p/HvbUB8TAPBgNVHRMBAf8EBTADAQH/MAoGCCqG
SM49BAMCA0gAMEUCIFjivr8gVblphypGW2N35rSeQxU6zu/hoC+6HgzEIEQiAiEA
tBi9D0yTmq0rxQA5z72wQrl0rbJdPXcqyfysf9vzjLI=
-----END CERTIFICATE-----";
    const SERVER: &str = "-----BEGIN CERTIFICATE-----
MIIBeDCCAR2gAwIBAgIUGuWXnvpQGnbSXPOaGYQy8dHp9ZswCgYIKoZIzj0EAwIw
HDEaMBgGA1UEAwwRU3ludGhldGljIHRlc3QgQ0EwHhcNMjYxMjI3MDAyNTE5WhcN
MzYxMjI0MDAyNTE5WjAZMRcwFQYDVQQDDA5zZXJ2ZXIuaW52YWxpZDBZMBMGByqG
SM49AgEGCCqGSM49AwEHA0IABDhq4Z3urorz05AIkq3bKZgT3lYVdcJIaYN8l12O
rXnNBbmdOmtJIx/xzRcMJ4Uvw/KVVRr+iwB3AbMrY6ETjiKjQDA+MBkGA1UdEQQS
MBCCDnNlcnZlci5pbnZhbGlkMAwGA1UdEwEB/wQCMAAwEwYDVR0lBAwwCgYIKwYB
BQUHAwEwCgYIKoZIzj0EAwIDSQAwRgIhAOqwvjYViyndoVcSSfV1H22kBHk1ozee
GRQtCEJ4yzPeAiEA8nexma2YfEt7qbTeV5he/3mZQnbA1cj2vfgCAzMWYIU=
-----END CERTIFICATE-----";

    /// Whether these roots accept the server of the synthetic authority.
    fn trusts(store: RootCertStore) -> bool {
        use rustls::{
            client::{WebPkiServerVerifier, danger::ServerCertVerifier},
            pki_types::UnixTime,
        };
        let server = CertificateDer::from_pem_slice(SERVER.as_bytes()).unwrap();
        #[allow(deprecated, reason = "Keep the existing ring-only TLS provider")]
        let provider = ring::default_provider();
        WebPkiServerVerifier::builder_with_provider(store.into(), provider.into())
            .build()
            .unwrap()
            .verify_server_cert(
                &server,
                &[],
                &"server.invalid".try_into().unwrap(),
                &[],
                UnixTime::since_unix_epoch(std::time::Duration::from_secs(1_830_000_000)),
            )
            .is_ok()
    }

    struct Folder(std::path::PathBuf);
    impl Folder {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!("ta-http-{name}-{}", std::process::id()));
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn certificate_folders_add_trust_and_skip_other_files() {
        let public = webpki_roots::TLS_SERVER_ROOTS.len();
        let (empty, private) = (Folder::new("empty"), Folder::new("private"));
        std::fs::write(private.0.join("README"), "no certificate").unwrap();
        std::fs::write(private.0.join("binary"), [0, 159, 146, 150]).unwrap();
        let broken = "-----BEGIN CERTIFICATE-----\nAAAA\n-----END CERTIFICATE-----\n";
        std::fs::write(private.0.join("broken.pem"), broken).unwrap();
        // The same certificate twice, as with the hashed links of OpenSSL.
        std::fs::write(private.0.join("authority.pem"), AUTHORITY).unwrap();
        std::fs::write(private.0.join("0a1b2c3d.0"), AUTHORITY).unwrap();
        let missing = private.0.join("missing");

        let mut store = roots(None).unwrap();
        for folders in [OsStr::new(""), missing.as_os_str(), empty.0.as_os_str()] {
            add_folders(&mut store, folders);
        }
        assert_eq!(store.len(), public);
        assert!(!trusts(store.clone()));

        let all = std::env::join_paths([&missing, &empty.0, &private.0]).unwrap();
        add_folders(&mut store, &all);
        assert_eq!(store.len(), public + 1);
        assert!(trusts(store));
    }

    /// SSL_CERT_DIR belongs to one process, so the test runs itself again as a child.
    #[test]
    fn a_client_trusts_the_folder_of_ssl_cert_dir_with_and_without_a_file() {
        const EXPECTED: &str = "TA_HTTP_TEST_TRUSTED";
        if let Ok(expected) = std::env::var(EXPECTED) {
            let file = std::env::var_os("SSL_CERT_FILE");
            let store = trusted(file.as_deref().map(Path::new)).unwrap();
            assert_eq!(format!("{} {}", store.len(), trusts(store)), expected);
            return;
        }
        let public = webpki_roots::TLS_SERVER_ROOTS.len();
        let folder = Folder::new("variable");
        std::fs::write(folder.0.join("authority.pem"), AUTHORITY).unwrap();
        let other = Folder::new("file");
        let file = other.0.join("other.pem");
        let cert = STANDARD.encode(&webpki_root_certs::TLS_SERVER_ROOT_CERTS[0]);
        let pem = format!("-----BEGIN CERTIFICATE-----\n{cert}\n-----END CERTIFICATE-----\n");
        std::fs::write(&file, pem).unwrap();
        for (file, folder, expected) in [
            (None, None, format!("{public} false")),
            (None, Some(&folder.0), format!("{} true", public + 1)),
            (Some(&file), None, "1 false".to_owned()),
            (Some(&file), Some(&folder.0), "2 true".to_owned()),
        ] {
            let mut child = std::process::Command::new(std::env::current_exe().unwrap());
            child
                .args([
                    "--exact",
                    "tests::a_client_trusts_the_folder_of_ssl_cert_dir_with_and_without_a_file",
                ])
                .env_remove("SSL_CERT_FILE")
                .env_remove("SSL_CERT_DIR")
                .env(EXPECTED, &expected);
            if let Some(file) = file {
                child.env("SSL_CERT_FILE", file);
            }
            if let Some(folder) = folder {
                child.env("SSL_CERT_DIR", folder);
            }
            let output = child.output().unwrap();
            assert!(output.status.success(), "{expected}: {output:?}");
        }
    }
}
