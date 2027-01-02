//! The window's words, in the two languages it speaks.
//!
//! Arabic is the default (`Lang::default` is `Arabic`, and a state file with no
//! language key loads as Arabic) and English is the setting, so every string the window
//! shows goes through `tr` and the table below decides what comes out. The
//! English stays in the call sites as the argument, which keeps the code
//! readable and makes a missing translation visible: an entry the table does not
//! have falls back to the English it was asked for, rather than to a blank or a
//! key name.
//!
//! Two rules hold for the whole table, and both are tests: a number is always
//! written 0-9, never Arabic-Indic, and an entry is one language, not half of
//! each.
//!
//! The table is sorted by the English side and searched by halves, so a missing
//! or out-of-order entry fails a test rather than quietly falling back forever.

use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum Lang {
    /// The language of the window: Arabic is what a fresh install gets, the
    /// layout is right to left, and every label in the window comes from the
    /// table below. English is the setting, and it changes the words, not the
    /// geometry.
    #[default]
    Arabic,
    English,
}

/// The language the window is drawing in. Set once when the state file loads,
/// changed when the setting changes.
static ARABIC: AtomicBool = AtomicBool::new(false);

/// How many strings the window asked for and the table could not answer, since
/// the last reset. A missing translation is a number, not a silence: the English
/// still draws, and the count says how many rows are still English.
static MISSING: AtomicUsize = AtomicUsize::new(0);

pub fn set(l: Lang) {
    ARABIC.store(l == Lang::Arabic, Ordering::Relaxed);
}

pub fn get() -> Lang {
    if ARABIC.load(Ordering::Relaxed) {
        Lang::Arabic
    } else {
        Lang::English
    }
}

/// The string the window should draw, given the English it was written with.
///
/// In Arabic this is the shaped string: joined forms and the run order a
/// left-to-right renderer has to receive. Shaping here rather than at the draw
/// site is the whole point - a page that forgot to shape was a page that drew
/// the right words in the wrong order, and there is no way for a hundred call
/// sites to each remember. The table is static, so each entry is shaped once
/// and kept.
pub fn tr(en: &'static str) -> &'static str {
    match get() {
        Lang::English => en,
        Lang::Arabic => {
            let a = ar(en);
            if a.is_empty() {
                // counted, and drawn in the English it was asked for: a blank
                // row is worse than an English one
                MISSING.fetch_add(1, Ordering::Relaxed);
                en
            } else {
                shaped(en, a)
            }
        }
    }
}

/// The sentence in the window's language, unshaped.
///
/// For a caller that will wrap it and shape it afterwards - a paragraph, a
/// tooltip - and for the argument of a `trf_plain` sentence. `tr` hands back the
/// shaped Arabic, which is right for a one-line label and wrong here: a shaped
/// argument inside a plain template makes the whole sentence look already shaped
/// to the shaper, so the plain part is never joined and its letters are drawn
/// isolated, on top of each other.
pub fn tr_plain(en: &'static str) -> &'static str {
    match get() {
        Lang::English => en,
        Lang::Arabic => {
            let a = ar(en);
            if a.is_empty() {
                MISSING.fetch_add(1, Ordering::Relaxed);
                en
            } else {
                a
            }
        }
    }
}

/// The shaped Arabic for one table entry, kept so a frame costs a lookup.
fn shaped(en: &'static str, arabic: &'static str) -> &'static str {
    use std::collections::HashMap;
    use std::sync::{Mutex, OnceLock};
    static CACHE: OnceLock<Mutex<HashMap<&'static str, &'static str>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let Ok(mut map) = cache.lock() else {
        // a poisoned cache must not take the window's words with it
        return arabic;
    };
    if let Some(hit) = map.get(en) {
        return hit;
    }
    let ready: &'static str = match crate::arabic::shape_in(arabic, true) {
        std::borrow::Cow::Borrowed(b) => b,
        std::borrow::Cow::Owned(o) => Box::leak(o.into_boxed_str()),
    };
    map.insert(en, ready);
    ready
}

/// A translated sentence with holes in it: `trf("{} of {} used", &[&a, &b])`.
///
/// `format!` needs its template at compile time, so a sentence the table holds
/// cannot be handed to it. This is the way a translated sentence with numbers
/// or names in it is built: the table carries the Arabic with the same `{}`
/// holes, and each hole is filled in order. A sentence with more holes than
/// arguments keeps the hole, so a mistake shows on the screen instead of
/// eating the rest of the line.
pub fn trf(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    let out = trf_plain(en, args);
    if get() == Lang::Arabic {
        // a table sentence is an Arabic sentence, so the line reads right to
        // left whatever its first character happens to be
        crate::arabic::shape_in(&out, true).into_owned()
    } else {
        out
    }
}

/// The same sentence, before it is shaped.
///
/// A tooltip is a paragraph: it is wrapped, and wrapping a string that has
/// already been reversed puts the sentence's first words on the bottom line.
/// The caller wraps this and shapes the lines it gets, so the shape has to be
/// the caller's step and not this one's.
pub fn trf_plain(en: &'static str, args: &[&dyn std::fmt::Display]) -> String {
    // The holes are filled in the order the sentence was written, and the whole
    // finished sentence is shaped once at the end. Filling a template that was
    // already shaped would hand the first argument to the leftmost hole, which
    // in an Arabic sentence is the last one the reader comes to: "{} of {}
    // used" would draw its two numbers the wrong way round.
    let arabic = get() == Lang::Arabic;
    let template: &'static str = if arabic {
        let a = ar(en);
        if a.is_empty() {
            MISSING.fetch_add(1, Ordering::Relaxed);
            en
        } else {
            a
        }
    } else {
        en
    };
    let mut out = String::new();
    let mut rest = template;
    let mut it = args.iter();
    while let Some(i) = rest.find("{}") {
        out.push_str(&rest[..i]);
        match it.next() {
            Some(a) => out.push_str(&format!("{a}")),
            None => out.push_str("{}"),
        }
        rest = &rest[i + 2..];
    }
    out.push_str(rest);
    out
}

/// How many strings the window asked for and the table could not answer since
/// the last reset.
pub fn missing() -> usize {
    MISSING.load(Ordering::Relaxed)
}

/// Start counting again. A page is checked by resetting, drawing it, and asking.
pub fn reset_missing() {
    MISSING.store(0, Ordering::Relaxed);
}

/// The window's word for a string it was handed at run time: the table's Arabic
/// when it has one, the string itself when it does not. The shared drawing
/// functions use this, so a label reaches the screen in the window's language
/// without every call site wrapping it.
pub fn tr_any(s: &str) -> &str {
    if get() == Lang::English {
        return s;
    }
    let a = ar(s);
    if a.is_empty() {
        MISSING.fetch_add(1, Ordering::Relaxed);
        s
    } else {
        a
    }
}

/// The window's word for a string it was handed at run time, shaped and ready
/// to draw: what a chip, a section title or a row built from a variable needs.
pub fn tr_any_shaped(s: &str) -> std::borrow::Cow<'_, str> {
    crate::arabic::shape(tr_any(s))
}

/// Whether the table has this string, without asking the language the process
/// happens to be drawing in.
pub fn table_has(en: &str) -> bool {
    !ar(en).is_empty()
}

/// The pages whose Arabic pass is done, in the order the brief names them.
///
/// A half-wired window is the one outcome the owner called worse than English,
/// so the release gate is this list holding all six, not "mostly done". A page
/// is added here in the same commit that finishes it.
pub fn wired_pages() -> &'static [&'static str] {
    &["settings", "home", "apps", "traffic", "log", "dialogs"]
}

/// The Arabic for an English string, or the English itself when the table has
/// no entry for it. Kept separate from `tr` so the table can be tested without
/// touching the language the process is drawing in.
pub fn ar(en: &str) -> &'static str {
    match TABLE.binary_search_by(|(k, _)| (*k).cmp(en)) {
        Ok(i) => TABLE[i].1,
        Err(_) => "",
    }
}

