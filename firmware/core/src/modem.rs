// AI-DRAFT: written by an AI assistant. Must be reviewed and understood by the team before use.
// Every AT command / response format below is [НЕ ПРОВЕРЕНО ПО ДОКУМЕНТАЦИИ] unless stated otherwise.
//
//! Transport-independent AT-command layer for the SIMCom A7670E (SMS, voice call, GNSS).
//!
//! No UART, no clock, no allocation, no floats: command builders write into a caller-provided
//! buffer, parsers take one received line, and the emergency sequence is a pure state machine
//! driven by events (timeouts are inputs, the machine never reads a clock).
//!
//! # Sources and honesty note
//!
//! Checked on 2026-12-14 against the SIMCom "A76XX Series AT Command Manual V1.12" (a family
//! manual, it does not name the A7670E; copy read:
//! <https://eicut.com/wp-content/uploads/2025/10/A76XX_Series_AT_Command_Manual_V1.12.pdf>)
//! and the A76XX Sleep Mode Application Note. Results per command: `docs/research/modem-at-check.md`.
//! Not yet checked against a real modem. The formats below were first taken from:
//!
//! * TinyGSM library source code (it targets SIM7600 / SIM800, NOT the A7670E) [НЕ ПРОВЕРЕНО ПО
//!   ДОКУМЕНТАЦИИ A7670E]:
//!   - SMS: `AT+CMGF=1`, `AT+CMGS="<number>"`, wait for `>`, text, byte 0x1A, wait up to 60 s:
//!     <https://raw.githubusercontent.com/vshymanskyy/TinyGSM/master/src/mixins/TinyGsmSMS.tpp>
//!   - Call: `ATD<number>;`, hang up `ATH`, wait for OK/BUSY/NO ANSWER/NO CARRIER (up to 60 s):
//!     <https://raw.githubusercontent.com/vshymanskyy/TinyGSM/master/src/mixins/TinyGsmCalling.tpp>
//!   - GNSS (SIM7600 file): `AT+CGPS=1` / `AT+CGPS=0`, query `AT+CGNSSINFO`, field order
//!     `mode,gps_sv,glonass_sv,beidou_sv,lat(ddmm.mmmmmm),N/S,lon(dddmm.mmmmmm),E/W,date,time,...`:
//!     <https://raw.githubusercontent.com/vshymanskyy/TinyGSM/master/src/modems/TinyGsmClientSIM7600.h>
//!     The same file also uses `AT+CHUP` for hang-up (an alternative to `ATH`).
//! * Forum report for an A7670-series board [ТОЛЬКО СНИППЕТ]: `AT+CGNSSPWR=1` -> `OK`, then the
//!   URC `+CGNSSPWR: READY!`; before a fix `AT+CGNSSINFO` returns `+CGNSSINFO: ,,,,,,,,` + `OK`:
//!   <https://forum.arduino.cc/t/t-a7670x-gps-gnss-not-working/1119704>
//!   Other forum posts say `AT+CGNSSPWR=1` returns ERROR on variants without GNSS
//!   (<https://community.lilygo.cc/post/1486>) [ТОЛЬКО СНИППЕТ].
//!
//! # Synthetic test data
//!
//! All response strings in the tests are SYNTHETIC: hand-written from the sources above, not
//! captured from a real modem. Before relying on this module they MUST be replaced / validated
//! with real captures from the A7670E (including the exact `+CGNSSINFO` field count, coordinate
//! padding, and what the modem answers to a cancelled `AT+CMGS`).
//!
//! # Injection safety
//!
//! Anything that reaches the UART goes through [`PhoneNumber`] / [`SmsText`] validation first:
//! digits with an optional leading `+`, and printable ASCII (0x20..=0x7E) text. CR, LF, Ctrl-Z
//! (0x1A), ESC (0x1B), NUL and every other control or non-ASCII byte are rejected, so user data
//! can never terminate the command, start a new one, or end the SMS body early.
//!
//! Known limit: printable ASCII is not the same as the GSM 7-bit alphabet. Characters such as
//! `@ $ _ ^ { } [ ] \ ~ |` may be mapped differently or cost two septets depending on
//! `AT+CSCS` [НЕ ПРОВЕРЕНО ПО ДОКУМЕНТАЦИИ]; the alarm texts built here only use letters, digits
//! and `. , : - space`.

use core::str;

/// Shortest accepted phone number: digits after the mandatory `+` (international format).
/// Emergency short numbers (2-4 digits) can therefore never pass, whatever the country.
/// A Kazakh mobile number is `+7` plus 10 digits = 11 digits.
pub const MIN_PHONE_DIGITS: usize = 8;
/// Longest accepted phone number in digits (E.164 limit of 15 digits [НЕ ПРОВЕРЕНО]).
pub const MAX_PHONE_DIGITS: usize = 15;
/// Longest accepted SMS text in bytes (single 160-character GSM SMS [НЕ ПРОВЕРЕНО]).
pub const MAX_SMS_LEN: usize = 160;
/// Byte that terminates the SMS body (Ctrl-Z).
pub const SMS_TERMINATOR: u8 = 0x1A;
/// Byte that cancels SMS input while the modem waits for the body (ESC).
pub const SMS_CANCEL: u8 = 0x1B;

/// Errors of the builders and validators.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ModemError {
    /// The caller-provided buffer is too small for the command.
    BufferTooSmall,
    /// Phone number is empty, longer than 15 digits or contains anything but one leading `+`
    /// and ASCII digits.
    InvalidPhone,
    /// Phone number is well-formed but not in full international format (`+` and at least
    /// [`MIN_PHONE_DIGITS`] digits), e.g. a national `8...` number or a short service number.
    NotInternational,
    /// Phone number is an emergency-service short number. The project rule is that the device
    /// never places automatic calls or SMS to 101/102/103/104/112/911/999 (see docs/safety.md).
    EmergencyNumber,
    /// SMS text is empty or contains a byte outside printable ASCII.
    InvalidText,
    /// SMS text is longer than [`MAX_SMS_LEN`].
    TextTooLong,
}

/// Short numbers of emergency services that the device must never contact automatically.
/// AI-DRAFT: the list is a conservative choice (Russia and common international numbers), the
/// team must confirm it with the supervisor. It is a second guard only: the main guarantee is the
/// international-format rule in [`PhoneNumber::new`], which no short number can pass. The list is
/// checked first so that such a number gets the clearer error [`ModemError::EmergencyNumber`].
const EMERGENCY_NUMBERS: [&str; 7] = ["101", "102", "103", "104", "112", "911", "999"];

/// Validated phone number: `+` then [`MIN_PHONE_DIGITS`]..=15 ASCII digits (international format),
/// not an emergency number. The relative's number is configured, never typed on the device.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct PhoneNumber<'a>(&'a str);

impl<'a> PhoneNumber<'a> {
    /// Validate `s` strictly. No spaces, dashes, `*`, `#`, quotes, `;` or control bytes.
    pub fn new(s: &'a str) -> Result<Self, ModemError> {
        let bytes = s.as_bytes();
        let (plus, digits) = match bytes.split_first() {
            Some((b'+', rest)) => (true, rest),
            _ => (false, bytes),
        };
        let len_ok = (1..=MAX_PHONE_DIGITS).contains(&digits.len());
        if !(len_ok && digits.iter().all(|c| c.is_ascii_digit())) {
            return Err(ModemError::InvalidPhone);
        }
        if EMERGENCY_NUMBERS.iter().any(|e| e.as_bytes() == digits) {
            return Err(ModemError::EmergencyNumber);
        }
        if !plus || digits.len() < MIN_PHONE_DIGITS {
            return Err(ModemError::NotInternational);
        }
        Ok(Self(s))
    }

    /// The validated text (safe to put between quotes or after `ATD`).
    pub fn as_str(&self) -> &'a str {
        self.0
    }
}

/// Validated SMS text: 1..=160 bytes, all printable ASCII (0x20..=0x7E).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmsText<'a>(&'a str);

impl<'a> SmsText<'a> {
    /// Validate `s` strictly (see the module docs for the injection rationale).
    pub fn new(s: &'a str) -> Result<Self, ModemError> {
        let bytes = s.as_bytes();
        if bytes.is_empty() {
            return Err(ModemError::InvalidText);
        }
        if bytes.len() > MAX_SMS_LEN {
            return Err(ModemError::TextTooLong);
        }
        if bytes.iter().all(|c| (0x20..=0x7E).contains(c)) {
            Ok(Self(s))
        } else {
            Err(ModemError::InvalidText)
        }
    }

    /// The validated text.
    pub fn as_str(&self) -> &'a str {
        self.0
    }
}

// ---------------------------------------------------------------------------------------------
// Buffer writer
// ---------------------------------------------------------------------------------------------

struct Writer<'a> {
    buf: &'a mut [u8],
    len: usize,
}

impl<'a> Writer<'a> {
    fn new(buf: &'a mut [u8]) -> Self {
        Self { buf, len: 0 }
    }

    fn put(&mut self, data: &[u8]) -> Result<(), ModemError> {
        let end = self
            .len
            .checked_add(data.len())
            .ok_or(ModemError::BufferTooSmall)?;
        self.buf
            .get_mut(self.len..end)
            .ok_or(ModemError::BufferTooSmall)?
            .copy_from_slice(data);
        self.len = end;
        Ok(())
    }

    fn put_uint(&mut self, mut n: u64) -> Result<(), ModemError> {
        let mut tmp = [0u8; 20];
        let mut i = tmp.len();
        loop {
            i -= 1;
            tmp[i] = b'0' + (n % 10) as u8;
            n /= 10;
            if n == 0 {
                break;
            }
        }
        self.put(&tmp[i..])
    }

    /// Writes `[-]I.FFFFFFF` from degrees * 1e7.
    fn put_coord(&mut self, e7: i32) -> Result<(), ModemError> {
        let v = i64::from(e7);
        if v < 0 {
            self.put(b"-")?;
        }
        let abs = v.unsigned_abs();
        self.put_uint(abs / E7)?;
        self.put(b".")?;
        let mut frac = abs % E7;
        let mut digits = [b'0'; 7];
        for slot in digits.iter_mut().rev() {
            *slot = b'0' + (frac % 10) as u8;
            frac /= 10;
        }
        self.put(&digits)
    }

    fn finish(self) -> &'a [u8] {
        let Self { buf, len } = self;
        &buf[..len]
    }
}

const E7: u64 = 10_000_000;

fn compose<'a>(buf: &'a mut [u8], parts: &[&[u8]]) -> Result<&'a [u8], ModemError> {
    let mut w = Writer::new(buf);
    for part in parts {
        w.put(part)?;
    }
    Ok(w.finish())
}

// ---------------------------------------------------------------------------------------------
// Command builders. Each returns the bytes to send (a sub-slice of `buf`).
// ---------------------------------------------------------------------------------------------

/// `ATE0\r` - switch command echo off (so echoed commands are not mistaken for responses).
pub fn echo_off(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"ATE0\r"])
}

/// `AT+CMGF=1\r` - text-mode SMS. [Checked: A76XX manual V1.12, 9.2.3; replies `OK`, max 9 s]
pub fn sms_text_mode(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"AT+CMGF=1\r"])
}

/// `AT+CMGS="<number>"\r` - start sending; the modem should answer with a `>` prompt
/// (see [`is_sms_prompt`]); only then send [`sms_body`]. [Checked: A76XX manual V1.12, 9.2.13;
/// success is `+CMGS: <mr>` then `OK`, failure `ERROR` or `+CMS ERROR: <err>`, max response 40 s]
pub fn sms_begin<'a>(buf: &'a mut [u8], to: PhoneNumber<'_>) -> Result<&'a [u8], ModemError> {
    compose(buf, &[b"AT+CMGS=\"", to.as_str().as_bytes(), b"\"\r"])
}

/// SMS body followed by the Ctrl-Z terminator (0x1A). Send after the `>` prompt.
/// [Checked: A76XX manual V1.12, 9.2.13 (`<CTRL-Z/ESC>`); 160 characters in 7-bit GSM coding]
pub fn sms_body<'a>(buf: &'a mut [u8], text: SmsText<'_>) -> Result<&'a [u8], ModemError> {
    compose(buf, &[text.as_str().as_bytes(), &[SMS_TERMINATOR]])
}

/// Single ESC byte: abort SMS input after the `>` prompt. [Checked: A76XX manual V1.12, 9.2.13;
/// a cancelled send is answered with `OK`, so `OK` alone is not proof that an SMS left]
pub fn sms_cancel(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[&[SMS_CANCEL]])
}

/// `ATD<number>;\r` - voice call (the `;` is mandatory for voice). [Checked: A76XX manual V1.12,
/// 2.2.1; success is `OK` then `VOICE CALL: BEGIN`, failure `ERROR`, `NO CARRIER` or `+CME ERROR`.
/// `BUSY` and `NO ANSWER` exist as result codes (manual 28.1) but are not listed under `ATD`]
pub fn dial<'a>(buf: &'a mut [u8], to: PhoneNumber<'_>) -> Result<&'a [u8], ModemError> {
    compose(buf, &[b"ATD", to.as_str().as_bytes(), b";\r"])
}

/// `AT+CHUP\r` - hang up a voice call. The A76XX manual (V1.12, 7.2.2) documents it as the
/// command that cancels voice calls (max response time 9 s, replies `OK` and `VOICE CALL: END: <time>`).
pub fn hangup(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"AT+CHUP\r"])
}

/// `ATH\r` - hang up, but per the A76XX manual (V1.12, 2.2.3) it ends a voice call only after
/// `AT+CVHU=0`; with the other mode it is ignored and the modem still answers `OK`. Prefer [`hangup`].
pub fn hangup_ath(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"ATH\r"])
}

/// `AT+CGNSSPWR=1\r` / `AT+CGNSSPWR=0\r` - GNSS power; SIM7600 uses `AT+CGPS=1` instead.
/// [Checked: A76XX manual V1.12, 24.2.1; replies `OK`, then the URC `+CGNSSPWR: READY!` when GNSS
/// works (about 9 s on some chips); `AT+CGNSSINFO` is valid only after that URC]
pub fn gnss_power(buf: &mut [u8], on: bool) -> Result<&[u8], ModemError> {
    if on {
        compose(buf, &[b"AT+CGNSSPWR=1\r"])
    } else {
        compose(buf, &[b"AT+CGNSSPWR=0\r"])
    }
}

