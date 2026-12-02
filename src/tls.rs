//! Local certificate authority + per-start server certificate.
//!
//! Apple devices trust the CA once (profile install), after which every server certificate it issues is trusted.
//! The CA carries X.509 *name constraints*: it may only vouch for `.local` names, this computer's name and private
//! IP ranges, so even though devices trust it, it cannot be used to impersonate public websites.

use std::fs;
use std::net::{IpAddr, Ipv4Addr};
use std::path::PathBuf;

use anyhow::{Context, Result};
use rcgen::{
    BasicConstraints, CertificateParams, CidrSubnet, DistinguishedName, DnType,
    ExtendedKeyUsagePurpose, GeneralSubtree, IsCa, Issuer, KeyPair, KeyUsagePurpose,
    NameConstraints, SanType,
};
use sha2::{Digest, Sha256};
use time::{Duration, OffsetDateTime};

use crate::config;

pub struct TlsMaterial {
    /// CA certificate in DER form (served for download / profile install).
    pub ca_der: Vec<u8>,
    /// Server certificate chain (server + CA) in PEM.
    pub chain_pem: String,
    /// Server private key in PEM.
    pub key_pem: String,
    /// SHA-256 fingerprint of the CA, shown during pairing so users can verify it.
    pub ca_fingerprint: String,
}

fn tls_dir() -> PathBuf {
    config::config_dir().join("tls")
}

/// Load (or create) the CA and issue a fresh server certificate for the current names and addresses.
pub fn ensure(hostname: &str, ips: &[Ipv4Addr]) -> Result<TlsMaterial> {
    let dir = tls_dir();
    fs::create_dir_all(&dir)?;
    let key_path = dir.join("ca-key.pem");
    let cn_path = dir.join("ca-name.txt");

    let (ca_key, ca_cn) = match (fs::read_to_string(&key_path), fs::read_to_string(&cn_path)) {
        (Ok(pem), Ok(cn)) => (
            KeyPair::from_pem(&pem).context("reading CA key")?,
            cn.trim().to_string(),
        ),
        _ => {
            let key = KeyPair::generate()?;
            let cn = format!("SyncTa Local CA ({hostname})");
            fs::write(&key_path, key.serialize_pem())?;
            fs::write(&cn_path, &cn)?;
            (key, cn)
        }
    };

    // The CA parameters are deterministic (same name, key and constraints), so re-creating the issuer each start
    // yields certificates that chain to the CA certificate devices already trust.
    let ca_params = ca_params(&ca_cn, hostname)?;
    let ca_cert = ca_params.self_signed(&ca_key)?;
    let ca_der = ca_cert.der().to_vec();
    let ca_pem_path = dir.join("ca.cer");
    if !ca_pem_path.exists() {
        fs::write(&ca_pem_path, &ca_der)?;
    }
    // Always serve the CA certificate that was installed first (stable fingerprint).
    let ca_der = fs::read(&ca_pem_path).unwrap_or(ca_der);

    let server_key = KeyPair::generate()?;
    let issuer = Issuer::from_params(&ca_params, &ca_key);
    let server_cert = server_params(hostname, ips)?.signed_by(&server_key, &issuer)?;
    let ca_pem = pem_encode("CERTIFICATE", &ca_der);

    Ok(TlsMaterial {
        ca_fingerprint: fingerprint(&ca_der),
        chain_pem: format!("{}{}", server_cert.pem(), ca_pem),
        key_pem: server_key.serialize_pem(),
        ca_der,
    })
}

