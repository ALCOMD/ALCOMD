use std::{io, path::Path, sync::Arc};

pub(super) fn server_config(cert: &Path, key: &Path) -> io::Result<rustls::ServerConfig> {
    fn invalid() -> io::Error {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            "HTTPS requires a valid localhost DER certificate and matching PKCS8 key; configure client trust separately",
        )
    }
    fn read(path: &Path) -> io::Result<Vec<u8>> {
        use std::io::Read;
        let mut bytes = Vec::new();
        std::fs::File::open(path)
            .map_err(|_| invalid())?
            .take(65537)
            .read_to_end(&mut bytes)
            .map_err(|_| invalid())?;
        if bytes.is_empty() || bytes.len() > 65536 {
            return Err(invalid());
        }
        Ok(bytes)
    }
    let cert = rustls::pki_types::CertificateDer::from(read(cert)?);
    let parsed = rustls::server::ParsedCertificate::try_from(&cert).map_err(|_| invalid())?;
    rustls::client::verify_server_name(
        &parsed,
        &rustls::pki_types::ServerName::try_from("localhost").map_err(|_| invalid())?,
    )
    .map_err(|_| invalid())?;
    let key = rustls::pki_types::PrivateKeyDer::Pkcs8(rustls::pki_types::PrivatePkcs8KeyDer::from(
        read(key)?,
    ));
    let mut config = rustls::ServerConfig::builder_with_provider(Arc::new(
        rustls::crypto::aws_lc_rs::default_provider(),
    ))
    .with_protocol_versions(&[&rustls::version::TLS13])
    .map_err(|_| invalid())?
    .with_no_client_auth()
    .with_single_cert(vec![cert], key)
    .map_err(|_| invalid())?;
    config.alpn_protocols = vec![b"http/1.1".to_vec()];
    Ok(config)
}
