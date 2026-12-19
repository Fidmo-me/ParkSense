// AI-DRAFT: written by an AI assistant. Must be reviewed and understood by the team before use.
//
//! Glue between a UART byte stream and the emergency sequence in [`crate::modem`].
//!
//! * [`LineSplitter`] cuts the incoming bytes into lines and spots the SMS prompt `>`, which the
//!   modem sends without a line end.
//! * [`classify`] turns one piece into the [`Event`] the sequence understands, or `None` for
//!   echo, URCs and other lines the sequence does not use.
//! * [`encode`] turns a [`Command`] from [`Action::Send`](crate::modem::Action::Send) into the
//!   bytes to write.
//!
//! No UART, no clock, no allocation: the firmware owns the port and the timers.
//!
//! Assumptions [НЕ ПРОВЕРЕНО НА МОДЕМЕ]: echo is off (`ATE0`), lines end with `\r\n`, and no
//! response line the sequence waits for starts with `>`. All test lines are synthetic.

use crate::incident::{Incident, Step};
use crate::modem::{
    Command, Event, FinalResult, MAX_SMS_LEN, ModemError, ParseError, PhoneNumber, Position,
    SmsKind, SmsText, State, build_alarm_sms, dial, gnss_power, gnss_query, hangup, is_call_end,
    parse_cmgs, parse_final_result, parse_gnss_info, sms_begin, sms_body, sms_cancel,
    sms_text_mode,
};

/// One piece cut out of the byte stream by [`LineSplitter`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Chunk<'a> {
    /// A non-empty line without its `\r\n`.
    Line(&'a [u8]),
    /// The SMS input prompt `>` at the start of a line.
    Prompt,
    /// A line longer than the buffer was dropped (worth a log line).
    Overflow,
}

/// Cuts a byte stream into lines. `N` is the longest line kept; longer lines are dropped whole.
#[derive(Debug)]
pub struct LineSplitter<const N: usize> {
    buf: [u8; N],
    len: usize,
    overflow: bool,
    emitted: bool,
}

impl<const N: usize> Default for LineSplitter<N> {
    fn default() -> Self {
        Self::new()
    }
}

impl<const N: usize> LineSplitter<N> {
    /// Empty splitter.
    pub const fn new() -> Self {
        Self {
            buf: [0; N],
            len: 0,
            overflow: false,
            emitted: false,
        }
    }

    /// Feed one received byte. Returns a piece when this byte completes one.
    pub fn push(&mut self, byte: u8) -> Option<Chunk<'_>> {
        if self.emitted {
            self.emitted = false;
            self.len = 0;
        }
        match byte {
            b'\n' => {
                if self.overflow {
                    self.overflow = false;
                    self.len = 0;
                    return Some(Chunk::Overflow);
                }
                if self.len == 0 {
                    return None;
                }
                self.emitted = true;
                Some(Chunk::Line(&self.buf[..self.len]))
            }
            // CR is never stored, so a line of exactly N bytes still fits.
            b'\r' => None,
            _ if self.overflow => None,
            // The prompt is "> " without a line end. Nothing the sequence waits for starts
            // with '>', so a '>' that opens a line is taken as the prompt right away. The space
            // after it lands in the next line, and the parsers trim it.
            b'>' if self.len == 0 => Some(Chunk::Prompt),
            _ => {
                if self.len == N {
                    self.overflow = true;
                } else {
                    self.buf[self.len] = byte;
                    self.len += 1;
                }
                None
            }
        }
    }
}

/// The event for one piece, or `None` when the sequence has no use for it.
///
/// A `+CGNSSINFO:` line that does not parse is reported as "no fix", so the sequence keeps
/// polling instead of waiting for a line that never comes.
pub fn classify(chunk: Chunk<'_>) -> Option<Event> {
    let line = match chunk {
        Chunk::Prompt => return Some(Event::Prompt),
        Chunk::Overflow => return None,
        Chunk::Line(line) => line,
    };
    if let Some(result) = parse_final_result(line) {
        return Some(Event::Final(result));
    }
    if let Some(reference) = parse_cmgs(line) {
        return Some(Event::SmsRef(reference));
    }
    match parse_gnss_info(line) {
        Ok(fix) => Some(Event::GnssInfo(fix)),
        Err(ParseError::Malformed) => Some(Event::GnssInfo(None)),
        Err(ParseError::NotGnssInfo) => None,
    }
}

