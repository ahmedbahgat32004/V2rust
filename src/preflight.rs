//! The pre-flight: walk the layers a connection has to cross, in order, and say
//! which one failed first.
//!
//! This exists because "it does not connect" is five different failures with one
//! symptom, and the only person who can see the machine is him. Each layer is a
//! real request to the real server - no invented numbers, no guessing - and the
//! report names the first layer that failed in a sentence he can act on, rather
//! than a list of five lines he has to sort out himself.
//!
//! Every step is a plain value, so the window can draw one per frame and the
//! diagnostics bundle can print the same block at its top.

use std::net::{SocketAddr, TcpStream};
use std::time::{Duration, Instant};

use crate::lang::{tr_plain, trf_plain};

/// The layers, in the order a connection crosses them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Layer {
    /// The resolver the app uses for names: the two addresses from Settings when
    /// he set them, otherwise the DoH server the settings name.
    Names,
    /// This machine's own resolver, which is what the browser uses.
    SystemResolver,
    /// A TCP connection to the server's address and port.
    Tcp,
    /// The TLS handshake, for a link that asks for one.
    Tls,
    /// The upgrade request the core sends (WebSocket), and the status that comes
    /// back - the layer where a 404 on the path shows up.
    Upgrade,
}

impl Layer {
    /// The layer's name for the diagnostics bundle, which is a file read next
    /// to the code, so it stays English whatever the window is drawing in.
    pub fn name(self) -> &'static str {
        match self {
            Layer::Names => "the DNS used for names",
            Layer::SystemResolver => "this machine's own resolver",
            Layer::Tcp => "the TCP connection to the server",
            Layer::Tls => "the TLS handshake",
            Layer::Upgrade => "the upgrade request to the server",
        }
    }

    /// What the window calls it, unshaped: the sentence it goes into is shaped
    /// once, at the end, and a shaped argument would stop that happening.
    pub fn title(self) -> &'static str {
        match self {
            Layer::Names => tr_plain("the DNS used for names"),
            Layer::SystemResolver => tr_plain("this machine's own resolver"),
            Layer::Tcp => tr_plain("the TCP connection to the server"),
            Layer::Tls => tr_plain("the TLS handshake"),
            Layer::Upgrade => tr_plain("the upgrade request to the server"),
        }
    }
}

/// What one layer came back with.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum State {
    Ok,
    Failed,
    /// Not a layer this server has: no TLS in the link, or a transport with no
    /// upgrade. It is not a failure and it is not silent.
    Skipped,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Step {
    pub layer: Layer,
    pub state: State,
    /// One line, in his words: what answered, or what went wrong.
    pub detail: String,
    /// The system's own words, when the detail is a plain sentence and the
    /// error text behind it is jargon. The bundle carries it; the row does not.
    pub raw: String,
}

impl Step {
    pub fn ok(layer: Layer, detail: impl Into<String>) -> Step {
        Step { layer, state: State::Ok, detail: detail.into(), raw: String::new() }
    }
    pub fn failed(layer: Layer, detail: impl Into<String>) -> Step {
        Step { layer, state: State::Failed, detail: detail.into(), raw: String::new() }
    }
    pub fn skipped(layer: Layer, detail: impl Into<String>) -> Step {
        Step { layer, state: State::Skipped, detail: detail.into(), raw: String::new() }
    }
    /// A failure with the system's own text kept beside it: the sentence is
    /// what the row shows, the raw line is what the diagnostics bundle keeps.
    pub fn failed_raw(layer: Layer, detail: impl Into<String>, raw: impl Into<String>) -> Step {
        Step { layer, state: State::Failed, detail: detail.into(), raw: raw.into() }
    }

    /// One line for the log and the bundle.
    pub fn line(&self) -> String {
        let mark = match self.state {
            State::Ok => "ok",
            State::Failed => "FAILED",
            State::Skipped => "skipped",
        };
        if self.raw.is_empty() {
            format!("pre-flight: {} - {mark}: {}", self.layer.name(), self.detail)
        } else {
            format!(
                "pre-flight: {} - {mark}: {} [{}]",
                self.layer.name(),
                self.detail,
                self.raw
            )
        }
    }
}

