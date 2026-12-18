//! HTTP through the system `curl`, so Switcheroo needs no HTTP dependency.
//! Headers and bodies reach it on stdin as a config file: they hold tokens,
//! which would be visible to other users on its command line.

use std::fmt;
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Debug, PartialEq)]
pub enum Error {
    /// No connection to the server: offline, or the server is down.
    Connect(String),
    /// The server answered with an error status.
    Status {
        code: u16,
        body: Vec<u8>,
    },
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Error::Connect(err) | Error::Other(err) => write!(f, "{err}"),
            Error::Status { code, .. } => write!(f, "the server answered HTTP {code}"),
        }
    }
}

/// GETs `url` with the given headers.
pub fn get(url: &str, headers: &[(&str, &str)]) -> Result<Vec<u8>, Error> {
    run(url, &headers_config(headers))
}

/// POSTs the JSON text `body` to `url`.
pub fn post_json(url: &str, body: &str) -> Result<Vec<u8>, Error> {
    let mut config = headers_config(&[("Content-Type", "application/json")]);
    config.push_str(&format!("data-raw = {}\n", quote(body)));
    run(url, &config)
}

fn run(url: &str, config: &str) -> Result<Vec<u8>, Error> {
    let failed = |err: std::io::Error| Error::Other(format!("running curl: {err}"));
    let mut child = Command::new("curl")
        .args(["--silent", "--show-error", "--max-time", "10"])
        // Adds the status as a last line after the body.
        .args(["--write-out", "\\n%{http_code}"])
        .args(["--config", "-", url])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(failed)?;
    child
        .stdin
        .take()
        .expect("stdin is piped")
        .write_all(config.as_bytes())
        .map_err(failed)?;
    let output = child.wait_with_output().map_err(failed)?;
    if !output.status.success() {
        let err = String::from_utf8_lossy(&output.stderr);
        let err = err.trim().trim_start_matches("curl: ").to_string();
        return Err(match output.status.code() {
            // Proxy or host not found, connection refused, timeout.
            Some(5 | 6 | 7 | 28) => Error::Connect(err),
            _ => Error::Other(err),
        });
    }
    split_status(output.stdout)
}

/// The body of `curl`'s output, which ends with the HTTP status on its own line.
fn split_status(mut output: Vec<u8>) -> Result<Vec<u8>, Error> {
    let status = output
        .iter()
        .rposition(|&byte| byte == b'\n')
        .and_then(|end| {
            let code = std::str::from_utf8(&output[end + 1..]).ok()?.parse().ok()?;
            Some((end, code))
        });
    let Some((end, code)) = status else {
        return Err(Error::Other("curl reported no HTTP status".into()));
    };
    output.truncate(end);
    match code {
        200..=299 => Ok(output),
        _ => Err(Error::Status { code, body: output }),
    }
}

fn headers_config(headers: &[(&str, &str)]) -> String {
    headers
        .iter()
        .map(|(name, value)| format!("header = {}\n", quote(&format!("{name}: {value}"))))
        .collect()
}

/// `text` as a quoted value in a `curl` config.
fn quote(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn config_quotes_values() {
        assert_eq!(
            headers_config(&[("Authorization", r#"Bearer a"b\c"#)]),
            "header = \"Authorization: Bearer a\\\"b\\\\c\"\n"
        );
    }

    #[test]
    fn splits_the_status_from_the_body() {
        assert_eq!(split_status(b"a\nb\n200".to_vec()), Ok(b"a\nb".to_vec()));
        assert_eq!(
            split_status(b"no\n404".to_vec()),
            Err(Error::Status {
                code: 404,
                body: b"no".to_vec()
            })
        );
        assert!(matches!(split_status(b"".to_vec()), Err(Error::Other(_))));
    }
}
