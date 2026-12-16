//! Tests de integración de `display00_core::update` (solo lógica pura: sin red ni instalaciones).
//!
//! Las constantes minisign se generaron con una clave de PRUEBA desechable (`minisign -G -W`);
//! la clave secreta no se conserva y no tiene relación con la clave de empaquetado real.

use display00_core::update::*;

const TEST_PUB: &str = "RWSawDaFv7FqRw6pH4dMG+ACqgn+/qM1cbE26PSe0XmpbPG4BYkb40Tb";
const TEST_PUB_FILE: &str = "untrusted comment: minisign public key 476AB1BF8536C09A\nRWSawDaFv7FqRw6pH4dMG+ACqgn+/qM1cbE26PSe0XmpbPG4BYkb40Tb\n";
const OTHER_PUB: &str = "RWTHK7Pvtwsgu2DR5UfYbx9jZ83mZ+IHysiDhZn1rfwKptvokQ15oer9";
const SUMS: &[u8] = b"abc  file\n";
const SIG: &str = "untrusted comment: signature from minisign secret key\nRUSawDaFv7FqR4ejU7yX6TvVrRALHbezuFT9OLfD0/FN+Z+hTI60yKjo1JksGzv6p7hopt9MkcQrOnk120PXJlXFN69NWO8PQgM=\ntrusted comment: timestamp:1796911838\tfile:SUMS\thashed\n3vv95nMwRdvExbfRAC4qN0TucydDheJlgHwvxce/qofvmsF7cmiw0vcQZBklS9zBPIb43KMPr6ZlMAryCumSAg==\n";

// ---------- parse_version ----------

#[test]
fn parse_version_with_and_without_v() {
    assert_eq!(parse_version("0.3.0"), Some((0, 3, 0)));
    assert_eq!(parse_version("v0.3.0"), Some((0, 3, 0)));
    assert_eq!(parse_version("v10.20.300"), Some((10, 20, 300)));
}

#[test]
fn parse_version_garbage_is_none() {
    for s in [
        "", "v", "abc", "1", "1.2", "1.2.x", "1..3", "-1.0.0", "1.2.3.4", "a.b.c", "v v1.0.0",
    ] {
        assert_eq!(parse_version(s), None, "{s:?}");
    }
}

#[test]
fn parse_version_overflow_is_none() {
    assert_eq!(parse_version("99999999999.0.0"), None);
}

#[test]
fn parse_version_tolerates_surrounding_whitespace_or_none() {
    // Contrato no especifica: solo exigimos que no entre en pánico.
    let _ = parse_version(" 0.3.0\n");
}

// ---------- is_newer ----------

#[test]
fn is_newer_numeric_not_lexicographic() {
    assert!(is_newer("0.10.0", "0.9.9"));
    assert!(!is_newer("0.9.9", "0.10.0"));
    assert!(is_newer("1.0.0", "0.99.99"));
    assert!(is_newer("0.3.1", "0.3.0"));
    assert!(is_newer("0.4.0", "0.3.9"));
}

#[test]
fn is_newer_equal_is_false() {
    assert!(!is_newer("0.3.0", "0.3.0"));
    assert!(!is_newer("v0.3.0", "0.3.0"));
    assert!(!is_newer("0.3.0", "v0.3.0"));
}

#[test]
fn is_newer_mixed_v_prefix() {
    assert!(is_newer("v0.4.0", "0.3.0"));
    assert!(is_newer("0.4.0", "v0.3.0"));
}

#[test]
fn is_newer_garbage_is_false() {
    assert!(!is_newer("garbage", "0.3.0"));
    assert!(!is_newer("0.3.0", "garbage"));
    assert!(!is_newer("", ""));
    assert!(!is_newer("nightly", "dev"));
}

#[test]
fn is_newer_prerelease_does_not_panic() {
    // Graceful: cualquier resultado es válido, pero una prerelease igual a la actual no es "más nueva".
    let _ = is_newer("0.4.0-rc1", "0.3.0");
    let _ = is_newer("0.3.0", "0.4.0-rc1");
    assert!(!is_newer("0.3.0-rc1", "0.3.0"));
    assert!(!is_newer("0.3.0", "0.3.0"));
}

#[test]
fn parse_version_prerelease_graceful() {
    // Debe ser None (rechazo) o la versión base; nunca pánico.
    let r = parse_version("0.4.0-rc1");
    assert!(r.is_none() || r == Some((0, 4, 0)), "{r:?}");
}

// ---------- asset_name ----------

#[test]
fn asset_names_per_kind() {
    assert_eq!(
        asset_name(InstallKind::Deb, "0.3.0").as_deref(),
        Some("Display00_0.3.0_amd64.deb")
    );
    assert_eq!(
        asset_name(InstallKind::Rpm, "0.3.0").as_deref(),
        Some("Display00-0.3.0-1.x86_64.rpm")
    );
    assert_eq!(
        asset_name(InstallKind::AppImage, "0.3.0").as_deref(),
        Some("Display00_0.3.0_amd64.AppImage")
    );
    assert_eq!(
        asset_name(InstallKind::Local, "0.3.0").as_deref(),
        Some("display00-0.3.0-linux-x86_64.tar.gz")
    );
}

#[test]
fn asset_names_strip_v_prefix() {
    for k in [
        InstallKind::Deb,
        InstallKind::Rpm,
        InstallKind::AppImage,
        InstallKind::Local,
    ] {
        assert_eq!(asset_name(k, "v1.2.3"), asset_name(k, "1.2.3"), "{k:?}");
        assert!(!asset_name(k, "v1.2.3").unwrap().contains("v1.2.3"));
    }
}

