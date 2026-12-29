//! Windows integrated authentication: answers `Negotiate` / `NTLM` challenges with the
//! signed-in user's credentials, through SSPI. No user name or password is ever configured.

use crate::error::{AppError, AppResult};
use crate::model::ErrorKind;
use base64::Engine;
use url::{Origin, Url};

const NEGOTIATE: &str = "Negotiate";
const NTLM: &str = "NTLM";
/// Shown in place of the token in recorded request headers and history.
const RECORDED_TOKEN: &str = "<Windows credentials>";
/// Kerberos takes one leg and NTLM two; anything past this is a server that never accepts.
const MAXIMUM_LEGS: usize = 6;

fn error(detail: impl Into<String>) -> AppError {
    AppError::detail(ErrorKind::Configuration, "auth", detail)
}

/// A `WWW-Authenticate` challenge this module can answer.
#[derive(Debug, PartialEq)]
struct Challenge {
    scheme: &'static str,
    token: Option<Vec<u8>>,
}

/// Picks the `Negotiate` challenge, or `NTLM` when the server offers only that.
fn challenge<'a>(values: impl Iterator<Item = &'a str>) -> Option<Challenge> {
    let mut found: Option<Challenge> = None;
    for value in values {
        let value = value.trim();
        let (scheme, rest) = value.split_once(char::is_whitespace).unwrap_or((value, ""));
        let scheme = if scheme.eq_ignore_ascii_case(NEGOTIATE) {
            NEGOTIATE
        } else if scheme.eq_ignore_ascii_case(NTLM) {
            NTLM
        } else {
            continue;
        };
        if scheme == NEGOTIATE || found.is_none() {
            let token = base64::engine::general_purpose::STANDARD.decode(rest.trim()).ok().filter(|t| !t.is_empty());
            found = Some(Challenge { scheme, token });
        }
    }
    found
}

/// The challenge-response exchange for one request. Credentials are only offered to the
/// origin the request was addressed to, never to an origin reached through a redirect.
pub struct Handshake {
    origin: Option<Origin>,
    host: String,
    negotiation: Option<sspi::Negotiation>,
    pending: Option<String>,
    legs: usize,
}

impl Handshake {
    pub fn new(enabled: bool, url: &Url) -> Self {
        Self {
            origin: enabled.then(|| url.origin()),
            host: url.host_str().unwrap_or_default().to_owned(),
            negotiation: None,
            pending: None,
            legs: 0,
        }
    }

    /// The `Authorization` value for the next attempt, as `(sent, recorded)`.
    pub fn take_authorization(&mut self) -> Option<(String, String)> {
        let sent = self.pending.take()?;
        let scheme = sent.split(' ').next().unwrap_or_default();
        let recorded = format!("{scheme} {RECORDED_TOKEN}");
        Some((sent, recorded))
    }

    /// Called for a `401`. True when the request should be sent again with the next token.
    pub fn answer<'a>(&mut self, url: &Url, challenges: impl Iterator<Item = &'a str>) -> AppResult<bool> {
        let Some(origin) = &self.origin else { return Ok(false) };
        if url.origin() != *origin || self.legs >= MAXIMUM_LEGS {
            return Ok(false);
        }
        let Some(challenge) = challenge(challenges) else { return Ok(false) };
        let token = match self.negotiation.as_mut() {
            None => {
                let mut negotiation = sspi::Negotiation::new(challenge.scheme, &self.host)?;
                let token = negotiation.step(None)?;
                self.negotiation = Some(negotiation);
                token
            }
            Some(negotiation) => match &challenge.token {
                Some(input) if !negotiation.is_complete() && negotiation.scheme() == challenge.scheme => negotiation.step(Some(input))?,
                // A bare challenge after tokens were sent means the server rejected the credentials.
                _ => None,
            },
        };
        let Some(token) = token else { return Ok(false) };
        self.legs += 1;
        self.pending = Some(format!("{} {}", challenge.scheme, base64::engine::general_purpose::STANDARD.encode(token)));
        Ok(true)
    }

    /// Called for any other status, so a later `401` from the same origin starts a new exchange.
    pub fn reset(&mut self) {
        self.negotiation = None;
        self.pending = None;
    }
}

