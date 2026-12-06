//! Shared native HTTP client configuration.
//!
//! Desktop requests use the operating system's certificate verifier so roots
//! installed by administrators, corporate proxies, and security software are
//! honoured without weakening TLS verification.

#![cfg(not(target_arch = "wasm32"))]

use std::time::Duration;
use ureq::tls::{RootCerts, TlsConfig};

/// The User-Agent the application's own HTTP requests send.
pub const USER_AGENT: &str = concat!("OpenCADStudio/", env!("OCS_APP_VERSION"));

pub fn agent(timeout: Duration) -> ureq::Agent {
    // The Android platform verifier needs its Java half, which a native
    // activity does not ship: there every request failed, so the Start page
    // never loaded its videos or supporters. The bundled roots stand in.
    let roots = if cfg!(target_os = "android") {
        RootCerts::WebPki
    } else {
        RootCerts::PlatformVerifier
    };
    let tls = TlsConfig::builder().root_certs(roots).build();
    ureq::Agent::config_builder()
        .timeout_global(Some(timeout))
        .tls_config(tls)
        .build()
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn agent_uses_platform_verifier_without_disabling_tls() {
        let agent = agent(Duration::from_secs(1));
        let tls = agent.config().tls_config();

        assert!(matches!(tls.root_certs(), &RootCerts::PlatformVerifier));
        assert!(!tls.disable_verification());
    }
}