#[test]
fn asset_names_none_for_unmanaged_kinds() {
    for k in [InstallKind::Nix, InstallKind::Dev] {
        assert_eq!(asset_name(k, "0.3.0"), None, "{k:?}");
    }
}

// ---------- InstallKind ----------

#[test]
fn install_kind_serializes_camel_case() {
    // serde_json está en las dependencias de display00-core.
    let j = |k| serde_json::to_string(&k).unwrap();
    assert_eq!(j(InstallKind::Deb), "\"deb\"");
    assert_eq!(j(InstallKind::AppImage), "\"appImage\"");
    assert_eq!(j(InstallKind::Local), "\"local\"");
    assert_eq!(j(InstallKind::Pacman), "\"pacman\"");
    assert_eq!(j(InstallKind::Nix), "\"nix\"");
    assert_eq!(j(InstallKind::NixSelf), "\"nixSelf\"");
    assert_eq!(j(InstallKind::Dev), "\"dev\"");
    assert_eq!(j(InstallKind::Rpm), "\"rpm\"");
}

// ---------- parse_sums ----------

const H1: &str = "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855";
const H2: &str = "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad";

#[test]
fn parse_sums_two_spaces() {
    let t = format!("{H1}  a.deb\n{H2}  b.rpm\n");
    assert_eq!(
        parse_sums(&t),
        vec![
            ("a.deb".to_string(), H1.to_string()),
            ("b.rpm".to_string(), H2.to_string())
        ]
    );
}

#[test]
fn parse_sums_single_space_and_binary_marker() {
    let t = format!("{H1} a.deb\n{H2} *b.rpm\n{H1}  *c.tar.gz\n");
    assert_eq!(
        parse_sums(&t),
        vec![
            ("a.deb".to_string(), H1.to_string()),
            ("b.rpm".to_string(), H2.to_string()),
            ("c.tar.gz".to_string(), H1.to_string()),
        ]
    );
}

#[test]
fn parse_sums_lowercases_hash() {
    let t = format!("{}  a.deb\n", H1.to_uppercase());
    assert_eq!(parse_sums(&t), vec![("a.deb".to_string(), H1.to_string())]);
}

#[test]
fn parse_sums_ignores_blank_and_malformed() {
    let t = format!(
        "\n   \nnot a sums line\n{H1}\nzzzz  nothex.deb\n{H1}  ok.deb\n\n12345  short.deb\n"
    );
    assert_eq!(parse_sums(&t), vec![("ok.deb".to_string(), H1.to_string())]);
}

#[test]
fn parse_sums_empty_and_crlf() {
    assert!(parse_sums("").is_empty());
    assert!(parse_sums("\n\n").is_empty());
    let t = format!("{H1}  a.deb\r\n{H2}  b.rpm\r\n");
    assert_eq!(
        parse_sums(&t),
        vec![
            ("a.deb".to_string(), H1.to_string()),
            ("b.rpm".to_string(), H2.to_string())
        ]
    );
}

#[test]
fn parse_sums_no_trailing_newline() {
    let t = format!("{H1}  a.deb");
    assert_eq!(parse_sums(&t), vec![("a.deb".to_string(), H1.to_string())]);
}

#[test]
fn parse_sums_filename_with_spaces() {
    let t = format!("{H1}  my file.deb\n");
    assert_eq!(
        parse_sums(&t),
        vec![("my file.deb".to_string(), H1.to_string())]
    );
}

// ---------- verify_sums_signature ----------

#[test]
fn signature_valid_ok() {
    assert_eq!(verify_sums_signature(SUMS, SIG, TEST_PUB), Ok(()));
}

#[test]
fn signature_valid_with_pubkey_file_format() {
    assert_eq!(verify_sums_signature(SUMS, SIG, TEST_PUB_FILE), Ok(()));
}

#[test]
fn signature_tampered_content_err() {
    assert!(verify_sums_signature(b"abd  file\n", SIG, TEST_PUB).is_err());
    assert!(verify_sums_signature(b"abc  file", SIG, TEST_PUB).is_err());
    assert!(verify_sums_signature(b"", SIG, TEST_PUB).is_err());
    assert!(verify_sums_signature(b"abc  file\nextra  evil\n", SIG, TEST_PUB).is_err());
}

#[test]
fn signature_wrong_key_err() {
    assert!(verify_sums_signature(SUMS, SIG, OTHER_PUB).is_err());
}

#[test]
fn signature_malformed_sig_err() {
    assert!(verify_sums_signature(SUMS, "", TEST_PUB).is_err());
    assert!(verify_sums_signature(SUMS, "garbage", TEST_PUB).is_err());
    assert!(
        verify_sums_signature(SUMS, "untrusted comment: x\n!!!notbase64!!!\n", TEST_PUB).is_err()
    );
    // Truncada.
    let cut = &SIG[..SIG.len() / 2];
    assert!(verify_sums_signature(SUMS, cut, TEST_PUB).is_err());
}

#[test]
fn signature_tampered_sig_err() {
    let bad = SIG.replace("RUSawDaFv7FqR4ej", "RUSawDaFv7FqR4eX");
    assert_ne!(bad, SIG);
    assert!(verify_sums_signature(SUMS, &bad, TEST_PUB).is_err());
}

#[test]
fn signature_malformed_pubkey_err() {
    assert!(verify_sums_signature(SUMS, SIG, "").is_err());
    assert!(verify_sums_signature(SUMS, SIG, "not a key").is_err());
}