#[cfg(windows)]
mod sspi {
    use super::{AppResult, error};
    use std::ffi::c_void;
    use std::ptr::{null, null_mut};
    use windows_sys::Win32::Foundation::{SEC_E_OK, SEC_I_CONTINUE_NEEDED};
    use windows_sys::Win32::Security::Authentication::Identity::{
        AcquireCredentialsHandleW, DeleteSecurityContext, FreeContextBuffer, FreeCredentialsHandle, ISC_REQ_ALLOCATE_MEMORY,
        ISC_REQ_CONNECTION, InitializeSecurityContextW, SECBUFFER_TOKEN, SECBUFFER_VERSION, SECPKG_CRED_OUTBOUND,
        SECURITY_NATIVE_DREP, SecBuffer, SecBufferDesc,
    };
    use windows_sys::Win32::Security::Credentials::SecHandle;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn failed(function: &str, status: i32) -> crate::error::AppError {
        error(format!("Windows authentication failed: {function} returned 0x{:08X}", status as u32))
    }

    /// One SSPI security context for the signed-in user.
    pub struct Negotiation {
        scheme: &'static str,
        credentials: SecHandle,
        context: Option<SecHandle>,
        target: Vec<u16>,
        complete: bool,
    }

    impl Negotiation {
        pub fn new(scheme: &'static str, host: &str) -> AppResult<Self> {
            let package = wide(scheme);
            let mut credentials = SecHandle { dwLower: 0, dwUpper: 0 };
            let mut expiry = 0i64;
            // SAFETY: every pointer is valid for the call; null authentication data selects the signed-in user.
            let status = unsafe {
                AcquireCredentialsHandleW(
                    null(),
                    package.as_ptr(),
                    SECPKG_CRED_OUTBOUND,
                    null(),
                    null(),
                    None,
                    null(),
                    &mut credentials,
                    &mut expiry,
                )
            };
            if status != SEC_E_OK {
                return Err(failed("AcquireCredentialsHandle", status));
            }
            Ok(Self { scheme, credentials, context: None, target: wide(&format!("HTTP/{host}")), complete: false })
        }

        pub fn scheme(&self) -> &'static str {
            self.scheme
        }

        pub fn is_complete(&self) -> bool {
            self.complete
        }

        /// Feeds the server's token (none on the first leg) and returns the token to send, if any.
        pub fn step(&mut self, input: Option<&[u8]>) -> AppResult<Option<Vec<u8>>> {
            let mut input_buffer = SecBuffer {
                cbBuffer: input.map_or(0, |i| i.len() as u32),
                BufferType: SECBUFFER_TOKEN,
                pvBuffer: input.map_or(null_mut(), |i| i.as_ptr() as *mut c_void),
            };
            let input_description = SecBufferDesc { ulVersion: SECBUFFER_VERSION, cBuffers: 1, pBuffers: &mut input_buffer };
            let mut output_buffer = SecBuffer { cbBuffer: 0, BufferType: SECBUFFER_TOKEN, pvBuffer: null_mut() };
            let mut output_description = SecBufferDesc { ulVersion: SECBUFFER_VERSION, cBuffers: 1, pBuffers: &mut output_buffer };
            let existing = self.context;
            let mut context = existing.unwrap_or(SecHandle { dwLower: 0, dwUpper: 0 });
            let mut attributes = 0u32;
            let mut expiry = 0i64;
            // SAFETY: the buffers outlive the call; SSPI allocates the output token, which is freed below.
            let status = unsafe {
                InitializeSecurityContextW(
                    &self.credentials,
                    existing.as_ref().map_or(null(), |handle| handle as *const SecHandle),
                    self.target.as_ptr(),
                    ISC_REQ_ALLOCATE_MEMORY | ISC_REQ_CONNECTION,
                    0,
                    SECURITY_NATIVE_DREP,
                    if input.is_some() { &input_description } else { null() },
                    0,
                    &mut context,
                    &mut output_description,
                    &mut attributes,
                    &mut expiry,
                )
            };
            let token = if output_buffer.pvBuffer.is_null() {
                None
            } else {
                // SAFETY: SSPI returned `cbBuffer` readable bytes at `pvBuffer`.
                let bytes = unsafe { std::slice::from_raw_parts(output_buffer.pvBuffer as *const u8, output_buffer.cbBuffer as usize) }.to_vec();
                // SAFETY: the buffer was allocated by SSPI because of ISC_REQ_ALLOCATE_MEMORY.
                unsafe { FreeContextBuffer(output_buffer.pvBuffer) };
                Some(bytes).filter(|b| !b.is_empty())
            };
            if status != SEC_E_OK && status != SEC_I_CONTINUE_NEEDED {
                return Err(failed("InitializeSecurityContext", status));
            }
            self.context = Some(context);
            self.complete = status == SEC_E_OK;
            Ok(token)
        }
    }

    impl Drop for Negotiation {
        fn drop(&mut self) {
            // SAFETY: both handles were returned by SSPI and are released exactly once.
            unsafe {
                if let Some(context) = &self.context {
                    DeleteSecurityContext(context);
                }
                FreeCredentialsHandle(&self.credentials);
            }
        }
    }
}