/// `AT+CGNSSINFO\r` - position query. [Checked: A76XX manual V1.12, 24.2.12; the field layout is
/// ambiguous there, see [`parse_gnss_info`]]
pub fn gnss_query(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"AT+CGNSSINFO\r"])
}

// Health checks: query SIM, registration and signal while the countdown runs and log the answers.
// They never decide whether the SMS is sent (see the emergency sequence notes below).

/// `AT+CPIN?\r` - SIM state, answer parsed by [`parse_cpin`]. [Checked: A76XX manual V1.12,
/// 6.2.2; replies `+CPIN: <code>` then `OK`, or `ERROR` / `+CME ERROR: <err>`, max 9 s]
pub fn sim_status(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"AT+CPIN?\r"])
}

/// `AT+CREG?\r` - circuit-switched registration (voice and SMS), answer parsed by [`parse_creg`].
/// [Checked: A76XX manual V1.12, 4.2.1; replies `+CREG: <n>,<stat>[,<lac>,<ci>]` then `OK`, max 9 s]
pub fn cs_registration(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"AT+CREG?\r"])
}

/// `AT+CEREG?\r` - LTE (EPS) registration, answer parsed by [`parse_cereg`]. [Checked: A76XX
/// manual V1.12, 5.2.2; replies `+CEREG: <n>,<stat>[,<tac>,<ci>]` then `OK`, max 9 s]
pub fn eps_registration(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"AT+CEREG?\r"])
}

/// `AT+CSQ\r` - signal quality, answer parsed by [`parse_csq`]. [Checked: A76XX manual V1.12,
/// 3.2.2; replies `+CSQ: <rssi>,<ber>` then `OK`, max 9 s]
pub fn signal_quality(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"AT+CSQ\r"])
}

// Time (decision 14): with `AT+CTZU=1` the modem sets its clock and time zone from the network
// (NITZ); the firmware reads `AT+CCLK?` and keeps the time itself. Fallback: the UTC time of a
// GNSS fix (GNSS runs only after a confirmed fall, decision 27). Whether Kazakh operators send
// NITZ is NOT VERIFIED: check with the real SIM.

/// `AT+CTZU=1\r` - let the modem update its clock and time zone from the network (NITZ).
/// [Checked: A76XX manual V1.12, 4.2.11; replies `OK`, the setting is nonvolatile (factory 0),
/// max 9 s]
pub fn auto_time_update_on(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"AT+CTZU=1\r"])
}

/// `AT+CCLK?\r` - read the modem clock, answer parsed by [`parse_cclk`]. [Checked: A76XX manual
/// V1.12, 3.2.10; replies `+CCLK: <time>` then `OK`, max 9 s]
pub fn clock_query(buf: &mut [u8]) -> Result<&[u8], ModemError> {
    compose(buf, &[b"AT+CCLK?\r"])
}

// ---------------------------------------------------------------------------------------------
// Response parsers. Input: one received line (CR/LF/space around it is ignored).
// ---------------------------------------------------------------------------------------------

/// Final result code of a command.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FinalResult {
    /// `OK`
    Ok,
    /// `ERROR`
    Error,
    /// `+CME ERROR: <n>`; `None` when the code is not numeric (verbose mode) or out of range.
    CmeError(Option<u16>),
    /// `+CMS ERROR: <n>`; `None` as above.
    CmsError(Option<u16>),
    /// `NO CARRIER`
    NoCarrier,
    /// `BUSY`
    Busy,
    /// `NO ANSWER`
    NoAnswer,
    /// `NO DIALTONE`
    NoDialtone,
}

fn parse_uint(s: &[u8]) -> Option<u32> {
    if s.is_empty() || s.len() > 9 || !s.iter().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(s.iter().fold(0u32, |acc, c| acc * 10 + u32::from(c - b'0')))
}

fn parse_code(s: &[u8]) -> Option<u16> {
    parse_uint(s.trim_ascii()).and_then(|n| u16::try_from(n).ok())
}

/// Parse a final result line. Returns `None` for any other line (echo, URC, data lines).
/// Matching is exact: `OK` inside a longer line is not a result. [НЕ ПРОВЕРЕНО ПО ДОКУМЕНТАЦИИ]
pub fn parse_final_result(line: &[u8]) -> Option<FinalResult> {
    let l = line.trim_ascii();
    match l {
        b"OK" => return Some(FinalResult::Ok),
        b"ERROR" => return Some(FinalResult::Error),
        b"NO CARRIER" => return Some(FinalResult::NoCarrier),
        b"BUSY" => return Some(FinalResult::Busy),
        b"NO ANSWER" => return Some(FinalResult::NoAnswer),
        b"NO DIALTONE" => return Some(FinalResult::NoDialtone),
        _ => {}
    }
    if let Some(rest) = l.strip_prefix(b"+CME ERROR:") {
        return Some(FinalResult::CmeError(parse_code(rest)));
    }
    if let Some(rest) = l.strip_prefix(b"+CMS ERROR:") {
        return Some(FinalResult::CmsError(parse_code(rest)));
    }
    None
}

/// Parse `+CMGS: <mr>` (message reference). Returns `None` for anything else.
/// [Checked: A76XX manual V1.12, 9.2.13]
pub fn parse_cmgs(line: &[u8]) -> Option<u16> {
    let rest = line.trim_ascii().strip_prefix(b"+CMGS:")?;
    parse_code(rest)
}

/// True if the line reports that a voice call is over: `VOICE CALL: END: <time>` or `NO CARRIER`.
/// [Checked: A76XX manual V1.12, 2.2.3 and 7.2.2 show `VOICE CALL: END: <time>` after a local
/// hang-up; 2.2.1 lists `NO CARRIER` for a failed call. What the modem reports when the OTHER side
/// or the network ends the call is not documented there: НЕ ПРОВЕРЕНО, capture it on the board]
pub fn is_call_end(line: &[u8]) -> bool {
    let l = line.trim_ascii();
    l.starts_with(b"VOICE CALL: END") || l == b"NO CARRIER"
}

/// True if the received bytes are the SMS input prompt `>` (usually `"> "` without line end).
pub fn is_sms_prompt(data: &[u8]) -> bool {
    data.trim_ascii() == b">"
}

/// SIM state from `+CPIN: <code>`. [Checked: A76XX manual V1.12, 6.2.2, list of `<code>` values]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SimStatus {
    /// `READY`: no password pending, the SIM can be used.
    Ready,
    /// `SIM PIN`
    SimPin,
    /// `SIM PUK`
    SimPuk,
    /// `PH-SIM PIN`
    PhSimPin,
    /// `SIM PIN2`
    SimPin2,
    /// `SIM PUK2`
    SimPuk2,
    /// `PH-NET PIN`
    PhNetPin,
    /// `SIM CRASH`: SIM initialisation failed or a serious SIM access error.
    SimCrash,
    /// Any other non-empty code (not in the manual's list).
    Other,
}

/// Parse `+CPIN: <code>`. Returns `None` for any other line. A missing SIM is NOT a `+CPIN` line:
/// the modem answers with an error result (see [`parse_final_result`]) [НЕ ПРОВЕРЕНО НА МОДЕМЕ].
pub fn parse_cpin(line: &[u8]) -> Option<SimStatus> {
    let code = line.trim_ascii().strip_prefix(b"+CPIN:")?.trim_ascii();
    Some(match code {
        b"" => return None,
        b"READY" => SimStatus::Ready,
        b"SIM PIN" => SimStatus::SimPin,
        b"SIM PUK" => SimStatus::SimPuk,
        b"PH-SIM PIN" => SimStatus::PhSimPin,
        b"SIM PIN2" => SimStatus::SimPin2,
        b"SIM PUK2" => SimStatus::SimPuk2,
        b"PH-NET PIN" => SimStatus::PhNetPin,
        b"SIM CRASH" => SimStatus::SimCrash,
        _ => SimStatus::Other,
    })
}

/// Registration `<stat>` of `+CREG` / `+CEREG`. [Checked: A76XX manual V1.12, 4.2.1 and 5.2.2]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegStatus {
    /// 0: not registered and not searching.
    NotSearching,
    /// 1: registered, home network.
    Home,
    /// 2: not registered, searching (or trying to attach).
    Searching,
    /// 3: registration denied.
    Denied,
    /// 4: unknown (for LTE e.g. out of coverage).
    Unknown,
    /// 5: registered, roaming.
    Roaming,
    /// 6: registered for SMS only, home network (`+CEREG` marks it "not applicable").
    SmsOnlyHome,
    /// 7: registered for SMS only, roaming (`+CEREG` marks it "not applicable").
    SmsOnlyRoaming,
    /// 11: attached for emergency bearer services only.
    EmergencyOnly,
}

/// Read response `<prefix> <n>,<stat>[,...]`: `<n>` must be 0..=2 and `<stat>` a listed value.
/// Unsolicited codes (`<prefix> <stat>[,<lac>,<ci>]`) have no `<n>` and are rejected: the firmware
/// keeps `<n>` = 0 (the default), so they should not appear at all.
fn parse_registration(line: &[u8], prefix: &[u8]) -> Option<RegStatus> {
    let mut fields = line
        .trim_ascii()
        .strip_prefix(prefix)?
        .split(|c| *c == b',');
    let n = parse_code(fields.next()?)?;
    let stat = parse_code(fields.next()?)?;
    if n > 2 {
        return None;
    }
    Some(match stat {
        0 => RegStatus::NotSearching,
        1 => RegStatus::Home,
        2 => RegStatus::Searching,
        3 => RegStatus::Denied,
        4 => RegStatus::Unknown,
        5 => RegStatus::Roaming,
        6 => RegStatus::SmsOnlyHome,
        7 => RegStatus::SmsOnlyRoaming,
        11 => RegStatus::EmergencyOnly,
        _ => return None,
    })
}

/// Parse the `AT+CREG?` answer `+CREG: <n>,<stat>[,<lac>,<ci>]`; `None` for any other line.
pub fn parse_creg(line: &[u8]) -> Option<RegStatus> {
    parse_registration(line, b"+CREG:")
}

/// Parse the `AT+CEREG?` answer `+CEREG: <n>,<stat>[,<tac>,<ci>]`; `None` for any other line.
pub fn parse_cereg(line: &[u8]) -> Option<RegStatus> {
    parse_registration(line, b"+CEREG:")
}

/// Raw `+CSQ` values. [Checked: A76XX manual V1.12, 3.2.2]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SignalQuality {
    /// 0..=31, or 99 = not known.
    pub rssi: u8,
    /// Bit error rate class 0..=7, or 99 = not known.
    pub ber: u8,
}

impl SignalQuality {
    /// Signal strength in dBm: `-113 + 2 * rssi`; `None` when not known. The ends are bounds:
    /// 0 means -113 dBm or less, 31 means -51 dBm or more.
    pub fn dbm(&self) -> Option<i16> {
        match self.rssi {
            0..=31 => Some(-113 + 2 * i16::from(self.rssi)),
            _ => None,
        }
    }
}

/// Parse `+CSQ: <rssi>,<ber>` with exactly two fields in the documented ranges; `None` otherwise.
pub fn parse_csq(line: &[u8]) -> Option<SignalQuality> {
    let mut fields = line
        .trim_ascii()
        .strip_prefix(b"+CSQ:")?
        .split(|c| *c == b',');
    let rssi = parse_code(fields.next()?)?;
    let ber = parse_code(fields.next()?)?;
    if fields.next().is_some() {
        return None;
    }
    let rssi_ok = rssi <= 31 || rssi == 99;
    let ber_ok = ber <= 7 || ber == 99;
    if !(rssi_ok && ber_ok) {
        return None;
    }
    Some(SignalQuality {
        rssi: u8::try_from(rssi).ok()?,
        ber: u8::try_from(ber).ok()?,
    })
}

/// Earliest time the firmware should accept as a set clock: 2026-01-01T00:00:00Z. A modem clock
/// that the network never set shows some older default (the default is not in the manual).
pub const MIN_PLAUSIBLE_UNIX_S: u32 = 1_767_225_600;

fn num2(a: u8, b: u8) -> Option<u32> {
    if a.is_ascii_digit() && b.is_ascii_digit() {
        Some(u32::from(a - b'0') * 10 + u32::from(b - b'0'))
    } else {
        None
    }
}

/// Two-digit year mapped to the manual's range 1970..=2069 (3.2.10): 70..=99 -> 19yy, else 20yy.
fn full_year(yy: u32) -> u32 {
    if yy >= 70 { 1900 + yy } else { 2000 + yy }
}

fn days_in_month(year: u32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if (year.is_multiple_of(4) && !year.is_multiple_of(100)) || year.is_multiple_of(400) => {
            29
        }
        2 => 28,
        _ => 0,
    }
}

/// Seconds since 1970-01-01T00:00:00Z of a civil time (year >= 1970); `None` if a field is out
/// of range. Days are counted with the "days from civil" method (years start in March, so the
/// leap day is the last day of the year).
fn unix_seconds(year: u32, month: u32, day: u32, h: u32, m: u32, sec: u32) -> Option<i64> {
    if day == 0 || day > days_in_month(year, month) || h > 23 || m > 59 || sec > 59 {
        return None;
    }
    let y = i64::from(year) - i64::from(month <= 2);
    let era = y / 400;
    let yoe = y - era * 400;
    let mp = i64::from((month + 9) % 12);
    let doy = (153 * mp + 2) / 5 + i64::from(day) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86_400 + i64::from(h) * 3_600 + i64::from(m) * 60 + i64::from(sec))
}

/// Parse `+CCLK: "yy/MM/dd,hh:mm:ss+zz"` (local time, `zz` = offset from GMT in quarters of an
/// hour, -96..=96) into UTC unix seconds. [Checked: A76XX manual V1.12, 3.2.10] `None` for other
/// lines, malformed or impossible times, and a time without the zone: the manual says the zone is
/// returned only when it is valid (factory value: invalid), and without it there is no UTC.
/// Check the result against [`MIN_PLAUSIBLE_UNIX_S`] before trusting it.
pub fn parse_cclk(line: &[u8]) -> Option<u32> {
    let t = line
        .trim_ascii()
        .strip_prefix(b"+CCLK:")?
        .trim_ascii()
        .strip_prefix(b"\"")?
        .strip_suffix(b"\"")?;
    let &[
        y1,
        y2,
        b'/',
        mo1,
        mo2,
        b'/',
        d1,
        d2,
        b',',
        h1,
        h2,
        b':',
        mi1,
        mi2,
        b':',
        s1,
        s2,
        sign,
        z1,
        z2,
    ] = t
    else {
        return None;
    };
    let zone = i64::from(num2(z1, z2).filter(|z| *z <= 96)?) * 15 * 60;
    let zone = match sign {
        b'+' => zone,
        b'-' => -zone,
        _ => return None,
    };
    let local = unix_seconds(
        full_year(num2(y1, y2)?),
        num2(mo1, mo2)?,
        num2(d1, d2)?,
        num2(h1, h2)?,
        num2(mi1, mi2)?,
        num2(s1, s2)?,
    )?;
    u32::try_from(local - zone).ok()
}