fn ca_params(cn: &str, hostname: &str) -> Result<CertificateParams> {
    let mut p = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, cn);
    dn.push(DnType::OrganizationName, "Syncta");
    p.distinguished_name = dn;
    p.is_ca = IsCa::Ca(BasicConstraints::Constrained(0));
    p.key_usages = vec![
        KeyUsagePurpose::KeyCertSign,
        KeyUsagePurpose::CrlSign,
        KeyUsagePurpose::DigitalSignature,
    ];
    // Fixed validity window so the regenerated issuer matches the installed CA exactly.
    p.not_before = time::macros::datetime!(2026-01-01 00:00 UTC);
    p.not_after = time::macros::datetime!(2036-01-01 00:00 UTC);
    p.name_constraints = Some(NameConstraints {
        permitted_subtrees: vec![
            GeneralSubtree::DnsName("local".into()),
            GeneralSubtree::DnsName("localhost".into()),
            GeneralSubtree::DnsName(hostname.to_lowercase()),
            GeneralSubtree::IpAddress(CidrSubnet::V4([10, 0, 0, 0], [255, 0, 0, 0])),
            GeneralSubtree::IpAddress(CidrSubnet::V4([172, 16, 0, 0], [255, 240, 0, 0])),
            GeneralSubtree::IpAddress(CidrSubnet::V4([192, 168, 0, 0], [255, 255, 0, 0])),
            GeneralSubtree::IpAddress(CidrSubnet::V4([169, 254, 0, 0], [255, 255, 0, 0])),
            GeneralSubtree::IpAddress(CidrSubnet::V4([127, 0, 0, 0], [255, 0, 0, 0])),
        ],
        excluded_subtrees: vec![],
    });
    Ok(p)
}

fn server_params(hostname: &str, ips: &[Ipv4Addr]) -> Result<CertificateParams> {
    let host = hostname.to_lowercase();
    let mut p = CertificateParams::default();
    let mut dn = DistinguishedName::new();
    dn.push(DnType::CommonName, format!("{host}.local"));
    p.distinguished_name = dn;
    let mut sans = vec![
        SanType::DnsName(format!("{host}.local").try_into()?),
        SanType::DnsName(host.clone().try_into()?),
        SanType::DnsName("localhost".try_into()?),
        SanType::IpAddress(IpAddr::V4(Ipv4Addr::LOCALHOST)),
    ];
    sans.extend(ips.iter().map(|ip| SanType::IpAddress(IpAddr::V4(*ip))));
    p.subject_alt_names = sans;
    p.extended_key_usages = vec![ExtendedKeyUsagePurpose::ServerAuth];
    p.key_usages = vec![
        KeyUsagePurpose::DigitalSignature,
        KeyUsagePurpose::KeyEncipherment,
    ];
    // Apple requires TLS server certificates to be valid for at most 825 days; keep it short and reissue each start.
    let now = OffsetDateTime::now_utc();
    p.not_before = now - Duration::days(1);
    p.not_after = now + Duration::days(397);
    // Strict verifiers (Python 3.13+, modern TLS stacks) require the Authority Key Identifier linking to the CA.
    p.use_authority_key_identifier_extension = true;
    Ok(p)
}

pub fn fingerprint(der: &[u8]) -> String {
    Sha256::digest(der)
        .iter()
        .map(|b| format!("{b:02X}"))
        .collect::<Vec<_>>()
        .join(":")
}