/// Pass one piece from the modem to the incident. Use this, not [`classify`] alone, in the
/// firmware: it also handles the end of the voice call.
///
/// The sequence has no command tags, so a line that is not the answer to the command in flight
/// would be taken as that answer. While the call is not being dialled:
/// * `VOICE CALL: END` and `NO CARRIER` mean the call is over ([`Incident::call_ended`]), not
///   the result of, say, the follow-up SMS;
/// * `BUSY` and `NO ANSWER` are dropped: they only answer `ATD`.
///
/// While `ATD` is in flight these three are its result, and `VOICE CALL: END` is dropped (no
/// call was placed yet, and a redial may still follow).
pub fn deliver(incident: &mut Incident, chunk: Chunk<'_>) -> Step {
    let dialing = incident.sequence_state() == State::Dialing;
    if let Chunk::Line(line) = chunk
        && !dialing
        && is_call_end(line)
    {
        return incident.call_ended();
    }
    match classify(chunk) {
        Some(Event::Final(FinalResult::NoCarrier | FinalResult::Busy | FinalResult::NoAnswer))
            if !dialing =>
        {
            Step::None
        }
        Some(event) => incident.modem_event(event),
        None => Step::None,
    }
}

/// Headlines of the SMS texts. The position (or "Position unknown") is appended to the alarm
/// and position headlines by [`build_alarm_sms`]; the all-clear text is sent as it is.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct SmsTexts<'a> {
    /// First SMS after the countdown.
    pub alarm: &'a str,
    /// Follow-up SMS once there is a fix.
    pub position: &'a str,
    /// "I'm OK" pressed after the alarm (decision 25).
    pub all_clear: &'a str,
}

/// PLACEHOLDER texts for the team to decide. Letters, digits and `. , :` only.
pub const DEFAULT_SMS_TEXTS: SmsTexts<'static> = SmsTexts {
    alarm: "ParkSense: fall detected.",
    position: "ParkSense: fall position update.",
    all_clear: crate::modem::ALL_CLEAR_SMS,
};

