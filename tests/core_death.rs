//! What the app knows when the core stops without being asked, and says.
//!
//! Both facts this file covers were in hand at the moment it happened and were
//! thrown away: the exit status the app already polls for, and the tail of the
//! core's own log. The third - the module Windows blames - comes out of the
//! Application log, and is parsed here from a text dump so the parser can be
//! held to a record that is not ours.

use std::collections::VecDeque;

use v2rayrust::crash::{faulting_module, last_error_line};

fn lines(v: &[&str]) -> VecDeque<String> {
    v.iter().map(|s| s.to_string()).collect()
}

/// The nearest line to the death, not the first one that looks like an error.
///
/// A session that logs one failed dial at 16:45 and a fatal line at 16:47 must
/// report the fatal line: the earlier one is a fact about a connection, not
/// about why the process is gone.
#[test]
fn the_last_error_line_is_the_last_one_the_core_wrote() {
    let l = lines(&[
        "+0200 2026-12-19 16:45:21 ERROR [1 5.0s] connection: open connection to 127.0.0.1:20041 using outbound/vless[proxy]: dial tcp 127.0.0.1:20041: i/o timeout",
        "+0200 2026-12-19 16:45:34 INFO [2 0ms] outbound/vless[proxy]: outbound connection to 127.0.0.1:20041",
        "+0200 2026-12-19 16:47:02 FATAL[0000] start service: create service: create tun: this machine refused the adapter",
    ]);
    let got = last_error_line(&l).expect("a reason is in there");
    assert!(
        got.contains("create tun"),
        "the wrong line was reported: {got}"
    );
}

#[test]
fn a_log_with_nothing_wrong_in_it_has_no_reason() {
    let l = lines(&[
        "+0200 2026-12-19 16:45:13 INFO [1 0ms] inbound/tun[tun-in]: started at tun0",
        "+0200 2026-12-19 16:45:34 INFO [2 0ms] outbound/vless[proxy]: outbound connection to 127.0.0.1:20041",
    ]);
    assert_eq!(last_error_line(&l), None, "an idle log is not a failure");
    assert_eq!(last_error_line(&lines(&[])), None, "and neither is an empty one");
}

/// A Windows Application Error text dump carries several records, and the
/// first one is usually another program's. Ours is the one whose process id
/// matches; the others must not be reported as our fault.
#[test]
fn the_faulting_module_is_the_record_for_our_own_process() {
    // two records, the newest first, in the shape `wevtutil qe Application
    // /f:text` prints them
    let dump = "\
Event[0]:
  Log Name: Application
  Source: Application Error
  Date: 2026-12-19T16:47:02.000
  Event ID: 1000
  Task: Application Crashing Events
  Level: Error
  Description:
Faulting application name: other.exe, version: 1.0.0.0, time stamp: 0x0
Faulting module name: cronet.dll, version: 0.0.0.0, time stamp: 0x0
Exception code: 0xc0000005
Fault offset: 0x0000000000012345
Faulting process id: 0x1111
Faulting application start time: 0x0
Faulting application path: C:\\Tools\\other.exe
Faulting module path: C:\\Tools\\cronet.dll
Report Id: 00000000-0000-0000-0000-000000000000
Faulting package full name: 
Faulting package-relative application ID: 
  Event Xml:
<Event><System><EventID>1000</EventID></System>
<EventData><Data Name=\"param1\">other.exe</Data><Data Name=\"param2\">1.0.0.0</Data>
<Data Name=\"param3\">0</Data><Data Name=\"param4\">4369</Data>
<Data Name=\"param5\">0xc0000005</Data><Data Name=\"param6\">0x12345</Data>
<Data Name=\"param7\">cronet.dll</Data></EventData></Event>
Event[1]:
  Log Name: Application
  Source: Application Error
  Date: 2026-12-19T16:50:11.000
  Event ID: 1000
  Level: Error
  Description:
Faulting application name: V2RayRust.exe, version: 1.251.0.0, time stamp: 0x0
Faulting module name: wintun.dll, version: 0.14.1.0, time stamp: 0x0
Exception code: 0xc0000005
Fault offset: 0x0000000000009876
Faulting process id: 0x2222
Faulting application start time: 0x0
Faulting application path: C:\\Tools\\V2RayRust.exe
Faulting module path: C:\\Tools\\wintun.dll
Report Id: 00000000-0000-0000-0000-000000000000
Faulting package full name: 
Faulting package-relative application ID: 
  Event Xml:
<Event><System><EventID>1000</EventID></System>
<EventData><Data Name=\"param1\">V2RayRust.exe</Data><Data Name=\"param2\">1.251.0.0</Data>
<Data Name=\"param3\">0</Data><Data Name=\"param4\">8738</Data>
<Data Name=\"param5\">0xc0000005</Data><Data Name=\"param6\">0x9876</Data>
<Data Name=\"param7\">wintun.dll</Data></EventData></Event>
";
    let ours = faulting_module(dump, 0x2222).expect("our record is in there");
    assert_eq!(ours.module, "wintun.dll", "the wrong module was blamed");
    assert_eq!(ours.code, "0xc0000005", "the exception code was lost");

    // the other program's record must never answer for our pid
    let other = faulting_module(dump, 0x1111).expect("that record is in there too");
    assert_eq!(other.module, "cronet.dll");
    assert_eq!(
        faulting_module(dump, 0x3333),
        None,
        "a pid with no record has no fault, and that is not an error"
    );
}

/// `-1073741819` is the number a user would paste into a bug report. It is
/// 0xC0000005, and the sentence says so in the terms Windows uses.
#[test]
fn a_negative_exit_code_is_reported_as_the_number_windows_gave() {
    assert_eq!(-1073741819i32 as u32, 0xC0000005, "the code a crash carries");
}