fn pem_encode(label: &str, der: &[u8]) -> String {
    use base64::Engine;
    let b64 = base64::engine::general_purpose::STANDARD.encode(der);
    let body: Vec<&str> = b64
        .as_bytes()
        .chunks(64)
        .map(|c| std::str::from_utf8(c).unwrap())
        .collect();
    format!(
        "-----BEGIN {label}-----\n{}\n-----END {label}-----\n",
        body.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn issues_chain_for_host_and_ips() {
        let key = KeyPair::generate().unwrap();
        let params = ca_params("SyncTa Test CA", "TESTPC").unwrap();
        let ca = params.self_signed(&key).unwrap();
        let skey = KeyPair::generate().unwrap();
        let cert = server_params("TESTPC", &[Ipv4Addr::new(192, 168, 1, 20)])
            .unwrap()
            .signed_by(&skey, &Issuer::from_params(&params, &key))
            .unwrap();
        assert!(cert.pem().contains("BEGIN CERTIFICATE"));
        assert_eq!(fingerprint(ca.der()).len(), 32 * 3 - 1);
    }

    /// Run once, before upgrading rcgen, to record a CA as the old version made it:
    /// `cargo test -- --ignored write_rcgen_fixture`. The key belongs to a throwaway test CA
    /// ("FIXTURE"), not to anyone's real pairing.
    #[test]
    #[ignore = "creates src/testdata; run once by hand"]
    fn write_rcgen_fixture() {
        let key = KeyPair::generate().unwrap();
        let ca = ca_params("SyncTa Local CA (FIXTURE)", "FIXTURE")
            .unwrap()
            .self_signed(&key)
            .unwrap();
        let dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src/testdata");
        fs::create_dir_all(&dir).unwrap();
        fs::write(dir.join("fixture-ca-key.txt"), key.serialize_pem()).unwrap();
        fs::write(dir.join("fixture-ca-rcgen-0.13.der"), ca.der()).unwrap();
    }

    /// The key identifier stored after an extension's OID (SKI: 55 1D 0E, AKI: 55 1D 23).
    fn key_id(der: &[u8], oid: [u8; 3]) -> Vec<u8> {
        let at = der
            .windows(3)
            .position(|w| w == oid)
            .expect("extension present")
            + 3;
        let mut i = at;
        if der[i] == 0x01 {
            i += 3; // "critical" BOOLEAN
        }
        assert_eq!(der[i], 0x04, "extension value is an OCTET STRING");
        i += 2;
        // SKI: OCTET STRING keyId. AKI: SEQUENCE { [0] keyId }.
        if der[i] == 0x30 {
            i += 2;
        }
        let len = der[i + 1] as usize;
        der[i + 2..i + 2 + len].to_vec()
    }

    /// Phones trust the CA certificate that was created when they paired (possibly by an older rcgen).
    /// Every start re-creates the issuer from the saved key, so certificates it signs must still chain
    /// to that original certificate, name constraints included.
    #[test]
    fn certificates_chain_to_a_ca_created_by_rcgen_0_13() {
        use rustls_pki_types::{CertificateDer, ServerName, UnixTime};
        let key = KeyPair::from_pem(include_str!("testdata/fixture-ca-key.txt")).unwrap();
        let installed: &[u8] = include_bytes!("testdata/fixture-ca-rcgen-0.13.der");
        let params = ca_params("SyncTa Local CA (FIXTURE)", "FIXTURE").unwrap();
        let server_key = KeyPair::generate().unwrap();
        let server = server_params("FIXTURE", &[Ipv4Addr::new(192, 168, 1, 20)])
            .unwrap()
            .signed_by(&server_key, &Issuer::from_params(&params, &key))
            .unwrap();

        const SKI: [u8; 3] = [0x55, 0x1D, 0x0E];
        const AKI: [u8; 3] = [0x55, 0x1D, 0x23];
        assert_eq!(key_id(server.der(), AKI), key_id(installed, SKI));

        let anchor_der = CertificateDer::from(installed.to_vec());
        let anchor = webpki::anchor_from_trusted_cert(&anchor_der).unwrap();
        let server_der = CertificateDer::from(server.der().to_vec());
        let cert = webpki::EndEntityCert::try_from(&server_der).unwrap();
        cert.verify_for_usage(
            webpki::ALL_VERIFICATION_ALGS,
            &[anchor],
            &[],
            UnixTime::now(),
            webpki::KeyUsage::server_auth(),
            None,
            None,
        )
        .expect("server certificate chains to the original CA");
        for name in ["fixture.local", "192.168.1.20"] {
            cert.verify_is_valid_for_subject_name(&ServerName::try_from(name).unwrap())
                .expect(name);
        }
    }

    #[test]
    fn regenerated_ca_keeps_same_subject_and_key() {
        let key = KeyPair::generate().unwrap();
        let a = ca_params("SyncTa Local CA (X)", "X")
            .unwrap()
            .self_signed(&key)
            .unwrap();
        let b = ca_params("SyncTa Local CA (X)", "X")
            .unwrap()
            .self_signed(&key)
            .unwrap();
        // Same key and parameters => same identity: subject key identifier (and subject, checked by
        // certificates_chain_to_a_ca_created_by_rcgen_0_13 against a certificate from an older rcgen).
        const SKI: [u8; 3] = [0x55, 0x1D, 0x0E];
        assert_eq!(key_id(a.der(), SKI), key_id(b.der(), SKI));
    }
}