/// The sentence that names the first failure, and nothing else.
///
/// A skipped layer is not a failure, and a failure below another failure is not
/// the answer: the first one is. When nothing failed the sentence says the
/// layers it checked all answered, which is a fact about those layers and not a
/// claim that the tunnel will work.
pub fn verdict(steps: &[Step]) -> String {
    match steps.iter().find(|s| s.state == State::Failed) {
        Some(first) => {
            let after = steps
                .iter()
                .skip_while(|s| s.layer != first.layer)
                .skip(1)
                .filter(|s| s.state == State::Failed)
                .count();
            // One sentence per line, and the layer's own detail on a line of
            // its own. The detail can arrive shaped (the names layer's sentence
            // is built by the DNS code) and a shaped run inside an Arabic
            // sentence stops the whole line being joined - so it is never put
            // inside one. Each line is shaped on its own where it is drawn.
            let mut out = trf_plain(
                "The first thing that failed is {}.",
                &[&first.layer.title()],
            );
            out.push('\n');
            out.push_str(&first.detail);
            if after > 0 {
                out.push('\n');
                out.push_str(&trf_plain(
                    " {} more layer(s) failed below it, and they are in the list, but this is the one to fix first.",
                    &[&after],
                ));
            }
            out
        }
        None => {
            let checked = steps.iter().filter(|s| s.state == State::Ok).count();
            let skipped = steps.iter().filter(|s| s.state == State::Skipped).count();
            let tail = if skipped > 0 {
                trf_plain(
                    " {} layer(s) do not apply to this server and are marked skipped.",
                    &[&skipped],
                )
            } else {
                String::new()
            };
            let mut out = trf_plain(
                "Every layer that applies answered: {} checked, nothing failed. That is the network \
                 path only - it does not say the server accepts this account or this transport.",
                &[&checked],
            );
            out.push_str(&tail);
            out
        }
    }
}

/// The word a row shows in place of a number when its test failed.
///
/// A function and not a literal at the call site: a single word was the one
/// shape the scan in `split_rules.rs` skipped, so this is where the row's word
/// is asked for and where the gate that reads the row's sentence can find it.
/// It lives here, beside the sentence, rather than with the drawing, so the gate
/// can ask for it without the pages feature.
pub fn failed_word() -> &'static str {
    crate::lang::tr("failed")
}

/// The sentence a failed row shows when the pointer is on its number.
///
/// One line per thought, because the row's tooltip is a paragraph: each line is
/// shaped on its own, so a line that is already shaped - the walk's verdict can
/// carry a sentence the DNS code built - is left exactly as it is, and a line
/// written here is joined properly.
///
pub fn row_sentence(reason: &str, layers_failed: bool) -> String {
    let mut out = trf_plain(
        "No number for this server: the core's own test did not get through.",
        &[],
    );
    out.push('\n');
    if layers_failed {
        if !reason.trim().is_empty() {
            out.push_str(reason.trim());
        }
    } else {
        // every layer answered and the row still says it failed: the network
        // is not the answer, so the sentence says what is left
        out.push_str(&trf_plain(
            "Every layer answered, so the path to the server is fine: the server is slow, or it \
             will not carry this transport. Try it again, or switch the transport in the link.",
            &[],
        ));
    }
    out.push('\n');
    out.push_str(&trf_plain("Click to ping this server again.", &[]));
    out
}

/// The block that goes at the top of a diagnostics bundle.
pub fn block(steps: &[Step], at: &str) -> String {
    if steps.is_empty() {
        return String::new();
    }
    let mut out = String::from("PRE-FLIGHT\n=========\n");
    out.push_str(&format!("run at {at}\n"));
    for s in steps {
        out.push_str(&s.line());
        out.push('\n');
    }
    out.push('\n');
    out.push_str(&verdict(steps));
    out.push_str("\n\n");
    out
}