/// Every string the window shows, English and Arabic. Sorted by the English
/// side: `cargo test lang` says so if it ever is not.
static TABLE: &[(&str, &str)] = &[
    ("  ·  last reading {}s ago", "  ·  آخر قراية قبل {} ثانية"),
    (" The certificate is for {}.", " الشهادة دي باسم {}."),
    (" {} layer(s) do not apply to this server and are marked skipped.", " و{} طبقة مش بتخص السيرفر ده ومتعلّمة skipped."),
    (" {} more layer(s) failed below it, and they are in the list, but this is the one to fix first.", " وكمان {} طبقة تحته فشلت، بس دي اللي تتصلّح الأول."),
    ("(no core next to the exe)", "(مفيش core جنب البرنامج)"),
    ("+  Add", "+  ضيف"),
    ("/the path", "/المسار"),
    ("/the path the server uses", "/المسار اللي السيرفر بيستخدمه"),
    ("1 address: {} IPv4, {} IPv6", "عنوان واحد: {} IPv4، {} IPv6"),
    ("1 rule in the config", "قاعدة واحدة في الإعدادات"),
    ("1 server", "سيرفر واحد"),
    ("1.1.1.1 or https://dns.google/dns-query", "1.1.1.1 أو https://dns.google/dns-query"),
    ("A config file carries the servers it names; its routing rules are not imported.", "ملف الإعدادات بيحمل السيرفرات اللي فيه، لكن قواعد التوجيه مش بتتستورد."),
    ("A picked row", "صف مختار"),
    ("A shadowsocks server has no TLS of its own. v2ray-plugin carries the stream inside a WebSocket: tls switches TLS on, host is the Host header and the TLS name together, path is the WebSocket path, and mux=0 turns the plugin's own multiplexing off. Leave both fields empty for a plain shadowsocks server.", "سيرفر shadowsocks ملهوش TLS بتاعه. الـ v2ray-plugin بيحط الستريم جوه WebSocket: كلمة tls بتشغّل الـ TLS، وhost هو الـ Host header واسم الـ TLS مع بعض، وpath هو مسار الـ WebSocket، وmux=0 بيقفل الـ multiplexing بتاع الـ plugin نفسه. سيب الحقلين فاضيين لو السيرفر shadowsocks عادي."),
    ("A share link carries one server: its address, its transport and its key.", "لينك المشاركة بيحمل سيرفر واحد: عنوانه، ونقله، ومفتاحه."),
    ("A subscription address has to start with https://", "عنوان الاشتراك لازم يبدأ بـ https://"),
    ("A subscription address has to start with https://. The address is the key that fetches your servers, so over plain http it would be sent in the clear every time the list refreshes.", "عنوان الاشتراك لازم يبدأ بـ https://. العنوان ده هو المفتاح اللي بيجيب سيرفراتك، فلو http عادي هيتبعت مكشوف كل مرة القايمة تتحدّث."),
    ("A subscription body carries many servers, and the app keeps the address it came from.", "الاشتراك بيحمل سيرفرات كتير، والبرنامج بيحفظ العنوان اللي جم منه."),
    ("A subscription is a list your provider keeps up to date. Nothing is downloaded until you add an address here, and it is only ever downloaded from that address.", "الاشتراك قائمة المزوّد بيحدّثها. مفيش حاجة بتتنزّل لحد ما تضيف عنوان هنا، وبيتنزّل من العنوان ده بس."),
    ("ABOUT", "عن البرنامج"),
    ("ADDRESS", "العنوان"),
    ("ALL TIME", "كل الوقت"),
    ("APPEARANCE", "الشكل"),
    ("Adapter", "الأداة"),
    ("Add", "ضيف"),
    ("Add a subscription", "ضيف اشتراك"),
    ("Add server", "ضيف سيرفر"),
    ("Added {} server(s).", "اتضاف {} سيرفر."),
    ("Added {} server(s). {} line(s) could not be read: {}", "اتضاف {} سيرفر. {} سطر مش مقروء: {}"),
    ("Address", "العنوان"),
    ("Address cannot be empty.", "العنوان مش ممكن يبقى فاضي."),
    ("All", "الكل"),
    ("Allow Cloudflare WARP", "اسمح لـ Cloudflare WARP"),
    ("Allow Insecure (TLS)", "اسمح بـ Insecure (TLS)"),
    ("Allow Insecure Ciphers (TLS)", "اسمح بشفرات غير آمنة (TLS)"),
    ("Allow QUIC (UDP 443)", "اسمح بـ QUIC (UDP 443)"),
    ("Also offer the static-RSA key exchange Go turns off by default.", "كمان اعرض تبادل مفاتيح static-RSA اللي Go بيقفله افتراضيًا."),
    ("Also offer the static-RSA key exchange that Go turns off by default.", "اعرض كمان تبادل مفتاح static-RSA اللي Go بيقفله افتراضي."),
    ("Also write the core's per-connection lines.", "اكتب كمان سطور الـ core لكل اتصال."),
    ("Also write the core's per-connection lines. Only needed when something has to be diagnosed.", "اكتب كمان سطور الـ core لكل اتصال. محتاجها بس لما يبقى فيه حاجة عايزة تشخيص."),
    ("Alter ID", "الـ Alter ID"),
    ("Answer names with a placeholder address so the tunnel carries the name itself.", "الأسماء تتجاوب بعنوان مؤقت، والنفق هو اللي بيجيب الاسم نفسه."),
    ("Answered by this PC's own resolver, with no tunnel up.", "الرد من ريسولفر الجهاز نفسه، ومفيش نفق شغّال."),
    ("Answered by this PC's resolver, which is the tunnel's resolver right now.", "الرد من ريسولفر الجهاز، وهو ريسولفر النفق دلوقتي."),
    ("App", "البرنامج"),
    ("Appearance", "المظهر"),
    ("Apps", "البرامج"),
    ("Apps: which programs use the tunnel", "البرامج: مين بيعدّي في النفق"),
    ("Arabic is the default. English changes the words, not the design: the same rows, the same order, the same colours.", "العربي هو الافتراضي. الإنجليزي بيغيّر الكلام، مش الشكل: نفس الصفوف، ونفس الترتيب، ونفس الألوان."),
    ("Ask plain resolvers over UDP instead of TCP inside the tunnel.", "اسأل ريسولفرز عادية على UDP بدل TCP جوه النفق."),
    ("Ask the rule set's address whether it changed.", "اسأل عنوان قائمة القواعد إذا كان اتغيّر."),
    ("Ask this PC's resolver what it answers before you change anything here.", "اسأل ريسولفر الجهاز بيرد بإيه قبل ما تغيّر حاجة هنا."),
    ("Asks Windows for administrator rights once, then removes the leftover V2RayRust tunnel adapter, its routes and its DNS settings.", "بيطلب صلاحيات أدمن من ويندوز مرة واحدة، وبعدين بيشيل أداة النفق V2RayRust اللي فاضلة، ومساراتها، وإعدادات الـ DNS بتاعتها."),
    ("Asks the address the rule set comes from whether it changed, and compares the answer with the last one it saw. Nothing is downloaded or replaced.", "بيسأل العنوان اللي قائمة القواعد جاية منه إذا كانت اتغيّرت، ويقارن الرد بآخر رد شافه. مفيش حاجة بتتنزّل أو بتتبدّل."),
    ("Asks the sing-box project for its latest release and compares it with the core in this folder. Nothing is downloaded or replaced.", "بيسأل مشروع sing-box عن آخر إصدار، ويقارنه بالـ core اللي في الفولدر ده. مفيش حاجة بتتنزّل أو بتتبدّل."),
    ("Automatic", "تلقائي"),
    ("Block", "بلوك"),
    ("Block known ad domains", "امنع دومينات الإعلانات المعروفة"),
    ("Block traffic if the tunnel drops.", "اقفل الترافيك لو النفق وقع."),
    ("Block traffic if the tunnel drops. A crash of this app drops the block with it, so a crash leaves the machine unprotected.", "اقفل الترافيك لو النفق وقع. ولو البرنامج نفسه وقع، ويندوز بيشيل القفل معاه، يعني الوقعة دي بتسيب الجهاز مكشوف."),
    ("Bypass the local network", "عدّي الشبكة المحلية"),
    ("Cancel", "إلغاء"),
    ("Cancel connecting", "إلغاء الاتصال"),
    ("Certificate check", "فحص الشهادة"),
    ("Certificate expired", "الشهادة منتهية"),
    ("Certificate not trusted", "الشهادة مش موثوقة"),
    ("Certificate: wrong name", "الشهادة باسم تاني"),
    ("Change anything here and save. The connection is built from these fields.", "غيّر أي حاجة هنا واحفظ. الاتصال بيتبني من الحقول دي."),
    ("Check accounting", "اتأكد من الحسابات"),
    ("Check every layer between this machine and the server, in order, and say which one failed first: the DNS for names, this machine's resolver, the port, TLS, then the upgrade request. It runs off the window thread and each result appears as it lands.", "افحص كل طبقة بين الجهاز والسيرفر بالترتيب، وقول أول واحدة فشلت: الـ DNS بتاع الأسماء، ريسولفر الجهاز، المنفذ، TLS، وبعدين طلب الـ upgrade. بيشتغل برّه ثريد النافذة، وكل نتيجة بتظهر لوحدها."),
    ("Check the core", "افحص الـ core"),
    ("Check the rule set for updates", "شوف فيه تحديث لقائمة القواعد"),
    ("Checking the release feed…", "بيشوف آخر نسخة…"),
    ("Checking…", "بيشوف…"),
    ("Clear", "امسح"),
    ("Click to ping this server again.", "دوس على الرقم ده تعمل بينج للسيرفر تاني."),
    ("Close", "اقفل"),
    ("Cloudflare's WARP client in Local proxy mode reaches its edge only over MASQUE over HTTP/3, which is QUIC on UDP 443, and that mode has no other transport. With this off, the tunnel refuses UDP 443 and WARP reports that it cannot reach its destination. With it on, UDP to Cloudflare's WARP ranges only, on Cloudflare's own ports, leaves outside the tunnel instead - the same path WARP takes when this app is not running - and everything else still goes through the server. The kill switch stays absolute: armed, it blocks WARP too. It takes effect on the next connection.", "عميل WARP في وضع Local proxy ملهوش طريق لكلاودفلير غير MASQUE فوق HTTP/3، يعني QUIC على UDP 443، ومفيش فيه مسار تاني. لو شغّلته، الـ UDP الرايح لعناوين Cloudflare WARP بس، على منافذ كلاودفلير نفسها، بيخرج برّه النفق - نفس المسار اللي WARP بيمشي فيه والبرنامج ده مش شغّال - وكل حاجة تانية لسه بتعدّي من السيرفر. لو قفلته، النفق بيرفض UDP 443 وWARP مش هيقدر يوصل. والكيل سويتش لسه مطلق: وهو شغّال، WARP بيترفض كمان. الإعداد بيتطبق على الاتصال الجاي."),
    ("Colour editor", "محرّر الألوان"),
    ("Colours", "الألوان"),
    ("Compare the core in this folder with the one this build expects.", "قارن الـ core اللي في الفولدر ده باللي النسخة دي متوقعاه."),
    ("Compares the core in this folder with the core this build expects, and says which is which. Nothing is downloaded, nothing is replaced, and nothing is sent anywhere.", "بيقارن الـ core اللي في الفولدر ده بالـ core اللي الإصدار ده متوقعه، وبيقول مين فيهم مين. مفيش حاجة بتتنزّل، ومفيش حاجة بتتبدّل، ومفيش حاجة بتتبعت لأي مكان."),
    ("Connect", "اتصل"),
    ("Connect even when the server's certificate cannot be verified.", "اتصل حتى لو شهادة السيرفر مش متحقق منها."),
    ("Connect even when the server's certificate cannot be verified. Only a server you set up yourself should ever need this.", "اتصل حتى لو شهادة السيرفر مش متحقق منها. السيرفر اللي انت ظابطه بنفسك هو اللي ممكن يحتاج ده."),
    ("Connect on launch", "اتصل أول ما يفتح"),
    ("Connect to the selected server as soon as the app starts.", "اتصل بالسيرفر المختار أول ما البرنامج يفتح."),
    ("Connected", "متصل"),
    ("Connected · in {}", "متصل · في {}"),
    ("Connected, but the kill switch is on and not blocking: if the tunnel drops, traffic leaves unprotected.", "متصل، بس القفل شغال ومش بيمنع: لو النفق وقع الترافيك هيخرج من غير حماية."),
    ("Connected. Nothing is moving at this moment.", "متصل. مفيش حاجة بتتحرك دلوقتي."),
    ("Connected. Traffic is moving, but below 1 B/s on every program.", "متصل. فيه ترافيك بيمشي، بس أقل من 1 بايت/ثانية في كل برنامج."),
    ("Connected{} · exit {}", "متصل{} · الخروج {}"),
    ("Connecting to {}… ({}s)", "بيتصل بـ {}… ({} ثانية)"),
    ("Connecting…", "بيتصل…"),
    ("Connection", "الاتصال"),
    ("Copied {} link(s).", "اتنسخ {} لينك على الكليبورد."),
    ("Copy as a link", "انسخه كلينك"),
    ("Copy details", "انسخ التفاصيل"),
    ("Copy log", "انسخ السجل"),
    ("Copy the links as they are, one per line.", "انسخ اللينكات زي ما هي، واحد في كل سطر."),
    ("Copy the picked servers' links, one per line, to paste them all at once.", "انسخ لينكات السيرفرات اللي اخترتها، واحد في كل سطر، عشان تلزقهم كلهم مرة واحدة."),
    ("Core", "الـ core"),
    ("Could not look up {}: {}. Check the name in the link, and check that this computer is online.", "معرفتش أدوّر على {}: {}. شوف الاسم اللي في اللينك، وشوف الجهاز ده متصل بالنت."),
    ("Could not look up {}: {}. Check the spelling of the name, and check that this PC is online.", "معرفتش أدوّر على {}: {}. شوف الاسم مكتوب صح، وشوف الجهاز ده متصل بالنت."),
    ("Could not read the public address through the tunnel: {}", "معرفتش أقرا العنوان العام من جوه النفق: {}"),
    ("Custom", "مخصص"),
    ("DNS", "دي إن إس"),
    ("DNS over HTTP/3", "DNS على HTTP/3"),
    ("DOWN", "نازل"),
    ("Dark", "غامق"),
    ("Data folder", "فولدر البيانات"),
    ("Date added", "تاريخ الإضافة"),
    ("Delete", "امسح"),
    ("Delete selected", "امسح المحدد"),
    ("Delete server", "شيل السيرفر"),
    ("Delete servers", "شيل السيرفرات"),
    ("Delete {}? Its {} servers move to Unfiled.", "تحذف {}؟ السيرفرات اللي فيه ({}) هتتنقل لـ «غير مصنّف»."),
    ("Derived from these", "متفرّعة من دول"),
    ("Detailed log (troubleshooting)", "السجل المفصّل (للمشاكل)"),
    ("Diagnostics", "التشخيص"),
    ("Direct", "ديركت"),
    ("Disconnect", "افصل"),
    ("Disconnect first to switch servers.", "اقفل الاتصال الأول علشان تغيّر السيرفر."),
    ("Disconnect first: the core cannot be replaced while a tunnel is running.", "افصل الأول: Core مش بيتبدّل والنفق شغّال."),
    ("Dismiss", "اقفل"),
    ("Download", "التنزيل"),
    ("Download the core built for this release and put it in place.", "نزّل الـ core المبني للنسخة دي وحطه في مكانه."),
    ("Downloading the core: {} of {} MB…", "بينزّل Core: {} من {} ميجا…"),
    ("Downloading the subscription", "بينزّل الاشتراك"),
    ("Downloads 8 MB through the tunnel, then compares what arrived with what the app and the core counted.", "بينزّل 8 ميجا من خلال النفق، وبعدين يقارن اللي وصل باللي البرنامج والـ core عدّوه."),
    ("Downloads the core built for this release, checks it against the digest built into this copy, asks it for its own version and for the config this app writes, and only then puts it in place. Nothing is replaced while a connection is running.", "بينزّل الـ core المبني للإصدار ده، وبيتأكد منه بالبصمة اللي جوه النسخة دي، وبيسأله عن نسخته وعن الإعداد اللي التطبيق بيكتبه، وبعد كده بس بيحطه مكانه. مفيش حاجة بتتبدّل والتونل شغال."),
    ("Drag to make the chart taller or shorter", "اسحب علشان تطوّل أو تقصّر الرسم"),
    ("Drop the servers this build could not read. The file from before this build is kept as a backup.", "شيل السيرفرات اللي النسخة دي معرفتش تقراها. الملف اللي قبل النسخة دي محفوظ كنسخة احتياطية."),
    ("Dropped. Retrying in {} s ({} of {}). Network is back to normal.", "اتقطع. هيحاول تاني بعد {} ثانية ({} من {}). الشبكة رجعت طبيعي."),
    ("Each press moves 8 MB through your own server, which counts against its quota.", "كل ضغطة بتنقل 8 ميجا من خلال السيرفر بتاعك، وده بيتحسب على الكوتة بتاعته."),
    ("Edit", "عدّل"),
    ("Edit server", "عدّل السيرفر"),
    ("Empty means the machine's own resolver is used for the server's name.", "لو فاضي، هيسأل الريسولفر بتاع الجهاز عن اسم السيرفر."),
    ("Error", "خطأ"),
    ("Errors", "أخطاء"),
    ("Every colour goes back to the theme's own values. The theme itself does not change.", "كل لون بيرجع لقيمة الثيم الأصلية. الثيم نفسه مش بيتغيّر."),
    ("Every colour the window draws with, in its own window.", "كل لون النافذة بتترسم بيه، في نافذة لوحدها."),
    ("Every layer answered, so the path to the server is fine: the server is slow, or it will not carry this transport. Try it again, or switch the transport in the link.", "كل الطبقات ردّت، فالمسار للسيرفر سليم: السيرفر بطيء، أو مش بيقبل النقل ده. جرّب تاني، أو غيّر النقل في اللينك."),
    ("Every layer that applies answered: {} checked, nothing failed. That is the network path only - it does not say the server accepts this account or this transport.", "كل طبقة ليها لازمة ردّت: {} اتفحصت، ومفيش حاجة فشلت. ده مسار الشبكة بس، مش معناه إن السيرفر بيقبل الحساب أو النقل ده."),
    ("Every program goes through the tunnel unless you say otherwise here. A rule takes effect on the next connection, and a name this app cannot read as a program file is ignored, so the traffic stays in the tunnel.", "كل برنامج بيعدّي من النفق إلا لو قلت غير كده هنا. القاعدة بتشتغل من الاتصال الجاي، والاسم اللي البرنامج مش قادر يقراه كملف برنامج بيتجاهل، فالترافيك بيفضل في النفق."),
    ("FAIL", "فشل"),
    ("Fail closed", "القفل التام"),
    ("Fail closed (keep blocking if the core dies)", "قفل تام (الفلاتر تفضل شغالة لو الـ core وقع)"),
    ("Fail closed is off: the filters come off with the tunnel, as before.", "القفل التام مقفول: الفلاتر بتتشال مع النفق، زي الأول."),
    ("Fail closed is on: a tunnel that dies keeps the kill switch blocking.", "القفل التام شغّال: لو النفق وقع، الكيل سويتش بيفضل قافل."),
    ("Fake IP for names", "أسماء IP وهمية"),
    ("Fastest measured first. A server that was never tested comes after the measured ones, and one whose test failed comes last.", "الأسرع في القياس الأول. السيرفر اللي ما اتقاسش يجي بعد اللي اتقاس، واللي فشل اختباره يجي في الآخر."),
    ("Fingerprint", "البصمة"),
    ("First look at the rule set: this is what it will be compared with from now on.", "أول مرة نشوف قائمة القواعد: ده اللي هتتقارن بيه من دلوقتي."),
    ("Fix-Network.bat in the app folder does the same thing.", "ملف Fix-Network.bat في فولدر البرنامج بيعمل نفس الحاجة."),
    ("Flow", "الـ Flow"),
    ("Font", "الخط"),
    ("For testing: turns some timeouts into slow successes.", "للتجربة: بيحوّل بعض الـ timeouts لنجاح بطيء."),
    ("Fragment the TLS handshake", "تفتيت مصافحة الـ TLS"),
    ("General", "عام"),
    ("Home", "الرئيسية"),
    ("Host header", "هيدر الهوست"),
    ("How often the per-app numbers are read from the core. The day file is still written every 5 s.", "كل قد إيه أرقام البرامج بتتقرأ من الـ core. ملف اليوم لسه بيتكتب كل 5 ثواني."),
    ("How the core moves packets through the tunnel adapter: gvisor, the stack that runs inside the app. The system and mixed stacks were offered in 1.142 and 1.143 and are gone, because on Windows they never carried a TCP connection.", "إزاي الـ core بيمشي الباكيتس جوّه أدابتر النفق: gvisor، المكدّس اللي بيشتغل جوّه البرنامج. خيارات system و mixed اتعرّضت في 1.142 و 1.143 واتشالت، لأنها على ويندوز عمرها ما نقلت اتصال TCP."),
    ("Hysteria and TUIC links need the QUIC part of the core, and this build leaves it out: it adds 5.3 MB to the exe and 2.5 MB to the zip. The core itself supports them; this build is what does not.", "لينكات Hysteria و TUIC محتاجة جزء QUIC اللي في Core، والبناء ده سايبه بره: بيزوّد 5.3 ميجا على الـ exe و2.5 ميجا على الـ zip. Core نفسه بيدعمها، اللي مش بيدعمها هو البناء ده."),
    ("IP unknown", "الـ IP مش معروف"),
    ("IPv6 through the tunnel", "IPv6 من جوه النفق"),
    ("If that file was ever copied off this machine, change the uuid on the server.", "لو الملف ده اتنسخ من الجهاز في أي وقت، غيّر الـ uuid على السيرفر."),
    ("Interface", "الواجهة"),
    ("Keep blocking if the core dies.", "يفضل قافل لو الـ core وقع."),
    ("Keep the check", "خلّي الفحص"),
    ("Keep this order", "خلّي الترتيب ده"),
    ("Kill switch", "الكيل سويتش"),
    ("Kill switch (block traffic if the tunnel drops)", "الكيل سويتش (اقفل الترافيك لو النفق وقع)"),
    ("LANGUAGE", "اللغة"),
    ("LAST 7 DAYS", "آخر 7 أيام"),
    ("LOG", "السجل"),
    ("Language", "اللغة"),
    ("Large", "كبير"),
    ("Largest", "أكبر"),
    ("Last used", "آخر استخدام"),
    ("Latency", "البنج"),
    ("Launch V2RayRust when you sign in to Windows.", "افتح V2RayRust لما تدخل ويندوز."),
    ("Light", "فاتح"),
    ("Locate core…", "حدّد مكان الـ core…"),
    ("Locked", "مقفول"),
    ("Log", "السجل"),
    ("Look up a name", "اسأل عن اسم"),
    ("Look up a name with this PC's resolver, to see what it answers before you change anything here.", "اسأل عن اسم بريسولفر الجهاز ده، تشوف بيرد بإيه قبل ما تغيّر أي حاجة هنا."),
    ("Measures the round trip to the selected server.", "بيقيس الرحلة للسيرفر المختار."),
    ("Measuring the stack: 8 MB through the tunnel…", "بيقيس المكدّس: 8 ميجا من خلال النفق…"),
    ("Measuring…", "بيبنج…"),
    ("Method", "الطريقة"),
    ("Midnight", "منتصف الليل"),
    ("Month", "الشهر"),
    ("Move to top", "طلّعه فوق"),
    ("Move {} servers to a profile", "انقل {} سيرفر لبروفايل"),
    ("Multiplexing", "تعدد المسارات على اتصال واحد"),
    ("NETWORK", "الشبكة"),
    ("Name", "الاسم"),
    ("New look", "الشكل الجديد"),
    ("New profile", "بروفايل جديد"),
    ("No answer inside the timeout. Press to test again.", "مفيش رد في الوقت المحدد. دوس تجرّب تاني."),
    ("No face passed the Arabic check on this machine, so the window draws in the face it carries.", "مفيش خط عدّى فحص العربي على الجهاز ده، فالبرنامج بيرسم بالخط اللي شايله معاه."),
    ("No number for this server: the core sent a real request through it and no answer came back.", "مفيش رقم للسيرفر ده: الـ core بعت طلب حقيقي من خلاله وما رجعش رد."),
    ("No number for this server: the core's own test did not get through.", "مفيش رقم للسيرفر ده: اختبار الـ core نفسه ماعدّاش."),
    ("No programs seen yet. Connect once and this list fills with the executables that used the tunnel.", "لسه مفيش برامج ظهرت. اتصل مرة والقائمة دي هتتملى بالبرامج اللي استخدمت النفق."),
    ("No rule set address is set, so there is nothing to check.", "مفيش عنوان لقائمة القواعد، فمفيش حاجة تتفحص."),
    ("No servers yet. Press + Add and paste a link.", "مفيش سيرفرات لسه. دوس + ضيف والزق لينك."),
    ("No subscriptions yet.", "لسه مفيش اشتراكات."),
    ("No traffic was recorded that day.", "مفيش ترافيك اتسجل اليوم ده."),
    ("Normal", "عادي"),
    ("Not a link I can read. Supported: vless://, vmess://, trojan://, ss://", "ده مش لينك أعرف أقراه. المدعوم: vless://، vmess://، trojan://، ss://"),
    ("Not built yet: the locked format comes next.", "لسه مش مبني: الشكل المقفول جاي بعد كده."),
    ("Not connected", "مش متصل"),
    ("Not connected.", "مش متصل."),
    ("Not running", "مش شغال"),
    ("Not running. The rule is still in the config; set it back to Proxy to remove it.", "مش شغال دلوقتي. القاعدة لسه في الإعدادات؛ رجّعها Proxy عشان تتشال."),
    ("Nothing logged yet.", "لسه مفيش حاجة في السجل."),
    ("Nothing matches that search.", "مفيش حاجة مطابقة للبحث ده."),
    ("Nothing recorded in this period.", "مفيش حاجة متسجلة في الفترة دي."),
    ("Nothing recorded.", "مفيش حاجة متسجلة."),
    ("Nothing usable was found in that text.", "مفيش حاجة تنفع في النص ده."),
    ("Nothing was added. {} line(s) could not be read: {}", "مفيش حاجة اتضافت. {} سطر مش مقروء: {}"),
    ("Nothing was deleted: the servers this subscription brought are still in the list.", "مفيش حاجة اتشالت: السيرفرات اللي الاشتراك ده جابها لسه في القائمة."),
    ("Off is the normal setting, and it is what keeps the app light: with it on, the core writes two lines for every connection a program opens, which is hundreds a second while a browser is busy. Errors and warnings are written either way, so a failure is never hidden. Turn it on only when you are asked for a log.", "مقفول هو الوضع الطبيعي، وهو اللي بيخلّي البرنامج خفيف: لما تشغّله، الـ core بيكتب سطرين لكل اتصال بيفتحه أي برنامج، وده مئات في الثانية والمتصفح شغّال. الأخطاء والتحذيرات بتتكتب في الحالتين، فمفيش فشل بيتخبّى. شغّله بس لما حد يطلب منك سجل."),
    ("Off is the normal setting, and it is what the app has always done: a dead tunnel releases the filters, so the machine goes back to its ordinary network. On is for someone who would rather have no network than an unguarded one: the window then says traffic is blocked and offers Retry and Disconnect. Quitting, exiting, disconnecting and a crash all still release the filters - the crash case because the filters live in a session Windows tears down with the process.", "مقفول هو الوضع الطبيعي، وهو اللي البرنامج عمله من الأول: النفق لو مات بيسيب الفلاتر، والجهاز بيرجع لشبكته العادية. لما تشغّله، ده للي يفضّل مفيش نت خالص على نت من غير حماية: النافذة ساعتها بتقول الترافيك مقفول وبتعرض جرّب تاني واقفل الاتصال. القفل بيترفع في كل الحالات: لما تقفل البرنامج، أو تخرج، أو تفصل، أو يحصل كراش - والكراش كمان لأن الفلاتر عايشة في جلسة ويندوز بتموت مع العملية."),
    ("Off is the normal setting. With it on, a tunnel that drops takes the machine offline instead of letting traffic out unguarded. What still gets out is only what the tunnel needs: its connection to your server, and name lookups to the DNS servers this PC is set to use - permitted by address, because Windows cannot tell the filter which program sent a packet. Local housekeeping stays allowed too, and none of it leaves the local network: loopback, the link-local ranges, DHCP on ports 67 and 68, and mDNS on 5353. The block belongs to this program: close the app and it is gone.", "مقفول هو الوضع الطبيعي. لما تشغّله، النفق لو وقع بياخد الجهاز أوفلاين بدل ما الترافيك يخرج من غير حماية. اللي لسه بيخرج هو بس اللي النفق محتاجه: اتصاله بسيرفرك، واستعلامات الأسماء على سيرفرات الـ DNS اللي الجهاز ده مظبوط عليها - مسموح بالعنوان، لأن ويندوز مش بيقول للفلتر أنهي برنامج بعت الباكيت. والخدمات المحلية مسموحة كمان، ومفيش منها بيخرج برّه الشبكة المحلية: اللوكال هوست، وعناوين اللينك-لوكال، والـ DHCP على المنافذ 67 و68، والـ mDNS على 5353. والقفل ده بتاع البرنامج ده: تقفل البرنامج والقفل يروح."),
    ("Off is the safe setting: a QUIC connection is refused with an immediate error and the browser retries the same request over TCP without any wait, so pages load the same and only the UDP path is gone. Turn it on if an app or a game that uses UDP 443 stops working. Either way it takes effect on the next connection.", "مقفول هو الاختيار الآمن: اتصال QUIC بيترفض بخطأ فوري والمتصفح بيعيد نفس الطلب على TCP من غير أي انتظار، فالصفحات بتحمّل زي ما هي ومسار UDP بس هو اللي بيروح. شغّله لو برنامج أو لعبة بتستخدم UDP 443 وقفت. في الحالتين بيشتغل من الاتصال الجاي."),
    ("Off is the safe setting: with it off, no IPv6 traffic leaves this machine on a path the server does not carry. Names are answered with no IPv6 address at all, and any IPv6 traffic that reaches the tunnel is refused rather than sent - so the machine's IPv6 cannot go round the tunnel either. On means IPv6 addresses travel inside the connection to the server, which is fine for a server that only has IPv4, and slower than IPv4. Turn it on only if something you use needs IPv6. Either way it takes effect on the next connection. The address next to Home is read over IPv4 when this is off, so it is the IPv4 the tunnel uses; a dual-stack site can still show the server's own IPv6, because that is the server's outbound, not this machine's.", "مقفول هو الاختيار الآمن: وهو مقفول، مفيش ترافيك IPv6 بيخرج من الجهاز ده على مسار السيرفر مش شايله. الأسماء بترجع من غير أي عنوان IPv6 خالص، وأي IPv6 بيوصل النفق بيترفض مش بيتبعت - يعني IPv6 بتاع الجهاز مش هيلف حول النفق كمان. لما تشغّله، عناوين IPv6 بتسافر جوه الاتصال للسيرفر، وده تمام لسيرفر عنده IPv4 بس، وأبطأ من IPv4. شغّله بس لو حاجة بتستخدمها محتاجة IPv6. في الحالتين بيشتغل من الاتصال الجاي. العنوان اللي جنب Home بيتقرأ على IPv4 وده مقفول، فهو الـ IPv4 اللي النفق بيستخدمه؛ وموقع dual-stack ممكن يوريك IPv6 بتاع السيرفر نفسه، لأن ده خروج السيرفر مش خروج الجهاز."),
    ("Off refuses Cloudflare's WARP client while the tunnel is up.", "لو شغّلته، WARP هيقدر يوصل لكلاودفلير وانت متصل. لو قفلته، مش هيقدر."),
    ("Off refuses IPv6 inside the tunnel. On carries it through the server.", "مقفول: IPv6 بيترفض جوه النفق. مفتوح: بيعدّي من السيرفر."),
    ("Off refuses QUIC, so browsers use TCP. On lets them use it.", "لما تقفله، QUIC بيترفض فالمتصفحات تستخدم TCP. ولما تشغّله، بتقدر تستخدمه."),
    ("Off refuses UDP 443, so browsers use TCP.", "مقفول: UDP 443 بيترفض، والمتصفح بيرجع لـ TCP."),
    ("Off. Nothing is added to Windows, and nothing starts on its own.", "مقفول. مفيش حاجة بتتضاف لويندوز، ومفيش حاجة بتفتح لوحدها."),
    ("On: a tunnel that dies leaves the kill switch blocking until you retry or disconnect. Off: the filters come off with the tunnel.", "لما تشغّله: لو النفق وقع، الكيل سويتش يفضل قافل لحد ما تعمل Retry أو Disconnect. ولما تقفله: الفلاتر بتتشال مع النفق."),
    ("On: the list switches to ping order by itself when a pass ends.", "مفتوح: القايمة بتترتب بالبنج لوحدها لما القياس يخلص."),
    ("On: the server list switches to ping order by itself when a ping pass finishes. Off: it stays in the order you chose and the page offers the switch instead. Neither ever moves a row you are dragging.", "مفعّل: القائمة بتحوّل لترتيب البنج لوحدها أول ما القياس يخلص. مقفول: بتفضل على الترتيب اللي اخترته والصفحة بتعرض عليك التحويل. والحالتين عمرهم ما بيحركوا صف وانت بتسحبه."),
    ("One of the local ports is already in use by another program. Change the SOCKS and HTTP ports in Settings.", "واحد من المنافذ المحلية مستخدم بالفعل في برنامج تاني. غيّر منافذ SOCKS وHTTP في الإعدادات."),
    ("One scale for every size in the window: the labels, the numbers and the log lines all move together, and the window keeps its shape. It takes effect in the frame you pick it, with no restart.", "مقاس واحد لكل حجم في النافذة: العناوين والأرقام وسطور السجل بيتحركوا مع بعض، والنافذة بتحافظ على شكلها. وبيتطبّق في نفس الإطار اللي تختاره فيه، من غير ما تقفل البرنامج."),
    ("One text file with the versions, this log, how the last run ended and the config that was built. Every password, uuid and key in it is replaced with ***, so the file can be sent as it is.", "ملف نصي واحد فيه الإصدارات، والسجل ده، وآخر تشغيل خلص إزاي، والإعدادات اللي اتبنت. كل باسورد وuuid ومفتاح فيه بيتبدّل بـ ***، فالملف ينفع يتبعت زي ما هو."),
    ("Open", "افتح"),
    ("Open folder", "افتح الفولدر"),
    ("Open the subscriptions", "افتح الاشتراكات"),
    ("Order the list by name.", "رتّب القائمة بالاسم."),
    ("PASS", "نجح"),
    ("PER APP", "لكل برنامج"),
    ("PER-APP PANEL", "لوحة البرامج"),
    ("PLUGIN", "الـ plugin"),
    ("Password", "الباسورد"),
    ("Paste a QR from the clipboard", "الزق QR من الكليبورد"),
    ("Paste an https address for the rule set, or turn the switch off. A rule set is downloaded and parsed, so it never comes over plain http.", "الزق عنوان https لقائمة القواعد، أو اقفل الاختيار. القائمة بتتنزّل وتتقرأ، فمش بتيجي على http عادي."),
    ("Paste one or more share links, a subscription body, or a whole v2ray/xray config file.", "الزق لينك مشاركة أو أكتر، أو جسم اشتراك، أو ملف إعدادات v2ray/xray كامل."),
    ("Paste the subscription address first.", "الزق عنوان الاشتراك الأول."),
    ("Path", "المسار"),
    ("Per-app refresh", "تحديث استخدام البرامج"),
    ("Per-app refresh changed. It takes effect on the next connection.", "مدة تحديث البرامج اتغيّرت. بتشتغل من الاتصال الجاي."),
    ("Pills and badges", "الشرائح والشارات"),
    ("Ping", "بنج"),
    ("Ping all", "بنج الكل"),
    ("Plain DNS over UDP", "DNS عادي على UDP"),
    ("Plugin", "الـ plugin"),
    ("Plugin options", "خيارات الـ plugin"),
    ("Port", "المنفذ"),
    ("Port must be a number between 1 and 65535.", "المنفذ لازم يكون رقم بين 1 و65535."),
    ("Presentation only. The same state, the same actions and the same words either way: nothing about connecting, the kill switch or the files changes with it.", "شكل بس. نفس الحالة ونفس الأزرار ونفس الكلام في الحالتين: مفيش حاجة في الاتصال أو الكيل سويتش أو الملفات بتتغيّر."),
    ("Press a colour to change it. The outlined row is the one you picked in the preview.", "دوس على اللون عشان تغيّره. الصف اللي عليه إطار هو اللي اخترته من المعاينة."),
    ("Primary", "الأساسي"),
    ("Primary DNS", "DNS أساسي"),
    ("Primary DNS for the server's name", "DNS أساسي لاسم السيرفر"),
    ("Profile: {}", "البروفايل: {}"),
    ("Program colours", "ألوان البرامج"),
    ("Proxy", "بروكسي"),
    ("Put everything in this log on the clipboard.", "حط كل اللي في السجل ده على الكليبورد."),
    ("Put the machine's routes back the way they were.", "رجّع مسارات الجهاز زي ما كانت."),
    ("Put the selected servers at the top of the list, in the order they are in now.", "طلّع السيرفرات المحددة فوق القائمة، بالترتيب اللي هي عليه دلوقتي."),
    ("RECOVERY", "الاسترجاع"),
    ("RIGHT NOW  ·  {}/s total{}", "دلوقتي  ·  {} في الثانية إجمالي{}"),
    ("RIGHT NOW{}", "دلوقتي{}"),
    ("Refresh", "حدّث"),
    ("Refresh each subscription on the interval its server asks for, and once after start.", "كل اشتراك بيتحدث بالمدة اللي سيرفره بيسمح بيها، ومرة كمان بعد ما البرنامج يفتح."),
    ("Refresh each subscription on the interval its server asks for.", "كل اشتراك بيتحدث بالمدة اللي سيرفره بيسمح بيها."),
    ("Reject the domains in a rule set you paste below.", "ارفض الدومينات اللي في قائمة القواعد اللي تحت."),
    ("Reject the domains in a rule set you paste below. Nothing is shipped with the app.", "ارفض الدومينات اللي في قائمة القواعد اللي بتلزقها تحت. مفيش حاجة جاهزة مع البرنامج."),
    ("Remove", "شيل"),
    ("Remove it", "شيله"),
    ("Remove {} from the list?", "تشيل {} من القائمة؟"),
    ("Remove {} server from the list?", "تشيل سيرفر واحد من القائمة؟"),
    ("Remove {} servers from the list?", "تشيل {} سيرفر من القائمة؟"),
    ("Removed {} server(s) this build could not read: {}. The copy from before this build is still at {}.", "اتشال {} سيرفر النسخة دي معرفتش تقراهم: {}. النسخة اللي قبل كده لسه موجودة في {}."),
    ("Rename", "غيّر الاسم"),
    ("Repair network", "صلّح الشبكة"),
    ("Reset", "رجّع"),
    ("Reset all", "رجّع كل الألوان"),
    ("Resolve", "دوّر"),
    ("Resolver", "الريسولفر"),
    ("Resolving…", "بيدوّر…"),
    ("Restore network", "رجّع الشبكة"),
    ("Retry", "جرّب تاني"),
    ("Retry now", "حاول تاني دلوقتي"),
    ("Rules match the program's file name, so a program that renames itself to a name on this list goes direct too. The list is a shortcut, not a lock.", "القواعد بتتطابق مع اسم ملف البرنامج، فأي برنامج يغيّر اسمه لاسم موجود في القائمة هيعدّي برّه النفق كمان. القائمة دي اختصار مش قفل."),
    ("Rules the config drops", "قواعد الإعدادات بترميها"),
    ("Run as administrator", "شغّله كأدمن"),
    ("Run pre-flight", "افحص الطبقات"),
    ("SECRET", "السرّ"),
    ("SOCKS upstream links are not supported yet", "لينكات SOCKS كأبستريم لسه مش مدعومة"),
    ("STARTUP", "البداية"),
    ("STREAMS", "الاتصالات"),
    ("SUBSCRIPTIONS", "الاشتراكات"),
    ("Save", "احفظ"),
    ("Save diagnostics", "احفظ التشخيص"),
    ("Scan this with the other device to add the same server.", "امسح ده بالجهاز التاني علشان تضيف نفس السيرفر."),
    ("Search", "دوّر"),
    ("Search name, host, protocol", "دوّر بالاسم أو الهوست أو البروتوكول"),
    ("Search settings", "دوّر في الإعدادات"),
    ("Search the log", "دوّر في السجل"),
    ("Secondary DNS", "DNS احتياطي"),
    ("Secondary DNS for the server's name", "DNS احتياطي لاسم السيرفر"),
    ("Select all", "اختار الكل"),
    ("Self-test", "الفحص الذاتي"),
    ("Send the local network straight out instead of through the tunnel.", "الشبكة المحلية تخرج على طول، مش من جوه النفق."),
    ("Server updated.", "السيرفر اتحدّث."),
    ("Servers", "السيرفرات"),
    ("Service name", "اسم الخدمة"),
    ("Session", "الجلسة"),
    ("Settings", "الإعدادات"),
    ("Several streams share one connection to the server. Turn it on if the server asks for it, or if the server drops connections when there are many: a server that does not carry it accepts the connection and then kills every stream inside it.", "كل الاتصالات بتشترك في اتصال واحد للسيرفر. شغّله لو السيرفر طالبه، أو لو السيرفر بيرمي الاتصالات لما تبقى كتير: السيرفر اللي مش شايله بيقبل الاتصال وبعدين يقتل كل اللي جوّه."),
    ("Share", "شير"),
    ("Show QR", "اعرض الـ QR"),
    ("Show them", "وريهم"),
    ("Show this server's share link as a QR code, for another device.", "اعرض لينك السيرفر ده كـ QR، لجهاز تاني."),
    ("Since this connection: {} up. Down {}.", "من أول الاتصال ده: {} شغّال. نازل {}."),
    ("Small", "صغير"),
    ("Sort by ping", "رتّب بالبنج"),
    ("Sort the list by ping after a ping pass", "رتّب القائمة بالبنج بعد ما يخلص قياس البنج"),
    ("Split rules, ads and DNS apply to VPN mode only.", "قواعد التقسيم والإعلانات والـ DNS بتشتغل في وضع VPN بس."),
    ("Splits the first TLS packet so a middlebox that inspects it sees less. Off unless the server or the network in front of it needs it.", "بيقسم أول باكيت TLS عشان أي حاجة في الشبكة بتفتّش عليه تشوف أقل. سيبه مقفول إلا لو السيرفر أو الشبكة اللي قبله محتاجاه."),
    ("Stack", "المكدّس"),
    ("Start with Windows", "يبدأ مع ويندوز"),
    ("Start with Windows is off, and its entry is gone.", "البدء مع ويندوز مقفول، ومدخله اتشال."),
    ("Starts with Windows from your account's Run key. Proxy mode needs no administrator rights.", "بيبدأ مع ويندوز من مفتاح Run بتاع حسابك. الـ proxy mode مش محتاج صلاحيات مسؤول."),
    ("Starts with Windows from your account's Run key. Windows starts it as you, so VPN mode will not connect until you press the administrator button; turn this on from a copy running as administrator to get a scheduled task instead.", "بيبدأ مع ويندوز من مفتاح Run بتاع حسابك. ويندوز بيشغّله بصلاحياتك، فالـ VPN mode مش هيتصل لحد ما تدوس زرار المسؤول؛ شغّل الخيار ده من نسخة شغالة كمسؤول عشان تبقى مهمة مجدولة بدل كده."),
    ("Starts with Windows through a scheduled task that runs as administrator, so VPN mode comes up without a UAC prompt.", "بيبدأ مع ويندوز عن طريق مهمة مجدولة بتشتغل كمسؤول، فالـ VPN mode بيفتح من غير سؤال UAC."),
    ("Startup", "البداية"),
    ("Still measuring. The core has been waiting {} s for this server to carry a request. The pass gives up at {} s and marks the row failed.", "لسه بيقيس. الـ core مستني {} ثانية علشان السيرفر ده يعدّي طلب. المحاولة بتستسلم عند {} ثانية وبتعلّم الصف فشل."),
    ("Stop", "بطّل"),
    ("Stored in the app data folder, traffic subfolder: {} over {} day(s). Delete that folder to clear it.", "متخزّن في فولدر بيانات البرنامج، فولدر traffic: {} على مدى {} يوم. امسح الفولدر ده عشان يتشال."),
    ("Subscription", "الاشتراك"),
    ("Subscriptions", "الاشتراكات"),
    ("Surfaces", "الأسطح"),
    ("Switch to VPN", "حوّل على VPN"),
    ("Switch to dark", "حوّل للغامق"),
    ("Switch to light", "حوّل للفاتح"),
    ("Switch to midnight", "حوّل لمنتصف الليل"),
    ("Switch to violet", "حوّل للبنفسجي"),
    ("System", "النظام"),
    ("System asks this machine's resolver. Google and Cloudflare send the same lookups over HTTPS inside the tunnel.", "System بيسأل ريسولفر الجهاز. Google و Cloudflare بيبعتوا نفس الأسئلة على HTTPS جوه النفق."),
    ("THIS MONTH", "الشهر ده"),
    ("THIS SESSION  ·  {} down / {} up{}", "الجلسة دي  ·  {} نازل / {} طالع{}"),
    ("THIS WEEK", "الأسبوع ده"),
    ("TLS did not start: {}", "TLS ماشتغلش: {}"),
    ("TODAY", "النهاردة"),
    ("TRANSPORT", "النقل"),
    ("Take a screenshot of a QR code the other device shows, copy it, and press this. Nothing leaves this machine.", "خد سكرين شوت لـ QR بيعرضه الجهاز التاني، وانسخها، ودوس هنا. مفيش حاجة بتخرج من الجهاز ده."),
    ("Test", "جرّب"),
    ("Testing the tunnel…", "بيجرّب النفق…"),
    ("Text", "النص"),
    ("Text size", "حجم الخط"),
    ("The Cloudflare WARP setting takes effect on the next connection.", "إعداد Cloudflare WARP بيتطبق على الاتصال الجاي."),
    ("The IPv6 setting takes effect on the next connection.", "اختيار IPv6 بيشتغل من الاتصال الجاي."),
    ("The QUIC setting takes effect on the next connection.", "اختيار QUIC بيشتغل من الاتصال الجاي."),
    ("The ad list is off from the next connection.", "قائمة الإعلانات مقفولة من الاتصال الجاي."),
    ("The ad list takes effect on the next connection.", "قائمة الإعلانات بتشتغل من الاتصال الجاي."),
    ("The address in this link is {} characters long, and a host name can be at most 253. Edit the server and put its real name or IP back.", "العنوان اللي في اللينك ده طوله {} حرف، واسم الجهاز أقصى حاجة 253. عدّل السيرفر وحطّ اسمه الحقيقي أو الـ IP بتاعه."),
    ("The address in this link, {}, has a character a host name cannot have. Edit the server and put its real name or IP back.", "العنوان اللي في اللينك ده، {}، فيه حرف اسم الجهاز مينفعش يكون فيه. عدّل السيرفر وحطّ اسمه الحقيقي أو الـ IP بتاعه."),
    ("The address in this link, {}, has a part longer than 63 characters. Edit the server and put its real name or IP back.", "العنوان اللي في اللينك ده، {}، فيه جزء أطول من 63 حرف. عدّل السيرفر وحطّ اسمه الحقيقي أو الـ IP بتاعه."),
    ("The address in this link, {}, has a part that starts or ends with a hyphen. Edit the server and put its real name or IP back.", "العنوان اللي في اللينك ده، {}، فيه جزء بيبدأ أو بينتهي بشرطة. عدّل السيرفر وحطّ اسمه الحقيقي أو الـ IP بتاعه."),
    ("The address in this link, {}, has an empty part (two dots in a row). Edit the server and put its real name or IP back.", "العنوان اللي في اللينك ده، {}، فيه جزء فاضي (نقطتين ورا بعض). عدّل السيرفر وحطّ اسمه الحقيقي أو الـ IP بتاعه."),
    ("The address the world sees while you are connected: {}{}. This is your server's address, not this PC's: the request leaves through the tunnel over IPv4 and your server makes the last hop with its own address. The IPv6 switch covers traffic from this PC, not the server's own outbound. Read through the tunnel just now, not from your config.", "العنوان اللي الدنيا شايفاه وانت متصل: {}{}. ده عنوان السيرفر بتاعك، مش الجهاز ده: الطلب بيخرج من النفق على IPv4 والسيرفر بيعمل آخر خطوة بعنوانه هو. اختيار IPv6 بيغطي ترافيك الجهاز ده، مش اللي السيرفر بيبعته لوحده. اتقرا من جوه النفق دلوقتي، مش من إعداداتك."),
    ("The connection attempt stopped without an answer. Try again.", "محاولة الاتصال وقفت من غير رد. جرّب تاني."),
    ("The core could not reach the server. The tunnel was not started, so nothing on this machine was changed.", "Core مقدرش يوصل للسيرفر. النفق ما اشتغلش، فمفيش حاجة على الجهاز ده اتغيّرت."),
    ("The core gives up on a connection after 6 seconds. This waits 10 instead. It is a measurement, not a fix: a run with it on and a run with it off is how a queue at the server is told apart from a hard limit there.", "الـ core بيسيب الاتصال بعد 6 ثواني. ده بيستنى 10 بدالها. ده قياس مش حل: تشغيل وهو شغال وتشغيل وهو مقفول هو اللي بيفرّق بين طابور على السيرفر وبين حد ثابت فيه."),
    ("The core has connections open, but none of them could be matched to a program, so the per-program split is unavailable.", "الـ core فاتح اتصالات، بس مفيش واحد منهم اتعرف على برنامج، فالتقسيم لكل برنامج مش متاح."),
    ("The core in this folder did not report a version, so it cannot be compared. This build expects {}.", "Core اللي في الفولدر ده ما قالش نسخته، فمش ممكن نقارنه. النسخة دي متوقعة {}."),
    ("The core in this folder is {}, which is the one this build expects.", "Core اللي في الفولدر ده {}، وده اللي النسخة دي متوقعاه."),
    ("The core in this folder is {}; this build expects {}. Updating replaces it with the core built for this release.", "Core اللي في الفولدر ده {}، والنسخة دي متوقعة {}. التحديث بيستبدله بCore المبني للإصدار ده."),
    ("The core makes a real request through each server and times it. A server that cannot carry the request says failed instead of showing a number.", "الـ core بيعمل طلب حقيقي من خلال كل سيرفر وبيوقّته. السيرفر اللي مش قادر يعدّي الطلب بيقول failed بدل ما يعرض رقم."),
    ("The core refused the config this server produces. The exact line is in the log; check the link, or try Proxy mode.", "Core رفض الإعداد اللي السيرفر ده بيعمله. السطر بالظبط في السجل؛ راجع اللينك، أو جرّب وضع البروكسي."),
    ("The core refused the config this server produces: {}. The full line is in the log; check the link, or try Proxy mode.", "Core رفض الإعداد اللي السيرفر ده بيعمله: {}. السطر الكامل في السجل؛ راجع اللينك، أو جرّب وضع البروكسي."),
    ("The core refused this config. Retrying it unchanged cannot work.", "الـ core رفض الإعدادات دي. إعادة المحاولة من غير تغيير مش هتنجح."),
    ("The core was missing, so it was downloaded, checked and put in place: {}.", "Core كانت مش موجودة، فاتنزّلت واتفحصت واتحطت في مكانها: {}."),
    ("The disc", "القرص"),
    ("The face the window draws in. Every face in this row carries the Arabic letter forms the window draws, or it is not in the row at all. Arabic still falls back to the bundled face for anything the chosen one is missing.", "الخط اللي النافذة بترسم بيه. كل خط في السطر ده فيه أشكال الحروف العربية اللي النافذة بترسمها، وإلا مكانش اتحط هنا أصلاً. والعربي بيرجع للخط المدمج لو الخط اللي اخترته ناقصه حاجة."),
    ("The first thing that failed is {}.", "أول حاجة فشلت: {}."),
    ("The kill switch is on but Windows would not accept its filters ({}), so nothing is being blocked. The tunnel itself is fine; if it drops, traffic is not held back. If connecting fails from here, read it as the switch refusing, not as the server being unreachable. The exact message is in the log.", "الكيل سويتش شغال بس ويندوز رفض فلاتره ({}), فمفيش حاجة متقفلة. النفق نفسه سليم؛ لو وقع، الترافيك مش هيتقفل. ولو الاتصال فشل من هنا، اقراها إن القفل هو اللي بيرفض، مش إن السيرفر مش متاح. الرسالة بالحرف في السجل."),
    ("The kill switch is on in the settings, but its filters are not in the firewall, so nothing is being blocked. Retry arms them again; turning it off stops the app from claiming a protection it does not have.", "الكيل سويتش شغّال في الإعدادات، بس فلاتره مش في الفايروول، فمفيش حاجة متقفلة. جرّب تاني وهيرجّعها، أو اقفله وما تخليش البرنامج يدّعي حماية مش موجودة."),
    ("The link is on the clipboard. It carries this server's credentials, so paste it where you mean to and clear the clipboard afterwards.", "اللينك على الكليبورد. فيه بيانات السيرفر، فالزقه في المكان اللي انت عايزه وفضّي الكليبورد بعده."),
    ("The log setting takes effect on the next connection.", "اختيار السجل بيشتغل من الاتصال الجاي."),
    ("The measurement runs while connected, in VPN mode.", "القياس بيشتغل وانت متصل، في وضع VPN."),
    ("The name came back with no addresses at all.", "الاسم رجع من غير أي عنوان خالص."),
    ("The order you dragged the rows into. A drag switches to it, because it is the only order where the list on screen is the list that is stored.", "الترتيب اللي سحبت بيه الصفوف. السحب بيحوّل عليه، لأنه الترتيب الوحيد اللي فيه القائمة اللي على الشاشة هي اللي متخزنة."),
    ("The ping pass finished. Sort the list by ping?", "قياس البنج خلص. ترتّب القائمة بالبنج؟"),
    ("The recipient needs this app to open a locked link. The address is hidden on screen, and the link itself still carries it.", "اللي هياخد اللينك محتاج البرنامج ده عشان يفتحه. العنوان مخفي على الشاشة، واللينك نفسه لسه شايله."),
    ("The rule set changed on {}; the core downloads the new copy next time it starts.", "قائمة القواعد اتغيّرت في {}؛ الـ core هينزّل النسخة الجديدة أول ما يفتح."),
    ("The rule set check could not run: {}", "فحص قائمة القواعد معرفش يشتغل: {}"),
    ("The rule set is unchanged since {}.", "قائمة القواعد زي ما هي من {}."),
    ("The server gives no version for the rule set, so it cannot be compared.", "السيرفر مش بيدّي إصدار لقائمة القواعد، فمفيش حاجة تتقارن."),
    ("The server the tunnel is using cannot be deleted while it is connected. Disconnect first to remove it.", "السيرفر اللي النفق شغّال عليه مش بيتشال وهو متصل. افصل الأول علشان تشيله."),
    ("The server the tunnel is using stays: disconnect first to remove it.", "السيرفر اللي النفق شغّال عليه بيفضل: افصل الأول علشان تشيله."),
    ("The server you added most recently first: a server you add now is at the top, and the order is kept in the file so it is the same after a restart.", "أحدث سيرفر ضفته هو اللي فوق: اللي تضيفه دلوقتي بيطلع في أول القائمة، والترتيب بيتحفظ في الملف فبيفضل زي ما هو بعد ما تقفل وتفتح."),
    ("The server you connected to most recently first. A server that has never carried a connection comes last.", "آخر سيرفر اتصلت بيه الأول. السيرفر اللي عمره ما شال اتصال يجي في الآخر."),
    ("The server's certificate does not match the name this connection asked for ({}), so the connection was refused before any traffic was sent.{} The name in this server's SNI field has to be the name on its certificate, or the certificate has to cover it; the dial reached {}. If the link carries no SNI, the server's own name is used.", "شهادة السيرفر مش مطابقة للاسم اللي الاتصال طلبه ({}), فالاتصال اترفض قبل ما أي ترافيك يخرج.{} الاسم اللي في خانة SNI للسيرفر لازم يكون الاسم اللي على شهادته، أو الشهادة تغطيه؛ والاتصال وصل لـ {}. لو اللينك مفيهوش SNI، اسم السيرفر نفسه هو اللي بيتستخدم."),
    ("The server's name did not resolve. Check the address in the link, or try another DNS resolver in Settings.", "اسم السيرفر ما اتحلّش. راجع العنوان اللي في اللينك، أو جرّب ريسولفر DNS تاني في الإعدادات."),
    ("The server's own name is resolved with this choice too: {}.", "اسم السيرفر نفسه بيتحل بالاختيار ده كمان: {}."),
    ("The switch is covering new connections only this session: the server's address could not be resolved in advance, so the packet layer is not armed and a connection that was already open is not held back.", "القفل بيغطي الاتصالات الجديدة بس في الجلسة دي: عنوان السيرفر ما اتحلّش مقدماً، فطبقة الباكيتات مش متسلّحة، والاتصال اللي كان مفتوح مش متقفل."),
    ("The switch is covering new connections only: the server's address could not be resolved before connecting, so a connection that was already open is not held back.", "السويتش بيحمي الاتصالات الجديدة بس: عنوان السيرفر ما اتحوّلش لعنوان قبل الاتصال، فأي اتصال كان مفتوح مش بيتحجب."),
    ("The switch is instant: the colours change in one frame.", "الاختيار فوري: الألوان بتتغيّر في إطار واحد."),
    ("The test failed: {}", "الاختبار فشل: {}"),
    ("The tunnel adapter is still on this PC from an earlier session, so the core cannot create it again. Close any other copy of V2RayRust, then press Retry. If it still fails, run Fix-Network.bat as administrator.", "أداة النفق لسه على الجهاز ده من جلسة قديمة، فCore مش قادر يعملها تاني. اقفل أي نسخة تانية من V2RayRust، وبعدين دوس حاول تاني. لو لسه بيفشل، شغّل Fix-Network.bat كأدمن."),
    ("The tunnel is down and the kill switch is still blocking: nothing leaves this machine until you retry or disconnect.", "النفق واقع والقفل لسه بيمنع: مفيش حاجة هتخرج من الجهاز ده لحد ما تحاول تاني أو تفصل."),
    ("The tunnel is down and the kill switch is still blocking: nothing leaves this machine while this window is running. Closing the app or a crash takes the filters with it.", "النفق واقع والقفل لسه بيمنع: مفيش حاجة بتخرج من الجهاز ده طول ما النافذة دي شغالة. لو قفلت البرنامج أو وقع، الفلاتر بتتشال معاه."),
    ("The tunnel is running {}, so a measurement now is filed under {} and not {}. Disconnect and connect again to measure {}.", "النفق شغال على {}، فأي قياس دلوقتي بيتسجّل على {} مش على {}. افصل واتصل تاني عشان تقيس {}."),
    ("The tunnel is up, but nothing is getting through it.
{}

Click to disconnect.", "النفق شغّال، بس مفيش حاجة بتعدّي منه.
{}

دوس تفصل."),
    ("The tunnel is up, but nothing is getting through it. {}", "النفق شغّال، بس مفيش حاجة بتعدّي منه. {}"),
    ("Theme", "الثيم"),
    ("These runs are not comparable: they were not on the same server, or the download moved a different number of bytes.", "القياسات دي مش قابلة للمقارنة: مش على نفس السيرفر، أو التنزيل نقل عدد بايتات مختلف."),
    ("This DNS server is not authenticated: the answer comes back with no check at all, so anyone on the network can forge it. If that matters to you, choose Google or Cloudflare, because both are encrypted.", "الـ DNS ده مش موثّق: الرد بيرجع من غير أي تحقّق، فأي حد على الشبكة يقدر يزوّره. لو ده يهمك، اختار Google أو Cloudflare لأن الاتنين مشفّرين."),
    ("This build's core does not carry the shadowsocks method \"{}\", which is what this server asks for. Change the method in the link, or use a server whose method this build supports - the server itself may be fine.", "الـ core اللي مع النسخة دي مش بيدعم طريقة shadowsocks \"{}\" اللي السيرفر ده بيطلبها. غيّر الطريقة في اللينك، أو استخدم سيرفر بطريقة النسخة دي بتدعمها - السيرفر نفسه ممكن يكون سليم."),
    ("This build's core does not carry the shadowsocks method this server asks for. Change the method in the link, or use a server whose method this build supports - the server itself may be fine.", "الـ core اللي مع النسخة دي مش بيدعم طريقة shadowsocks اللي السيرفر ده بيطلبها. غيّر الطريقة في اللينك، أو استخدم سيرفر بطريقة النسخة دي بتدعمها - السيرفر نفسه ممكن يكون سليم."),
    ("This file listed your server keys in clear; it has been cleaned, and the log from before is not affected.", "الملف ده كان فيه مفاتيح سيرفراتك مكشوفة ومش مشفّرة، واتنضّف خلاص. السجل اللي اتكتب قبل كده مش متأثر."),
    ("This server has no address. Edit it and put the server's name or IP back.", "السيرفر ده ملوش عنوان. عدّله وحطّ اسم السيرفر أو الـ IP بتاعه تاني."),
    ("This server needs its {} before it can be saved.", "السيرفر ده محتاج الـ{} قبل ما يتحفظ."),
    ("This server's config was refused by the core.", "الـ core رفض إعدادات السيرفر ده."),
    ("Tinted log rows, chips, pills and proportion bars. Off is the classic window.", "صفوف السجل الملوّنة، والشرائح، والبيانات، وشرايط النسبة. لو قافله تبقى النافذة الكلاسيكية."),
    ("Today", "النهاردة"),
    ("Traffic", "الترافيك"),
    ("Traffic per app", "الترافيك لكل برنامج"),
    ("Transport", "النقل"),
    ("Tunnel stack", "مكدّس النفق"),
    ("Turn it off", "اقفله"),
    ("Turn off the certificate check for every server? With it off, this app no longer verifies who answers on the addresses you connect to: anything that holds a connection open can read what you send, and a certificate that has expired or is for another name stops being a reason to refuse. The badges on the card and the marks in the list stay, so you can still see which servers have a certificate this machine would not accept.", "تقفل فحص الشهادة لكل السيرفرات؟ لو قفلته، البرنامج مش هيتأكد مين اللي بيرد على العناوين اللي بتتصل بيها: أي حاجة ماسكة الاتصال تقدر تقرا اللي بتبعته، والشهادة اللي انتهت صلاحيتها أو اللي باسم تاني مش هتبقى سبب إننا نرفض. العلامات على الكارت وفي القايمة بتفضل، فتقدر تشوف السيرفرات اللي شهادتها مش مقبولة على الجهاز ده."),
    ("Turn the check off for every server", "اقفل الفحص لكل السيرفرات"),
    ("Type a hostname first, for example www.example.com.", "اكتب اسم الأول، زي www.example.com."),
    ("Type a name and press Resolve. Every address it answers with is listed, IPv4 and IPv6 apart.", "اكتب اسم ودوس Resolve. كل عنوان بيرد بيه بيتعرض، الـ IPv4 والـ IPv6 كل واحد لوحده."),
    ("UP", "طالع"),
    ("UUID / password", "UUID / الباسورد"),
    ("Unfiled", "غير مصنّف"),
    ("Update subscriptions automatically", "حدّث الاشتراكات تلقائي"),
    ("Update the core", "حدّث Core"),
    ("Updating the core…", "بيحدّث Core…"),
    ("Use HTTP/3 for an https resolver. Ignored for a plain address.", "استخدم HTTP/3 مع ريسولفر https. مش بيتطبّق على عنوان عادي."),
    ("V2RayRust - Colours", "V2RayRust - الألوان"),
    ("V2RayRust - Edit server", "V2RayRust - تعديل سيرفر"),
    ("VPN mode does not support {} yet", "وضع الـ VPN مش بيدعم {} لسه"),
    ("VPN mode needs administrator rights, and this copy does not have them", "الـ VPN mode محتاج صلاحيات مسؤول، والنسخة دي مش معاها."),
    ("VPN mode needs administrator rights.", "وضع الـ VPN محتاج صلاحيات أدمن."),
    ("VPN mode only", "وضع الـ VPN بس"),
    ("Violet", "بنفسجي"),
    ("Wait 10 seconds for a server that does not answer", "استنى 10 ثواني على السيرفر اللي مش بيرد"),
    ("Waiting for the first reading.", "مستني أول قراية."),
    ("Warnings", "تحذيرات"),
    ("Warnings and errors", "التحذيرات والأخطاء"),
    ("Week", "الأسبوع"),
    ("When", "امتى"),
    ("While a VPN session is up, nothing leaves except the tunnel, the local network and DHCP.", "طول ما جلسة الـ VPN شغالة، مفيش حاجة بتخرج غير من النفق، والشبكة المحلية، والـ DHCP."),
    ("Why?", "ليه؟"),
    ("Windows blocked the file as unsafe (antivirus)", "ويندوز منع الملف على إنه غير آمن (الأفاست)"),
    ("Windows refused to create the tunnel adapter. Run the app as administrator (the button at the top), or switch to Proxy mode.", "ويندوز رفض يعمل أداة النفق. شغّل البرنامج كأدمن (الزرار اللي فوق)، أو حوّل لوضع البروكسي."),
    ("Windows would not make the folder that holds the core's config writable only by administrators, so nothing was connected. The config the core runs with administrator rights has to be out of reach of other programs on this PC. Proxy mode still connects.", "ويندوز ما قدرتش أقفل الفولدر اللي فيه إعدادات Core على الأدمن بس، فمفيش اتصال حصل. إعدادات Core اللي بيشتغل بصلاحيات أدمن لازم تبقى بعيدة عن أي برنامج تاني على الجهاز. وضع البروكسي لسه بيوصل."),
    ("With a fingerprint set, the WebSocket request carries the browser headers Xray sends, so the server sees the same request v2rayN sends.", "لما تحدد بصمة، طلب الـ WebSocket بيشيل هيدرز المتصفح اللي Xray بيبعتها، فالسيرفر بيشوف نفس الطلب اللي v2rayN بيبعته."),
    ("With this off, a subscription is downloaded only when you press Refresh in the Subscriptions window. Nothing is ever downloaded from an address you did not add.", "لما تقفله، الاشتراك بيتنزّل بس لما تدوس Refresh في نافذة الاشتراكات. مفيش حاجة بتتنزّل من عنوان انت مضفتهوش."),
    ("Work", "شغل"),
    ("Yours", "ترتيبك"),
    ("a chip's fill", "تعبئة الشيب"),
    ("a label for the list", "اسم يبان في القائمة"),
    ("a minute", "دقيقة"),
    ("a pressed button", "الزرار المضغوط"),
    ("a section's rule", "خط العنوان"),
    ("a shadowsocks server cannot carry {} by itself: the bundled core's shadowsocks outbound has no TLS settings, so the TLS layer has to come from a plugin. A server that asks for TLS is carried by v2ray-plugin - add plugin=v2ray-plugin;tls;host=NAME;path=/PATH to the link - or use a vless, vmess or trojan server.", "سيرفر shadowsocks مش قادر يشيل {} لوحده: الـ shadowsocks في الـ core اللي جوه البرنامج ملهوش إعدادات TLS، فطبقة الـ TLS لازم تيجي من plugin. السيرفر اللي بيطلب TLS بيتشال بـ v2ray-plugin - ضيف plugin=v2ray-plugin;tls;host=NAME;path=/PATH في اللينك - أو استخدم سيرفر vless أو vmess أو trojan."),
    ("a {} server cannot be exported as a link", "سيرفر {} مش ممكن يتصدّر كلينك"),
    ("access denied (antivirus or a permission is blocking the file)", "مرفوض (الأفاست أو صلاحية بتمنع الملف)"),
    ("all", "الكل"),
    ("all time", "كل الوقت"),
    ("allow quic", "اسمح بـ quic"),
    ("allow warp", "اسمح بـ WARP"),
    ("an answer was cut short.", "إجابة في الرد مقطوعة."),
    ("armed · VPN mode only", "مسلّح · وضع VPN بس"),
    ("armed · kill switch", "مسلّح · كيل سويتش"),
    ("armed · new connections only", "مسلّح · الاتصالات الجديدة بس"),
    ("auto · Fake-IP {}", "تلقائي · Fake-IP {}"),
    ("bad base64: {}", "الـ base64 في اللينك ده مكسور: {}"),
    ("cert expired", "الشهادة منتهية"),
    ("cert name", "اسم الشهادة"),
    ("cert untrusted", "شهادة مش موثوقة"),
    ("checking…", "بيشوف…"),
    ("connecting to {}:{} failed after {} ms: {}. Either nothing is listening there, or something between this machine and the server drops that port. Try another port, or another server.", "الاتصال بـ {}:{} فشل بعد {} مللي ثانية: {}. يا مفيش حاجة شغالة على البورت ده، يا حاجة بينك وبين السيرفر بتقفله. جرّب بورت تاني، أو سيرفر تاني."),
    ("could not connect to {}: {}", "معرفتش أتصل بـ {}: {}"),
    ("could not open a socket: {}.", "مش ممكن نفتح سوكت: {}."),
    ("could not run PowerShell: {}", "معرفتش أشغّل PowerShell: {}"),
    ("could not send the upgrade: {}", "معرفتش أبعت الـ upgrade: {}"),
    ("detailed log", "سجل مفصّل"),
    ("display scale", "مقياس الشاشة"),
    ("down · {}", "نازل · {}"),
    ("dpi awareness", "الوعي بالـ DPI"),
    ("empty base64", "base64 فاضي"),
    ("error", "خطأ"),
    ("errors only", "الأخطاء بس"),
    ("example.com or 1.2.3.4", "example.com أو 1.2.3.4"),
    ("failed", "فشل"),
    ("follows the colours above, not a setting of its own", "بتتبع الألوان اللي فوق، مش لون تظبطه لوحده"),
    ("found links but none of them could be read", "لقيت لينكات بس مفيش واحد فيهم اتقرا"),
    ("hard to read on the page or the card", "مش مقروء على الصفحة أو الكارت"),
    ("http port", "منفذ http"),
    ("https://… the address of a rule set (.srs)", "https://… عنوان قائمة قواعد (.srs)"),
    ("imported the server from that config; its routing and other settings are not carried over.", "اتسحب السيرفر من الإعدادات دي، وقواعد التوجيه وباقي الإعدادات مش بتتعدّي."),
    ("insecure allowed", "مسموح بالغير آمن"),
    ("kill switch off", "الكيل سويتش مقفول"),
    ("multiplexing is not available for {} servers. Turn it off for this server.", "الـ multiplexing مش متاح لسيرفرات {}. اقفله للسيرفر ده."),
    ("mux did not connect on this server, so it is off for this session. Reconnect to try it again.", "الـ mux ما اتصلش على السيرفر ده، فهو مقفول في الجلسة دي. اتصل تاني عشان تجربه من جديد."),
    ("never updated, every {} h", "عمره ما اتحدّث، كل {} ساعة"),
    ("no address for the server: the layer above it did not answer.", "مفيش عنوان للسيرفر: الطبقة اللي فوقه مردّتش."),
    ("no answer", "مفيش رد"),
    ("no answer came back: {}", "مفيش رد رجع: {}"),
    ("no program file", "مفيش ملف برنامج"),
    ("no reason given", "مفيش سبب مذكور"),
    ("no server address", "مفيش عنوان سيرفر"),
    ("no servers list", "مفيش قايمة سيرفرات"),
    ("no stored traffic yet", "مفيش ترافيك متخزّن لحد دلوقتي"),
    ("no traffic", "مفيش ترافيك"),
    ("no usable port", "مفيش منفذ ينفع"),
    ("no usable server in that SIP008 list", "مفيش سيرفر ينفع في قايمة SIP008 دي"),
    ("no vless/vmess/trojan/shadowsocks outbound found in that config", "مفيش outbound من نوع vless/vmess/trojan/shadowsocks في الإعداد ده"),
    ("none = no list of our own. A fingerprint sends its own list, and WebSocket always speaks HTTP/1.1.", "none = مفيش قائمة من عندنا. البصمة بتبعت قائمتها، والـ WebSocket دايمًا بيتكلم HTTP/1.1."),
    ("not connected", "مش متصل"),
    ("nothing to import", "مفيش حاجة تتستورد"),
    ("off", "مقفول"),
    ("on", "شغّال"),
    ("on · not in the firewall", "شغّال · مش في الفايروول"),
    ("only if the server asks for it", "بس لو السيرفر طالبه"),
    ("or use Proxy mode", "أو استخدم وضع البروكسي"),
    ("proxy mode", "وضع البروكسي"),
    ("read-only", "مشتق"),
    ("rules only", "القواعد بس"),
    ("rules {}", "{} قاعدة"),
    ("server address is empty", "عنوان السيرفر فاضي"),
    ("session", "الجلسة"),
    ("set by you", "متغيّرة بإيدك"),
    ("shadowsocks needs a method and a password", "shadowsocks محتاج method وباسورد"),
    ("sing-box.exe belongs next to V2RayRust.exe, in {}. Unzip the whole folder there.", "sing-box.exe لازم يبقى جنب V2RayRust.exe، في {}. فك ضغط الفولدر كله هناك."),
    ("sing-box.exe is missing. Unzip the whole folder.", "sing-box.exe مش موجود. فك ضغط الفولدر كله."),
    ("skip-cert-verify is not supported", "skip-cert-verify مش مدعوم"),
    ("socks port", "منفذ socks"),
    ("ss link is malformed", "لينك الـ ss مكسور"),
    ("ss link is missing method:password", "لينك الـ ss ناقصه method:password"),
    ("ss with no cipher", "ss من غير cipher"),
    ("ss with no password", "ss من غير باسورد"),
    ("support: {}", "الدعم: {}"),
    ("that QR code holds a subscription address. Open Subscription and press Add there.", "الـ QR ده فيه عنوان اشتراك. افتح الاشتراكات ودوس ضيف هناك."),
    ("that YAML could not be read: {}", "الـ YAML ده مش مقروء: {}"),
    ("that YAML has no proxies list", "الـ YAML ده مفيهوش قايمة proxies"),
    ("that YAML is nested {} levels deep, and this app reads {}, so nothing was imported", "الـ YAML ده متجوّف {} مستوى، والبرنامج ده بيقرا {}، فمفيش حاجة اتستوردت"),
    ("that address cannot be used", "العنوان ده مش ممكن يتستخدم"),
    ("that subscription did not contain any servers", "الاشتراك ده مفيهوش أي سيرفر"),
    ("the DNS used for names", "الـ DNS اللي بيترجم الأسماء"),
    ("the Host the server expects", "الهوست اللي السيرفر مستنيه"),
    ("the TCP connection to the server", "الاتصال بالسيرفر على TCP"),
    ("the TLS handshake", "مصافحة TLS"),
    ("the TLS handshake can only be checked in the Windows build.", "مصافحة TLS بتتفحص في نسخة ويندوز بس."),
    ("the TLS handshake failed: {}", "مصافحة TLS فشلت: {}"),
    ("the answer had a different query id.", "الرد جاي برقم سؤال مختلف."),
    ("the answer was not a response.", "اللي وصل مش رد أصلاً."),
    ("the answer was too short to be DNS.", "الرد أقصر من إنه يكون DNS."),
    ("the bloom's edge", "حرف الإضاءة"),
    ("the bundled core carries two plugins: v2ray-plugin, which puts the shadowsocks stream inside a WebSocket and can add TLS, and obfs-local, which only disguises it. This server asks for \"{}\", which it does not have.", "الـ core اللي جوه البرنامج فيه اتنين plugins: v2ray-plugin، اللي بيحط ستريم الـ shadowsocks جوه WebSocket وممكن يضيف TLS، وobfs-local، اللي بيلوّي شكله وبس. السيرفر ده بيطلب \"{}\" وهو مش موجود."),
    ("the bundled core carries two plugins: v2ray-plugin, which puts the shadowsocks stream inside a WebSocket and can add TLS, and obfs-local, which only disguises it. This server asks for one it does not have.", "الـ core اللي جوه البرنامج فيه اتنين plugins: v2ray-plugin، اللي بيحط ستريم الـ shadowsocks جوه WebSocket وممكن يضيف TLS، وobfs-local، اللي بيلوّي شكله وبس. السيرفر ده بيطلب واحد مش موجود."),
    ("the certificate can only be checked in the Windows build.", "الشهادة بتتفحص في نسخة ويندوز بس."),
    ("the certificate did not verify, so the probe stopped before sending the server's path over it: {}. Allow insecure for this server if you want the probe to go ahead anyway", "الشهادة مش متحققة، فالفحص وقف قبل ما يبعت مسار السيرفر عليها: {}. اسمح بـ insecure للسيرفر ده لو عايز الفحص يكمل."),
    ("the connection above it did not open.", "الاتصال اللي فوقه مفتحش."),
    ("the connection timed out", "الاتصال خد وقت أطول من المسموح"),
    ("the connection to {}:{} did not answer within {} ms. The server is slow, or the port is closed from the other side. Try again, or look for another server.", "الاتصال بـ {}:{} مردّش في {} مللي ثانية. السيرفر بطيء، أو البورت مقفول من الناحية التانية. جرّب تاني، أو شوف سيرفر تاني."),
    ("the connection to {}:{} did not open ({} ms). Try again, or look for another server.", "الاتصال بـ {}:{} مفتحش ({} مللي ثانية). جرّب تاني، أو شوف سيرفر تاني."),
    ("the connection to {}:{} was accepted in {} ms.", "الاتصال بـ {}:{} اتقبل في {} مللي ثانية."),
    ("the connection to {}:{} was refused: nothing is listening on that port. Try another port, or another server.", "الاتصال بـ {}:{} اترفض: مفيش حاجة شغالة على البورت ده. جرّب بورت تاني، أو سيرفر تاني."),
    ("the connection was refused", "الاتصال اترفض"),
    ("the core could not read this server's plugin options. They are one string of key=value pairs separated by semicolons - tls;host=example.com;path=/ws - and the core's own line is in the log.", "الـ core مش قادر يقرا خيارات الـ plugin بتاعة السيرفر ده. هي سلسلة واحدة من key=value بينهم semicolon - tls;host=example.com;path=/ws - وسطر الـ core نفسه موجود في اللوج."),
    ("the core could not start: {}", "Core ماقدرش يشتغل: {}"),
    ("the core stopped unexpectedly", "Core وقف من غير سبب واضح"),
    ("the core stopped unexpectedly (exit code {})", "Core اتوقف من غير ما حد يطلبه (كود الخروج {})"),
    ("the core stopped unexpectedly (exit code {}). Its last line: {}", "Core اتوقف من غير ما حد يطلبه (كود الخروج {}). آخر سطر قاله: {}"),
    ("the core stopped unexpectedly (exit code {}). Windows names the faulting module: {} ({}).", "Core اتوقف من غير ما حد يطلبه (كود الخروج {}). ويندوز بيقول إن الموديول اللي وقع: {} ({})."),
    ("the core would not take these", "الـ core مش هيقبل دول"),
    ("the disc's fill", "تعبئة القرص"),
    ("the download does not match the digest built into this copy, so it was deleted and nothing was replaced", "التحميل مش مطابق للبصمة اللي جوه النسخة دي، فاتحذف ومفيش حاجة اتبدلت."),
    ("the download is {} bytes and the core this build expects is {} bytes, so nothing was replaced", "التحميل {} بايت وCore اللي النسخة دي متوقعاه {} بايت، فمفيش حاجة اتبدلت."),
    ("the elevation prompt was cancelled", "طلب صلاحيات الأدمن اتلغى"),
    ("the file is being used by another program", "الملف مستخدم في برنامج تاني"),
    ("the file is not a Windows program", "الملف ده مش برنامج ويندوز"),
    ("the file is not there", "الملف مش موجود"),
    ("the folder is not there", "الفولدر مش موجود"),
    ("the gRPC service name", "اسم خدمة gRPC"),
    ("the gRPC service name, if the server sets one", "اسم خدمة gRPC لو السيرفر بيحدده"),
    ("the handshake failed: {}", "المصافحة فشلت: {}"),
    ("the handshake with {} completed in {} ms (the tunnel itself checks the certificate, not this check).", "المصافحة مع {} خلصت في {} مللي ثانية (النفق نفسه هو اللي بيتحقق من الشهادة، مش الفحص ده)."),
    ("the id from your config", "الـ id اللي في الإعدادات بتاعتك"),
    ("the last try failed: {}", "آخر محاولة فشلت: {}"),
    ("the live row stays", "الصف الشغّال بيفضل"),
    ("the locked link has more in it than it should", "اللينك المقفول فيه أكتر من اللي المفروض"),
    ("the locked link has no readable version", "اللينك المقفول مفيهوش نسخة تتقرا"),
    ("the locked link is damaged", "اللينك المقفول تالف"),
    ("the locked link is incomplete", "اللينك المقفول ناقص"),
    ("the name did not resolve", "الاسم ما اتحلّش"),
    ("the name does not exist.", "الاسم ده مش موجود."),
    ("the name the server presents", "الاسم اللي السيرفر بيقدّمه"),
    ("the password from your config", "الباسورد اللي في إعدادك"),
    ("the pieces these colours land on", "الأجزاء اللي الألوان دي بتقع عليها"),
    ("the port is already in use", "المنفذ مستخدم بالفعل"),
    ("the port is blocked or already in use", "المنفذ مقفول أو مستخدم بالفعل"),
    ("the port is missing: the address needs :port after it, and it is never filled in for you", "المنفذ ناقص: العنوان محتاج :port بعده، ومش بيتحطّ لوحده"),
    ("the question was cut short.", "السؤال في الرد مقطوع."),
    ("the question was not a name.", "السؤال اللي في الرد مش اسم."),
    ("the resolver in Settings is {}, an address: nothing has to be looked up for it.", "الريسولفر في الإعدادات {}، عنوان جاهز: مفيش حاجة محتاجة تترجم."),
    ("the route table could not be read (0x{})", "معرفتش أقرا جدول المسارات (0x{})"),
    ("the server", "السيرفر"),
    ("the server answered a web page, not a subscription. Check the address in a browser: if it asks you to sign in, or it is a provider's home page, the subscription link is a different one.", "السيرفر رد بصفحة ويب، مش باشتراك. افتح العنوان في المتصفح: لو بيطلب منك تسجيل دخول، أو ده الصفحة الرئيسية للشركة، فـ لينك الاشتراك حاجة تانية."),
    ("the server answered the upgrade with {}. A working tunnel gets 101 Switching Protocols; anything else means the front on that port is not the tunnel, or the path is wrong. Check the path and the transport in the link.", "السيرفر رد على الـ upgrade بـ {}. النفق الشغال بياخد 101 Switching Protocols؛ أي حاجة تانية معناها إن اللي على البورت ده مش النفق، أو المسار غلط. راجع المسار والنقل في اللينك."),
    ("the server answered with error code {}.", "السيرفر رد بكود خطأ {}."),
    ("the server at {}:{} closed the connection as soon as it opened. Something in front of it is refusing; try another port, or another server.", "السيرفر على {}:{} قفل الاتصال أول ما فتح. فيه حاجة قدامه بترفض؛ جرّب بورت تاني، أو سيرفر تاني."),
    ("the server closed the connection without answering", "السيرفر قفل الاتصال من غير ما يرد"),
    ("the server could not be reached", "مقدرتش أوصل للسيرفر"),
    ("the server's address is {}, an address: nothing has to be looked up.", "عنوان السيرفر {}، عنوان جاهز: مفيش حاجة محتاجة تترجم."),
    ("the ss link has no port: put it right after the address, as in {}:8388", "لينك الـ ss ملوش منفذ: حطّه بعد العنوان على طول، زي {}:8388"),
    ("the text on it", "النص اللي عليها"),
    ("the text on it is hard to read", "النص اللي عليها صعب يتقرا"),
    ("the trojan link has no port: put it right after the address, as in {}:443", "لينك الـ trojan ملوش منفذ: حطّه بعد العنوان على طول، زي {}:443"),
    ("the tunnel adapter is not there", "أداة النفق مش موجودة"),
    ("the upgrade request to the server", "طلب الـ upgrade للسيرفر"),
    ("the vless link has no port: put it right after the address, as in {}:443", "لينك الـ vless ملوش منفذ: حطّه بعد العنوان على طول، زي {}:443"),
    ("the {} transport is not implemented", "النقلة {} مش منفّذة"),
    ("there is no link to lock", "مفيش لينك يتقفل"),
    ("there is no route to {}:{} from this network. If another firewall or VPN is running, that is what is blocking it; turn it off and try again.", "مفيش طريق لـ {}:{} من الشبكة دي. لو فيه فايروول أو VPN تاني شغال، ده اللي بيمنعها؛ اقفله وجرّب تاني."),
    ("this build carries no usable digest for its core, so nothing was installed", "النسخة دي مش حاملة بصمة صالحة لـ Core، فمفيش حاجة اتثبتت."),
    ("this folder: {}", "الفولدر ده: {}"),
    ("this is not a locked link", "ده مش لينك مقفول"),
    ("this link asks for no TLS ({}).", "اللينك ده مش طالب TLS ({})."),
    ("this link uses the {} transport, which has no upgrade request.", "اللينك ده بيستخدم نقل {}، ومالوش طلب upgrade."),
    ("this locked link is version {}, and this build reads version {}. Update the app.", "اللينك المقفول ده نسخته {}، والنسخة دي بتقرا نسخة {}. حدّث البرنامج."),
    ("this machine's own resolver", "ريسولفر الجهاز نفسه"),
    ("this machine's resolver answered {} in {} ms.", "ريسولفر الجهاز ردّ على {} في {} مللي ثانية."),
    ("this machine's resolver could not answer for {}: {}. That is the resolver the browser uses too, so a browser that works means the answer is being cached somewhere rather than resolved.", "ريسولفر الجهاز مردّش على {}: {}. ده نفس الريسولفر اللي المتصفح بيستخدمه، فلو المتصفح بيفتح الصفحات يبقى الإجابة متخزنة في مكان. غيّر الـ DNS من الإعدادات وجرّب تاني."),
    ("this month", "الشهر ده"),
    ("this server asks for the plugin \"{}\", and the bundled core carries two: v2ray-plugin, which puts the shadowsocks stream inside a WebSocket and can add TLS, and obfs-local, which only disguises it. Change the plugin in the link, or use a server that needs neither.", "السيرفر ده بيطلب plugin اسمه \"{}\"، والـ core اللي جوه البرنامج فيه اتنين بس: v2ray-plugin، اللي بيحط ستريم الـ shadowsocks جوه WebSocket وممكن يضيف TLS، وobfs-local، اللي بيلوّي شكله وبس. غيّر الـ plugin في اللينك، أو استخدم سيرفر مش محتاج ولا واحد منهم."),
    ("this server uses {}, which the bundled sing-box core does not implement. Proxy mode cannot carry it either. Use another server, or one of the transports it does carry: tcp, ws, grpc, h2.", "السيرفر ده بيستخدم {}، والـ sing-box اللي جوه البرنامج مش بينفّذها. وضع البروكسي مش قادر يشيلها برضه. استخدم سيرفر تاني، أو واحدة من النقلات اللي بيشيلها: tcp، ws، grpc، h2."),
    ("this server uses {}, which the bundled sing-box core does not implement. VPN mode cannot carry it either. Use another server, or one of the transports it does carry: tcp, ws, grpc, h2.", "السيرفر ده بيستخدم {}، والـ sing-box اللي جوه البرنامج مش بينفّذها. وضع الـ VPN مش قادر يشيلها برضه. استخدم سيرفر تاني، أو واحدة من النقلات اللي بيشيلها: tcp، ws، grpc، h2."),
    ("this server's v2ray-plugin asks for mode=quic, which needs the QUIC part of the core, and this build leaves it out. Use mode=websocket - it is what the plugin does when no mode is named.", "الـ v2ray-plugin بتاع السيرفر ده بيطلب mode=quic، وده محتاج جزء الـ QUIC من الـ core، والنسخة دي مش حاطّاه. استخدم mode=websocket - ده اللي بيعمله الـ plugin لما مفيش mode مكتوب."),
    ("this week", "الأسبوع ده"),
    ("today", "النهاردة"),
    ("total", "الإجمالي"),
    ("trojan link has no password", "لينك الـ trojan ملوش باسورد"),
    ("trojan link is missing '@'", "لينك الـ trojan ناقصه '@'"),
    ("trojan needs a password", "trojan محتاج باسورد"),
    ("trojan with no password", "trojan من غير باسورد"),
    ("under 1 ms", "أقل من 1 مللي ثانية"),
    ("unexpected answer from {}", "رد غير متوقع من {}"),
    ("unsupported protocol {}", "بروتوكول مش مدعوم: {}"),
    ("up · {}", "طالع · {}"),
    ("updated {} ago, every {} h", "اتحدّث قبل {}، كل {} ساعة"),
    ("usually 0", "غالبًا 0"),
    ("usually empty", "غالبًا فاضي"),
    ("verbose · two lines per connection", "مفصّل · سطرين لكل اتصال"),
    ("vless link has no id", "لينك الـ vless ملوش id"),
    ("vless link is missing '@'", "لينك الـ vless ناقصه '@'"),
    ("vless with no uuid", "vless من غير uuid"),
    ("vmess link JSON is malformed", "JSON بتاع لينك الـ vmess مكسور"),
    ("vmess link has a bad port", "المنفذ في لينك الـ vmess غلط"),
    ("vmess link has no address", "لينك الـ vmess ملوش عنوان"),
    ("vmess link has no id", "لينك الـ vmess ملوش id"),
    ("vmess link is not base64 JSON", "لينك الـ vmess مش JSON متشفّر بـ base64"),
    ("vmess with no uuid", "vmess من غير uuid"),
    ("warning: start with Windows: {e}", "تحذير: يبدأ مع ويندوز: {e}"),
    ("warning: the kill switch could not be armed: {}. The tunnel still runs, but nothing is blocked if it drops.", "تحذير: الكيل سويتش ما قدرش يتسلّح: {}. النفق لسه شغال، بس مفيش حاجة متقفلة لو وقع."),
    ("warning: the kill switch was not armed: the server address is not one this app can allow through, so blocking everything would also block the tunnel.", "تحذير: الكيل سويتش ما اتسلّحش: عنوان السيرفر مش من العناوين اللي البرنامج يقدر يسمح بيها، فقفل كل حاجة كان هيقفل النفق نفسه."),
    ("wintun.dll is missing or blocked, so VPN mode cannot create the tunnel adapter. Put wintun.dll back next to V2RayRust.exe, or switch to Proxy mode.", "wintun.dll ناقص أو مقفول، فوضع الـ VPN مش قادر يعمل أداة النفق. رجّع wintun.dll جنب V2RayRust.exe، أو حوّل لوضع البروكسي."),
    ("{}  ·  THE APPS THAT USED IT", "{}  ·  البرامج اللي استخدمته"),
    ("{} (VPN mode only)", "{} (وضع الـ VPN بس)"),
    ("{} Click to ping this server again", "{} دوس تعمل بينج للسيرفر ده تاني"),
    ("{} Session time starts when the tunnel is confirmed.", "{} وقت الجلسة بيبدأ لما النفق يتأكد."),
    ("{} addresses: {} IPv4, {} IPv6", "{} عنوان: {} IPv4، {} IPv6"),
    ("{} answered with no address at all. Check the name in the link.", "{} رد من غير أي عنوان خالص. شوف الاسم اللي في اللينك."),
    ("{} answered with no address.", "{} رد من غير أي عنوان."),
    ("{} could not be reached: {}.", "مش ممكن نوصل لـ{}: {}."),
    ("{} could not be read by this build: {}. The file they came from is kept as a backup.", "{} مش مقروءين في النسخة دي: {}. الملف اللي جم منه محفوظ كنسخة احتياطية."),
    ("{} d", "{} يوم"),
    ("{} did not answer.", "{} مردش."),
    ("{} h", "{} ساعة"),
    ("{} has no address", "{} مالوش عنوان"),
    ("{} has no address to dial.", "{} مالوش عنوان يتصل بيه."),
    ("{} has no program file behind it, so it cannot be a rule.", "{} مفيش وراه ملف برنامج، فمش ممكن يبقى قاعدة."),
    ("{} is not an IP address.", "{} مش عنوان IP."),
    ("{} is not supported", "{} مش مدعوم"),
    ("{} is {} times faster than {} on this server.", "{} أسرع {} مرة من {} على السيرفر ده."),
    ("{} min", "{} دقيقة"),
    ("{} mode did not come up within 30 seconds", "وضع {} ماجاش في خلال 30 ثانية"),
    ("{} ms", "{} مللي ثانية"),
    ("{} ms, from the core's own delay test. The core fetched {} through {} and timed it, so the number is what this server did with a real request, not how fast something answered its address.", "{} مللي ثانية، من اختبار التأخير بتاع الـ core نفسه. الـ core جاب {} من خلال {} ووقّته، فالرقم ده اللي السيرفر عمله بطلب حقيقي، مش سرعة حد رد على عنوانه."),
    ("{} needs an id", "{} محتاج id"),
    ("{} of {} used", "{} من {} مستخدم"),
    ("{} rule in the config", "قاعدة واحدة في الإعدادات"),
    ("{} rules in the config", "{} قاعدة في الإعدادات"),
    ("{} selected", "{} متحدد"),
    ("{} server in the file cannot be built by this build. Nothing will be written over them.", "{} سيرفر في الملف مش هيتقرا بالبناء ده. مش هيتكتب فوقه حاجة."),
    ("{} server(s) skipped: {}", "{} سيرفر اتخطّى: {}"),
    ("{} servers", "{} سيرفر"),
    ("{} servers in the file cannot be built by this build. Nothing will be written over them.", "{} سيرفرات في الملف مش هيتقروا بالبناء ده. مش هيتكتب فوقهم حاجة."),
    ("{} servers left out of the last update: {}", "{} سيرفر اتسابوا من آخر تحديث: {}"),
    ("{} set by you", "{} متغيّرة"),
    ("{} stored, {} ignored", "{} متخزّن، {} متجاهل"),
    ("{} was shared with its address hidden, so it cannot be edited. Delete it and add another if it stops working.", "{} اتشارك معاك وعنوانه مخفي، فمينفعش يتعدّل. امسحه وضيف غيره لو وقف عن الشغل."),
    ("{} was shared with its address hidden, so it cannot be shown as a QR code.", "{} اتشارك معاك وعنوانه مخفي، فمينفعش يطلع كود QR."),
    ("{}:{} is not an address this machine can dial.", "{}:{} مش عنوان الجهاز يقدر يتصل بيه."),
];

/// A lock for tests that change the language: it is a process-global, the
/// library tests run in parallel, and two of them flipping it under each other
/// is a race that shows up as a test failing once in a while - the shape this
/// release exists to remove.
#[cfg(test)]
pub fn test_lock() -> std::sync::MutexGuard<'static, ()> {
    static L: std::sync::Mutex<()> = std::sync::Mutex::new(());
    L.lock().unwrap_or_else(|e| e.into_inner())
}