/// The bytes to write for `cmd`. `position` is
/// [`Incident::position`](crate::incident::Incident::position) at the time of the send.
pub fn encode<'a>(
    buf: &'a mut [u8],
    cmd: Command,
    to: PhoneNumber<'_>,
    texts: &SmsTexts<'_>,
    position: Option<Position>,
) -> Result<&'a [u8], ModemError> {
    match cmd {
        Command::GnssPowerOn => gnss_power(buf, true),
        Command::GnssQuery => gnss_query(buf),
        Command::SmsTextMode => sms_text_mode(buf),
        Command::SmsBegin => sms_begin(buf, to),
        Command::SmsCancel => sms_cancel(buf),
        Command::Hangup => hangup(buf),
        Command::Dial => dial(buf, to),
        Command::SmsBody(kind) => {
            // Room for the headline plus the position; longer results are refused below.
            let mut text = [0u8; MAX_SMS_LEN + 32];
            let text = match kind {
                SmsKind::Alarm => build_alarm_sms(&mut text, texts.alarm, position)?,
                SmsKind::Position => build_alarm_sms(&mut text, texts.position, position)?,
                SmsKind::AllClear => texts.all_clear,
            };
            sms_body(buf, SmsText::new(text)?)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::alarm::DEFAULT_COUNTDOWN_MS;
    use crate::incident::{DEFAULT_CALL_CAP_MS, Phase};
    use crate::modem::{Action, SMS_CANCEL, SMS_TERMINATOR, SequenceConfig};

    const PHONE: &str = "+79991234567";

    fn split(bytes: &[u8]) -> ([Option<Event>; 8], usize, usize) {
        let mut s = LineSplitter::<32>::new();
        let mut events = [None; 8];
        let (mut n, mut overflows) = (0, 0);
        for &b in bytes {
            if let Some(chunk) = s.push(b) {
                if chunk == Chunk::Overflow {
                    overflows += 1;
                }
                if let Some(e) = classify(chunk) {
                    events[n] = Some(e);
                    n += 1;
                }
            }
        }
        (events, n, overflows)
    }

    fn lines(bytes: &[u8]) -> usize {
        let mut s = LineSplitter::<32>::new();
        bytes.iter().filter(|&&b| s.push(b).is_some()).count()
    }

    #[test]
    fn lines_are_cut_at_crlf_and_empty_lines_are_skipped() {
        let mut s = LineSplitter::<32>::new();
        let mut got = [[0u8; 8]; 2];
        let mut n = 0;
        for &b in b"\r\nOK\r\n\r\n+CMGS: 9\r\n" {
            if let Some(Chunk::Line(l)) = s.push(b) {
                got[n][..l.len()].copy_from_slice(l);
                n += 1;
            }
        }
        assert_eq!(n, 2);
        assert_eq!(&got[0][..2], b"OK");
        assert_eq!(&got[1], b"+CMGS: 9");
    }

    #[test]
    fn a_bare_lf_also_ends_a_line() {
        assert_eq!(lines(b"OK\nERROR\n"), 2);
    }

    #[test]
    fn final_results_and_the_sms_reference_become_events() {
        let (e, n, _) = split(b"\r\n+CMGS: 9\r\n\r\nOK\r\n\r\n+CMS ERROR: 500\r\n");
        assert_eq!(n, 3);
        assert_eq!(e[0], Some(Event::SmsRef(9)));
        assert_eq!(e[1], Some(Event::Final(FinalResult::Ok)));
        assert_eq!(e[2], Some(Event::Final(FinalResult::CmsError(Some(500)))));
    }

    #[test]
    fn the_prompt_without_a_line_end_is_reported_at_once() {
        let mut s = LineSplitter::<32>::new();
        assert_eq!(s.push(b'\r'), None);
        assert_eq!(s.push(b'\n'), None);
        assert_eq!(s.push(b'>'), Some(Chunk::Prompt));
        assert_eq!(s.push(b' '), None);
        // The next line after the prompt is read normally.
        let (e, n, _) = split(b"\r\n> +CMGS: 3\r\n\r\nOK\r\n");
        assert_eq!(n, 3);
        assert_eq!(e[0], Some(Event::Prompt));
        assert_eq!(e[1], Some(Event::SmsRef(3)));
    }

    #[test]
    fn a_gt_inside_a_line_is_not_a_prompt() {
        let (_, n, _) = split(b"+X: a>b\r\n");
        assert_eq!(n, 0);
    }

    #[test]
    fn gnss_lines_report_a_fix_or_no_fix() {
        let fix = b"+CGNSSINFO: 2,09,02,00,5507.407402,N,03739.259260,E,140324,120000.0,150.5,0.0,0.0,1.2,0.9,0.8\r\n";
        let mut s = LineSplitter::<128>::new();
        let mut got = None;
        for &b in fix {
            if let Some(c) = s.push(b) {
                got = classify(c);
            }
        }
        assert!(matches!(got, Some(Event::GnssInfo(Some(_)))));

        let (e, n, _) = split(b"+CGNSSINFO: ,,,,,,,,\r\n");
        assert_eq!((n, e[0]), (1, Some(Event::GnssInfo(None))));
        let (e, n, _) = split(b"+CGNSSINFO: 2,garbage\r\n");
        assert_eq!((n, e[0]), (1, Some(Event::GnssInfo(None))));
    }

    #[test]
    fn echo_and_urcs_are_ignored() {
        let (_, n, _) = split(b"AT+CMGF=1\r\n+CGNSSPWR: READY!\r\nRDY\r\n");
        assert_eq!(n, 0);
    }

    #[test]
    fn a_too_long_line_is_dropped_whole_and_the_next_one_is_read() {
        let mut long = [b'A'; 40];
        long[38] = b'\r';
        long[39] = b'\n';
        let mut s = LineSplitter::<32>::new();
        let mut chunks = 0;
        for &b in &long {
            if let Some(c) = s.push(b) {
                assert_eq!(c, Chunk::Overflow);
                chunks += 1;
            }
        }
        assert_eq!(chunks, 1);
        let mut ok = None;
        for &b in b"OK\r\n" {
            if let Some(c) = s.push(b) {
                ok = classify(c);
            }
        }
        assert_eq!(ok, Some(Event::Final(FinalResult::Ok)));
    }

    #[test]
    fn a_line_of_exactly_the_buffer_size_is_kept() {
        let mut s = LineSplitter::<4>::new();
        let mut got = None;
        for &b in b"+CMGS: 1\r\nBUSY\r\n" {
            if let Some(c) = s.push(b) {
                got = Some(c == Chunk::Line(b"BUSY"));
            }
        }
        assert_eq!(got, Some(true));
    }

    fn enc(cmd: Command, pos: Option<Position>) -> ([u8; 256], usize) {
        let mut buf = [0u8; 256];
        let to = PhoneNumber::new(PHONE).unwrap();
        let n = encode(&mut buf, cmd, to, &DEFAULT_SMS_TEXTS, pos)
            .unwrap()
            .len();
        (buf, n)
    }

    #[test]
    fn every_command_has_its_bytes() {
        let cases: [(Command, &[u8]); 7] = [
            (Command::GnssPowerOn, b"AT+CGNSSPWR=1\r"),
            (Command::GnssQuery, b"AT+CGNSSINFO\r"),
            (Command::SmsTextMode, b"AT+CMGF=1\r"),
            (Command::SmsBegin, b"AT+CMGS=\"+79991234567\"\r"),
            (Command::SmsCancel, &[SMS_CANCEL]),
            (Command::Hangup, b"AT+CHUP\r"),
            (Command::Dial, b"ATD+79991234567;\r"),
        ];
        for (cmd, want) in cases {
            let (buf, n) = enc(cmd, None);
            assert_eq!(&buf[..n], want, "{cmd:?}");
        }
    }

    #[test]
    fn sms_bodies_carry_their_headline_and_the_position() {
        let fix = Position {
            lat_e7: 551_234_567,
            lon_e7: 376_543_210,
        };
        let (buf, n) = enc(Command::SmsBody(SmsKind::Alarm), None);
        assert_eq!(&buf[..n], b"ParkSense: fall detected. Position unknown\x1a");
        let (buf, n) = enc(Command::SmsBody(SmsKind::Position), Some(fix));
        assert_eq!(
            &buf[..n],
            b"ParkSense: fall position update. Position: 55.1234567,37.6543210\x1a"
        );
        let (buf, n) = enc(Command::SmsBody(SmsKind::AllClear), Some(fix));
        assert_eq!(&buf[..n - 1], crate::modem::ALL_CLEAR_SMS.as_bytes());
        assert_eq!(buf[n - 1], SMS_TERMINATOR);
    }

    #[test]
    fn a_bad_text_is_refused_not_sent() {
        let mut buf = [0u8; 256];
        let to = PhoneNumber::new(PHONE).unwrap();
        let bad = SmsTexts {
            all_clear: "line\x1aend",
            ..DEFAULT_SMS_TEXTS
        };
        let r = encode(
            &mut buf,
            Command::SmsBody(SmsKind::AllClear),
            to,
            &bad,
            None,
        );
        assert_eq!(r, Err(ModemError::InvalidText));
        let long = [b'a'; MAX_SMS_LEN];
        let long = core::str::from_utf8(&long).unwrap();
        let bad = SmsTexts {
            alarm: long,
            ..DEFAULT_SMS_TEXTS
        };
        let r = encode(&mut buf, Command::SmsBody(SmsKind::Alarm), to, &bad, None);
        assert_eq!(r, Err(ModemError::TextTooLong));
    }

    /// Feed `bytes` through a splitter into `inc`; returns the last step that was not `None`.
    fn feed(inc: &mut Incident, bytes: &[u8]) -> Step {
        let mut s = LineSplitter::<128>::new();
        let mut last = Step::None;
        for &b in bytes {
            if let Some(chunk) = s.push(b) {
                let step = deliver(inc, chunk);
                if step != Step::None {
                    last = step;
                }
            }
        }
        last
    }

    /// Countdown over, alarm SMS sent, GNSS on: the sequence waits for the answer to `ATD`.
    fn dialing(polls: u8) -> Incident {
        let cfg = SequenceConfig {
            followup_max_polls: polls,
            ..SequenceConfig::default()
        };
        let mut inc = Incident::new(DEFAULT_COUNTDOWN_MS, cfg, DEFAULT_CALL_CAP_MS);
        inc.fall_detected(false);
        inc.tick(DEFAULT_COUNTDOWN_MS);
        feed(&mut inc, b"\r\nOK\r\n> \r\n+CMGS: 7\r\n\r\nOK\r\n");
        // GNSS is switched on first only when follow-up polls are enabled.
        if polls > 0 {
            feed(&mut inc, b"\r\nOK\r\n");
        }
        assert_eq!(inc.sequence_state(), State::Dialing);
        inc
    }

    #[test]
    fn busy_while_dialling_is_the_answer_to_atd() {
        let mut inc = dialing(0);
        let step = feed(&mut inc, b"\r\nBUSY\r\n");
        assert_ne!(step, Step::None);
        assert_ne!(inc.sequence_state(), State::Dialing);
    }

    #[test]
    fn call_end_while_dialling_is_dropped() {
        let mut inc = dialing(0);
        assert_eq!(feed(&mut inc, b"VOICE CALL: END: 000000\r\n"), Step::None);
        assert_eq!(inc.sequence_state(), State::Dialing);
        // The dial then succeeds: the call is open, not already over.
        feed(&mut inc, b"\r\nOK\r\n");
        assert_eq!(inc.phase(), Phase::CallOpen);
    }

    #[test]
    fn the_end_of_an_open_call_closes_the_incident() {
        let mut inc = dialing(0);
        let step = feed(&mut inc, b"\r\nOK\r\nVOICE CALL: BEGIN\r\n");
        assert!(matches!(step, Step::Modem(Action::Finished(_))));
        assert_eq!(inc.phase(), Phase::CallOpen);
        assert_eq!(
            feed(&mut inc, b"\r\nVOICE CALL: END: 000017\r\n"),
            Step::None
        );
        assert_eq!(inc.phase(), Phase::Over);
        assert!(!inc.active());
    }

    #[test]
    fn no_carrier_after_the_call_is_not_taken_for_a_gnss_answer() {
        let mut inc = dialing(3);
        feed(&mut inc, b"\r\nOK\r\n");
        assert_eq!(inc.sequence_state(), State::GnssQuerying);
        // The relative hangs up while the GNSS query is in flight.
        assert_eq!(feed(&mut inc, b"\r\nNO CARRIER\r\n"), Step::None);
        assert_eq!(inc.sequence_state(), State::GnssQuerying);
        // BUSY / NO ANSWER outside dialling are dropped too.
        assert_eq!(feed(&mut inc, b"\r\nBUSY\r\n\r\nNO ANSWER\r\n"), Step::None);
        assert_eq!(inc.sequence_state(), State::GnssQuerying);
        // The real answer still moves it on.
        assert_ne!(
            feed(&mut inc, b"+CGNSSINFO: ,,,,,,,,\r\nOK\r\n"),
            Step::None
        );
    }
}
