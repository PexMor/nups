//! Minimal async client for the NUT `upsd` line protocol.
use anyhow::{Context, Result, anyhow, bail};
use std::collections::HashMap;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};
use tokio::net::TcpStream;
use tokio::sync::Mutex;
use tokio::time::timeout;

const CONNECT_TIMEOUT: Duration = Duration::from_secs(3);
const IO_TIMEOUT: Duration = Duration::from_secs(4);

/// Undo NUT's quoting: `\"` and `\\` inside a quoted string.
pub fn unquote(s: &str) -> String {
    let s = s.trim();
    let s = s.strip_prefix('"').and_then(|x| x.strip_suffix('"')).unwrap_or(s);
    let mut out = String::with_capacity(s.len());
    let mut it = s.chars();
    while let Some(c) = it.next() {
        if c == '\\' {
            if let Some(n) = it.next() {
                out.push(n);
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// Parse `VAR <ups> <name> "<value>"` lines (also used for `CMD <ups> <name>`).
pub fn parse_list_line(kind: &str, ups: &str, line: &str) -> Option<(String, String)> {
    let rest = line.strip_prefix(kind)?.strip_prefix(' ')?;
    let rest = rest.strip_prefix(ups)?.strip_prefix(' ')?;
    match rest.split_once(' ') {
        Some((name, val)) => Some((name.to_string(), unquote(val))),
        None => Some((rest.to_string(), String::new())),
    }
}

pub struct NutClient {
    addr: String,
    ups: String,
    conn: Mutex<Option<BufReader<TcpStream>>>,
}

type Conn = BufReader<TcpStream>;

async fn connect(addr: &str) -> Result<Conn> {
    let s = timeout(CONNECT_TIMEOUT, TcpStream::connect(addr))
        .await
        .context("connect timed out")?
        .with_context(|| format!("connect {addr}"))?;
    s.set_nodelay(true).ok();
    Ok(BufReader::new(s))
}

async fn send(c: &mut Conn, line: &str) -> Result<()> {
    timeout(IO_TIMEOUT, async {
        c.get_mut().write_all(format!("{line}\n").as_bytes()).await?;
        c.get_mut().flush().await
    })
    .await
    .context("write timed out")??;
    Ok(())
}

async fn read_line(c: &mut Conn) -> Result<String> {
    let mut l = String::new();
    let n = timeout(IO_TIMEOUT, c.read_line(&mut l))
        .await
        .context("upsd did not answer (timed out)")??;
    if n == 0 {
        bail!("upsd closed the connection");
    }
    Ok(l.trim_end().to_string())
}

fn check_err(line: &str) -> Result<()> {
    if let Some(e) = line.strip_prefix("ERR ") {
        bail!("upsd error: {e}");
    }
    Ok(())
}

async fn list(c: &mut Conn, what: &str, ups: &str) -> Result<Vec<String>> {
    send(c, &format!("LIST {what} {ups}")).await?;
    let first = read_line(c).await?;
    check_err(&first)?;
    if first != format!("BEGIN LIST {what} {ups}") {
        bail!("unexpected reply: {first}");
    }
    let end = format!("END LIST {what} {ups}");
    let mut out = Vec::new();
    loop {
        let l = read_line(c).await?;
        if l == end {
            return Ok(out);
        }
        check_err(&l)?;
        out.push(l);
    }
}

impl NutClient {
    pub fn new(addr: String, ups: String) -> Self {
        Self { addr, ups, conn: Mutex::new(None) }
    }

    pub fn ups(&self) -> &str {
        &self.ups
    }

    async fn with_conn<T, F>(&self, f: F) -> Result<T>
    where
        F: for<'a> FnOnce(&'a mut Conn) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<T>> + Send + 'a>>,
    {
        let mut g = self.conn.lock().await;
        if g.is_none() {
            *g = Some(connect(&self.addr).await?);
        }
        let r = f(g.as_mut().unwrap()).await;
        if r.is_err() {
            *g = None; // reconnect next time
        }
        r
    }

    pub async fn vars(&self) -> Result<HashMap<String, String>> {
        let ups = self.ups.clone();
        self.with_conn(move |c| {
            Box::pin(async move {
                let lines = list(c, "VAR", &ups).await?;
                Ok(lines
                    .iter()
                    .filter_map(|l| parse_list_line("VAR", &ups, l))
                    .collect())
            })
        })
        .await
    }

    pub async fn commands(&self) -> Result<Vec<String>> {
        let ups = self.ups.clone();
        self.with_conn(move |c| {
            Box::pin(async move {
                let lines = list(c, "CMD", &ups).await?;
                Ok(lines
                    .iter()
                    .filter_map(|l| parse_list_line("CMD", &ups, l))
                    .map(|(n, _)| n)
                    .collect())
            })
        })
        .await
    }

    /// Run an instant command on a dedicated, authenticated connection.
    pub async fn instcmd(&self, cmd: &str, user: &str, pass: &str) -> Result<()> {
        if cmd.chars().any(|c| c.is_whitespace() || c.is_control()) {
            bail!("invalid command name");
        }
        let mut c = connect(&self.addr).await?;
        for line in [
            format!("USERNAME {user}"),
            format!("PASSWORD {pass}"),
            format!("INSTCMD {} {cmd}", self.ups),
        ] {
            send(&mut c, &line).await?;
            let r = read_line(&mut c).await?;
            if r != "OK" {
                return Err(anyhow!("upsd refused: {}", r.strip_prefix("ERR ").unwrap_or(&r)));
            }
        }
        send(&mut c, "LOGOUT").await.ok();
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::io::AsyncReadExt;
    use tokio::net::TcpListener;

    #[test]
    fn parses_var_lines() {
        assert_eq!(
            parse_list_line("VAR", "ups", r#"VAR ups device.model "VP1600ELCD""#),
            Some(("device.model".into(), "VP1600ELCD".into()))
        );
        assert_eq!(
            parse_list_line("VAR", "ups", r#"VAR ups ups.serial "  ""#).unwrap().1.trim(),
            ""
        );
        assert_eq!(
            parse_list_line("VAR", "ups", r#"VAR ups ups.mfr "a \"b\" \\ c""#).unwrap().1,
            r#"a "b" \ c"#
        );
        assert_eq!(
            parse_list_line("CMD", "ups", "CMD ups test.battery.stop"),
            Some(("test.battery.stop".into(), String::new()))
        );
        assert_eq!(parse_list_line("VAR", "ups", "VAR other x \"1\""), None);
    }

    async fn fake(reply: &'static str) -> String {
        let l = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let addr = l.local_addr().unwrap().to_string();
        tokio::spawn(async move {
            loop {
                let (mut s, _) = l.accept().await.unwrap();
                tokio::spawn(async move {
                    let mut b = [0u8; 256];
                    let _ = s.read(&mut b).await;
                    if !reply.is_empty() {
                        let _ = s.write_all(reply.as_bytes()).await;
                    }
                    // else: accept and stay silent (hung upsd)
                    tokio::time::sleep(Duration::from_secs(30)).await;
                });
            }
        });
        addr
    }

    #[tokio::test]
    async fn lists_vars_from_fake_upsd() {
        let addr = fake("BEGIN LIST VAR ups\nVAR ups ups.status \"OL\"\nVAR ups battery.charge \"100\"\nEND LIST VAR ups\n").await;
        let c = NutClient::new(addr, "ups".into());
        let v = c.vars().await.unwrap();
        assert_eq!(v["ups.status"], "OL");
        assert_eq!(v["battery.charge"], "100");
    }

    #[tokio::test]
    async fn err_reply_is_reported() {
        let addr = fake("ERR UNKNOWN-UPS\n").await;
        let c = NutClient::new(addr, "ups".into());
        let e = c.vars().await.unwrap_err().to_string();
        assert!(e.contains("UNKNOWN-UPS"), "{e}");
    }

    #[tokio::test]
    async fn silent_upsd_times_out() {
        let addr = fake("").await;
        let c = NutClient::new(addr, "ups".into());
        let t = std::time::Instant::now();
        assert!(c.vars().await.is_err());
        assert!(t.elapsed() < Duration::from_secs(6));
    }
}