#[cfg(test)]
mod tests {

    /// A tooltip needs the sentence before it is reversed, so that the wrap can
    /// happen on the text as it was written.
    ///
    /// `trf` shapes; `trf_plain` does not, and the two have to differ or a
    /// tooltip built from a sentence with a value in it would wrap the wrong
    /// way round. The sentence here is in the table and has one hole.
    #[test]
    fn trf_plain_leaves_the_sentence_unshaped_and_trf_shapes_it() {
        let _g = super::test_lock();
        super::set(super::Lang::Arabic);
        let sentence = super::trf_plain("{} Session time starts when the tunnel is confirmed.", &[&"12m"]);
        let shaped = super::trf("{} Session time starts when the tunnel is confirmed.", &[&"12m"]);
        assert!(sentence.starts_with("12m"), "the plain sentence is in reading order: {sentence:?}");
        assert_eq!(shaped, v2rayrust_arabic_shape(&sentence), "trf is the plain sentence shaped once");
        assert_ne!(sentence, shaped, "the table has this sentence, so shaping has to change it");
        super::set(super::Lang::English);
    }

    fn v2rayrust_arabic_shape(s: &str) -> String {
        crate::arabic::shape_in(s, true).into_owned()
    }
    use super::*;

    #[test]
    fn a_template_fills_its_holes_in_order() {
        // first statement: this test changes the language, and a lock taken
        // halfway protects only the half it is taken in
        let _serial = test_lock();
        set(Lang::Arabic);
        // the holes are filled in the order the sentence was written, and the
        // finished sentence is shaped: the first argument is the one the reader
        // meets first, which on the screen is the one furthest to the right
        let filled = trf("{} of {} used", &[&"38.0 GB", &"100 GB"]);
        assert_eq!(
            filled,
            crate::arabic::shape_in("38.0 GB من 100 GB مستخدم", true)
        );
        let first = filled.find("38.0").expect("the first argument is drawn");
        let second = filled.find("100 GB").expect("the second argument is drawn");
        assert!(
            first > second,
            "the first argument has to sit to the right of the second: {filled}"
        );
        assert!(!filled.contains("{}"), "a hole was left in the sentence: {filled}");
        set(Lang::English);
        assert_eq!(trf("{} of {} used", &[&1, &2]), "1 of 2 used");
        assert_eq!(trf("{} of {} used", &[&1]), "1 of {} used");
    }