#[cfg(not(windows))]
mod sspi {
    use super::{AppResult, error};

    pub struct Negotiation;

    impl Negotiation {
        pub fn new(_scheme: &'static str, _host: &str) -> AppResult<Self> {
            Err(error("Windows authentication is only available on Windows"))
        }

        pub fn scheme(&self) -> &'static str {
            ""
        }

        pub fn is_complete(&self) -> bool {
            true
        }

        pub fn step(&mut self, _input: Option<&[u8]>) -> AppResult<Option<Vec<u8>>> {
            Ok(None)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn prefers_negotiate_and_decodes_the_token() {
        assert_eq!(challenge(["Basic realm=\"x\""].into_iter()), None);
        assert_eq!(challenge(["NTLM", "Negotiate"].into_iter()), Some(Challenge { scheme: NEGOTIATE, token: None }));
        assert_eq!(challenge(["Bearer", "ntlm"].into_iter()), Some(Challenge { scheme: NTLM, token: None }));
        assert_eq!(challenge(["negotiate AQID"].into_iter()), Some(Challenge { scheme: NEGOTIATE, token: Some(vec![1, 2, 3]) }));
    }

    #[test]
    fn stays_silent_when_disabled_or_on_another_origin() {
        let url = Url::parse("https://a.test/x").unwrap();
        let mut disabled = Handshake::new(false, &url);
        assert!(!disabled.answer(&url, ["Negotiate"].into_iter()).unwrap());
        let mut enabled = Handshake::new(true, &url);
        let other = Url::parse("https://b.test/x").unwrap();
        assert!(!enabled.answer(&other, ["Negotiate"].into_iter()).unwrap());
        assert!(!enabled.answer(&url, ["Basic realm=\"x\""].into_iter()).unwrap());
        assert!(enabled.take_authorization().is_none());
    }

    #[cfg(windows)]
    #[test]
    fn offers_a_token_once_and_records_it_redacted() {
        let url = Url::parse("http://localhost/x").unwrap();
        let mut handshake = Handshake::new(true, &url);
        assert!(handshake.answer(&url, ["Negotiate"].into_iter()).unwrap());
        let (sent, recorded) = handshake.take_authorization().unwrap();
        assert!(sent.starts_with("Negotiate ") && sent.len() > "Negotiate ".len());
        assert_eq!(recorded, "Negotiate <Windows credentials>");
        // A bare challenge after a token was sent means the credentials were rejected.
        assert!(!handshake.answer(&url, ["Negotiate"].into_iter()).unwrap());
    }
}