/// A GNSS position in degrees * 1e7 (north and east positive).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Position {
    /// Latitude, degrees * 1e7, within +-90e7.
    pub lat_e7: i32,
    /// Longitude, degrees * 1e7, within +-180e7.
    pub lon_e7: i32,
}

impl Position {
    /// Range-checked constructor. The BLE "unknown" value 0x7FFFFFFF is out of range -> `None`.
    pub fn new(lat_e7: i32, lon_e7: i32) -> Option<Self> {
        if lat_e7.unsigned_abs() <= 90 * 10_000_000 && lon_e7.unsigned_abs() <= 180 * 10_000_000 {
            Some(Self { lat_e7, lon_e7 })
        } else {
            None
        }
    }
}

/// Why a line could not be parsed as a GNSS info line.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ParseError {
    /// The line does not start with `+CGNSSINFO:`.
    NotGnssInfo,
    /// Wrong field count, partly empty position fields, bad digits, bad hemisphere, out of range.
    Malformed,
}

/// Parse a coordinate in NMEA-like `[d]ddmm.mmmm...` form plus hemisphere letter into degrees*1e7.
/// Integer arithmetic only; digits beyond the 7th fractional digit of the minutes are truncated.
fn parse_nmea_coord(field: &[u8], hemi: &[u8], is_lat: bool) -> Option<i32> {
    let (pos, neg, max_deg, max_int_digits) = if is_lat {
        (b'N', b'S', 90i64, 4usize)
    } else {
        (b'E', b'W', 180i64, 5usize)
    };
    let negative = match hemi {
        [h] if *h == pos => false,
        [h] if *h == neg => true,
        _ => return None,
    };
    let (int_part, frac_part) = match field.iter().position(|c| *c == b'.') {
        Some(i) => (&field[..i], &field[i + 1..]),
        None => (field, &field[field.len()..]),
    };
    if int_part.len() < 3 || int_part.len() > max_int_digits {
        return None;
    }
    if !frac_part.iter().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let int_val = i64::from(parse_uint(int_part)?);
    let (deg, min) = (int_val / 100, int_val % 100);
    if min >= 60 {
        return None;
    }
    let mut frac_e7 = 0i64;
    for i in 0..7 {
        let d = frac_part.get(i).map_or(0, |c| i64::from(c - b'0'));
        frac_e7 = frac_e7 * 10 + d;
    }
    let min_e7 = min * E7 as i64 + frac_e7;
    // minutes -> degrees, rounded to nearest 1e-7 degree
    let total = deg * E7 as i64 + (min_e7 + 30) / 60;
    if total > max_deg * E7 as i64 {
        return None;
    }
    let signed = if negative { -total } else { total };
    i32::try_from(signed).ok()
}

/// Number of leading fields [`parse_gnss_info`] looks at (up to and including the E/W field of the
/// widest layout).
const GNSS_FIELDS: usize = 9;

/// Parse a `+CGNSSINFO:` line into a position.
///
/// * `Ok(Some(pos))` - a fix.
/// * `Ok(None)` - no fix: no hemisphere letter and no coordinate in the position fields
///   (e.g. `+CGNSSINFO:,,,,,,,,,,,,,,,`); satellite counts may still be filled.
/// * `Err(..)` - not this line or malformed (a half-filled position is malformed, never a fix).
///
/// The A76XX manual (V1.12, 24.2.12) describes three layouts that differ in how many satellite
/// counts precede the latitude: its example has three (`mode,gps,bds,glo,lat,N/S,lon,E/W,...`), its
/// field list for the "foreign version" has four (`mode,gps,bds,glo,gal,lat,...`) and its note for
/// the "domestic version" has two. Which one an A7670E sends is not settled by the document, so
/// the parser does not hard-code an index: the `N`/`S` field (one of fields 4..=6) marks the
/// position, the latitude is the field before it and the longitude and `E`/`W` follow. Validate
/// against a real capture.
pub fn parse_gnss_info(line: &[u8]) -> Result<Option<Position>, ParseError> {
    let rest = line
        .trim_ascii()
        .strip_prefix(b"+CGNSSINFO:")
        .ok_or(ParseError::NotGnssInfo)?;
    let mut fields: [&[u8]; GNSS_FIELDS] = [&[]; GNSS_FIELDS];
    let mut count = 0usize;
    for part in rest.split(|c| *c == b',') {
        if let Some(slot) = fields.get_mut(count) {
            *slot = part.trim_ascii();
        }
        count += 1;
    }
    if count < GNSS_FIELDS {
        return Err(ParseError::Malformed);
    }
    match (4..=6).find(|&i| matches!(fields[i], b"N" | b"S")) {
        Some(k) => {
            let (lat, ns, lon, ew) = (fields[k - 1], fields[k], fields[k + 1], fields[k + 2]);
            let lat_e7 = parse_nmea_coord(lat, ns, true).ok_or(ParseError::Malformed)?;
            let lon_e7 = parse_nmea_coord(lon, ew, false).ok_or(ParseError::Malformed)?;
            Position::new(lat_e7, lon_e7)
                .map(Some)
                .ok_or(ParseError::Malformed)
        }
        // No N/S letter. Satellite counts are plain digits, so a letter or a decimal point in the
        // position area means a damaged position, not "no fix".
        None => {
            let damaged = fields[3..GNSS_FIELDS]
                .iter()
                .any(|f| f.iter().any(|c| c.is_ascii_alphabetic() || *c == b'.'));
            if damaged {
                Err(ParseError::Malformed)
            } else {
                Ok(None)
            }
        }
    }
}

/// Fields [`parse_gnss_utc`] looks at: up to the UTC time of the widest layout.
const GNSS_TIME_FIELDS: usize = GNSS_FIELDS + 2;

/// UTC unix seconds from the `<date>` (`ddmmyy`) and `<UTC-time>` (`hhmmss.ss`) fields of a
/// `+CGNSSINFO:` fix line; `None` without a valid fix or with damaged fields. [Checked: A76XX
/// manual V1.12, 24.2.12: in all three layouts the date and the time follow `E`/`W`, which is how
/// they are found, as in [`parse_gnss_info`]]
pub fn parse_gnss_utc(line: &[u8]) -> Option<u32> {
    parse_gnss_info(line).ok()??;
    let rest = line.trim_ascii().strip_prefix(b"+CGNSSINFO:")?;
    let mut fields: [&[u8]; GNSS_TIME_FIELDS] = [&[]; GNSS_TIME_FIELDS];
    for (slot, part) in fields.iter_mut().zip(rest.split(|c| *c == b',')) {
        *slot = part.trim_ascii();
    }
    let k = (4..=6).find(|&i| matches!(fields[i], b"N" | b"S"))?;
    let &[d1, d2, mo1, mo2, y1, y2] = fields[k + 3] else {
        return None;
    };
    let mut time = fields[k + 4].split(|c| *c == b'.');
    let &[h1, h2, mi1, mi2, s1, s2] = time.next()? else {
        return None;
    };
    // optional fraction of a second: digits only, at most one point
    if let Some(frac) = time.next()
        && (!frac.iter().all(u8::is_ascii_digit) || time.next().is_some())
    {
        return None;
    }
    let t = unix_seconds(
        full_year(num2(y1, y2)?),
        num2(mo1, mo2)?,
        num2(d1, d2)?,
        num2(h1, h2)?,
        num2(mi1, mi2)?,
        num2(s1, s2)?,
    )?;
    u32::try_from(t).ok()
}

// ---------------------------------------------------------------------------------------------
// SMS body formatter
// ---------------------------------------------------------------------------------------------

/// Format `[-]I.FFFFFFF` (degrees from degrees*1e7) into `buf`, integer-only.
pub fn format_coord(buf: &mut [u8], e7: i32) -> Result<&str, ModemError> {
    let mut w = Writer::new(buf);
    w.put_coord(e7)?;
    ascii_str(w.finish())
}

fn ascii_str(bytes: &[u8]) -> Result<&str, ModemError> {
    str::from_utf8(bytes).map_err(|_| ModemError::InvalidText)
}

/// Build an alarm SMS body, e.g. `"Fall detected. Position: 55.1234567,37.6543210"`, or
/// `"Fall detected. Position unknown"` when `pos` is `None`. `headline` is validated like any
/// SMS text; the result is guaranteed to be valid [`SmsText`] content (<= 160 bytes).
pub fn build_alarm_sms<'a>(
    buf: &'a mut [u8],
    headline: &str,
    pos: Option<Position>,
) -> Result<&'a str, ModemError> {
    let headline = SmsText::new(headline)?;
    let mut w = Writer::new(buf);
    w.put(headline.as_str().as_bytes())?;
    match pos {
        Some(p) => {
            w.put(b" Position: ")?;
            w.put_coord(p.lat_e7)?;
            w.put(b",")?;
            w.put_coord(p.lon_e7)?;
        }
        None => w.put(b" Position unknown")?,
    }
    let bytes = w.finish();
    if bytes.len() > MAX_SMS_LEN {
        return Err(ModemError::TextTooLong);
    }
    ascii_str(bytes)
}

/// Suggested text for [`SmsKind::AllClear`]: letters, digits and `. , :` only, like the alarm SMS.
pub const ALL_CLEAR_SMS: &str = "ParkSense: the user pressed the OK button. Alarm cancelled.";

// ---------------------------------------------------------------------------------------------
// Emergency sequence state machine
// ---------------------------------------------------------------------------------------------
//
// Order (changed 2026-12-14 after checking the A76XX documents, see docs/decisions.md):
//   alarm SMS right away -> GNSS on (unless pre-warmed) -> call -> poll GNSS -> follow-up SMS with
//   the position once there is a fix.
// The old order waited for a GNSS fix BEFORE the SMS. A cold start needs about 9 s until
// `+CGNSSPWR: READY!` (A76XX AT manual V1.12, 24.2.1) plus up to 40 s to a fix (figure for the
// sibling A7672X series, Hardware Design V1.04, table 37; NOT VERIFIED for the A7670E), and
// indoors there may be no fix at all, so the SMS could leave minutes after the countdown.
//
// GNSS is switched on only after the countdown expired (team decision 27, 2026-12-16, following
// docs/safety.md section 5): no pre-warming during the countdown, so a cancelled fall never turns
// GNSS on. Create the machine with `known_fix = None` and `gnss_prewarmed = false` (the default);
// the position then follows in the second SMS. Switch GNSS off (`gnss_power(false)`) once the
// machine has finished: it never does that itself.
//
// What the firmware (not this machine) should do, recommended:
// * During the countdown also check `AT+CPIN?`, `AT+CREG?`, `AT+CEREG?`, `AT+CSQ` and log them
//   (`sim_status`/`parse_cpin`, `cs_registration`/`parse_creg`, `eps_registration`/`parse_cereg`,
//   `signal_quality`/`parse_csq`); send the SMS even if registration looks bad (manual 6.2.2,
//   4.2.1, 5.2.2, 3.2.2).
// * `AT+CLCC=1` before dialling: an outgoing call with `<stat>` 0 (active) means it was answered
//   (manual 7.2.6). `Outcome::call_placed` only means the modem accepted `ATD`.
// Running GNSS during an SMS or a voice call is not forbidden by any document read, but it is NOT
// VERIFIED: test it once on the real board.

/// Which SMS the caller must build for [`Command::SmsBody`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmsKind {
    /// First SMS, sent right away. [`EmergencySequence::position`] may be `None`; then a
    /// follow-up SMS with the position may come later (if enabled in the config).
    Alarm,
    /// Follow-up SMS with the position; [`EmergencySequence::position`] is always `Some` here.
    Position,
    /// The user pressed "I'm OK" after the countdown (decision 25), e.g. [`ALL_CLEAR_SMS`].
    AllClear,
}

/// Which command the caller must send for an [`Action::Send`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    /// [`gnss_power`]`(true)`
    GnssPowerOn,
    /// [`gnss_query`]
    GnssQuery,
    /// [`sms_text_mode`]
    SmsTextMode,
    /// [`sms_begin`]; then wait for the prompt and feed [`Event::Prompt`].
    SmsBegin,
    /// [`sms_body`] with the text for this kind (e.g. [`build_alarm_sms`] with
    /// [`EmergencySequence::position`]).
    SmsBody(SmsKind),
    /// [`sms_cancel`]
    SmsCancel,
    /// [`hangup`] (before a redial)
    Hangup,
    /// [`dial`]
    Dial,
}

/// Timing / retry parameters. All durations are milliseconds and are only *passed out* in
/// actions; the machine has no clock. The defaults are PLACEHOLDERS for the team to decide.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SequenceConfig {
    /// Timeout for short commands. The A76XX manual gives 9000 ms as the max response time of
    /// `AT+CMGF`, `AT+CHUP`, `AT+CGNSSPWR` and `AT+CGNSSINFO`, so the default must not be lower.
    pub cmd_timeout_ms: u32,
    /// Timeout for the SMS body result (TinyGSM waits 60 s; the manual gives 40 s for `AT+CMGS`).
    pub sms_timeout_ms: u32,
    /// Timeout for the `ATD` result (TinyGSM waits 60 s).
    pub call_timeout_ms: u32,
    /// The caller already switched GNSS on when the countdown started; skip [`Command::GnssPowerOn`].
    /// Keep `false`: decision 27 forbids GNSS before the countdown expired.
    pub gnss_prewarmed: bool,
    /// Pause between GNSS queries after the call, while waiting for a fix for the follow-up SMS.
    pub followup_poll_interval_ms: u32,
    /// Maximum number of GNSS queries after the call. 0 = no GNSS and no follow-up SMS.
    /// Default 60 queries every 5 s, about 5 minutes plus query time.
    pub followup_max_polls: u8,
    /// Maximum attempts for each SMS (alarm and follow-up separately; 0 = send no SMS).
    pub sms_max_attempts: u8,
    /// Maximum call attempts (0 = do not call).
    pub call_max_attempts: u8,
}