    #[test]
    fn the_table_is_sorted_by_its_english_side() {
        // first statement: everything below reads or changes the language, and
        // a lock taken halfway protects the half it is taken in
        let _serial = test_lock();
        for w in TABLE.windows(2) {
            assert!(w[0].0 < w[1].0, "out of order: {:?} then {:?}", w[0].0, w[1].0);
        }
    }

    #[test]
    fn no_entry_appears_twice() {
        for w in TABLE.windows(2) {
            assert_ne!(w[0].0, w[1].0);
        }
    }

    #[test]
    fn every_entry_is_translated_and_neither_side_is_empty() {
        for (en, ar) in TABLE {
            assert!(!en.trim().is_empty());
            assert!(!ar.trim().is_empty(), "{en:?} has no Arabic");
            assert_ne!(en, ar, "{en:?} was left as it is");
        }
    }

    #[test]
    fn a_number_in_the_table_is_written_0_to_9() {
        // his rule: numbers are Latin everywhere, including inside a sentence
        for (en, ar) in TABLE {
            for side in [en, ar] {
                assert!(
                    !side.chars().any(|c| matches!(c as u32, 0x0660..=0x0669 | 0x06F0..=0x06F9)),
                    "Arabic-Indic digit in {side:?}"
                );
            }
        }
    }