/// A TCP connection to one address, timed.
///
/// Its own function so the layer can be tested against a listener on this
/// machine: what it proves is the layer, not the server.
pub fn tcp_layer(addr: &str, port: u16, cap: Duration) -> Step {
    let sa: SocketAddr = match format!("{addr}:{port}").parse() {
        Ok(a) => a,
        Err(_) => {
            return Step::failed(
                Layer::Tcp,
                trf_plain(
                    "{}:{} is not an address this machine can dial.",
                    &[&addr, &port],
                ),
            )
        }
    };
    let t0 = Instant::now();
    match TcpStream::connect_timeout(&sa, cap) {
        Ok(_) => Step::ok(
            Layer::Tcp,
            trf_plain(
                "the connection to {}:{} was accepted in {} ms.",
                &[&addr, &port, &t0.elapsed().as_millis()],
            ),
        ),
        Err(e) => {
            let ms = t0.elapsed().as_millis();
            // Four failures cover almost everything, and each one has a plain
            // sentence and a next step. The system's own words go to the
            // bundle, where a person reading it wants them.
            use std::io::ErrorKind;
            let detail = match e.kind() {
                ErrorKind::ConnectionRefused => trf_plain(
                    "the connection to {}:{} was refused: nothing is listening on that port. \
                     Try another port, or another server.",
                    &[&addr, &port],
                ),
                ErrorKind::TimedOut => trf_plain(
                    "the connection to {}:{} did not answer within {} ms. The server is slow, \
                     or the port is closed from the other side. Try again, or look for another \
                     server.",
                    &[&addr, &port, &ms],
                ),
                ErrorKind::NetworkUnreachable | ErrorKind::HostUnreachable => trf_plain(
                    "there is no route to {}:{} from this network. If another firewall or VPN \
                     is running, that is what is blocking it; turn it off and try again.",
                    &[&addr, &port],
                ),
                ErrorKind::ConnectionReset => trf_plain(
                    "the server at {}:{} closed the connection as soon as it opened. Something in \
                     front of it is refusing; try another port, or another server.",
                    &[&addr, &port],
                ),
                _ => trf_plain(
                    "the connection to {}:{} did not open ({} ms). Try again, or look for \
                     another server.",
                    &[&addr, &port, &ms],
                ),
            };
            Step::failed_raw(Layer::Tcp, detail, e.to_string())
        }
    }
}

/// The names layer: the address it found (when it found one) and the line that
/// says what answered, or the sentence saying why nothing did.
pub type NamesFn<'a> = Box<dyn Fn() -> Result<(Option<std::net::IpAddr>, String), String> + 'a>;

/// What the pre-flight needs from the rest of the app, so the layer order and
/// the verdict can be tested without a server, a core or a network.
pub struct Parts<'a> {
    pub host: &'a str,
    pub port: u16,
    pub security: &'a str,
    pub network: &'a str,
    /// The names layer: the address it found (when it found one) and the line
    /// that says what answered, or the sentence saying why nothing did.
    pub names: NamesFn<'a>,
    /// The machine's own resolver.
    pub system: Box<dyn Fn() -> Result<String, String> + 'a>,
    /// TLS, when the link asks for it.
    pub tls: Box<dyn Fn() -> Result<String, String> + 'a>,
    /// The upgrade, when the transport has one.
    pub upgrade: Box<dyn Fn() -> Result<String, String> + 'a>,
}