impl Default for SequenceConfig {
    fn default() -> Self {
        Self {
            cmd_timeout_ms: 9_000,
            sms_timeout_ms: 60_000,
            call_timeout_ms: 60_000,
            gnss_prewarmed: false,
            followup_poll_interval_ms: 5_000,
            followup_max_polls: 60,
            sms_max_attempts: 2,
            call_max_attempts: 2,
        }
    }
}

/// Input to the state machine. Timeouts and delays are reported by the caller.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Event {
    /// Begin the sequence (only valid in `Idle`): the countdown expired.
    Start,
    /// A final result code was received for the command in flight ([`parse_final_result`]).
    Final(FinalResult),
    /// The SMS `>` prompt was received ([`is_sms_prompt`]).
    Prompt,
    /// A `+CGNSSINFO:` line was parsed ([`parse_gnss_info`]); `None` = no fix.
    GnssInfo(Option<Position>),
    /// A `+CMGS: <n>` line was parsed ([`parse_cmgs`]).
    SmsRef(u16),
    /// The timeout of the last [`Action::Send`] elapsed without the awaited response.
    Timeout,
    /// The delay requested by the last [`Action::Wait`] elapsed.
    DelayElapsed,
    /// The user pressed "I'm OK" after the countdown (decision 25). A command in flight is
    /// finished first; then the call is hung up (if one was dialled) and, if the alarm may have
    /// reached the relative (SMS body handed to the modem or a call dialled), an all-clear SMS
    /// follows. Also accepted after `Finished`,
    /// because the machine never hangs up a placed call by itself. Ignored before `Start`
    /// (the countdown in `alarm.rs` owns the button then) and after a first cancel.
    UserCancel,
}

/// Final result of the sequence.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Outcome {
    /// The modem confirmed the alarm SMS (`+CMGS`/`OK`). A timeout after the body may still have sent it.
    pub sms_sent: bool,
    /// The modem accepted `ATD` (call setup started). NOT proof that anyone answered; the call
    /// is not hung up by the machine.
    pub call_placed: bool,
    /// Last known position, if any.
    pub position: Option<Position>,
    /// Message reference reported by `+CMGS` for the alarm SMS, if any.
    pub sms_ref: Option<u16>,
    /// The follow-up SMS with the position was confirmed by the modem.
    pub followup_sms_sent: bool,
    /// The user pressed "I'm OK" after the countdown ([`Event::UserCancel`]).
    pub user_cancelled: bool,
    /// The all-clear SMS was confirmed by the modem.
    pub all_clear_sms_sent: bool,
}

/// What the caller must do next.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    /// Nothing to do (event ignored or only recorded).
    None,
    /// Send `cmd`, arm a timer of `timeout_ms`, feed [`Event::Timeout`] if it expires.
    Send {
        /// Command to send.
        cmd: Command,
        /// Time to wait for the response.
        timeout_ms: u32,
    },
    /// Wait `ms`, then feed [`Event::DelayElapsed`].
    Wait {
        /// Delay in milliseconds.
        ms: u32,
    },
    /// The sequence is over.
    Finished(Outcome),
}

/// Internal step of the sequence (public for inspection / logging).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum State {
    /// Not started.
    Idle,
    /// `SmsTextMode` sent.
    SmsTextMode,
    /// `SmsBegin` sent, waiting for the prompt.
    SmsAwaitPrompt,
    /// `SmsBody` sent, waiting for `+CMGS` / result.
    SmsAwaitResult,
    /// `SmsCancel` sent.
    SmsCancelling,
    /// `GnssPowerOn` sent (after the alarm SMS, before the call).
    GnssPowering,
    /// `Hangup` sent before a redial.
    HangingUp,
    /// `Dial` sent.
    Dialing,
    /// `GnssQuery` sent (after the call).
    GnssQuerying,
    /// Pause between queries.
    GnssDelay,
    /// Terminal.
    Finished,
}

/// Emergency sequence: alarm SMS (with the position if already known) -> GNSS on -> call ->
/// poll GNSS -> follow-up SMS with the position. Each step runs even if the previous one failed.
/// [`Event::UserCancel`] switches to the cancel steps: hang up, then the all-clear SMS.
#[derive(Debug, Clone, Copy)]
pub struct EmergencySequence {
    cfg: SequenceConfig,
    state: State,
    sms_kind: SmsKind,
    sms_attempts: u8,
    call_attempts: u8,
    polls_done: u8,
    fix: Option<Position>,
    fix_in_alarm_sms: bool,
    sms_ref: Option<u16>,
    sms_sent: bool,
    followup_sms_sent: bool,
    call_placed: bool,
    /// `ATD` was sent at least once: a call may exist even if its result never came.
    dial_attempted: bool,
    /// The alarm SMS body was handed to the modem at least once: it may have left.
    alarm_body_sent: bool,
    /// [`Event::UserCancel`] was received.
    cancel_requested: bool,
    /// The cancel steps (hang up, all-clear SMS) are running or done.
    cancelling: bool,
    all_clear_sms_sent: bool,
}

impl EmergencySequence {
    /// New machine in `Idle`. `known_fix`: a position the caller already has, or `None`. With
    /// decision 27 (no GNSS during the countdown) it is normally `None`.
    pub fn new(cfg: SequenceConfig, known_fix: Option<Position>) -> Self {
        Self {
            cfg,
            state: State::Idle,
            sms_kind: SmsKind::Alarm,
            sms_attempts: 0,
            call_attempts: 0,
            polls_done: 0,
            fix: known_fix,
            fix_in_alarm_sms: false,
            sms_ref: None,
            sms_sent: false,
            followup_sms_sent: false,
            call_placed: false,
            dial_attempted: false,
            alarm_body_sent: false,
            cancel_requested: false,
            cancelling: false,
            all_clear_sms_sent: false,
        }
    }

    /// Current step.
    pub fn state(&self) -> State {
        self.state
    }

    /// The alarm may have reached the relative: the alarm SMS body was handed to the modem, or
    /// their phone may have rung. Only then a cancel sends the all-clear SMS (decision 25).
    pub fn alarm_may_have_reached(&self) -> bool {
        self.alarm_body_sent || self.dial_attempted
    }

    /// [`Event::UserCancel`] was accepted.
    pub fn user_cancelled(&self) -> bool {
        self.cancel_requested
    }

    /// Position known so far (use it to build the SMS text for [`Command::SmsBody`]).
    pub fn position(&self) -> Option<Position> {
        self.fix
    }

    fn send(&mut self, state: State, cmd: Command, timeout_ms: u32) -> Action {
        self.state = state;
        Action::Send { cmd, timeout_ms }
    }

    fn start_sms(&mut self, kind: SmsKind) -> Action {
        self.sms_kind = kind;
        self.sms_attempts = 0;
        self.next_sms_attempt()
    }

    fn next_sms_attempt(&mut self) -> Action {
        if self.sms_attempts >= self.cfg.sms_max_attempts {
            return self.after_sms();
        }
        if self.sms_kind == SmsKind::Alarm {
            // Recorded at the first attempt: the text of every alarm attempt uses this position.
            self.fix_in_alarm_sms = self.fix.is_some();
        }
        self.send(
            State::SmsTextMode,
            Command::SmsTextMode,
            self.cfg.cmd_timeout_ms,
        )
    }

    fn sms_failed(&mut self) -> Action {
        self.sms_attempts = self.sms_attempts.saturating_add(1);
        self.next_sms_attempt()
    }

    fn sms_ok(&mut self) -> Action {
        match self.sms_kind {
            SmsKind::Alarm => self.sms_sent = true,
            SmsKind::Position => self.followup_sms_sent = true,
            SmsKind::AllClear => self.all_clear_sms_sent = true,
        }
        self.after_sms()
    }

    /// Next step after the alarm SMS (sent or given up) or after the follow-up SMS.
    fn after_sms(&mut self) -> Action {
        match self.sms_kind {
            SmsKind::Alarm => {
                if self.cfg.followup_max_polls > 0 && !self.cfg.gnss_prewarmed {
                    self.send(
                        State::GnssPowering,
                        Command::GnssPowerOn,
                        self.cfg.cmd_timeout_ms,
                    )
                } else {
                    self.go_dial()
                }
            }
            SmsKind::Position | SmsKind::AllClear => self.finish(),
        }
    }

    fn go_dial(&mut self) -> Action {
        if self.call_attempts >= self.cfg.call_max_attempts {
            return self.after_call();
        }
        self.dial()
    }

    fn dial(&mut self) -> Action {
        self.dial_attempted = true;
        self.send(State::Dialing, Command::Dial, self.cfg.call_timeout_ms)
    }

    /// Start the cancel steps: hang up if a call may exist, then the all-clear SMS.
    fn begin_cancel(&mut self) -> Action {
        self.cancelling = true;
        if self.dial_attempted {
            self.send(State::HangingUp, Command::Hangup, self.cfg.cmd_timeout_ms)
        } else {
            self.after_hangup()
        }
    }

    /// The relative gets the all-clear only if the alarm may have reached them.
    fn after_hangup(&mut self) -> Action {
        if self.alarm_may_have_reached() {
            self.start_sms(SmsKind::AllClear)
        } else {
            self.finish()
        }
    }

    /// After [`Event::UserCancel`], the result of the command that was in flight leads to the
    /// cancel steps instead of the next alert step. `None` = handle the event as usual.
    fn divert_to_cancel(&mut self, event: Event) -> Option<Action> {
        use Event as E;
        use FinalResult as R;
        use State as S;
        match (self.state, event) {
            // The modem waits for body text (or may): leave input mode with ESC, never send it.
            (S::SmsAwaitPrompt, E::Prompt | E::Timeout) => Some(self.send(
                S::SmsCancelling,
                Command::SmsCancel,
                self.cfg.cmd_timeout_ms,
            )),
            (S::SmsAwaitResult, E::Final(R::Ok)) => {
                match self.sms_kind {
                    SmsKind::Alarm => self.sms_sent = true,
                    SmsKind::Position => self.followup_sms_sent = true,
                    SmsKind::AllClear => {}
                }
                Some(self.begin_cancel())
            }
            (S::Dialing, E::Final(R::Ok)) => {
                self.call_placed = true;
                Some(self.begin_cancel())
            }
            (
                S::SmsTextMode
                | S::SmsAwaitPrompt
                | S::SmsAwaitResult
                | S::SmsCancelling
                | S::GnssPowering
                | S::HangingUp
                | S::Dialing
                | S::GnssQuerying,
                E::Final(_) | E::Timeout,
            ) => Some(self.begin_cancel()),
            _ => None,
        }
    }

    fn call_failed(&mut self) -> Action {
        self.call_attempts = self.call_attempts.saturating_add(1);
        if self.call_attempts >= self.cfg.call_max_attempts {
            return self.after_call();
        }
        // Make sure no half-open call is left before dialling again.
        self.send(State::HangingUp, Command::Hangup, self.cfg.cmd_timeout_ms)
    }

    /// After the call: follow up with the position unless it already went out in the alarm SMS.
    fn after_call(&mut self) -> Action {
        if self.fix_in_alarm_sms && self.sms_sent {
            return self.finish();
        }
        if self.fix.is_some() {
            return self.start_sms(SmsKind::Position);
        }
        if self.cfg.followup_max_polls == 0 {
            return self.finish();
        }
        self.query_gnss()
    }

    fn query_gnss(&mut self) -> Action {
        self.send(
            State::GnssQuerying,
            Command::GnssQuery,
            self.cfg.cmd_timeout_ms,
        )
    }

    fn finish(&mut self) -> Action {
        self.state = State::Finished;
        Action::Finished(Outcome {
            sms_sent: self.sms_sent,
            call_placed: self.call_placed,
            position: self.fix,
            sms_ref: self.sms_ref,
            followup_sms_sent: self.followup_sms_sent,
            user_cancelled: self.cancel_requested,
            all_clear_sms_sent: self.all_clear_sms_sent,
        })
    }

    /// Feed one event, get the next action. Events that make no sense in the current state are
    /// ignored (`Action::None`), so stray lines cannot derail the sequence.
    pub fn handle(&mut self, event: Event) -> Action {
        use Event as E;
        use FinalResult as R;
        use State as S;
        if event == E::UserCancel {
            if self.state == S::Idle || self.cancel_requested {
                return Action::None;
            }
            self.cancel_requested = true;
            // Nothing in flight: start the cancel steps now. Otherwise wait for the result.
            return match self.state {
                S::GnssDelay | S::Finished => self.begin_cancel(),
                _ => Action::None,
            };
        }
        if self.cancel_requested
            && !self.cancelling
            && let Some(action) = self.divert_to_cancel(event)
        {
            return action;
        }
        match (self.state, event) {
            (S::Idle, E::Start) => self.start_sms(SmsKind::Alarm),
            (S::SmsTextMode, E::Final(R::Ok)) => self.send(
                S::SmsAwaitPrompt,
                Command::SmsBegin,
                self.cfg.cmd_timeout_ms,
            ),
            (S::SmsTextMode, E::Final(_) | E::Timeout) => self.sms_failed(),
            (S::SmsAwaitPrompt, E::Prompt) => {
                if self.sms_kind == SmsKind::Alarm {
                    self.alarm_body_sent = true;
                }
                self.send(
                    S::SmsAwaitResult,
                    Command::SmsBody(self.sms_kind),
                    self.cfg.sms_timeout_ms,
                )
            }
            (S::SmsAwaitPrompt, E::Final(_)) => self.sms_failed(),
            (S::SmsAwaitPrompt, E::Timeout) => self.send(
                S::SmsCancelling,
                Command::SmsCancel,
                self.cfg.cmd_timeout_ms,
            ),
            (S::SmsAwaitResult, E::SmsRef(n)) => {
                if self.sms_kind == SmsKind::Alarm {
                    self.sms_ref = Some(n);
                }
                Action::None
            }
            (S::SmsAwaitResult, E::Final(R::Ok)) => self.sms_ok(),
            (S::SmsAwaitResult, E::Final(_) | E::Timeout) => self.sms_failed(),
            (S::SmsCancelling, E::Final(_) | E::Timeout) => self.sms_failed(),
            // Even if power-on failed, GNSS may already be on: the queries after the call decide.
            (S::GnssPowering, E::Final(_) | E::Timeout) => self.go_dial(),
            (S::HangingUp, E::Final(_) | E::Timeout) => {
                if self.cancelling {
                    self.after_hangup()
                } else {
                    self.dial()
                }
            }
            (S::Dialing, E::Final(R::Ok)) => {
                self.call_placed = true;
                self.after_call()
            }
            (S::Dialing, E::Final(_) | E::Timeout) => self.call_failed(),
            (S::GnssQuerying, E::GnssInfo(info)) => {
                if info.is_some() {
                    self.fix = info;
                }
                Action::None
            }
            (S::GnssQuerying, E::Final(_) | E::Timeout) => {
                if self.fix.is_some() {
                    return self.start_sms(SmsKind::Position);
                }
                self.polls_done = self.polls_done.saturating_add(1);
                if self.polls_done >= self.cfg.followup_max_polls {
                    self.finish()
                } else {
                    self.state = S::GnssDelay;
                    Action::Wait {
                        ms: self.cfg.followup_poll_interval_ms,
                    }
                }
            }
            (S::GnssDelay, E::DelayElapsed) => self.query_gnss(),
            _ => Action::None,
        }
    }
}

