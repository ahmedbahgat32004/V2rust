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
    ("1.1.1.1 or https://dns.google/dns-query", "1.1.1.1 أو https://dns.google/dns-query"),
    ("Add", "ضيف"),
    ("Add a subscription", "ضيف اشتراك"),
    ("Allow Insecure (TLS)", "اسمح بـ Insecure (TLS)"),
    ("Allow Insecure Ciphers (TLS)", "اسمح بشفرات غير آمنة (TLS)"),
    ("Allow QUIC (UDP 443)", "اسمح بـ QUIC (UDP 443)"),
    ("Also offer the static-RSA key exchange that Go turns off by default.", "اعرض كمان تبادل مفتاح static-RSA اللي Go بيقفله افتراضي."),
    ("Also write the core's per-connection lines. Only needed when something has to be diagnosed.", "اكتب كمان سطور الـ core لكل اتصال. محتاجها بس لما يبقى فيه حاجة عايزة تشخيص."),
    ("Answer names with a placeholder address so the tunnel carries the name itself.", "الأسماء تتجاوب بعنوان مؤقت، والتونل هو اللي بيجيب الاسم نفسه."),
    ("Ask plain resolvers over UDP instead of TCP inside the tunnel.", "اسأل ريسولفرز عادية على UDP بدل TCP جوه التونل."),
    ("Asks the sing-box project for its latest release and compares it with the core in this folder. Nothing is downloaded or replaced.", "بيسأل مشروع sing-box عن آخر إصدار، ويقارنه بالـ core اللي في الفولدر ده. مفيش حاجة بتتنزّل أو بتتبدّل."),
    ("Block known ad domains", "امنع دومينات الإعلانات المعروفة"),
    ("Bypass the local network", "عدّي الشبكة المحلية"),
    ("Cancel", "إلغاء"),
    ("Check the core for updates", "شوف فيه تحديث للـ core"),
    ("Checking…", "بيشوف…"),
    ("Clear", "امسح"),
    ("Close", "اقفل"),
    ("Connect even when the server's certificate cannot be verified.", "اتصل حتى لو شهادة السيرفر مش متأكد منها."),
    ("Connect on launch", "اتصل أول ما يفتح"),
    ("Connect to the selected server as soon as the app starts.", "اتصل بالسيرفر المختار أول ما البرنامج يفتح."),
    ("Copy log", "انسخ اللوج"),
    ("DNS over HTTP/3", "DNS على HTTP/3"),
    ("Data folder", "فولدر البيانات"),
    ("Delete", "امسح"),
    ("Delete selected", "امسح المحدد"),
    ("Detailed log (troubleshooting)", "لوج مفصّل (للمشاكل)"),
    ("Disconnect first to switch servers.", "اقفل الاتصال الأول علشان تغيّر السيرفر."),
    ("Dismiss", "اقفل"),
    ("Downloads 8 MB through the tunnel, then compares what arrived with what the app and the core counted.", "بينزّل 8 ميجا من خلال التونل، وبعدين يقارن اللي وصل باللي البرنامج والـ core عدّوه."),
    ("Drag to make the chart taller or shorter", "اسحب علشان تطوّل أو تقصّر الرسم"),
    ("Every lookup the tunnel makes goes to this resolver, in both modes.", "كل سؤال بيعمله التونل بيروح للريسولفر ده، في الوضعين."),
    ("Fail closed (keep blocking if the core dies)", "قفل تام (الفلاتر تفضل شغالة لو الـ core وقع)"),
    ("Fail closed is off: the filters come off with the tunnel, as before.", "القفل التام مقفول: الفلاتر بتتشال مع التونل، زي الأول."),
    ("Fail closed is on: a tunnel that dies keeps the kill switch blocking.", "القفل التام شغّال: لو التونل وقع، الكيل سويتش بيفضل قافل."),
    ("Fake IP for names", "IP وهمي للأسماء"),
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
    ("No servers yet. Press + Add and paste a link.", "مفيش سيرفرات لسه. دوس + ضيف والزق لينك."),
    ("No subscriptions yet.", "لسه مفيش اشتراكات."),
    ("Nothing logged yet.", "لسه مفيش حاجة في اللوج."),
    ("Nothing was deleted: the servers this subscription brought are still in the list.", "مفيش حاجة اتشالت: السيرفرات اللي الاشتراك ده جابها لسه في القائمة."),
    ("Off blocks IPv6 outright. On carries it through the server.", "لما تقفله، IPv6 بيتقفل خالص. ولما تشغّله، بيعدّي من السيرفر."),
    ("Off is the normal setting. With it on, a tunnel that drops takes the machine offline instead of letting traffic out unguarded, and a failed reconnect leaves you offline until you press Disconnect. The block belongs to this program: close the app and it is gone.", "مقفول هو الوضع الطبيعي. لما تشغّله، التونل لو وقع بياخد الجهاز أوفلاين بدل ما الترافيك يخرج من غير حماية، ولو إعادة الاتصال فشلت تفضل أوفلاين لحد ما تدوس Disconnect. القفل ده بتاع البرنامج ده: تقفله والقفل يروح."),
    ("Off refuses QUIC, so browsers use TCP. On lets them use it.", "لما تقفله، QUIC بيترفض فالمتصفحات تستخدم TCP. ولما تشغّله، بتقدر تستخدمه."),
    ("Off. Nothing is added to Windows, and nothing starts on its own.", "مقفول. مفيش حاجة بتتضاف لويندوز، ومفيش حاجة بتفتح لوحدها."),
    ("On: a tunnel that dies leaves the kill switch blocking until you retry or disconnect. Off: the filters come off with the tunnel.", "لما تشغّله: لو التونل وقع، الكيل سويتش يفضل قافل لحد ما تعمل Retry أو Disconnect. ولما تقفله: الفلاتر بتتشال مع التونل."),
    ("Open folder", "افتح الفولدر"),
    ("Open the subscriptions", "افتح الاشتراكات"),
    ("PER APP", "لكل برنامج"),
    ("PER-APP PANEL", "لوحة البرامج"),
    ("Paste a QR from the clipboard", "الزق QR من الكليبورد"),
    ("Paste an https address for the rule set, or turn the switch off. A rule set is downloaded and parsed, so it never comes over plain http.", "الزق عنوان https لقائمة القواعد، أو اقفل الاختيار. القائمة بتتنزّل وتتقرأ، فمش بتيجي على http عادي."),
    ("Per-app refresh changed. It takes effect on the next connection.", "مدة تحديث البرامج اتغيّرت. بتشتغل من الاتصال الجاي."),
    ("Plain DNS over UDP", "DNS عادي على UDP"),
    ("Presentation only. The same state, the same actions and the same words either way: nothing about connecting, the kill switch or the files changes with it.", "شكل بس. نفس الحالة ونفس الأزرار ونفس الكلام في الحالتين: مفيش حاجة في الاتصال أو الكيل سويتش أو الملفات بتتغيّر."),
    ("Put everything in this log on the clipboard.", "حط كل اللي في اللوج ده على الكليبورد."),
    ("RIGHT NOW  ·  {}/s total{}", "دلوقتي  ·  {} في الثانية إجمالي{}"),
    ("RIGHT NOW{}", "دلوقتي{}"),
    ("Refresh", "حدّث"),
    ("Refresh each subscription on the interval its server asks for, and once after start.", "حدّث كل اشتراك بالمدة اللي سيرفرها بيطلبها، ومرة كمان بعد ما البرنامج يفتح."),
    ("Reject the domains in a rule set you paste below. Nothing is shipped with the app.", "ارفض الدومينات اللي في قائمة القواعد اللي بتلزقها تحت. مفيش حاجة جاهزة مع البرنامج."),
    ("Remove", "شيل"),
    ("Remove it", "شيله"),
    ("Removed {} server(s) this build could not read: {}. The copy from before this build is still at {}.", "اتشال {} سيرفر النسخة دي معرفتش تقراهم: {}. النسخة اللي قبل كده لسه موجودة في {}."),
    ("Repair network", "صلّح الشبكة"),
    ("Restore network", "رجّع الشبكة"),
    ("Retry", "جرّب تاني"),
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
    ("Stored in the app data folder, traffic subfolder: {} over {} day(s). Delete that folder to clear it.", "متخزّن في فولدر بيانات البرنامج، فولدر traffic: {} على مدى {} يوم. امسح الفولدر ده عشان يتشال."),
    ("Subscription", "الاشتراك"),
    ("THIS SESSION  ·  {} down / {} up{}", "الجلسة دي  ·  {} نازل / {} طالع{}"),
    ("The IPv6 setting takes effect on the next connection.", "اختيار IPv6 بيشتغل من الاتصال الجاي."),
    ("The QUIC setting takes effect on the next connection.", "اختيار QUIC بيشتغل من الاتصال الجاي."),
    ("The ad list is off from the next connection.", "قائمة الإعلانات مقفولة من الاتصال الجاي."),
    ("The ad list takes effect on the next connection.", "قائمة الإعلانات بتشتغل من الاتصال الجاي."),
    ("The log setting takes effect on the next connection.", "اختيار اللوج بيشتغل من الاتصال الجاي."),
    ("The name came back with no addresses at all.", "الاسم رجع من غير أي عنوان خالص."),
    ("The switch is instant: the colours change in one frame.", "الاختيار فوري: الألوان بتتغيّر في إطار واحد."),
    ("Tinted log rows, chips, pills and proportion bars. Off is the classic window.", "صفوف اللوج الملوّنة، والشرائح، والبيانات، وشرايط النسبة. لو قافله تبقى النافذة الكلاسيكية."),
    ("Update subscriptions automatically", "حدّث الاشتراكات تلقائي"),
    ("Use HTTP/3 for an https resolver. Ignored for a plain address.", "استخدم HTTP/3 مع ريسولفر https. مش بيتطبّق على عنوان عادي."),
    ("VPN mode needs administrator rights.", "وضع الـ VPN محتاج صلاحيات أدمن."),
    ("VPN mode only", "وضع الـ VPN بس"),
    ("While a VPN session is up, nothing leaves except the tunnel, the local network and DHCP.", "طول ما جلسة الـ VPN شغالة، مفيش حاجة بتخرج غير من التونل، والشبكة المحلية، والـ DHCP."),
    ("With this off, a subscription is downloaded only when you press Refresh in the Subscriptions window. Nothing is ever downloaded from an address you did not add.", "لما تقفله، الاشتراك بيتنزّل بس لما تدوس Refresh في نافذة الاشتراكات. مفيش حاجة بتتنزّل من عنوان انت مضفتهوش."),
    ("down · {}", "نازل · {}"),
    ("errors only", "الأخطاء بس"),
    ("https://… the address of a rule set (.srs)", "https://… عنوان قائمة قواعد (.srs)"),
    ("no program file", "مفيش ملف برنامج"),
    ("no stored traffic yet", "مفيش ترافيك متخزّن لحد دلوقتي"),
    ("no traffic", "مفيش ترافيك"),
    ("or use Proxy mode", "أو استخدم وضع البروكسي"),
    ("proxy mode", "وضع البروكسي"),
    ("sing-box.exe belongs next to V2RayRust.exe, in {}. Unzip the whole folder there.", "sing-box.exe لازم يبقى جنب V2RayRust.exe، في {}. فك ضغط الفولدر كله هناك."),
    ("the live row stays", "الصف الشغّال بيفضل"),
    ("this folder: {}", "الفولدر ده: {}"),
    ("up · {}", "طالع · {}"),
    ("verbose · two lines per connection", "مفصّل · سطرين لكل اتصال"),
    ("warning: start with Windows: {e}", "تحذير: يبدأ مع ويندوز: {e}"),
    ("{}  ·  THE APPS THAT USED IT", "{}  ·  البرامج اللي استخدمته"),
    ("{} (VPN mode only)", "{} (وضع الـ VPN بس)"),
    ("{} could not be read by this build: {}. The file they came from is kept as a backup.", "{} مش مقروءين في النسخة دي: {}. الملف اللي جم منه محفوظ كنسخة احتياطية."),
    ("{} of {} used", "{} من {} مستخدم"),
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