/// The same walk, for any server in the list.
///
/// `walk` needs its four layers built from a server, and until now that was only
/// ever done for the connected one, behind a button on the Log page. A row that
/// fails a ping knows nothing but "no answer inside the core's timeout"; this is
/// the machinery that can say which layer failed, and it is the same machinery,
/// not a second copy of it.
///
/// Everything it needs is owned or cloned into the closures, so a caller can run
/// it on its own thread.
pub fn walk_server(
    srv: &crate::link::Server,
    pair: crate::dns::ServerDns,
    resolver: crate::dns::Resolver,
    insecure: bool,
    cap: Duration,
    on_step: impl FnMut(Step),
) {
    let host = srv.address.trim().to_string();
    let port = if srv.port == 0 { 443 } else { srv.port };
    let security = srv.security.clone();
    let network = srv.network.clone();
    let names = {
        let host = host.clone();
        let pair = pair.clone();
        let resolver = resolver.clone();
        move || -> Result<(Option<std::net::IpAddr>, String), String> {
            if pair.is_set() {
                return match crate::dns::resolve_name(&host, &pair, cap) {
                    Ok((ip, line)) => Ok((Some(ip), line)),
                    Err(crate::dns::ServerDnsError::NoSuchName(s)) => Err(s),
                    Err(crate::dns::ServerDnsError::NoAnswer(s)) => Err(s),
                };
            }
            if let Ok(ip) = host.parse::<std::net::IpAddr>() {
                return Ok((
                    Some(ip),
                    trf_plain(
                        "the server's address is {}, an address: nothing has to be looked up.",
                        &[&ip],
                    ),
                ));
            }
            if resolver.plain_addr().is_some() && crate::dns::doh_url_of(&resolver).is_none() {
                return Ok((
                    None,
                    trf_plain(
                        "the resolver in Settings is {}, an address: nothing has to be looked up for it.",
                        &[&resolver.summary()],
                    ),
                ));
            }
            let (ip, note, why) = crate::dns::pin_doh_host(&resolver, cap);
            match (ip, why) {
                (Some(a), _) => Ok((a.parse().ok(), note)),
                (None, Some(w)) => Err(format!("{note} ({w})")),
                (None, None) => Err(note),
            }
        }
    };
    let system = {
        let host = host.clone();
        move || -> Result<String, String> {
            match crate::probe::via_system(&host) {
                Ok(ms) => Ok(trf_plain(
                    "this machine's resolver answered {} in {} ms.",
                    &[&host, &ms],
                )),
                Err(e) => Err(trf_plain(
                    "this machine's resolver could not answer for {}: {}. That is the resolver the \
                     browser uses too, so a browser that works means the answer is being cached \
                     somewhere rather than resolved.",
                    &[&host, &e],
                )),
            }
        }
    };
    let tls = {
        let srv = srv.clone();
        move || {
            match crate::probe::cert_check(&srv) {
                Ok(state) => {
                    crate::cert::note(state);
                    let line = crate::probe::tls_only(&srv)?;
                    Ok(format!("{} {}", line, crate::cert::log_line(&srv, state)))
                }
                Err(_) => crate::probe::tls_only(&srv),
            }
        }
    };
    let upgrade = {
        let srv = srv.clone();
        move || match crate::probe::ws_probe(&srv, insecure) {
            Ok(a) => {
                if a.is_switching() {
                    Ok(a.summary())
                } else {
                    Err(trf_plain(
                        "the server answered the upgrade with {}. A working tunnel gets 101 \
                         Switching Protocols; anything else means the front on that port is \
                         not the tunnel, or the path is wrong. Check the path and the transport \
                         in the link.",
                        &[&a.summary()],
                    ))
                }
            }
            Err(e) => Err(e),
        }
    };
    walk(
        Parts {
            host: &host,
            port,
            security: &security,
            network: &network,
            names: Box::new(names),
            system: Box::new(system),
            tls: Box::new(tls),
            upgrade: Box::new(upgrade),
        },
        cap,
        on_step,
    );
}

/// Which failed rows are waiting for a walk, one at a time.
///
/// A ping pass over a large list can fail many rows at once, and each walk is
/// five network layers with a timeout on every one: running them all would turn
/// one slow list into a flood of dials from his own address, which is what a
/// provider reads as an attack. So one at a time, never the same row twice, and
/// nothing started for a row that is already running.
#[derive(Default, Debug)]
pub struct Reasons {
    pending: std::collections::VecDeque<usize>,
    running: Option<usize>,
}

impl Reasons {
    /// A row failed: it needs a sentence. Ignored if it is already queued or
    /// already being walked.
    pub fn failed(&mut self, row: usize) {
        if self.running == Some(row) || self.pending.contains(&row) {
            return;
        }
        self.pending.push_back(row);
    }

    /// The next row to walk, or `None` when nothing is waiting or one is
    /// already running. Named `take_next` rather than `next`: this is not an
    /// iterator, and a method that reads like one invites a `for` loop that
    /// would silently drop the row it could not start.
    pub fn take_next(&mut self) -> Option<usize> {
        if self.running.is_some() {
            return None;
        }
        self.running = self.pending.pop_front();
        self.running
    }

    /// The walk that was running has finished.
    pub fn finished(&mut self) {
        self.running = None;
    }

    /// Nothing waiting and nothing running: the pass is answered.
    pub fn idle(&self) -> bool {
        self.running.is_none() && self.pending.is_empty()
    }

    /// How many rows are still owed a sentence.
    pub fn waiting(&self) -> usize {
        self.pending.len() + usize::from(self.running.is_some())
    }
}