    #[test]
    fn a_string_the_table_does_not_have_falls_back_to_the_english() {
        assert_eq!(ar("a sentence nobody translated"), "");
        assert_eq!(ar("New look"), "الشكل الجديد");
        assert_eq!(ar("New Look"), "");
    }

    /// Every number the release report quotes comes from here rather than from
    /// somebody counting by hand. Run with `--nocapture` to read them.
    #[test]
    fn the_numbers_the_report_quotes_are_printed_by_a_test() {
        println!("lang::TABLE.len() = {}", TABLE.len());
        println!("lang::wired_pages().len() = {}", wired_pages().len());
        println!("lang::missing() = {}", missing());
        assert!(!TABLE.is_empty(), "the table is empty");
        assert!(TABLE.len() >= 65, "the table lost entries: {}", TABLE.len());
    }

    /// The release gate: six pages or none.
    #[test]
    fn the_release_ships_all_six_pages() {
        assert_eq!(
            wired_pages(),
            ["settings", "home", "apps", "traffic", "log", "dialogs"],
            "the Arabic pass ships all six pages or none of them"
        );
    }

    #[test]
    fn the_language_setting_moves_the_whole_window() {
        // first statement, for the same reason as above: this one changes the
        // language more often than any test in the file
        let _serial = test_lock();
        set(Lang::Arabic);
        assert_eq!(get(), Lang::Arabic);
        assert_eq!(
            tr("New look"),
            crate::arabic::shape_in("الشكل الجديد", true),
            "tr hands the window the shaped sentence, not the logical one"
        );
        set(Lang::English);
        assert_eq!(get(), Lang::English);
        assert_eq!(tr("New look"), "New look");
        set(Lang::Arabic);
    }
}
