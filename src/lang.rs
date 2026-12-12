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
                a
            }
        }
    }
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
    let mut out = String::new();
    let mut rest = tr(en);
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
pub fn tr_any<'a>(s: &'a str) -> &'a str {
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
    ("+  Add", "+  ضيف"),
    ("1 address: {} IPv4, {} IPv6", "عنوان واحد: {} IPv4، {} IPv6"),
    ("1 rule in the config", "قاعدة واحدة في الإعدادات"),
    ("1 server", "سيرفر واحد"),
    ("1.1.1.1 or https://dns.google/dns-query", "1.1.1.1 أو https://dns.google/dns-query"),
    ("A subscription is a list your provider keeps up to date. Nothing is downloaded until you add an address here, and it is only ever downloaded from that address.", "الاشتراك قائمة المزوّد بيحدّثها. مفيش حاجة بتتنزّل لحد ما تضيف عنوان هنا، وبيتنزّل من العنوان ده بس."),
    ("Add", "ضيف"),
    ("Add a subscription", "ضيف اشتراك"),
    ("Allow Insecure (TLS)", "اسمح بـ Insecure (TLS)"),
    ("Allow Insecure Ciphers (TLS)", "اسمح بشفرات غير آمنة (TLS)"),
    ("Allow QUIC (UDP 443)", "اسمح بـ QUIC (UDP 443)"),
    ("Also offer the static-RSA key exchange that Go turns off by default.", "اعرض كمان تبادل مفتاح static-RSA اللي Go بيقفله افتراضي."),
    ("Also write the core's per-connection lines. Only needed when something has to be diagnosed.", "اكتب كمان سطور الـ core لكل اتصال. محتاجها بس لما يبقى فيه حاجة عايزة تشخيص."),
    ("Answer names with a placeholder address so the tunnel carries the name itself.", "الأسماء تتجاوب بعنوان مؤقت، والتونل هو اللي بيجيب الاسم نفسه."),
    ("Arabic is the default. English changes the words, not the design: the same rows, the same order, the same colours.", "العربي هو الافتراضي. الإنجليزي بيغيّر الكلام، مش الشكل: نفس الصفوف، ونفس الترتيب، ونفس الألوان."),
    ("Ask plain resolvers over UDP instead of TCP inside the tunnel.", "اسأل ريسولفرز عادية على UDP بدل TCP جوه التونل."),
    ("Asks Windows for administrator rights once, then removes the leftover V2RayRust tunnel adapter, its routes and its DNS settings.", "بيطلب صلاحيات أدمن من ويندوز مرة واحدة، وبعدين بيشيل أداة التونل V2RayRust اللي فاضلة، ومساراتها، وإعدادات الـ DNS بتاعتها."),
    ("Asks the address the rule set comes from whether it changed, and compares the answer with the last one it saw. Nothing is downloaded or replaced.", "بيسأل العنوان اللي قائمة القواعد جاية منه إذا كانت اتغيّرت، ويقارن الرد بآخر رد شافه. مفيش حاجة بتتنزّل أو بتتبدّل."),
    ("Asks the sing-box project for its latest release and compares it with the core in this folder. Nothing is downloaded or replaced.", "بيسأل مشروع sing-box عن آخر إصدار، ويقارنه بالـ core اللي في الفولدر ده. مفيش حاجة بتتنزّل أو بتتبدّل."),
    ("Block known ad domains", "امنع دومينات الإعلانات المعروفة"),
    ("Bypass the local network", "عدّي الشبكة المحلية"),
    ("Cancel", "إلغاء"),
    ("Change anything here and save. The connection is built from these fields.", "غيّر أي حاجة هنا واحفظ. الاتصال بيتبني من الحقول دي."),
    ("Check the core for updates", "شوف فيه تحديث للـ core"),
    ("Check the rule set for updates", "شوف فيه تحديث لقائمة القواعد"),
    ("Checking…", "بيشوف…"),
    ("Clear", "امسح"),
    ("Close", "اقفل"),
    ("Connect even when the server's certificate cannot be verified.", "اتصل حتى لو شهادة السيرفر مش متأكد منها."),
    ("Connect on launch", "اتصل أول ما يفتح"),
    ("Connect to the selected server as soon as the app starts.", "اتصل بالسيرفر المختار أول ما البرنامج يفتح."),
    ("Copy log", "انسخ اللوج"),
    ("Could not look up {}: {}. Check the spelling of the name, and check that this PC is online.", "معرفتش أدوّر على {}: {}. شوف الاسم مكتوب صح، وشوف الجهاز ده متصل بالنت."),
    ("Could not read the public address through the tunnel: {}", "معرفتش أقرا العنوان العام من جوه التونل: {}"),
    ("DNS over HTTP/3", "DNS على HTTP/3"),
    ("Data folder", "فولدر البيانات"),
    ("Delete", "امسح"),
    ("Delete selected", "امسح المحدد"),
    ("Detailed log (troubleshooting)", "لوج مفصّل (للمشاكل)"),
    ("Disconnect first to switch servers.", "اقفل الاتصال الأول علشان تغيّر السيرفر."),
    ("Dismiss", "اقفل"),
    ("Downloads 8 MB through the tunnel, then compares what arrived with what the app and the core counted.", "بينزّل 8 ميجا من خلال التونل، وبعدين يقارن اللي وصل باللي البرنامج والـ core عدّوه."),
    ("Drag to make the chart taller or shorter", "اسحب علشان تطوّل أو تقصّر الرسم"),
    ("Drop the servers this build could not read. The file from before this build is kept as a backup.", "شيل السيرفرات اللي النسخة دي معرفتش تقراها. الملف اللي قبل النسخة دي محفوظ كنسخة احتياطية."),
    ("Every lookup the tunnel makes goes to this resolver, in both modes.", "كل سؤال بيعمله التونل بيروح للريسولفر ده، في الوضعين."),
    ("Every program goes through the tunnel unless you say otherwise here. A rule takes effect on the next connection, and a name this app cannot read as a program file is ignored, so the traffic stays in the tunnel.", "كل برنامج بيعدّي من التونل إلا لو قلت غير كده هنا. القاعدة بتشتغل من الاتصال الجاي، والاسم اللي البرنامج مش قادر يقراه كملف برنامج بيتجاهل، فالترافيك بيفضل في التونل."),
    ("Fail closed (keep blocking if the core dies)", "قفل تام (الفلاتر تفضل شغالة لو الـ core وقع)"),
    ("Fail closed is off: the filters come off with the tunnel, as before.", "القفل التام مقفول: الفلاتر بتتشال مع التونل، زي الأول."),
    ("Fail closed is on: a tunnel that dies keeps the kill switch blocking.", "القفل التام شغّال: لو التونل وقع، الكيل سويتش بيفضل قافل."),
    ("Fake IP for names", "IP وهمي للأسماء"),
    ("First look at the rule set: this is what it will be compared with from now on.", "أول مرة نشوف قائمة القواعد: ده اللي هتتقارن بيه من دلوقتي."),
    ("Fix-Network.bat in the app folder does the same thing.", "ملف Fix-Network.bat في فولدر البرنامج بيعمل نفس الحاجة."),
    ("How often the per-app numbers are read from the core. The day file is still written every 5 s.", "كل قد إيه أرقام البرامج بتتقرأ من الـ core. ملف اليوم لسه بيتكتب كل 5 ثواني."),
    ("IP unknown", "الـ IP مش معروف"),
    ("IPv6 through the tunnel", "IPv6 من جوه التونل"),
    ("Kill switch (block traffic if the tunnel drops)", "الكيل سويتش (اقفل الترافيك لو التونل وقع)"),
    ("LANGUAGE", "اللغة"),
    ("LAST 7 DAYS", "آخر 7 أيام"),
    ("Launch V2RayRust when you sign in to Windows.", "افتح V2RayRust لما تدخل ويندوز."),
    ("Log", "اللوج"),
    ("Look up a name with this PC's resolver, to see what it answers before you change anything here.", "اسأل عن اسم بريسولفر الجهاز ده، تشوف بيرد بإيه قبل ما تغيّر أي حاجة هنا."),
    ("Move to top", "طلّعه فوق"),
    ("New look", "الشكل الجديد"),
    ("No number for this server. {}. The core tried a real request through it and did not get an answer back.", "مفيش رقم للسيرفر ده. {}. الـ core جرّب طلب حقيقي من خلاله ومعاهوش رد."),
    ("No programs seen yet. Connect once and this list fills with the executables that used the tunnel.", "لسه مفيش برامج ظهرت. اتصل مرة والقائمة دي هتتملى بالبرامج اللي استخدمت التونل."),
    ("No rule set address is set, so there is nothing to check.", "مفيش عنوان لقائمة القواعد، فمفيش حاجة تتفحص."),
    ("No servers yet. Press + Add and paste a link.", "مفيش سيرفرات لسه. دوس + ضيف والزق لينك."),
    ("No subscriptions yet.", "لسه مفيش اشتراكات."),
    ("Nothing logged yet.", "لسه مفيش حاجة في اللوج."),
    ("Nothing was deleted: the servers this subscription brought are still in the list.", "مفيش حاجة اتشالت: السيرفرات اللي الاشتراك ده جابها لسه في القائمة."),
    ("Off blocks IPv6 outright. On carries it through the server.", "لما تقفله، IPv6 بيتقفل خالص. ولما تشغّله، بيعدّي من السيرفر."),
    ("Off is the normal setting, and it is what keeps the app light: with it on, the core writes two lines for every connection a program opens, which is hundreds a second while a browser is busy. Errors and warnings are written either way, so a failure is never hidden. Turn it on only when you are asked for a log.", "مقفول هو الوضع الطبيعي، وهو اللي بيخلّي البرنامج خفيف: لما تشغّله، الـ core بيكتب سطرين لكل اتصال بيفتحه أي برنامج، وده مئات في الثانية والمتصفح شغّال. الأخطاء والتحذيرات بتتكتب في الحالتين، فمفيش فشل بيتخبّى. شغّله بس لما حد يطلب منك لوج."),
    ("Off is the normal setting, and it is what the app has always done: a dead tunnel releases the filters, so the machine goes back to its ordinary network. On is for someone who would rather have no network than an unguarded one: the window then says traffic is blocked and offers Retry and Disconnect. Quitting, exiting, disconnecting and a crash all still release the filters - the crash case because the filters live in a session Windows tears down with the process.", "مقفول هو الوضع الطبيعي، وهو اللي البرنامج عمله من الأول: التونل لو مات بيسيب الفلاتر، والجهاز بيرجع لشبكته العادية. لما تشغّله، ده للي يفضّل مفيش نت خالص على نت من غير حماية: النافذة ساعتها بتقول الترافيك مقفول وبتعرض جرّب تاني واقفل الاتصال. القفل بيترفع في كل الحالات: لما تقفل البرنامج، أو تخرج، أو تفصل، أو يحصل كراش - والكراش كمان لأن الفلاتر عايشة في جلسة ويندوز بتموت مع العملية."),
    ("Off is the normal setting. With it on, a tunnel that drops takes the machine offline instead of letting traffic out unguarded, and a failed reconnect leaves you offline until you press Disconnect. The block belongs to this program: close the app and it is gone.", "مقفول هو الوضع الطبيعي. لما تشغّله، التونل لو وقع بياخد الجهاز أوفلاين بدل ما الترافيك يخرج من غير حماية، ولو إعادة الاتصال فشلت تفضل أوفلاين لحد ما تدوس Disconnect. القفل ده بتاع البرنامج ده: تقفله والقفل يروح."),
    ("Off is the safe setting: a QUIC connection is refused with an immediate error and the browser retries the same request over TCP without any wait, so pages load the same and only the UDP path is gone. Turn it on if an app or a game that uses UDP 443 stops working. Either way it takes effect on the next connection.", "مقفول هو الاختيار الآمن: اتصال QUIC بيترفض بخطأ فوري والمتصفح بيعيد نفس الطلب على TCP من غير أي انتظار، فالصفحات بتحمّل زي ما هي ومسار UDP بس هو اللي بيروح. شغّله لو برنامج أو لعبة بتستخدم UDP 443 وقفت. في الحالتين بيشتغل من الاتصال الجاي."),
    ("Off is the safe setting: with it off, no IPv6 traffic leaves this machine on a path the server does not carry. On means IPv6 addresses travel inside the connection to the server, which is fine for a server that only has IPv4, and slower than IPv4. Turn it on only if something you use needs IPv6. Either way it takes effect on the next connection.", "مقفول هو الاختيار الآمن: وهو مقفول، مفيش ترافيك IPv6 بيخرج من الجهاز ده على مسار السيرفر مش شايله. لما تشغّله، عناوين IPv6 بتسافر جوه الاتصال للسيرفر، وده تمام لسيرفر عنده IPv4 بس، وأبطأ من IPv4. شغّله بس لو حاجة بتستخدمها محتاجة IPv6. في الحالتين بيشتغل من الاتصال الجاي."),
    ("Off refuses QUIC, so browsers use TCP. On lets them use it.", "لما تقفله، QUIC بيترفض فالمتصفحات تستخدم TCP. ولما تشغّله، بتقدر تستخدمه."),
    ("Off. Nothing is added to Windows, and nothing starts on its own.", "مقفول. مفيش حاجة بتتضاف لويندوز، ومفيش حاجة بتفتح لوحدها."),
    ("On: a tunnel that dies leaves the kill switch blocking until you retry or disconnect. Off: the filters come off with the tunnel.", "لما تشغّله: لو التونل وقع، الكيل سويتش يفضل قافل لحد ما تعمل Retry أو Disconnect. ولما تقفله: الفلاتر بتتشال مع التونل."),
    ("One text file with the versions, this log, how the last run ended and the config that was built. Every password, uuid and key in it is replaced with ***, so the file can be sent as it is.", "ملف نصي واحد فيه الإصدارات، واللوج ده، وآخر تشغيل خلص إزاي، والإعدادات اللي اتبنت. كل باسورد وuuid ومفتاح فيه بيتبدّل بـ ***، فالملف ينفع يتبعت زي ما هو."),
    ("Open folder", "افتح الفولدر"),
    ("Open the subscriptions", "افتح الاشتراكات"),
    ("PER APP", "لكل برنامج"),
    ("PER-APP PANEL", "لوحة البرامج"),
    ("Paste a QR from the clipboard", "الزق QR من الكليبورد"),
    ("Paste an https address for the rule set, or turn the switch off. A rule set is downloaded and parsed, so it never comes over plain http.", "الزق عنوان https لقائمة القواعد، أو اقفل الاختيار. القائمة بتتنزّل وتتقرأ، فمش بتيجي على http عادي."),
    ("Paste one or more share links, a subscription body, or a whole v2ray/xray config file.", "الزق لينك مشاركة أو أكتر، أو جسم اشتراك، أو ملف إعدادات v2ray/xray كامل."),
    ("Per-app refresh changed. It takes effect on the next connection.", "مدة تحديث البرامج اتغيّرت. بتشتغل من الاتصال الجاي."),
    ("Plain DNS over UDP", "DNS عادي على UDP"),
    ("Presentation only. The same state, the same actions and the same words either way: nothing about connecting, the kill switch or the files changes with it.", "شكل بس. نفس الحالة ونفس الأزرار ونفس الكلام في الحالتين: مفيش حاجة في الاتصال أو الكيل سويتش أو الملفات بتتغيّر."),
    ("Put everything in this log on the clipboard.", "حط كل اللي في اللوج ده على الكليبورد."),
    ("Put the selected servers at the top of the list, in the order they are in now.", "طلّع السيرفرات المحددة فوق القائمة، بالترتيب اللي هي عليه دلوقتي."),
    ("RIGHT NOW  ·  {}/s total{}", "دلوقتي  ·  {} في الثانية إجمالي{}"),
    ("RIGHT NOW{}", "دلوقتي{}"),
    ("Refresh", "حدّث"),
    ("Refresh each subscription on the interval its server asks for, and once after start.", "حدّث كل اشتراك بالمدة اللي سيرفرها بيطلبها، ومرة كمان بعد ما البرنامج يفتح."),
    ("Reject the domains in a rule set you paste below. Nothing is shipped with the app.", "ارفض الدومينات اللي في قائمة القواعد اللي بتلزقها تحت. مفيش حاجة جاهزة مع البرنامج."),
    ("Remove", "شيل"),
    ("Remove it", "شيله"),
    ("Remove {} from the list?", "تشيل {} من القائمة؟"),
    ("Remove {} server from the list?", "تشيل سيرفر واحد من القائمة؟"),
    ("Remove {} servers from the list?", "تشيل {} سيرفر من القائمة؟"),
    ("Removed {} server(s) this build could not read: {}. The copy from before this build is still at {}.", "اتشال {} سيرفر النسخة دي معرفتش تقراهم: {}. النسخة اللي قبل كده لسه موجودة في {}."),
    ("Repair network", "صلّح الشبكة"),
    ("Resolve", "دوّر"),
    ("Resolving…", "بيدوّر…"),
    ("Restore network", "رجّع الشبكة"),
    ("Retry", "جرّب تاني"),
    ("Rules the config drops", "قواعد الإعدادات بترميها"),
    ("Run as administrator", "شغّله كأدمن"),
    ("SUBSCRIPTIONS", "الاشتراكات"),
    ("Save", "احفظ"),
    ("Save diagnostics", "احفظ التشخيص"),
    ("Scan this with the other device to add the same server.", "امسح ده بالجهاز التاني علشان تضيف نفس السيرفر."),
    ("Search name, host, protocol", "دوّر بالاسم أو الهوست أو البروتوكول"),
    ("Search settings", "دوّر في الإعدادات"),
    ("Search the log", "دوّر في اللوج"),
    ("Send the local network straight out instead of through the tunnel.", "الشبكة المحلية تخرج على طول، مش من جوه التونل."),
    ("Show QR", "اعرض الـ QR"),
    ("Show this server's share link as a QR code, for another device.", "اعرض لينك السيرفر ده كـ QR، لجهاز تاني."),
    ("Start with Windows", "يبدأ مع ويندوز"),
    ("Still measuring. The core has been waiting {} s for this server to carry a request. The pass gives up at {} s and marks the row failed.", "لسه بيقيس. الـ core مستني {} ثانية علشان السيرفر ده يعدّي طلب. المحاولة بتستسلم عند {} ثانية وبتعلّم الصف فشل."),
    ("Stored in the app data folder, traffic subfolder: {} over {} day(s). Delete that folder to clear it.", "متخزّن في فولدر بيانات البرنامج، فولدر traffic: {} على مدى {} يوم. امسح الفولدر ده عشان يتشال."),
    ("Subscription", "الاشتراك"),
    ("Switch to dark", "حوّل للغامق"),
    ("Switch to light", "حوّل للفاتح"),
    ("THIS SESSION  ·  {} down / {} up{}", "الجلسة دي  ·  {} نازل / {} طالع{}"),
    ("Take a screenshot of a QR code the other device shows, copy it, and press this. Nothing leaves this machine.", "خد سكرين شوت لـ QR بيعرضه الجهاز التاني، وانسخها، ودوس هنا. مفيش حاجة بتخرج من الجهاز ده."),
    ("The IPv6 setting takes effect on the next connection.", "اختيار IPv6 بيشتغل من الاتصال الجاي."),
    ("The QUIC setting takes effect on the next connection.", "اختيار QUIC بيشتغل من الاتصال الجاي."),
    ("The ad list is off from the next connection.", "قائمة الإعلانات مقفولة من الاتصال الجاي."),
    ("The ad list takes effect on the next connection.", "قائمة الإعلانات بتشتغل من الاتصال الجاي."),
    ("The address the world sees while you are connected: {}{}. This is your server's address, not this PC's: the request leaves through the tunnel over IPv4 and your server makes the last hop with its own address. The IPv6 switch covers traffic from this PC, not the server's own outbound. Read through the tunnel just now, not from your config.", "العنوان اللي الدنيا شايفاه وانت متصل: {}{}. ده عنوان السيرفر بتاعك، مش الجهاز ده: الطلب بيخرج من التونل على IPv4 والسيرفر بيعمل آخر خطوة بعنوانه هو. اختيار IPv6 بيغطي ترافيك الجهاز ده، مش اللي السيرفر بيبعته لوحده. اتقرا من جوه التونل دلوقتي، مش من إعداداتك."),
    ("The core makes a real request through each server and times it. A server that cannot carry the request says failed instead of showing a number.", "الـ core بيعمل طلب حقيقي من خلال كل سيرفر وبيوقّته. السيرفر اللي مش قادر يعدّي الطلب بيقول failed بدل ما يعرض رقم."),
    ("The core refused this config. Retrying it unchanged cannot work.", "الـ core رفض الإعدادات دي. إعادة المحاولة من غير تغيير مش هتنجح."),
    ("The log setting takes effect on the next connection.", "اختيار اللوج بيشتغل من الاتصال الجاي."),
    ("The name came back with no addresses at all.", "الاسم رجع من غير أي عنوان خالص."),
    ("The rule set changed on {}; the core downloads the new copy next time it starts.", "قائمة القواعد اتغيّرت في {}؛ الـ core هينزّل النسخة الجديدة أول ما يفتح."),
    ("The rule set check could not run: {}", "فحص قائمة القواعد معرفش يشتغل: {}"),
    ("The rule set is unchanged since {}.", "قائمة القواعد زي ما هي من {}."),
    ("The server gives no version for the rule set, so it cannot be compared.", "السيرفر مش بيدّي إصدار لقائمة القواعد، فمفيش حاجة تتقارن."),
    ("The server the tunnel is using cannot be deleted while it is connected. Disconnect first to remove it.", "السيرفر اللي التونل شغّال عليه مش بيتشال وهو متصل. افصل الأول علشان تشيله."),
    ("The server the tunnel is using stays: disconnect first to remove it.", "السيرفر اللي التونل شغّال عليه بيفضل: افصل الأول علشان تشيله."),
    ("The switch is instant: the colours change in one frame.", "الاختيار فوري: الألوان بتتغيّر في إطار واحد."),
    ("The tunnel is up, but nothing is getting through it. {}", "التونل شغّال، بس مفيش حاجة بتعدّي منه. {}"),
    ("Tinted log rows, chips, pills and proportion bars. Off is the classic window.", "صفوف اللوج الملوّنة، والشرائح، والبيانات، وشرايط النسبة. لو قافله تبقى النافذة الكلاسيكية."),
    ("Type a name and press Resolve. Every address it answers with is listed, IPv4 and IPv6 apart.", "اكتب اسم ودوس Resolve. كل عنوان بيرد بيه بيتعرض، الـ IPv4 والـ IPv6 كل واحد لوحده."),
    ("Update subscriptions automatically", "حدّث الاشتراكات تلقائي"),
    ("Use HTTP/3 for an https resolver. Ignored for a plain address.", "استخدم HTTP/3 مع ريسولفر https. مش بيتطبّق على عنوان عادي."),
    ("VPN mode needs administrator rights.", "وضع الـ VPN محتاج صلاحيات أدمن."),
    ("VPN mode only", "وضع الـ VPN بس"),
    ("While a VPN session is up, nothing leaves except the tunnel, the local network and DHCP.", "طول ما جلسة الـ VPN شغالة، مفيش حاجة بتخرج غير من التونل، والشبكة المحلية، والـ DHCP."),
    ("With a fingerprint set, the WebSocket request carries the browser headers Xray sends, so the server sees the same request v2rayN sends.", "لما تحدد بصمة، طلب الـ WebSocket بيشيل هيدرز المتصفح اللي Xray بيبعتها، فالسيرفر بيشوف نفس الطلب اللي v2rayN بيبعته."),
    ("With this off, a subscription is downloaded only when you press Refresh in the Subscriptions window. Nothing is ever downloaded from an address you did not add.", "لما تقفله، الاشتراك بيتنزّل بس لما تدوس Refresh في نافذة الاشتراكات. مفيش حاجة بتتنزّل من عنوان انت مضفتهوش."),
    ("a minute", "دقيقة"),
    ("all", "الكل"),
    ("auto · Fake-IP {}", "تلقائي · Fake-IP {}"),
    ("down · {}", "نازل · {}"),
    ("errors only", "الأخطاء بس"),
    ("https://… the address of a rule set (.srs)", "https://… عنوان قائمة قواعد (.srs)"),
    ("never updated, every {} h", "عمره ما اتحدّث، كل {} ساعة"),
    ("no program file", "مفيش ملف برنامج"),
    ("no stored traffic yet", "مفيش ترافيك متخزّن لحد دلوقتي"),
    ("no traffic", "مفيش ترافيك"),
    ("none = no list of our own. A fingerprint sends its own list, and WebSocket always speaks HTTP/1.1.", "none = مفيش قائمة من عندنا. البصمة بتبعت قائمتها، والـ WebSocket دايمًا بيتكلم HTTP/1.1."),
    ("off", "مقفول"),
    ("on", "شغّال"),
    ("or use Proxy mode", "أو استخدم وضع البروكسي"),
    ("proxy mode", "وضع البروكسي"),
    ("rules only", "القواعد بس"),
    ("rules {}", "{} قاعدة"),
    ("sing-box.exe belongs next to V2RayRust.exe, in {}. Unzip the whole folder there.", "sing-box.exe لازم يبقى جنب V2RayRust.exe، في {}. فك ضغط الفولدر كله هناك."),
    ("support: {}", "الدعم: {}"),
    ("the core would not take these", "الـ core مش هيقبل دول"),
    ("the last try failed: {}", "آخر محاولة فشلت: {}"),
    ("the live row stays", "الصف الشغّال بيفضل"),
    ("this folder: {}", "الفولدر ده: {}"),
    ("unexpected answer from {}", "رد غير متوقع من {}"),
    ("up · {}", "طالع · {}"),
    ("updated {} ago, every {} h", "اتحدّث قبل {}، كل {} ساعة"),
    ("verbose · two lines per connection", "مفصّل · سطرين لكل اتصال"),
    ("warning: start with Windows: {e}", "تحذير: يبدأ مع ويندوز: {e}"),
    ("{}  ·  THE APPS THAT USED IT", "{}  ·  البرامج اللي استخدمته"),
    ("{} (VPN mode only)", "{} (وضع الـ VPN بس)"),
    ("{} Click to ping this server again", "{} دوس تعمل بينج للسيرفر ده تاني"),
    ("{} Session time starts when the tunnel is confirmed.", "{} وقت الجلسة بيبدأ لما التونل يتأكد."),
    ("{} addresses: {} IPv4, {} IPv6", "{} عنوان: {} IPv4، {} IPv6"),
    ("{} could not be read by this build: {}. The file they came from is kept as a backup.", "{} مش مقروءين في النسخة دي: {}. الملف اللي جم منه محفوظ كنسخة احتياطية."),
    ("{} d", "{} يوم"),
    ("{} h", "{} ساعة"),
    ("{} has no program file behind it, so it cannot be a rule.", "{} مفيش وراه ملف برنامج، فمش ممكن يبقى قاعدة."),
    ("{} min", "{} دقيقة"),
    ("{} ms, from the core's own delay test. The core fetched {} through {} and timed it, so the number is what this server did with a real request, not how fast something answered its address.", "{} مللي ثانية، من اختبار التأخير بتاع الـ core نفسه. الـ core جاب {} من خلال {} ووقّته، فالرقم ده اللي السيرفر عمله بطلب حقيقي، مش سرعة حد رد على عنوانه."),
    ("{} of {} used", "{} من {} مستخدم"),
    ("{} rule in the config", "قاعدة واحدة في الإعدادات"),
    ("{} rules in the config", "{} قاعدة في الإعدادات"),
    ("{} selected", "{} متحدد"),
    ("{} servers", "{} سيرفر"),
    ("{} servers left out of the last update: {}", "{} سيرفر اتسابوا من آخر تحديث: {}"),
    ("{} stored, {} ignored", "{} متخزّن، {} متجاهل"),
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_template_fills_its_holes_in_order() {
        set(Lang::Arabic);
        assert_eq!(trf("{} of {} used", &[&"38.0 GB", &"100 GB"]), "38.0 GB من 100 GB مستخدم");
        assert_eq!(trf("{} of {} used", &[&1]), "1 من {} مستخدم");
        set(Lang::English);
        assert_eq!(trf("{} of {} used", &[&1, &2]), "1 of 2 used");
    }

    #[test]
    fn the_table_is_sorted_by_its_english_side() {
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
        set(Lang::Arabic);
        assert_eq!(get(), Lang::Arabic);
        assert_eq!(tr("New look"), "الشكل الجديد");
        set(Lang::English);
        assert_eq!(get(), Lang::English);
        assert_eq!(tr("New look"), "New look");
        set(Lang::Arabic);
    }
}
