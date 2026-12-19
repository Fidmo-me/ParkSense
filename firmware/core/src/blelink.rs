// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review and understand it before use.
//! BLE link state for event delivery: turns GATT server events into what
//! [`crate::delivery::Delivery::set_link`] needs (is the app subscribed to indications, which ATT
//! MTU). Kept apart from the ESP-IDF code so it can be tested on a laptop.
//!
//! One connection at a time: events for another connection are ignored, a new connection
//! replaces the old one. The subscription (CCCD, descriptor 0x2902) and the MTU belong to a
//! connection and start from "not subscribed" and the default MTU on every connect: the belt
//! does not bond, so nothing is remembered between connections.

/// Default ATT MTU of a new connection.
pub const DEFAULT_MTU: u16 = 23;

/// CCCD bit for indications (bit 0 is notifications, which the belt does not send).
pub const CCCD_INDICATE: u16 = 0x0002;

/// A GATT server event that matters for delivery.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LinkEvent<'a> {
    Connected {
        conn: u16,
    },
    Disconnected {
        conn: u16,
    },
    Mtu {
        conn: u16,
        mtu: u16,
    },
    /// The app wrote the CCCD of the event characteristic.
    Cccd {
        conn: u16,
        value: &'a [u8],
    },
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BleLink {
    conn: Option<u16>,
    mtu: u16,
    indicate: bool,
}

impl Default for BleLink {
    fn default() -> Self {
        Self::new()
    }
}

impl BleLink {
    pub const fn new() -> Self {
        Self {
            conn: None,
            mtu: 0,
            indicate: false,
        }
    }

    pub fn apply(&mut self, event: LinkEvent<'_>) {
        match event {
            LinkEvent::Connected { conn } => {
                *self = Self {
                    conn: Some(conn),
                    mtu: DEFAULT_MTU,
                    indicate: false,
                };
            }
            LinkEvent::Disconnected { conn } if self.conn == Some(conn) => *self = Self::new(),
            LinkEvent::Mtu { conn, mtu } if self.conn == Some(conn) => self.mtu = mtu,
            LinkEvent::Cccd {
                conn,
                value: &[lo, hi],
            } if self.conn == Some(conn) => {
                self.indicate = u16::from_le_bytes([lo, hi]) & CCCD_INDICATE != 0;
            }
            _ => {}
        }
    }

    /// The current connection, if any.
    pub fn conn(&self) -> Option<u16> {
        self.conn
    }

    /// The app is connected and subscribed to indications.
    pub fn subscribed(&self) -> bool {
        // Disconnect clears `indicate`, so it is only set while connected.
        self.indicate
    }

    /// The negotiated ATT MTU of the current connection (0 when there is none).
    pub fn mtu(&self) -> u16 {
        self.mtu
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn link(events: &[LinkEvent<'_>]) -> BleLink {
        let mut l = BleLink::new();
        for &e in events {
            l.apply(e);
        }
        l
    }

    const ON: &[u8] = &[0x02, 0x00];
    const OFF: &[u8] = &[0x00, 0x00];

    #[test]
    fn nothing_before_a_connection() {
        let l = BleLink::new();
        assert_eq!((l.conn(), l.subscribed()), (None, false));
        // A CCCD write or an MTU with no connection changes nothing.
        let l = link(&[
            LinkEvent::Cccd { conn: 0, value: ON },
            LinkEvent::Mtu { conn: 0, mtu: 100 },
        ]);
        assert_eq!(l, BleLink::new());
    }

    #[test]
    fn connect_starts_unsubscribed_with_the_default_mtu() {
        let l = link(&[LinkEvent::Connected { conn: 3 }]);
        assert_eq!(
            (l.conn(), l.subscribed(), l.mtu()),
            (Some(3), false, DEFAULT_MTU)
        );
    }

    #[test]
    fn cccd_indicate_bit_subscribes_and_clearing_it_unsubscribes() {
        let mut l = link(&[
            LinkEvent::Connected { conn: 3 },
            LinkEvent::Cccd { conn: 3, value: ON },
        ]);
        assert!(l.subscribed());
        l.apply(LinkEvent::Cccd {
            conn: 3,
            value: OFF,
        });
        assert!(!l.subscribed());
        // Notifications only (bit 0) is not a subscription to indications.
        l.apply(LinkEvent::Cccd {
            conn: 3,
            value: &[0x01, 0x00],
        });
        assert!(!l.subscribed());
        // Both bits: indications are on.
        l.apply(LinkEvent::Cccd {
            conn: 3,
            value: &[0x03, 0x00],
        });
        assert!(l.subscribed());
    }

    #[test]
    fn malformed_cccd_value_is_ignored() {
        let mut l = link(&[
            LinkEvent::Connected { conn: 3 },
            LinkEvent::Cccd { conn: 3, value: ON },
        ]);
        for bad in [&[][..], &[0x00][..], &[0x00, 0x00, 0x00][..]] {
            l.apply(LinkEvent::Cccd {
                conn: 3,
                value: bad,
            });
            assert!(l.subscribed());
        }
    }

    #[test]
    fn mtu_is_taken_for_the_current_connection_only() {
        let mut l = link(&[
            LinkEvent::Connected { conn: 3 },
            LinkEvent::Mtu { conn: 3, mtu: 128 },
        ]);
        assert_eq!(l.mtu(), 128);
        l.apply(LinkEvent::Mtu { conn: 4, mtu: 517 });
        l.apply(LinkEvent::Cccd { conn: 4, value: ON });
        assert_eq!((l.mtu(), l.subscribed()), (128, false));
    }

    #[test]
    fn disconnect_of_the_current_connection_resets_everything() {
        let mut l = link(&[
            LinkEvent::Connected { conn: 3 },
            LinkEvent::Mtu { conn: 3, mtu: 128 },
            LinkEvent::Cccd { conn: 3, value: ON },
        ]);
        l.apply(LinkEvent::Disconnected { conn: 4 });
        assert!(l.subscribed());
        l.apply(LinkEvent::Disconnected { conn: 3 });
        assert_eq!(l, BleLink::new());
        // Reconnecting does not bring the old subscription or MTU back.
        l.apply(LinkEvent::Connected { conn: 3 });
        assert_eq!((l.subscribed(), l.mtu()), (false, DEFAULT_MTU));
    }

    #[test]
    fn a_new_connection_replaces_the_old_one() {
        let mut l = link(&[
            LinkEvent::Connected { conn: 3 },
            LinkEvent::Mtu { conn: 3, mtu: 128 },
            LinkEvent::Cccd { conn: 3, value: ON },
        ]);
        l.apply(LinkEvent::Connected { conn: 5 });
        assert_eq!(
            (l.conn(), l.subscribed(), l.mtu()),
            (Some(5), false, DEFAULT_MTU)
        );
        // The late disconnect of the old one does not drop the new one.
        l.apply(LinkEvent::Cccd { conn: 5, value: ON });
        l.apply(LinkEvent::Disconnected { conn: 3 });
        assert!(l.subscribed());
    }
}