/// Walk the layers in order, handing each result to `on_step` as it lands.
///
/// The callback is what keeps the window alive: each step is drawn as it
/// arrives, and nothing here touches the frame.
pub fn walk(parts: Parts<'_>, cap: Duration, mut on_step: impl FnMut(Step)) {
    let (found, step) = match (parts.names)() {
        Ok((ip, d)) => (ip, Step::ok(Layer::Names, d)),
        Err(d) => (None, Step::failed(Layer::Names, d)),
    };
    let names_failed = step.state == State::Failed;
    on_step(step);

    let step = match (parts.system)() {
        Ok(d) => Step::ok(Layer::SystemResolver, d),
        Err(d) => Step::failed(Layer::SystemResolver, d),
    };
    on_step(step);

    // The dial is attempted either way: a names failure is a fact about the
    // resolver, and the server may still answer an address the app already has.
    // The address the names layer found is the address the dial uses: that is
    // the address the core will dial, so it is the one this checks.
    let target = found.or_else(|| parts.host.parse::<std::net::IpAddr>().ok());
    let dial = match target {
        Some(ip) => tcp_layer(&ip.to_string(), parts.port, cap),
        None => {
            if names_failed {
                Step::skipped(
                    Layer::Tcp,
                    trf_plain(
                        "no address for the server: the layer above it did not answer.",
                        &[],
                    ),
                )
            } else {
                Step::failed(
                    Layer::Tcp,
                    trf_plain("{} has no address to dial.", &[&parts.host]),
                )
            }
        }
    };
    let tcp_ok = dial.state == State::Ok;
    on_step(dial);

    let wants_tls = matches!(parts.security, "tls" | "reality");
    let step = if !wants_tls {
        Step::skipped(
            Layer::Tls,
            trf_plain("this link asks for no TLS ({}).", &[&parts.security]),
        )
    } else if !tcp_ok {
        Step::skipped(Layer::Tls, trf_plain("the connection above it did not open.", &[]))
    } else {
        match (parts.tls)() {
            Ok(d) => Step::ok(Layer::Tls, d),
            Err(d) => Step::failed(Layer::Tls, d),
        }
    };
    let tls_ok = step.state != State::Failed;
    on_step(step);

    let has_upgrade = matches!(parts.network, "ws" | "httpupgrade" | "");
    let step = if !has_upgrade {
        Step::skipped(
            Layer::Upgrade,
            trf_plain(
                "this link uses the {} transport, which has no upgrade request.",
                &[&parts.network],
            ),
        )
    } else if !tcp_ok || !tls_ok {
        Step::skipped(
            Layer::Upgrade,
            trf_plain("the connection above it did not open.", &[]),
        )
    } else {
        match (parts.upgrade)() {
            Ok(d) => Step::ok(Layer::Upgrade, d),
            Err(d) => Step::failed(Layer::Upgrade, d),
        }
    };
    on_step(step);
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok_all() -> Vec<Step> {
        vec![
            Step::ok(Layer::Names, "answered"),
            Step::ok(Layer::SystemResolver, "answered"),
            Step::ok(Layer::Tcp, "opened"),
            Step::ok(Layer::Tls, "handshake done"),
            Step::ok(Layer::Upgrade, "101"),
        ]
    }

    /// The verdict names the first failure, not the last one and not all of them.
    #[test]
    fn the_first_failure_is_the_one_named() {
        let mut steps = ok_all();
        steps[1] = Step::failed(Layer::SystemResolver, "no answer in 1500 ms.");
        steps[2] = Step::failed(Layer::Tcp, "connection refused.");
        let v = verdict(&steps);
        assert!(v.starts_with("The first thing that failed is this machine's own resolver."), "{v}");
        assert!(v.contains("no answer in 1500 ms."), "the sentence carries the detail: {v}");
        assert!(v.contains("1 more layer(s) failed below it"), "and says the rest is below it: {v}");
        assert!(!v.contains("connection refused"), "the lower failure is not the answer: {v}");
    }

    /// A skipped layer is not a failure: a link with no TLS whose TCP layer fails
    /// still names the TCP layer, not the TLS one.
    #[test]
    fn a_skipped_layer_is_not_a_failure() {
        let steps = vec![
            Step::ok(Layer::Names, "answered"),
            Step::ok(Layer::SystemResolver, "answered"),
            Step::failed(Layer::Tcp, "connection refused."),
            Step::skipped(Layer::Tls, "this link asks for no TLS (none)."),
            Step::skipped(Layer::Upgrade, "the connection above it did not open."),
        ];
        let v = verdict(&steps);
        assert!(v.contains("the TCP connection to the server"), "{v}");
        assert!(!v.contains("TLS"), "a skipped layer is not the answer: {v}");
    }

    /// And when nothing failed the sentence does not promise a working tunnel: it
    /// says what was checked.
    #[test]
    fn a_clean_walk_says_what_it_checked_and_no_more() {
        let v = verdict(&ok_all());
        assert!(v.contains("5 checked, nothing failed"), "{v}");
        assert!(v.contains("does not say the server accepts this account"), "{v}");
    }

    /// The layers arrive in the order a connection crosses them, one at a time.
    #[test]
    fn the_layers_arrive_in_order_and_each_one_once() {
        // a real listener, so the TCP layer genuinely answers: the point of this
        // test is the order of the layers, not the layers themselves
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let mut seen: Vec<Layer> = Vec::new();
        let mut n = 0;
        walk(
            Parts {
                host: "127.0.0.1",
                port,
                security: "tls",
                network: "ws",
                names: Box::new(|| Ok((None, "answered".into()))),
                system: Box::new(|| Ok("answered".into())),
                tls: Box::new(|| Ok("handshake done".into())),
                upgrade: Box::new(|| Ok("101".into())),
            },
            Duration::from_millis(50),
            |s| {
                n += 1;
                assert_eq!(s.state, State::Ok, "each stub answered: {s:?}");
                seen.push(s.layer);
            },
        );
        assert_eq!(
            seen,
            vec![Layer::Names, Layer::SystemResolver, Layer::Tcp, Layer::Tls, Layer::Upgrade],
            "the walk has to be the order a connection crosses the layers"
        );
        assert_eq!(n, 5);
        drop(listener);
    }

    /// A real listener and a closed port: the TCP layer reports both, and a
    /// closed port is a failure with the port in the sentence.
    #[test]
    fn the_tcp_layer_reports_an_open_port_and_a_closed_one() {
        let listener = std::net::TcpListener::bind(("127.0.0.1", 0)).expect("a port");
        let port = listener.local_addr().expect("an address").port();
        let open = tcp_layer("127.0.0.1", port, Duration::from_millis(500));
        assert_eq!(open.state, State::Ok, "{open:?}");
        assert!(open.detail.contains(&port.to_string()), "the line names the port: {}", open.detail);
        drop(listener);
        let closed = tcp_layer("127.0.0.1", port, Duration::from_millis(500));
        assert_eq!(closed.state, State::Failed, "{closed:?}");
        assert!(closed.detail.contains(&port.to_string()), "{}", closed.detail);
    }

    /// The block is what a bundle starts with, and it carries the verdict.
    #[test]
    fn the_block_leads_with_the_lines_and_ends_with_the_verdict() {
        let mut steps = ok_all();
        steps[2] = Step::failed(Layer::Tcp, "connection refused.");
        let b = block(&steps, "22 Dec 19:30");
        assert!(b.starts_with("PRE-FLIGHT\n"), "{b}");
        assert!(b.contains("pre-flight: the TCP connection to the server - FAILED: connection refused."), "{b}");
        assert!(b.trim_end().ends_with(&verdict(&steps)), "{b}");
        assert_eq!(block(&[], "x"), "", "no run, no block");
    }
    /// One at a time, never twice, and never a row that is already running.
    ///
    /// A pass over a large list can fail forty rows at once. Walking them all
    /// would be forty sequences of five dials from his own address.
    #[test]
    fn a_failed_row_is_walked_once_and_only_one_at_a_time() {
        let mut q = Reasons::default();
        assert!(q.idle(), "a fresh queue owes nothing");
        q.failed(3);
        q.failed(7);
        q.failed(3); // asked twice, walked once
        assert_eq!(q.waiting(), 2, "a row asked for twice is queued once");

        assert_eq!(q.take_next(), Some(3), "the first failure is walked first");
        assert_eq!(q.take_next(), None, "a second walk does not start while one runs");
        assert_eq!(q.waiting(), 2, "the running row is still owed its sentence");

        q.failed(3); // the row that is running fails again
        q.finished();
        assert_eq!(q.take_next(), Some(7), "the next row follows the one that finished");
        assert_eq!(q.take_next(), None);
        q.finished();
        assert!(q.idle(), "both rows answered, so the queue is empty");

        // and a row that failed after its walk was answered is asked again
        q.failed(3);
        assert_eq!(q.take_next(), Some(3), "a new failure is a new question");
    }

}

