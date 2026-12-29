use crate::locale::tr;
use std::io;
use windows_sys::Win32::{
    Foundation::CRYPT_E_NOT_FOUND,
    Security::Cryptography::{CertCloseStore, CertEnumCertificatesInStore, CertOpenSystemStoreW},
};

pub fn tls_config() -> Result<ureq::tls::TlsConfig, String> {
    let roots = windows_roots().map_err(|error| {
        format!(
            "{}: {error}",
            tr("Корневые сертификаты Windows", "Windows root certificates")
        )
    })?;
    Ok(ureq::tls::TlsConfig::builder().root_certs(roots).build())
}

fn windows_roots() -> io::Result<ureq::tls::RootCerts> {
    let store = unsafe { CertOpenSystemStoreW(0, windows_sys::w!("ROOT")) };
    if store.is_null() {
        return Err(io::Error::last_os_error());
    }
    let mut roots = Vec::new();
    let mut context = std::ptr::null();
    loop {
        // Enumeration frees the previous context, so copy its DER before advancing.
        context = unsafe { CertEnumCertificatesInStore(store, context) };
        if context.is_null() {
            let error = io::Error::last_os_error();
            unsafe { CertCloseStore(store, 0) };
            if error.raw_os_error() != Some(CRYPT_E_NOT_FOUND) {
                return Err(error);
            }
            if roots.is_empty() {
                return Err(io::Error::other(tr(
                    "Хранилище корневых сертификатов пусто",
                    "The root certificate store is empty",
                )));
            }
            return Ok(roots.into());
        }
        let der = unsafe {
            std::slice::from_raw_parts((*context).pbCertEncoded, (*context).cbCertEncoded as usize)
        };
        roots.push(ureq::tls::Certificate::from_der(der).to_owned());
    }
}