#[cfg(test)]
mod tests {
    // NOTE: every modem response string below is SYNTHETIC (hand-written from the sources listed
    // in the module docs), not a capture from a real A7670E.
    use super::*;

    const PHONE: &str = "+79991234567";

    fn phone() -> PhoneNumber<'static> {
        PhoneNumber::new(PHONE).unwrap()
    }

    // ---- validation ----

    #[test]
    fn phone_accepts_valid_numbers() {
        for s in [
            "+79991234567",
            "+77011234567",
            "+12345678",
            "+123456789012345",
        ] {
            assert!(PhoneNumber::new(s).is_ok(), "{s}");
        }
        assert_eq!(phone().as_str(), PHONE);
    }

    #[test]
    fn phone_requires_international_format() {
        // National formats and short service numbers never pass, so an emergency number that is
        // missing from EMERGENCY_NUMBERS (e.g. another country's) still cannot be dialled.
        for s in [
            "89991234567",
            "87011234567",
            "123456789012345",
            "12",
            "+12",
            "03",
            "0103",
            "+1234567",
            "113",
            "+113",
        ] {
            assert_eq!(
                PhoneNumber::new(s),
                Err(ModemError::NotInternational),
                "{s}"
            );
        }
    }

    #[test]
    fn phone_rejects_emergency_service_numbers() {
        for s in [
            "101", "102", "103", "104", "112", "+112", "911", "+911", "999",
        ] {
            assert_eq!(PhoneNumber::new(s), Err(ModemError::EmergencyNumber), "{s}");
        }
    }

    #[test]
    fn phone_rejects_hostile_and_malformed_input() {
        let long16 = "1234567890123456";
        let cases = [
            "",
            "+",
            long16,
            "+1234567890123456",
            "12+345",
            "++79991234567",
            " 79991234567",
            "79991234567 ",
            "7999-123-4567",
            "123;ATH",
            "123\";AT+CMGD=1,4;\"",
            "+7999\r\nATH",
            "+7999\rATH",
            "123\n",
            "123\x00456",
            "123\x1a",
            "123\x1b",
            "*123#",
            "ATD123",
            "٣٣٣٣",             // Arabic-Indic digits
            "＋７９９９１２３", // full-width characters
            "+7999123456é",
        ];
        for s in cases {
            assert_eq!(PhoneNumber::new(s), Err(ModemError::InvalidPhone), "{s:?}");
        }
    }

    #[test]
    fn sms_text_accepts_printable_ascii() {
        assert!(SmsText::new("Fall detected. Position: 55.1234567,37.6543210").is_ok());
        let all: [u8; 95] = core::array::from_fn(|i| 0x20 + i as u8);
        assert!(SmsText::new(str::from_utf8(&all).unwrap()).is_ok());
        let max = "a".repeat(MAX_SMS_LEN);
        assert!(SmsText::new(&max).is_ok());
    }

    #[test]
    fn sms_text_rejects_hostile_input() {
        assert_eq!(SmsText::new(""), Err(ModemError::InvalidText));
        let too_long = "a".repeat(MAX_SMS_LEN + 1);
        assert_eq!(SmsText::new(&too_long), Err(ModemError::TextTooLong));
        let cases = [
            "hello\r\nAT+CMGD=1,4",
            "hello\rworld",
            "hello\nworld",
            "stop\x1aAT+CHUP",
            "cancel\x1bAT",
            "nul\0byte",
            "tab\there",
            "del\x7f",
            "\x01",
            "Привет",
            "caf\u{e9}",
            "emoji \u{1F6A8}",
            "\u{85}",   // C1 control NEL
            "\u{2028}", // line separator
        ];
        for s in cases {
            assert_eq!(SmsText::new(s), Err(ModemError::InvalidText), "{s:?}");
        }
    }

    // ---- builders ----

    #[test]
    fn builders_produce_exact_bytes() {
        let mut b = [0u8; 64];
        assert_eq!(echo_off(&mut b).unwrap(), b"ATE0\r");
        assert_eq!(sms_text_mode(&mut b).unwrap(), b"AT+CMGF=1\r");
        assert_eq!(
            sms_begin(&mut b, phone()).unwrap(),
            b"AT+CMGS=\"+79991234567\"\r"
        );
        assert_eq!(sms_cancel(&mut b).unwrap(), &[0x1B]);
        assert_eq!(dial(&mut b, phone()).unwrap(), b"ATD+79991234567;\r");
        assert_eq!(hangup(&mut b).unwrap(), b"AT+CHUP\r");
        assert_eq!(hangup_ath(&mut b).unwrap(), b"ATH\r");
        assert_eq!(gnss_power(&mut b, true).unwrap(), b"AT+CGNSSPWR=1\r");
        assert_eq!(gnss_power(&mut b, false).unwrap(), b"AT+CGNSSPWR=0\r");
        assert_eq!(gnss_query(&mut b).unwrap(), b"AT+CGNSSINFO\r");
    }

    #[test]
    fn sms_body_ends_with_ctrl_z_only_once() {
        let mut b = [0u8; 200];
        let text = SmsText::new("Fall detected. Position unknown").unwrap();
        let out = sms_body(&mut b, text).unwrap();
        assert_eq!(out.last(), Some(&0x1A));
        assert_eq!(out.iter().filter(|c| **c == 0x1A).count(), 1);
        assert_eq!(&out[..out.len() - 1], text.as_str().as_bytes());
    }

    #[test]
    fn builders_never_emit_injected_control_bytes() {
        // Whatever passes validation must produce a command with exactly one CR at the very end
        // (or the single Ctrl-Z of an SMS body) and no other control bytes.
        let mut b = [0u8; 256];
        for s in ["+79991234567", "+123456789012345"] {
            let p = PhoneNumber::new(s).unwrap();
            for out in [
                sms_begin(&mut b, p).unwrap().to_vec(),
                dial(&mut b, p).unwrap().to_vec(),
            ] {
                let (last, body) = out.split_last().unwrap();
                assert_eq!(*last, b'\r');
                assert!(body.iter().all(|c| (0x20..=0x7E).contains(c)));
            }
        }
    }

    #[test]
    fn builders_report_small_buffers() {
        let mut tiny = [0u8; 3];
        assert_eq!(sms_text_mode(&mut tiny), Err(ModemError::BufferTooSmall));
        assert_eq!(
            sms_begin(&mut tiny, phone()),
            Err(ModemError::BufferTooSmall)
        );
        let mut empty: [u8; 0] = [];
        assert_eq!(hangup(&mut empty), Err(ModemError::BufferTooSmall));
        // exact fit works, one byte less fails
        let mut exact = [0u8; 8];
        assert_eq!(hangup(&mut exact).unwrap(), b"AT+CHUP\r");
        let mut short = [0u8; 7];
        assert_eq!(hangup(&mut short), Err(ModemError::BufferTooSmall));
        // body needs text + terminator
        let text = SmsText::new("abc").unwrap();
        let mut four = [0u8; 4];
        assert_eq!(sms_body(&mut four, text).unwrap(), b"abc\x1a");
        let mut three = [0u8; 3];
        assert_eq!(sms_body(&mut three, text), Err(ModemError::BufferTooSmall));
    }

    // ---- final results ----

    #[test]
    fn final_results_are_parsed() {
        use FinalResult as R;
        assert_eq!(parse_final_result(b"OK"), Some(R::Ok));
        assert_eq!(parse_final_result(b"\r\nOK\r\n"), Some(R::Ok));
        assert_eq!(parse_final_result(b"ERROR\r\n"), Some(R::Error));
        assert_eq!(
            parse_final_result(b"+CME ERROR: 10"),
            Some(R::CmeError(Some(10)))
        );
        assert_eq!(
            parse_final_result(b"+CME ERROR:515"),
            Some(R::CmeError(Some(515)))
        );
        assert_eq!(
            parse_final_result(b"+CMS ERROR: 500"),
            Some(R::CmsError(Some(500)))
        );
        assert_eq!(
            parse_final_result(b"+CME ERROR: SIM not inserted"),
            Some(R::CmeError(None))
        );
        assert_eq!(
            parse_final_result(b"+CMS ERROR: 99999999"),
            Some(R::CmsError(None))
        );
        assert_eq!(parse_final_result(b"NO CARRIER"), Some(R::NoCarrier));
        assert_eq!(parse_final_result(b"BUSY"), Some(R::Busy));
        assert_eq!(parse_final_result(b"NO ANSWER"), Some(R::NoAnswer));
        assert_eq!(parse_final_result(b"NO DIALTONE"), Some(R::NoDialtone));
    }

    #[test]
    fn non_results_are_not_final_results() {
        for l in [
            &b""[..],
            b"AT+CMGF=1",
            b"OK?",
            b"NOT OK",
            b"ok",
            b"+CMGS: 5",
            b"+CGNSSPWR: READY!",
            b"+CME ERROR",
            b"> ",
            b"\x1a",
        ] {
            assert_eq!(parse_final_result(l), None, "{l:?}");
        }
    }

    #[test]
    fn cmgs_and_prompt() {
        assert_eq!(parse_cmgs(b"+CMGS: 123\r\n"), Some(123));
        assert_eq!(parse_cmgs(b"+CMGS:7"), Some(7));
        assert_eq!(parse_cmgs(b"+CMGS: "), None);
        assert_eq!(parse_cmgs(b"+CMGS: x"), None);
        assert_eq!(parse_cmgs(b"+CMGS: 70000"), None);
        assert_eq!(parse_cmgs(b"OK"), None);
        assert!(is_sms_prompt(b"> "));
        assert!(is_sms_prompt(b"\r\n> "));
        assert!(is_sms_prompt(b">"));
        assert!(!is_sms_prompt(b">>"));
        assert!(!is_sms_prompt(b"OK"));
        assert!(!is_sms_prompt(b""));
    }

    // ---- health checks (lines follow the syntax and examples of manual V1.12) ----

    #[test]
    fn health_check_builders_produce_exact_bytes() {
        let mut b = [0u8; 16];
        assert_eq!(sim_status(&mut b).unwrap(), b"AT+CPIN?\r");
        assert_eq!(cs_registration(&mut b).unwrap(), b"AT+CREG?\r");
        assert_eq!(eps_registration(&mut b).unwrap(), b"AT+CEREG?\r");
        assert_eq!(signal_quality(&mut b).unwrap(), b"AT+CSQ\r");
        let mut short = [0u8; 6];
        assert_eq!(signal_quality(&mut short), Err(ModemError::BufferTooSmall));
    }

    #[test]
    fn cpin_codes_are_parsed() {
        for (line, want) in [
            (&b"+CPIN: READY\r\n"[..], SimStatus::Ready),
            (b"+CPIN:READY", SimStatus::Ready),
            (b"+CPIN: SIM PIN", SimStatus::SimPin),
            (b"+CPIN: SIM PUK", SimStatus::SimPuk),
            (b"+CPIN: PH-SIM PIN", SimStatus::PhSimPin),
            (b"+CPIN: SIM PIN2", SimStatus::SimPin2),
            (b"+CPIN: SIM PUK2", SimStatus::SimPuk2),
            (b"+CPIN: PH-NET PIN", SimStatus::PhNetPin),
            (b"+CPIN: SIM CRASH", SimStatus::SimCrash),
            // not in the manual's list: reported, not guessed
            (b"+CPIN: NOT READY", SimStatus::Other),
            (b"+CPIN: READYX", SimStatus::Other),
        ] {
            assert_eq!(parse_cpin(line), Some(want), "{line:?}");
        }
    }

    #[test]
    fn cpin_rejects_other_lines() {
        // No SIM is reported as an error result, not as a +CPIN line.
        for line in [
            &b"+CPIN: "[..],
            b"+CPIN:",
            b"OK",
            b"+CME ERROR: 10",
            b"CPIN: READY",
        ] {
            assert_eq!(parse_cpin(line), None, "{line:?}");
        }
    }

    #[test]
    fn registration_read_responses_are_parsed() {
        use RegStatus as S;
        for (stat, want) in [
            (0, S::NotSearching),
            (1, S::Home),
            (2, S::Searching),
            (3, S::Denied),
            (4, S::Unknown),
            (5, S::Roaming),
            (6, S::SmsOnlyHome),
            (7, S::SmsOnlyRoaming),
            (11, S::EmergencyOnly),
        ] {
            let creg = format!("+CREG: 0,{stat}\r\n");
            let cereg = format!("+CEREG: 0,{stat}\r\n");
            assert_eq!(parse_creg(creg.as_bytes()), Some(want), "{creg}");
            assert_eq!(parse_cereg(cereg.as_bytes()), Some(want), "{cereg}");
        }
        // <n>=2 adds location fields after <stat>
        assert_eq!(
            parse_creg(b"+CREG: 2,5,\"00C3\",\"1A2B\""),
            Some(S::Roaming)
        );
        assert_eq!(
            parse_cereg(b"+CEREG: 2,1,\"00C3\",\"0001A2B3\",7"),
            Some(S::Home)
        );
        assert_eq!(parse_creg(b"+CREG:1,3"), Some(S::Denied));
    }

    #[test]
    fn registration_rejects_other_lines() {
        // Unsolicited forms (+CREG: <stat>[,<lac>,<ci>]) have no <n>: they are not read responses.
        for line in [
            &b"+CREG: 1"[..],
            b"+CREG: 1,\"00C3\",\"1A2B\"",
            b"+CREG: 0,8",
            b"+CREG: 0,12",
            b"+CREG: 3,1",
            b"+CREG: 0,",
            b"+CREG: ,1",
            b"+CREG: x,1",
            b"+CREG: 0,1x",
            b"+CEREG: 0,1",
            b"OK",
        ] {
            assert_eq!(parse_creg(line), None, "{line:?}");
        }
        assert_eq!(parse_cereg(b"+CREG: 0,1"), None);
        assert_eq!(parse_cereg(b"+CEREG: 1"), None);
    }

    #[test]
    fn csq_is_parsed_with_dbm() {
        let q = parse_csq(b"+CSQ: 31,99\r\n").unwrap();
        assert_eq!(q, SignalQuality { rssi: 31, ber: 99 });
        assert_eq!(q.dbm(), Some(-51));
        assert_eq!(parse_csq(b"+CSQ: 0,0").unwrap().dbm(), Some(-113));
        assert_eq!(parse_csq(b"+CSQ: 2,7").unwrap().dbm(), Some(-109));
        assert_eq!(parse_csq(b"+CSQ: 30,3").unwrap().dbm(), Some(-53));
        assert_eq!(parse_csq(b"+CSQ: 99,99").unwrap().dbm(), None);
        // the fields are public, so dbm() must not trust them
        assert_eq!(SignalQuality { rssi: 32, ber: 0 }.dbm(), None);
        assert_eq!(SignalQuality { rssi: 98, ber: 0 }.dbm(), None);
        assert_eq!(
            parse_csq(b"+CSQ:15,99"),
            Some(SignalQuality { rssi: 15, ber: 99 })
        );
    }

    #[test]
    fn csq_rejects_out_of_range_and_other_lines() {
        for line in [
            &b"+CSQ: 32,99"[..],
            b"+CSQ: 98,0",
            b"+CSQ: 100,0",
            b"+CSQ: 20,8",
            b"+CSQ: 20,98",
            b"+CSQ: 20",
            b"+CSQ: 20,1,1",
            b"+CSQ: ,",
            b"+CSQ: (0-31,99),(0-7,99)",
            b"OK",
        ] {
            assert_eq!(parse_csq(line), None, "{line:?}");
        }
    }

    // ---- time (decision 14; lines follow manual V1.12, 3.2.10, 4.2.11 and 24.2.12) ----

    #[test]
    fn time_builders_produce_exact_bytes() {
        let mut b = [0u8; 16];
        assert_eq!(auto_time_update_on(&mut b).unwrap(), b"AT+CTZU=1\r");
        assert_eq!(clock_query(&mut b).unwrap(), b"AT+CCLK?\r");
        let mut short = [0u8; 8];
        assert_eq!(clock_query(&mut short), Err(ModemError::BufferTooSmall));
    }

    #[test]
    fn cclk_local_time_is_converted_to_utc() {
        // examples printed in the manual (3.2.10): GMT+2 and GMT+8
        assert_eq!(
            parse_cclk(b"+CCLK: \"14/01/01,02:14:36+08\"\r\n"),
            Some(1_388_535_276)
        );
        assert_eq!(
            parse_cclk(b"+CCLK: \"08/05/06,14:28:10+32\""),
            Some(1_210_055_290)
        );
        // Kazakhstan, GMT+5
        assert_eq!(
            parse_cclk(b"+CCLK:\"26/12/16,15:04:05+20\""),
            Some(1_797_415_445)
        );
        // negative offset crossing midnight and the year
        assert_eq!(
            parse_cclk(b"+CCLK: \"26/12/31,23:30:00-12\""),
            Some(1_798_770_600)
        );
        // leap day, epoch, two-digit year ends
        assert_eq!(
            parse_cclk(b"+CCLK: \"28/02/29,12:00:00+00\""),
            Some(1_835_438_400)
        );
        assert_eq!(parse_cclk(b"+CCLK: \"70/01/01,00:00:00+00\""), Some(0));
        // 2000 is a leap year (divisible by 400)
        assert_eq!(
            parse_cclk(b"+CCLK: \"00/02/29,00:00:00+00\""),
            Some(951_782_400)
        );
        assert_eq!(
            parse_cclk(b"+CCLK: \"37/12/31,23:59:59+00\""),
            Some(2_145_916_799)
        );
        assert_eq!(
            parse_cclk(b"+CCLK: \"69/12/31,23:59:59+00\""),
            Some(3_155_759_999)
        );
        assert_eq!(
            parse_cclk(b"+CCLK: \"26/01/01,00:00:00+00\""),
            Some(MIN_PLAUSIBLE_UNIX_S)
        );
    }

    #[test]
    fn cclk_rejects_bad_or_zoneless_times() {
        for line in [
            // no time zone: cannot be turned into UTC
            &b"+CCLK: \"26/12/16,15:04:05\""[..],
            b"+CCLK: 26/12/16,15:04:05+20",
            b"+CCLK: \"26/12/16,15:04:05+97\"",
            b"+CCLK: \"26/12/16,15:04:05+5\"",
            b"+CCLK: \"26/12/16,15:04:05*20\"",
            b"+CCLK: \"26/13/16,15:04:05+20\"",
            b"+CCLK: \"26/00/16,15:04:05+20\"",
            b"+CCLK: \"26/12/00,15:04:05+20\"",
            b"+CCLK: \"26/04/31,15:04:05+20\"",
            b"+CCLK: \"27/02/29,15:04:05+20\"",
            b"+CCLK: \"26/12/16,24:04:05+20\"",
            b"+CCLK: \"26/12/16,15:60:05+20\"",
            b"+CCLK: \"26/12/16,15:04:60+20\"",
            b"+CCLK: \"26-12-16,15:04:05+20\"",
            b"+CCLK: \"2x/12/16,15:04:05+20\"",
            b"+CCLK: \"\"",
            b"+CCLK:",
            b"OK",
            // before the epoch after the offset
            b"+CCLK: \"70/01/01,00:00:00+04\"",
        ] {
            assert_eq!(parse_cclk(line), None, "{line:?}");
        }
    }

    #[test]
    fn gnss_utc_is_taken_from_a_fix() {
        // manual example (three satellite counts): 13 Nov 2017, 09:19:18 UTC
        let line = b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,131117,091918.00,32.9,0.0,255.0,1.1,0.8,0.7\r\n";
        assert_eq!(parse_gnss_utc(line), Some(1_510_564_758));
        // two and four satellite counts
        let two = b"+CGNSSINFO: 2,09,05,5507.407402,N,03739.259260,E,140324,120000.0,150.5";
        let four = b"+CGNSSINFO: 2,09,02,00,01,5507.407402,N,03739.259260,E,140324,120000,150.5";
        assert_eq!(parse_gnss_utc(two), Some(1_710_417_600));
        assert_eq!(parse_gnss_utc(four), Some(1_710_417_600));
    }

    #[test]
    fn gnss_utc_needs_a_fix_and_sane_fields() {
        for line in [
            &b"+CGNSSINFO:,,,,,,,,,,,,,,,"[..],
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,,091918.00,32.9",
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,131117,,32.9",
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,131117",
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,321117,091918.00",
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,13111,091918.00",
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,131117,0919,32.9",
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,131117,256060.00",
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,131117,0919x8.00",
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,131117,091918.x0",
            // a damaged position: the line is not a valid fix, so its time is not trusted either
            b"+CGNSSINFO: 2,09,05,00,31x3.330650,N,12121.262554,E,131117,091918.00",
            b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,131117,091918.00.1",
            b"+CCLK: \"14/01/01,02:14:36+08\"",
        ] {
            assert_eq!(parse_gnss_utc(line), None, "{line:?}");
        }
    }

    // ---- GNSS ----

    #[test]
    fn gnss_fix_is_parsed_to_e7() {
        // SYNTHETIC: 55 deg 07.407402' N, 37 deg 39.259260' E == 55.1234567, 37.6543210
        let line = b"+CGNSSINFO: 2,09,02,00,5507.407402,N,03739.259260,E,140324,120000.0,150.5,0.0,0.0,1.2,0.9,0.8\r\n";
        let pos = parse_gnss_info(line).unwrap().unwrap();
        assert_eq!(
            pos,
            Position {
                lat_e7: 551_234_567,
                lon_e7: 376_543_210
            }
        );
    }

    #[test]
    fn gnss_manual_example_line_is_parsed() {
        // The example printed in the A76XX manual V1.12, 24.2.12 (three satellite counts).
        let line = b"+CGNSSINFO: 2,09,05,00,3113.330650,N,12121.262554,E,131117,091918.00,32.9,0.0,255.0,1.1,0.8,0.7\r\n";
        let pos = parse_gnss_info(line).unwrap().unwrap();
        // 31 + 13.330650/60 = 31.2221775 ; 121 + 21.262554/60 = 121.3543759
        assert_eq!(
            pos,
            Position {
                lat_e7: 312_221_775,
                lon_e7: 1_213_543_759
            }
        );
    }

    #[test]
    fn gnss_layouts_with_two_and_four_satellite_counts_are_parsed() {
        // SYNTHETIC, built from the manual's field lists: four counts (gps, bds, glo, gal)
        let four = b"+CGNSSINFO: 2,09,05,00,03,5507.407402,N,03739.259260,E,140324,120000.00,150.5,0.0,0.0,1.2,0.9,0.8";
        // two counts (domestic version note: gps, bds)
        let two = b"+CGNSSINFO: 2,09,05,5507.407402,N,03739.259260,E,140324,120000.00,150.5,0.0,0.0,1.2,0.9,0.8,07";
        let expected = Position {
            lat_e7: 551_234_567,
            lon_e7: 376_543_210,
        };
        assert_eq!(parse_gnss_info(four).unwrap(), Some(expected));
        assert_eq!(parse_gnss_info(two).unwrap(), Some(expected));
    }

    #[test]
    fn gnss_southern_western_hemispheres_are_negative() {
        let line = b"+CGNSSINFO: 3,05,00,00,3351.000000,S,15112.000000,W,010124,000000.0,10.0,0.0,0.0,1,1,1";
        let pos = parse_gnss_info(line).unwrap().unwrap();
        // 33 + 51/60 = 33.85 ; 151 + 12/60 = 151.2
        assert_eq!(
            pos,
            Position {
                lat_e7: -338_500_000,
                lon_e7: -1_512_000_000
            }
        );
    }

    #[test]
    fn gnss_no_fix_variants() {
        assert_eq!(parse_gnss_info(b"+CGNSSINFO: ,,,,,,,,"), Ok(None));
        // the no-fix example in the manual (16 empty fields) and one more field
        assert_eq!(parse_gnss_info(b"+CGNSSINFO:,,,,,,,,,,,,,,,"), Ok(None));
        assert_eq!(parse_gnss_info(b"+CGNSSINFO:,,,,,,,,,,,,,,,,"), Ok(None));
        // four satellite counts filled, no position
        assert_eq!(
            parse_gnss_info(b"+CGNSSINFO: 1,03,01,00,02,,,,,,,,,,,,"),
            Ok(None)
        );
        assert_eq!(
            parse_gnss_info(b"+CGNSSINFO: ,,,,,,,,,,,,,,,\r\n"),
            Ok(None)
        );
        assert_eq!(parse_gnss_info(b"+CGNSSINFO:,,,,,,,,"), Ok(None));
        // mode / satellite fields filled but position empty: still no fix
        assert_eq!(
            parse_gnss_info(b"+CGNSSINFO: 1,03,00,00,,,,,,,,,,,,"),
            Ok(None)
        );
    }

    #[test]
    fn gnss_rounding_and_precision() {
        // minutes with fewer / more fractional digits
        let p = |lat: &str, lon: &str| {
            let mut s = [0u8; 128];
            let line = format_line(&mut s, lat, lon);
            parse_gnss_info(line).unwrap().unwrap()
        };
        // 0 deg 00.0006' = 1e-5 deg ->  100 e7 units ; fraction shorter than 7 digits is padded
        assert_eq!(p("0000.0006", "00000.0006").lat_e7, 100);
        // 0.0000001 deg = 6e-6 minutes; "0000.000006" -> 1 e7 unit
        assert_eq!(p("0000.000006", "00000.000006").lon_e7, 1);
        // extra digits beyond the 7th are truncated, result still rounded to nearest
        assert_eq!(
            p("5507.40740299999", "03739.25926099999").lat_e7,
            551_234_567
        );
        // exactly 90 and 180 degrees are valid
        let max = p("9000.000000", "18000.000000");
        assert_eq!((max.lat_e7, max.lon_e7), (900_000_000, 1_800_000_000));
        // no fractional part at all
        assert_eq!(p("5500", "03700").lat_e7, 550_000_000);
    }

    fn format_line<'a>(buf: &'a mut [u8], lat: &str, lon: &str) -> &'a [u8] {
        let w = Writer::new(buf);
        let mut w = w;
        w.put(b"+CGNSSINFO: 2,1,0,0,").unwrap();
        w.put(lat.as_bytes()).unwrap();
        w.put(b",N,").unwrap();
        w.put(lon.as_bytes()).unwrap();
        w.put(b",E,010124,000000.0").unwrap();
        w.finish()
    }

    #[test]
    fn gnss_hostile_or_malformed_lines() {
        let bad: &[&[u8]] = &[
            b"+CGNSSINFO: 2,09,02,00,5507.407402,N,03739.259260", // too few fields
            b"+CGNSSINFO: 2,09,02,00,5507.407402,N,,E,x,y",       // half empty
            b"+CGNSSINFO: 2,09,02,00,,N,03739.259260,E,x,y",      // half empty
            b"+CGNSSINFO: 2,09,02,00,5507.407402,,03739.259260,E,x,y",
            b"+CGNSSINFO: 2,0,0,0,5507.407402,X,03739.259260,E,x,y", // bad hemisphere
            b"+CGNSSINFO: 2,0,0,0,5507.407402,n,03739.259260,E,x,y", // lowercase
            b"+CGNSSINFO: 2,0,0,0,5507.407402,N,03739.259260,N,x,y", // lon with N
            b"+CGNSSINFO: 2,0,0,0,5507.407402,E,03739.259260,E,x,y", // lat with E
            b"+CGNSSINFO: 2,0,0,0,5507.407402,NS,03739.259260,E,x,y",
            b"+CGNSSINFO: 2,0,0,0,9100.000000,N,03739.259260,E,x,y", // lat > 90
            b"+CGNSSINFO: 2,0,0,0,9000.000010,N,03739.259260,E,x,y", // just above 90
            b"+CGNSSINFO: 2,0,0,0,5507.407402,N,18000.000010,E,x,y", // just above 180
            b"+CGNSSINFO: 2,0,0,0,5507.407402,N,18100.000000,E,x,y", // lon > 180
            b"+CGNSSINFO: 2,0,0,0,5560.000000,N,03739.259260,E,x,y", // minutes = 60
            b"+CGNSSINFO: 2,0,0,0,5507.4074a2,N,03739.259260,E,x,y", // letter in fraction
            b"+CGNSSINFO: 2,0,0,0,55a7.407402,N,03739.259260,E,x,y", // letter in integer
            b"+CGNSSINFO: 2,0,0,0,-507.407402,N,03739.259260,E,x,y", // sign
            b"+CGNSSINFO: 2,0,0,0,57.407402,N,03739.259260,E,x,y",   // too few int digits
            b"+CGNSSINFO: 2,0,0,0,005507.407402,N,03739.259260,E,x,y", // too many int digits
            b"+CGNSSINFO: 2,0,0,0,5507.407.402,N,03739.259260,E,x,y", // two dots
            b"+CGNSSINFO: 2,0,0,0,.5,N,03739.259260,E,x,y",          // no int part
            b"+CGNSSINFO: 2,0,0,0,99999999999999999999.0,N,03739.259260,E,x,y", // huge
        ];
        for line in bad {
            assert_eq!(
                parse_gnss_info(line),
                Err(ParseError::Malformed),
                "{:?}",
                str::from_utf8(line)
            );
        }
        assert_eq!(parse_gnss_info(b"OK"), Err(ParseError::NotGnssInfo));
        assert_eq!(parse_gnss_info(b""), Err(ParseError::NotGnssInfo));
        assert_eq!(
            parse_gnss_info(b"+CGNSSPWR: READY!"),
            Err(ParseError::NotGnssInfo)
        );
        assert_eq!(
            parse_gnss_info(b"+CGPSINFO: ,,,,,,,,"),
            Err(ParseError::NotGnssInfo)
        );
    }

    #[test]
    fn position_new_checks_range_and_rejects_unknown_sentinel() {
        assert!(Position::new(0, 0).is_some());
        assert!(Position::new(900_000_000, 1_800_000_000).is_some());
        assert!(Position::new(-900_000_000, -1_800_000_000).is_some());
        assert!(Position::new(900_000_001, 0).is_none());
        assert!(Position::new(0, 1_800_000_001).is_none());
        assert!(Position::new(i32::MAX, i32::MAX).is_none()); // 0x7FFFFFFF = "unknown" in BLE
        assert!(Position::new(i32::MIN, 0).is_none());
    }

    // ---- SMS text formatting ----

    #[test]
    fn coord_formatting() {
        let mut b = [0u8; 32];
        assert_eq!(format_coord(&mut b, 551_234_567).unwrap(), "55.1234567");
        assert_eq!(format_coord(&mut b, 376_543_210).unwrap(), "37.6543210");
        assert_eq!(format_coord(&mut b, 0).unwrap(), "0.0000000");
        assert_eq!(format_coord(&mut b, 1).unwrap(), "0.0000001");
        assert_eq!(format_coord(&mut b, -5_000_000).unwrap(), "-0.5000000");
        assert_eq!(format_coord(&mut b, -338_500_000).unwrap(), "-33.8500000");
        assert_eq!(format_coord(&mut b, 1_800_000_000).unwrap(), "180.0000000");
        assert_eq!(format_coord(&mut b, i32::MIN).unwrap(), "-214.7483648");
        assert_eq!(format_coord(&mut b, i32::MAX).unwrap(), "214.7483647");
        let mut tiny = [0u8; 5];
        assert_eq!(
            format_coord(&mut tiny, 551_234_567),
            Err(ModemError::BufferTooSmall)
        );
    }

    #[test]
    fn alarm_sms_text() {
        let mut b = [0u8; 200];
        let pos = Position::new(551_234_567, 376_543_210);
        assert_eq!(
            build_alarm_sms(&mut b, "Fall detected.", pos).unwrap(),
            "Fall detected. Position: 55.1234567,37.6543210"
        );
        assert_eq!(
            build_alarm_sms(&mut b, "Fall detected.", None).unwrap(),
            "Fall detected. Position unknown"
        );
        let neg = Position::new(-338_500_000, -1_512_000_000);
        let s = build_alarm_sms(&mut b, "Freezing of gait.", neg).unwrap();
        assert_eq!(s, "Freezing of gait. Position: -33.8500000,-151.2000000");
        // result is always valid SMS text
        assert!(SmsText::new(s).is_ok());
    }

    #[test]
    fn alarm_sms_rejects_bad_headline_and_small_or_oversized_output() {
        let mut b = [0u8; 300];
        assert_eq!(
            build_alarm_sms(&mut b, "bad\r\nAT", None),
            Err(ModemError::InvalidText)
        );
        assert_eq!(
            build_alarm_sms(&mut b, "", None),
            Err(ModemError::InvalidText)
        );
        let long = "x".repeat(150);
        assert_eq!(
            build_alarm_sms(&mut b, &long, Position::new(1, 1)),
            Err(ModemError::TextTooLong)
        );
        let mut tiny = [0u8; 10];
        assert_eq!(
            build_alarm_sms(&mut tiny, "Fall detected.", None),
            Err(ModemError::BufferTooSmall)
        );
    }

    // ---- state machine ----

    fn send(cmd: Command, timeout_ms: u32) -> Action {
        Action::Send { cmd, timeout_ms }
    }

    fn fix() -> Position {
        Position::new(551_234_567, 376_543_210).unwrap()
    }

    #[test]
    fn alarm_sms_goes_first_with_a_known_fix() {
        let cfg = SequenceConfig::default();
        let mut s = EmergencySequence::new(cfg, Some(fix()));
        assert_eq!(s.state(), State::Idle);
        // no GNSS wait before the SMS
        assert_eq!(
            s.handle(Event::Start),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::SmsBegin, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Prompt),
            send(Command::SmsBody(SmsKind::Alarm), cfg.sms_timeout_ms)
        );
        assert_eq!(s.position(), Some(fix()));
        assert_eq!(s.handle(Event::SmsRef(42)), Action::None);
        // not pre-warmed: GNSS is switched on after the SMS, before the call
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::GnssPowerOn, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::Dial, cfg.call_timeout_ms)
        );
        // the position already went out in the alarm SMS: no follow-up
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            Action::Finished(Outcome {
                sms_sent: true,
                call_placed: true,
                position: Some(fix()),
                sms_ref: Some(42),
                followup_sms_sent: false,
                user_cancelled: false,
                all_clear_sms_sent: false,
            })
        );
        assert_eq!(s.state(), State::Finished);
        // terminal: everything is ignored
        assert_eq!(s.handle(Event::Start), Action::None);
        assert_eq!(s.handle(Event::Timeout), Action::None);
        assert_eq!(s.handle(Event::Final(FinalResult::Ok)), Action::None);
    }

    #[test]
    fn without_a_fix_the_position_follows_in_a_second_sms() {
        let cfg = SequenceConfig {
            gnss_prewarmed: true,
            ..SequenceConfig::default()
        };
        let mut s = EmergencySequence::new(cfg, None);
        s.handle(Event::Start);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        // pre-warmed: straight from the alarm SMS to the call
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::Dial, cfg.call_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::GnssQuery, cfg.cmd_timeout_ms)
        );
        // no fix yet (empty +CGNSSINFO, then OK)
        assert_eq!(s.handle(Event::GnssInfo(None)), Action::None);
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            Action::Wait {
                ms: cfg.followup_poll_interval_ms
            }
        );
        assert_eq!(s.state(), State::GnssDelay);
        assert_eq!(
            s.handle(Event::DelayElapsed),
            send(Command::GnssQuery, cfg.cmd_timeout_ms)
        );
        // fix; the OK after the info line must not be mistaken for a later step's OK
        assert_eq!(s.handle(Event::GnssInfo(Some(fix()))), Action::None);
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        s.handle(Event::Final(FinalResult::Ok));
        assert_eq!(
            s.handle(Event::Prompt),
            send(Command::SmsBody(SmsKind::Position), cfg.sms_timeout_ms)
        );
        // the follow-up message reference does not overwrite the alarm SMS reference
        s.handle(Event::SmsRef(7));
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            Action::Finished(Outcome {
                sms_sent: true,
                call_placed: true,
                position: Some(fix()),
                sms_ref: None,
                followup_sms_sent: true,
                user_cancelled: false,
                all_clear_sms_sent: false,
            })
        );
    }

    #[test]
    fn follow_up_gives_up_after_max_polls() {
        let cfg = SequenceConfig {
            gnss_prewarmed: true,
            followup_max_polls: 2,
            ..SequenceConfig::default()
        };
        let mut s = EmergencySequence::new(cfg, None);
        s.handle(Event::Start);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        s.handle(Event::Final(FinalResult::Ok)); // alarm SMS ok -> dial
        s.handle(Event::Final(FinalResult::Ok)); // call ok -> query 1
        assert!(matches!(
            s.handle(Event::Final(FinalResult::Ok)),
            Action::Wait { .. }
        ));
        s.handle(Event::DelayElapsed); // query 2
        assert_eq!(
            s.handle(Event::Timeout),
            Action::Finished(Outcome {
                sms_sent: true,
                call_placed: true,
                position: None,
                sms_ref: None,
                followup_sms_sent: false,
                user_cancelled: false,
                all_clear_sms_sent: false,
            })
        );
    }

    #[test]
    fn follow_up_can_be_disabled() {
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            ..SequenceConfig::default()
        };
        let mut s = EmergencySequence::new(cfg, None);
        s.handle(Event::Start);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        // no GNSS power-on either
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::Dial, cfg.call_timeout_ms)
        );
        assert!(matches!(
            s.handle(Event::Final(FinalResult::Ok)),
            Action::Finished(Outcome {
                call_placed: true,
                followup_sms_sent: false,
                ..
            })
        ));
    }

    #[test]
    fn gnss_power_failure_still_dials() {
        let cfg = SequenceConfig::default();
        let mut s = EmergencySequence::new(cfg, None);
        s.handle(Event::Start);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        s.handle(Event::Final(FinalResult::Ok)); // alarm SMS ok -> GNSS power on
        assert_eq!(s.state(), State::GnssPowering);
        assert_eq!(
            s.handle(Event::Final(FinalResult::Error)),
            send(Command::Dial, cfg.call_timeout_ms)
        );
    }

    fn run_to_sms(s: &mut EmergencySequence) {
        s.handle(Event::Start);
        assert_eq!(s.state(), State::SmsTextMode);
    }

    #[test]
    fn failed_alarm_sms_is_retried_and_the_position_sms_is_a_second_chance() {
        let cfg = SequenceConfig {
            gnss_prewarmed: true,
            ..SequenceConfig::default()
        }; // 2 sms attempts
        let mut s = EmergencySequence::new(cfg, Some(fix()));
        run_to_sms(&mut s);
        s.handle(Event::Final(FinalResult::Ok)); // text mode ok -> SmsBegin
        // attempt 1: +CMS ERROR instead of a prompt
        assert_eq!(
            s.handle(Event::Final(FinalResult::CmsError(Some(500)))),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        // attempt 2: body rejected -> attempts exhausted -> dial anyway
        assert_eq!(
            s.handle(Event::Final(FinalResult::Error)),
            send(Command::Dial, cfg.call_timeout_ms)
        );
        // the alarm SMS never left, but the position is known: try the position SMS
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        s.handle(Event::Final(FinalResult::Ok));
        assert_eq!(
            s.handle(Event::Prompt),
            send(Command::SmsBody(SmsKind::Position), cfg.sms_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            Action::Finished(Outcome {
                sms_sent: false,
                call_placed: true,
                position: Some(fix()),
                sms_ref: None,
                followup_sms_sent: true,
                user_cancelled: false,
                all_clear_sms_sent: false,
            })
        );
    }

    #[test]
    fn prompt_timeout_cancels_input_before_retry() {
        let cfg = SequenceConfig::default();
        let mut s = EmergencySequence::new(cfg, None);
        run_to_sms(&mut s);
        s.handle(Event::Final(FinalResult::Ok)); // SmsBegin sent, awaiting prompt
        assert_eq!(s.state(), State::SmsAwaitPrompt);
        assert_eq!(
            s.handle(Event::Timeout),
            send(Command::SmsCancel, cfg.cmd_timeout_ms)
        );
        assert_eq!(s.state(), State::SmsCancelling);
        // cancel answered (or timed out) -> next attempt starts again with text mode
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
    }

    #[test]
    fn sms_body_timeout_counts_as_failed_attempt() {
        let cfg = SequenceConfig {
            sms_max_attempts: 1,
            followup_max_polls: 0,
            ..SequenceConfig::default()
        };
        let mut s = EmergencySequence::new(cfg, None);
        run_to_sms(&mut s);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        assert_eq!(
            s.handle(Event::Timeout),
            send(Command::Dial, cfg.call_timeout_ms)
        );
    }

    #[test]
    fn call_failure_hangs_up_and_retries_then_gives_up() {
        let cfg = SequenceConfig {
            sms_max_attempts: 0,
            followup_max_polls: 0,
            ..SequenceConfig::default()
        };
        let mut s = EmergencySequence::new(cfg, None);
        // sms and gnss disabled: straight to dialling
        assert_eq!(
            s.handle(Event::Start),
            send(Command::Dial, cfg.call_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Busy)),
            send(Command::Hangup, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::Dial, cfg.call_timeout_ms)
        );
        // second attempt times out -> attempts exhausted -> finished, call not placed
        assert_eq!(
            s.handle(Event::Timeout),
            Action::Finished(Outcome {
                sms_sent: false,
                call_placed: false,
                position: None,
                sms_ref: None,
                followup_sms_sent: false,
                user_cancelled: false,
                all_clear_sms_sent: false,
            })
        );
    }

    #[test]
    fn nothing_to_do_finishes_immediately() {
        let cfg = SequenceConfig {
            followup_max_polls: 0,
            sms_max_attempts: 0,
            call_max_attempts: 0,
            ..SequenceConfig::default()
        };
        let mut s = EmergencySequence::new(cfg, None);
        assert!(matches!(s.handle(Event::Start), Action::Finished(_)));
    }

    #[test]
    fn stray_events_are_ignored() {
        let mut s = EmergencySequence::new(SequenceConfig::default(), None);
        // before Start
        for ev in [
            Event::Final(FinalResult::Ok),
            Event::Prompt,
            Event::Timeout,
            Event::DelayElapsed,
            Event::SmsRef(1),
            Event::GnssInfo(Some(fix())),
        ] {
            assert_eq!(s.handle(ev), Action::None);
            assert_eq!(s.state(), State::Idle);
        }
        s.handle(Event::Start);
        // a prompt while waiting for the text-mode result does nothing
        assert_eq!(s.handle(Event::Prompt), Action::None);
        assert_eq!(s.state(), State::SmsTextMode);
        // a GNSS line in the middle of the SMS dialogue is ignored, the position is unchanged
        assert_eq!(s.handle(Event::GnssInfo(Some(fix()))), Action::None);
        assert_eq!(s.position(), None);
        // a second Start does not restart
        assert_eq!(s.handle(Event::Start), Action::None);
        // a delay event while a command is in flight does nothing
        assert_eq!(s.handle(Event::DelayElapsed), Action::None);
    }

    // ---- "I'm OK" after the countdown (decision 25) ----

    fn outcome() -> Outcome {
        Outcome {
            sms_sent: false,
            call_placed: false,
            position: None,
            sms_ref: None,
            followup_sms_sent: false,
            user_cancelled: false,
            all_clear_sms_sent: false,
        }
    }

    /// Feed the all-clear SMS dialogue from text mode on, all answers OK.
    fn all_clear_sms_ok(s: &mut EmergencySequence, cfg: SequenceConfig) -> Action {
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::SmsBegin, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Prompt),
            send(Command::SmsBody(SmsKind::AllClear), cfg.sms_timeout_ms)
        );
        s.handle(Event::Final(FinalResult::Ok))
    }

    #[test]
    fn all_clear_text_is_a_valid_sms() {
        let t = SmsText::new(ALL_CLEAR_SMS).unwrap();
        assert!(t.as_str().len() <= MAX_SMS_LEN);
    }

    #[test]
    fn cancel_during_the_call_hangs_up_and_sends_all_clear() {
        let cfg = SequenceConfig::default();
        let mut s = EmergencySequence::new(cfg, None);
        s.handle(Event::Start);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        s.handle(Event::Final(FinalResult::Ok)); // alarm SMS ok -> GNSS on
        s.handle(Event::Final(FinalResult::Ok)); // GNSS on -> dial
        assert_eq!(s.state(), State::Dialing);
        // the button while ATD is in flight: wait for its result first
        assert_eq!(s.handle(Event::UserCancel), Action::None);
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::Hangup, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            all_clear_sms_ok(&mut s, cfg),
            Action::Finished(Outcome {
                sms_sent: true,
                call_placed: true,
                user_cancelled: true,
                all_clear_sms_sent: true,
                ..outcome()
            })
        );
        // no GNSS polling and no position SMS after the cancel; a second press does nothing
        assert_eq!(s.state(), State::Finished);
        assert_eq!(s.handle(Event::UserCancel), Action::None);
    }

    #[test]
    fn cancel_before_the_alarm_body_left_sends_nothing() {
        let cfg = SequenceConfig::default();
        let mut s = EmergencySequence::new(cfg, None);
        run_to_sms(&mut s);
        assert_eq!(s.handle(Event::UserCancel), Action::None);
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            Action::Finished(Outcome {
                user_cancelled: true,
                ..outcome()
            })
        );
    }

    #[test]
    fn cancel_while_waiting_for_the_prompt_escapes_first() {
        let cfg = SequenceConfig::default();
        let mut s = EmergencySequence::new(cfg, None);
        run_to_sms(&mut s);
        s.handle(Event::Final(FinalResult::Ok)); // awaiting the prompt
        assert_eq!(s.handle(Event::UserCancel), Action::None);
        // the modem now expects body text: leave input mode with ESC, never send the alarm body
        assert_eq!(
            s.handle(Event::Prompt),
            send(Command::SmsCancel, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            Action::Finished(Outcome {
                user_cancelled: true,
                ..outcome()
            })
        );
    }

    #[test]
    fn cancel_after_a_body_timeout_still_sends_all_clear_with_retries() {
        let cfg = SequenceConfig::default(); // 2 SMS attempts
        let mut s = EmergencySequence::new(cfg, None);
        run_to_sms(&mut s);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt); // alarm body handed to the modem
        assert_eq!(s.handle(Event::UserCancel), Action::None);
        // no confirmation, but the body may have left: the relative must get the all-clear
        assert_eq!(
            s.handle(Event::Timeout),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        // first all-clear attempt fails, the second one goes out
        assert_eq!(
            s.handle(Event::Final(FinalResult::Error)),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            all_clear_sms_ok(&mut s, cfg),
            Action::Finished(Outcome {
                user_cancelled: true,
                all_clear_sms_sent: true,
                ..outcome()
            })
        );
    }

    #[test]
    fn all_clear_gives_up_after_max_attempts() {
        let cfg = SequenceConfig {
            sms_max_attempts: 1,
            ..SequenceConfig::default()
        };
        let mut s = EmergencySequence::new(cfg, None);
        run_to_sms(&mut s);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        s.handle(Event::UserCancel);
        s.handle(Event::Final(FinalResult::Ok)); // alarm SMS confirmed -> all-clear
        assert_eq!(s.state(), State::SmsTextMode);
        assert_eq!(
            s.handle(Event::Timeout),
            Action::Finished(Outcome {
                sms_sent: true,
                user_cancelled: true,
                ..outcome()
            })
        );
    }

    #[test]
    fn cancel_between_gnss_polls_acts_at_once() {
        let cfg = SequenceConfig {
            gnss_prewarmed: true,
            ..SequenceConfig::default()
        };
        let mut s = EmergencySequence::new(cfg, None);
        s.handle(Event::Start);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        s.handle(Event::Final(FinalResult::Ok)); // alarm SMS -> dial
        s.handle(Event::Final(FinalResult::Ok)); // call placed -> GNSS query
        s.handle(Event::GnssInfo(None));
        s.handle(Event::Final(FinalResult::Ok)); // no fix -> wait
        assert_eq!(s.state(), State::GnssDelay);
        // nothing is in flight, so the cancel starts right away
        assert_eq!(
            s.handle(Event::UserCancel),
            send(Command::Hangup, cfg.cmd_timeout_ms)
        );
        // the pending delay no longer matters
        assert_eq!(s.handle(Event::DelayElapsed), Action::None);
        assert_eq!(
            s.handle(Event::Timeout), // hang-up unanswered: go on anyway
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            all_clear_sms_ok(&mut s, cfg),
            Action::Finished(Outcome {
                sms_sent: true,
                call_placed: true,
                user_cancelled: true,
                all_clear_sms_sent: true,
                ..outcome()
            })
        );
    }

    #[test]
    fn cancel_after_the_sequence_finished_hangs_up_and_sends_all_clear() {
        let cfg = SequenceConfig::default();
        let mut s = EmergencySequence::new(cfg, Some(fix()));
        s.handle(Event::Start);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Prompt);
        s.handle(Event::SmsRef(42));
        s.handle(Event::Final(FinalResult::Ok)); // alarm SMS with position
        s.handle(Event::Final(FinalResult::Ok)); // GNSS on
        let done = s.handle(Event::Final(FinalResult::Ok)); // call placed -> finished
        assert!(matches!(done, Action::Finished(_)));
        // the machine never hangs up by itself, so the call may still be ringing
        assert_eq!(
            s.handle(Event::UserCancel),
            send(Command::Hangup, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            all_clear_sms_ok(&mut s, cfg),
            Action::Finished(Outcome {
                sms_sent: true,
                call_placed: true,
                position: Some(fix()),
                sms_ref: Some(42),
                user_cancelled: true,
                all_clear_sms_sent: true,
                ..outcome()
            })
        );
        assert_eq!(s.handle(Event::UserCancel), Action::None);
    }

    #[test]
    fn cancel_after_only_the_call_went_out_still_sends_all_clear() {
        // the alarm SMS never reached the body stage, but the relative's phone rang
        let cfg = SequenceConfig {
            gnss_prewarmed: true,
            ..SequenceConfig::default()
        }; // 2 SMS attempts
        let mut s = EmergencySequence::new(cfg, None);
        run_to_sms(&mut s);
        s.handle(Event::Final(FinalResult::Ok));
        s.handle(Event::Final(FinalResult::CmsError(Some(500)))); // no prompt, attempt 1
        s.handle(Event::Final(FinalResult::Ok));
        assert_eq!(
            s.handle(Event::Final(FinalResult::CmsError(Some(500)))), // attempt 2
            send(Command::Dial, cfg.call_timeout_ms)
        );
        s.handle(Event::Final(FinalResult::Ok)); // call placed -> GNSS query
        assert_eq!(s.handle(Event::UserCancel), Action::None);
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::Hangup, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            s.handle(Event::Final(FinalResult::Ok)),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
        assert_eq!(
            all_clear_sms_ok(&mut s, cfg),
            Action::Finished(Outcome {
                call_placed: true,
                user_cancelled: true,
                all_clear_sms_sent: true,
                ..outcome()
            })
        );
    }

    #[test]
    fn call_end_reports_are_recognised() {
        assert!(is_call_end(b"VOICE CALL: END: 000017\r\n"));
        assert!(is_call_end(b"VOICE CALL: END: 000033"));
        assert!(is_call_end(b"\r\nNO CARRIER\r\n"));
        for line in [
            &b"VOICE CALL: BEGIN"[..],
            b"OK",
            b"NO CARRIERX",
            b"BUSY",
            b"+CMGS: 1",
            b"",
        ] {
            assert!(!is_call_end(line), "{line:?}");
        }
    }

    #[test]
    fn cancel_before_start_is_ignored() {
        let cfg = SequenceConfig::default();
        let mut s = EmergencySequence::new(cfg, None);
        // before Start the countdown (alarm.rs) owns the button
        assert_eq!(s.handle(Event::UserCancel), Action::None);
        assert_eq!(s.state(), State::Idle);
        assert_eq!(
            s.handle(Event::Start),
            send(Command::SmsTextMode, cfg.cmd_timeout_ms)
        );
    }

    #[test]
    fn end_to_end_with_builders() {
        // Drive the machine like a real caller would, using only builders and parsers.
        // Modem answers are SYNTHETIC. No fix at the start: alarm SMS without position, then the
        // position SMS after the call.
        let mut s = EmergencySequence::new(SequenceConfig::default(), None);
        let mut buf = [0u8; 256];
        let mut sms = [0u8; 200];
        let mut texts: [Option<SmsKind>; 2] = [None, None];
        let mut n_sms = 0;
        let mut act = s.handle(Event::Start);
        let mut steps = 0;
        loop {
            steps += 1;
            assert!(steps < 50, "sequence did not terminate");
            act = match act {
                Action::Finished(_) => break,
                Action::None => panic!("stuck"),
                Action::Wait { .. } => s.handle(Event::DelayElapsed),
                Action::Send { cmd, .. } => match cmd {
                    Command::GnssPowerOn => {
                        assert_eq!(gnss_power(&mut buf, true).unwrap(), b"AT+CGNSSPWR=1\r");
                        s.handle(Event::Final(parse_final_result(b"OK").unwrap()))
                    }
                    Command::GnssQuery => {
                        assert_eq!(gnss_query(&mut buf).unwrap(), b"AT+CGNSSINFO\r");
                        let line = b"+CGNSSINFO: 2,09,02,00,5507.407402,N,03739.259260,E,140324,120000.0,150.5,0.0,0.0,1.2,0.9,0.8";
                        s.handle(Event::GnssInfo(parse_gnss_info(line).unwrap()));
                        s.handle(Event::Final(FinalResult::Ok))
                    }
                    Command::SmsTextMode => {
                        sms_text_mode(&mut buf).unwrap();
                        s.handle(Event::Final(FinalResult::Ok))
                    }
                    Command::SmsBegin => {
                        sms_begin(&mut buf, phone()).unwrap();
                        assert!(is_sms_prompt(b"> "));
                        s.handle(Event::Prompt)
                    }
                    Command::SmsBody(kind) => {
                        let headline = match kind {
                            SmsKind::Alarm => "Fall detected.",
                            SmsKind::Position => "Fall position update.",
                            SmsKind::AllClear => panic!("unexpected all-clear SMS"),
                        };
                        let text = build_alarm_sms(&mut sms, headline, s.position()).unwrap();
                        match kind {
                            SmsKind::Alarm => {
                                assert_eq!(text, "Fall detected. Position unknown")
                            }
                            SmsKind::Position => assert_eq!(
                                text,
                                "Fall position update. Position: 55.1234567,37.6543210"
                            ),
                            SmsKind::AllClear => unreachable!(),
                        }
                        let out = sms_body(&mut buf, SmsText::new(text).unwrap()).unwrap();
                        assert_eq!(out.last(), Some(&SMS_TERMINATOR));
                        texts[n_sms] = Some(kind);
                        n_sms += 1;
                        s.handle(Event::SmsRef(parse_cmgs(b"+CMGS: 9").unwrap()));
                        s.handle(Event::Final(FinalResult::Ok))
                    }
                    Command::Dial => {
                        assert_eq!(dial(&mut buf, phone()).unwrap(), b"ATD+79991234567;\r");
                        s.handle(Event::Final(FinalResult::Ok))
                    }
                    Command::SmsCancel | Command::Hangup => panic!("unexpected {cmd:?}"),
                },
            };
        }
        assert_eq!(texts, [Some(SmsKind::Alarm), Some(SmsKind::Position)]);
        assert!(matches!(
            act,
            Action::Finished(Outcome {
                sms_sent: true,
                call_placed: true,
                sms_ref: Some(9),
                followup_sms_sent: true,
                ..
            })
        ));
    }
}
