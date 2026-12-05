//! Shared helpers: a throwaway RSA key, a fake service account and mock FCM/OAuth servers.
#![allow(dead_code)]

use std::sync::OnceLock;

use base64::Engine;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use laravel_fcm::{ClientConfig, FcmClient};
use rsa::pkcs1v15::{Signature, VerifyingKey};
use rsa::pkcs8::{EncodePrivateKey, LineEnding};
use rsa::sha2::Sha256;
use rsa::signature::Verifier;
use rsa::{RsaPrivateKey, RsaPublicKey};
use serde_json::{Value, json};
use wiremock::matchers::{method, path};
use wiremock::{Mock, MockServer, ResponseTemplate};

pub const PROJECT: &str = "test-project";
pub const EMAIL: &str = "fcm@test-project.iam.gserviceaccount.com";
pub const TOKEN_URI: &str = "https://oauth2.googleapis.com/token";
pub const ACCESS_TOKEN: &str = "ya29.test-access-token";

fn keys() -> &'static (String, RsaPublicKey) {
    static KEYS: OnceLock<(String, RsaPublicKey)> = OnceLock::new();

    KEYS.get_or_init(|| {
        let private = RsaPrivateKey::new(&mut rand::thread_rng(), 2048).expect("generate a throwaway RSA key");
        let pem = private
            .to_pkcs8_pem(LineEnding::LF)
            .expect("encode the key as PKCS#8")
            .to_string();

        (pem, private.to_public_key())
    })
}

/// A service account key file for the throwaway key.
pub fn service_account_json() -> String {
    json!({
        "type": "service_account",
        "project_id": PROJECT,
        "private_key_id": "key-id-1",
        "private_key": keys().0,
        "client_email": EMAIL,
        "token_uri": TOKEN_URI,
    })
    .to_string()
}

/// A client whose token endpoint and send endpoint are the mock server.
pub fn client(server: &MockServer) -> FcmClient {
    FcmClient::new(config(server)).expect("build the client")
}

pub fn config(server: &MockServer) -> ClientConfig {
    ClientConfig::from_json(service_account_json())
        .api_url(server.uri())
        .token_url(format!("{}/token", server.uri()))
}

pub fn token_response(expires_in: u64) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({
        "access_token": ACCESS_TOKEN,
        "expires_in": expires_in,
        "token_type": "Bearer",
    }))
}

/// Mount the token endpoint; it must be called `times` times.
pub async fn mount_token(server: &MockServer, expires_in: u64, times: u64) {
    Mock::given(method("POST"))
        .and(path("/token"))
        .respond_with(token_response(expires_in))
        .expect(times)
        .mount(server)
        .await;
}

pub fn send_path() -> String {
    format!("/v1/projects/{PROJECT}/messages:send")
}

pub fn ok_response(id: &str) -> ResponseTemplate {
    ResponseTemplate::new(200).set_body_json(json!({ "name": format!("projects/{PROJECT}/messages/{id}") }))
}

/// An FCM v1 error answer, shaped like the documented REST error response.
pub fn fcm_error(status: u16, canonical: &str, code: &str, message: &str) -> ResponseTemplate {
    ResponseTemplate::new(status).set_body_json(json!({
        "error": {
            "code": status,
            "message": message,
            "status": canonical,
            "details": [{
                "@type": "type.googleapis.com/google.firebase.fcm.v1.FcmError",
                "errorCode": code,
            }],
        }
    }))
}

pub fn percent_decode(text: &str) -> String {
    let bytes = text.replace('+', " ").into_bytes();
    let mut out = Vec::new();
    let mut index = 0;

    while index < bytes.len() {
        if bytes[index] == b'%' && index + 2 < bytes.len() {
            let hex = std::str::from_utf8(&bytes[index + 1..index + 3]).unwrap_or("00");
            out.push(u8::from_str_radix(hex, 16).unwrap_or(b'?'));
            index += 3;
        } else {
            out.push(bytes[index]);
            index += 1;
        }
    }

    String::from_utf8(out).expect("utf-8 form body")
}

/// A form field of a recorded request.
pub fn form_field(body: &[u8], name: &str) -> Option<String> {
    String::from_utf8_lossy(body).split('&').find_map(|pair| {
        let (key, value) = pair.split_once('=')?;

        (key == name).then(|| percent_decode(value))
    })
}

/// Split a JWT into its decoded header and claims and check its RS256 signature.
pub fn verify_jwt(jwt: &str) -> (Value, Value) {
    let parts: Vec<&str> = jwt.split('.').collect();

    assert_eq!(parts.len(), 3, "a JWT has three parts");

    let decode = |part: &str| URL_SAFE_NO_PAD.decode(part).expect("base64url part");
    let header: Value = serde_json::from_slice(&decode(parts[0])).expect("JSON header");
    let claims: Value = serde_json::from_slice(&decode(parts[1])).expect("JSON claims");
    let signature = Signature::try_from(decode(parts[2]).as_slice()).expect("signature bytes");
    let verifier = VerifyingKey::<Sha256>::new(keys().1.clone());

    verifier
        .verify(format!("{}.{}", parts[0], parts[1]).as_bytes(), &signature)
        .expect("the RS256 signature verifies with the public key");

    (header, claims)
}

/// The JSON body of the n-th request received on a path.
pub async fn request_json(server: &MockServer, request_path: &str, index: usize) -> Value {
    let requests = server.received_requests().await.unwrap_or_default();
    let request = requests
        .iter()
        .filter(|request| request.url.path() == request_path)
        .nth(index)
        .expect("a recorded request");

    serde_json::from_slice(&request.body).expect("JSON request body")
}
