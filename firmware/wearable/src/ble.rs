// AI-DRAFT: written by an AI assistant (Claude Code, 2026-12-19); the team must review it.
//! BLE GATT server for event delivery (decision 36): one service with one characteristic that
//! sends packets (or fragments, PROTOCOL.md 4.1) to the app as indications.
//!
//! Only the transport lives here. What to send and when is `parksense_core::delivery`, the
//! link state (connected, subscribed, MTU) is `parksense_core::blelink`; both are host-tested.
//!
//! Bluedroid calls the callbacks below from its own task. They only answer the stack and
//! forward events over a channel ([`BleServer::try_recv`]); the main loop owns the journal and
//! `Delivery`, so those stay single-threaded.
//!
//! GATT server events are decoded here, not by `EspGatts::subscribe`: esp-idf-svc 0.54.2 does
//! `reason.try_into().unwrap()` on a disconnect, and its `GattConnReason` lacks common HCI codes
//! (0x15 "remote powered off" among them), so a phone switching Bluetooth off would panic the
//! belt. Checked in the crate source and on the upstream main branch on 2026-12-19. `EspGatts`
//! is kept for the calls (create service, indicate, respond); `gatts_handler` replaces its
//! callback right after `EspGatts::new`.
//!
//! Verified against the ESP-IDF v5.5.5 sources (not on a board): the confirm event carries the
//! characteristic value handle; `add_descriptor` passes no auto-response control.
//!
//! NOT VERIFIED on the board:
//! - That the CCCD write reaches us as a write event. A second review found that "no control"
//!   becomes `GATT_RSP_DEFAULT` in `gatt_db.c` and could not settle what that means for a CCCD.
//!   We answer only when `need_rsp` is set, so there is no double response; but if the stack
//!   answered by itself without a write event, `subscribed()` would stay false and nothing would
//!   be sent. First thing to check on the board: the "CCCD" log line after the phone subscribes.
//! - Advertising data (flags 3 bytes + 128-bit service UUID 18 bytes) and the scan response
//!   (name, 2 + 9 bytes) each fit in 31 bytes; counted by hand.
//! - Advertising restarts after a disconnect; interval 20-40 ms is the esp-idf-svc default and
//!   costs battery. A failed restart is only logged: the belt stays invisible until reboot.
//! - The link is not encrypted and not bonded: any phone nearby can subscribe (team decision).

use std::sync::atomic::{AtomicU8, Ordering};
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::{Arc, Mutex, OnceLock};

use esp_idf_svc::bt::ble::gap::{AdvConfiguration, BleGapEvent, EspBleGap};
use esp_idf_svc::bt::ble::gatt::server::{ConnectionId, EspGatts};
use esp_idf_svc::bt::ble::gatt::{
    set_local_mtu, AutoResponse, GattCharacteristic, GattDescriptor, GattId, GattInterface,
    GattResponse, GattServiceId, GattStatus, Handle, Permission, Property,
};
use esp_idf_svc::bt::{Ble, BtDriver, BtStatus, BtUuid};
use esp_idf_svc::hal::modem::BluetoothModemPeripheral;
use esp_idf_svc::nvs::EspDefaultNvsPartition;
use esp_idf_svc::sys::{
    esp, esp_ble_gatts_cb_param_t, esp_ble_gatts_close, esp_ble_gatts_register_callback,
    esp_gatt_if_t, esp_gatt_status_t, esp_gatt_status_t_ESP_GATT_BUSY,
    esp_gatt_status_t_ESP_GATT_CONGESTED, esp_gatt_status_t_ESP_GATT_OK, esp_gatts_cb_event_t,
    esp_gatts_cb_event_t_ESP_GATTS_ADD_CHAR_DESCR_EVT, esp_gatts_cb_event_t_ESP_GATTS_ADD_CHAR_EVT,
    esp_gatts_cb_event_t_ESP_GATTS_CONF_EVT, esp_gatts_cb_event_t_ESP_GATTS_CONNECT_EVT,
    esp_gatts_cb_event_t_ESP_GATTS_CREATE_EVT, esp_gatts_cb_event_t_ESP_GATTS_DISCONNECT_EVT,
    esp_gatts_cb_event_t_ESP_GATTS_MTU_EVT, esp_gatts_cb_event_t_ESP_GATTS_READ_EVT,
    esp_gatts_cb_event_t_ESP_GATTS_REG_EVT, esp_gatts_cb_event_t_ESP_GATTS_START_EVT,
    esp_gatts_cb_event_t_ESP_GATTS_WRITE_EVT, EspError, ESP_BLE_ADV_FLAG_BREDR_NOT_SPT,
    ESP_BLE_ADV_FLAG_GEN_DISC, ESP_ERR_INVALID_STATE,
};
use parksense_core::blelink::LinkEvent;
use parksense_core::delivery::MIN_MTU;
use parksense_core::proto::PACKET_LEN;

/// Service UUID. PLACEHOLDER: must match `SERVICE_UUID` in `app/src/ble.ts`; the team picks
/// the final value.
pub const SERVICE_UUID: u128 = 0xffffffff_0000_4000_8000_00000000a001;
/// Event characteristic (indicate). PLACEHOLDER: must match `EVENT_CHAR_UUID` in the app.
pub const EVENT_CHAR_UUID: u128 = 0xffffffff_0000_4000_8000_00000000a002;
/// Name in the scan response.
pub const DEVICE_NAME: &str = "ParkSense";

/// Client Characteristic Configuration Descriptor.
const CCCD_UUID: u16 = 0x2902;
const APP_ID: u16 = 0;
/// Service + characteristic declaration + value + CCCD.
const NUM_HANDLES: u16 = 4;

type Driver = BtDriver<'static, Ble>;
type Gap = EspBleGap<'static, Ble, Arc<Driver>>;
type Gatts = EspGatts<'static, Ble, Arc<Driver>>;

/// An event for the main loop.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BleMsg {
    Connected(ConnectionId),
    Disconnected(ConnectionId),
    Mtu {
        conn: ConnectionId,
        mtu: u16,
    },
    /// The app wrote the CCCD (2 bytes, little-endian).
    Cccd {
        conn: ConnectionId,
        value: [u8; 2],
    },
    /// The phone answered our indication.
    Confirm {
        conn: ConnectionId,
        ok: bool,
    },
}

impl BleMsg {
    /// The part of the event that changes the link state, if any.
    pub fn link_event(&self) -> Option<LinkEvent<'_>> {
        Some(match self {
            BleMsg::Connected(conn) => LinkEvent::Connected { conn: *conn },
            BleMsg::Disconnected(conn) => LinkEvent::Disconnected { conn: *conn },
            BleMsg::Mtu { conn, mtu } => LinkEvent::Mtu {
                conn: *conn,
                mtu: *mtu,
            },
            BleMsg::Cccd { conn, value } => LinkEvent::Cccd { conn: *conn, value },
            BleMsg::Confirm { .. } => return None,
        })
    }
}

/// Handles learned while the service is set up.
#[derive(Default)]
struct Handles {
    gatts_if: Option<GattInterface>,
    event: Option<Handle>,
    cccd: Option<Handle>,
    /// Current CCCD value, for reads by the app.
    cccd_value: [u8; 2],
}

struct Ctx {
    gap: Arc<Gap>,
    gatts: Arc<Gatts>,
    handles: Arc<Mutex<Handles>>,
    tx: Mutex<Sender<BleMsg>>,
}

static CTX: OnceLock<Ctx> = OnceLock::new();

pub struct BleServer {
    gatts: Arc<Gatts>,
    handles: Arc<Mutex<Handles>>,
    rx: Receiver<BleMsg>,
    // Keeps Bluetooth alive; dropping it stops Bluedroid.
    _gap: Arc<Gap>,
}

impl BleServer {
    /// Start Bluetooth, register the service and start advertising. Works once per boot.
    pub fn start(
        modem: impl BluetoothModemPeripheral + 'static,
        nvs: Option<EspDefaultNvsPartition>,
    ) -> Result<Self, EspError> {
        let driver = Arc::new(BtDriver::<Ble>::new(modem, nvs)?);
        let gap = Arc::new(EspBleGap::new(driver.clone())?);
        let gatts = Arc::new(EspGatts::new(driver)?);
        let handles = Arc::new(Mutex::new(Handles::default()));
        let (tx, rx) = channel();

        // Advertising starts once both the advertising data and the scan response are set.
        let configured = AtomicU8::new(0);
        let gap_cb = gap.clone();
        gap.subscribe(move |event| match event {
            BleGapEvent::AdvertisingConfigured(status)
            | BleGapEvent::ScanResponseConfigured(status) => {
                if !matches!(status, BtStatus::Success) {
                    log::error!("ble: advertising setup failed: {status:?}");
                } else if configured.fetch_add(1, Ordering::Relaxed) == 1 {
                    if let Err(e) = gap_cb.start_advertising() {
                        log::error!("ble: cannot start advertising: {e:?}");
                    }
                }
            }
            BleGapEvent::AdvertisingStarted(status) => log::info!("ble: advertising: {status:?}"),
            _ => {}
        })?;

        let ctx = Ctx {
            gap: gap.clone(),
            gatts: gatts.clone(),
            handles: handles.clone(),
            tx: Mutex::new(tx),
        };
        if CTX.set(ctx).is_err() {
            // EspGatts::new above already fails on a second start; this is a second guard.
            return Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>());
        }
        // Replace the callback EspGatts::new registered (see the module docs).
        esp!(unsafe { esp_ble_gatts_register_callback(Some(gatts_handler)) })?;

        // The phone proposes the MTU and the smaller of the two is used. A whole packet needs
        // MIN_MTU; more buys nothing.
        set_local_mtu(MIN_MTU)?;
        gap.set_device_name(DEVICE_NAME)?;
        gap.set_adv_conf(&AdvConfiguration {
            // LE only, general discoverable, as in the ESP-IDF gatt_server example.
            flag: (ESP_BLE_ADV_FLAG_GEN_DISC | ESP_BLE_ADV_FLAG_BREDR_NOT_SPT) as u8,
            service_uuid: Some(BtUuid::uuid128(SERVICE_UUID)),
            ..Default::default()
        })?;
        gap.set_adv_conf(&AdvConfiguration {
            set_scan_rsp: true,
            include_name: true,
            ..Default::default()
        })?;
        gatts.register_app(APP_ID)?;

        Ok(Self {
            gatts,
            handles,
            rx,
            _gap: gap,
        })
    }

    /// The next event from the Bluetooth task, if any.
    pub fn try_recv(&self) -> Option<BleMsg> {
        self.rx.try_recv().ok()
    }

    /// Send one indication on the event characteristic. Its answer comes as
    /// [`BleMsg::Confirm`].
    pub fn indicate(&self, conn: ConnectionId, data: &[u8]) -> Result<(), EspError> {
        let (gatts_if, event) = {
            let h = lock(&self.handles);
            (h.gatts_if, h.event)
        };
        let (Some(gatts_if), Some(event)) = (gatts_if, event) else {
            return Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>());
        };
        self.gatts.indicate(gatts_if, conn, event, data)
    }

    /// Drop the connection, e.g. when the phone does not answer an indication: the stack
    /// refuses a new indication on that connection until the old one is answered.
    pub fn close(&self, conn: ConnectionId) -> Result<(), EspError> {
        let Some(gatts_if) = lock(&self.handles).gatts_if else {
            return Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>());
        };
        esp!(unsafe { esp_ble_gatts_close(gatts_if, conn) })
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    // A panic elsewhere while holding the lock leaves plain data behind: still usable.
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// A GATT server event, decoded without panics. Statuses stay raw.
enum Event<'a> {
    Registered {
        status: esp_gatt_status_t,
        app_id: u16,
    },
    Created {
        status: esp_gatt_status_t,
        service_handle: Handle,
    },
    CharAdded {
        status: esp_gatt_status_t,
        attr_handle: Handle,
        service_handle: Handle,
    },
    DescrAdded {
        status: esp_gatt_status_t,
        attr_handle: Handle,
    },
    Started {
        status: esp_gatt_status_t,
    },
    Connected {
        conn: ConnectionId,
    },
    Disconnected {
        conn: ConnectionId,
        reason: u32,
    },
    Mtu {
        conn: ConnectionId,
        mtu: u16,
    },
    Write {
        conn: ConnectionId,
        trans_id: u32,
        handle: Handle,
        offset: u16,
        need_rsp: bool,
        is_prep: bool,
        value: &'a [u8],
    },
    Read {
        conn: ConnectionId,
        trans_id: u32,
        handle: Handle,
        need_rsp: bool,
    },
    Confirm {
        status: esp_gatt_status_t,
        conn: ConnectionId,
        handle: Handle,
    },
}

impl<'a> Event<'a> {
    /// # Safety
    /// `param` must be the parameter block Bluedroid passed with `event`.
    // The bindgen event constants are lower case, as in the C headers.
    #[allow(non_upper_case_globals)]
    unsafe fn decode(
        event: esp_gatts_cb_event_t,
        param: &'a esp_ble_gatts_cb_param_t,
    ) -> Option<Self> {
        // SAFETY: each arm reads the union field that belongs to its event.
        unsafe {
            Some(match event {
                esp_gatts_cb_event_t_ESP_GATTS_REG_EVT => Event::Registered {
                    status: param.reg.status,
                    app_id: param.reg.app_id,
                },
                esp_gatts_cb_event_t_ESP_GATTS_CREATE_EVT => Event::Created {
                    status: param.create.status,
                    service_handle: param.create.service_handle,
                },
                esp_gatts_cb_event_t_ESP_GATTS_ADD_CHAR_EVT => Event::CharAdded {
                    status: param.add_char.status,
                    attr_handle: param.add_char.attr_handle,
                    service_handle: param.add_char.service_handle,
                },
                esp_gatts_cb_event_t_ESP_GATTS_ADD_CHAR_DESCR_EVT => Event::DescrAdded {
                    status: param.add_char_descr.status,
                    attr_handle: param.add_char_descr.attr_handle,
                },
                esp_gatts_cb_event_t_ESP_GATTS_START_EVT => Event::Started {
                    status: param.start.status,
                },
                esp_gatts_cb_event_t_ESP_GATTS_CONNECT_EVT => Event::Connected {
                    conn: param.connect.conn_id,
                },
                esp_gatts_cb_event_t_ESP_GATTS_DISCONNECT_EVT => Event::Disconnected {
                    conn: param.disconnect.conn_id,
                    reason: param.disconnect.reason,
                },
                esp_gatts_cb_event_t_ESP_GATTS_MTU_EVT => Event::Mtu {
                    conn: param.mtu.conn_id,
                    mtu: param.mtu.mtu,
                },
                esp_gatts_cb_event_t_ESP_GATTS_WRITE_EVT => {
                    let w = &param.write;
                    let value = if w.value.is_null() || w.len == 0 {
                        &[][..]
                    } else {
                        core::slice::from_raw_parts(w.value, w.len as usize)
                    };
                    Event::Write {
                        conn: w.conn_id,
                        trans_id: w.trans_id,
                        handle: w.handle,
                        offset: w.offset,
                        need_rsp: w.need_rsp,
                        is_prep: w.is_prep,
                        value,
                    }
                }
                esp_gatts_cb_event_t_ESP_GATTS_READ_EVT => Event::Read {
                    conn: param.read.conn_id,
                    trans_id: param.read.trans_id,
                    handle: param.read.handle,
                    need_rsp: param.read.need_rsp,
                },
                esp_gatts_cb_event_t_ESP_GATTS_CONF_EVT => Event::Confirm {
                    status: param.conf.status,
                    conn: param.conf.conn_id,
                    handle: param.conf.handle,
                },
                _ => return None,
            })
        }
    }
}

unsafe extern "C" fn gatts_handler(
    event: esp_gatts_cb_event_t,
    gatts_if: esp_gatt_if_t,
    param: *mut esp_ble_gatts_cb_param_t,
) {
    // SAFETY: Bluedroid passes a valid parameter block for the duration of the call.
    let (Some(ctx), Some(param)) = (CTX.get(), unsafe { param.as_ref() }) else {
        return;
    };
    // SAFETY: `param` came with `event`.
    let Some(event) = (unsafe { Event::decode(event, param) }) else {
        return;
    };
    if let Err(e) = on_gatts(ctx, gatts_if, event) {
        log::error!("ble: {e:?}");
    }
}

fn on_gatts(ctx: &Ctx, gatts_if: GattInterface, event: Event) -> Result<(), EspError> {
    let gatts = &ctx.gatts;
    match event {
        Event::Registered { status, app_id } if app_id == APP_ID => {
            check(status, "register")?;
            lock(&ctx.handles).gatts_if = Some(gatts_if);
            let id = GattServiceId {
                id: GattId {
                    uuid: BtUuid::uuid128(SERVICE_UUID),
                    inst_id: 0,
                },
                is_primary: true,
            };
            gatts.create_service(gatts_if, &id, NUM_HANDLES)?;
        }
        Event::Created {
            status,
            service_handle,
        } => {
            check(status, "create service")?;
            gatts.start_service(service_handle)?;
            let event_char = GattCharacteristic {
                uuid: BtUuid::uuid128(EVENT_CHAR_UUID),
                // The value is never read or written, only indicated.
                permissions: Default::default(),
                properties: Property::Indicate.into(),
                max_len: PACKET_LEN,
                auto_rsp: AutoResponse::ByApp,
            };
            gatts.add_characteristic(service_handle, &event_char, &[])?;
        }
        Event::CharAdded {
            status,
            attr_handle,
            service_handle,
        } => {
            check(status, "add characteristic")?;
            lock(&ctx.handles).event = Some(attr_handle);
            let cccd = GattDescriptor {
                uuid: BtUuid::uuid16(CCCD_UUID),
                permissions: Permission::Read | Permission::Write,
            };
            gatts.add_descriptor(service_handle, &cccd)?;
        }
        Event::DescrAdded {
            status,
            attr_handle,
        } => {
            check(status, "add CCCD")?;
            lock(&ctx.handles).cccd = Some(attr_handle);
        }
        Event::Started { status } => {
            check(status, "start service")?;
            log::info!("ble: service started");
        }
        Event::Connected { conn } => {
            lock(&ctx.handles).cccd_value = [0, 0];
            send(ctx, BleMsg::Connected(conn));
        }
        Event::Disconnected { conn, reason } => {
            log::info!("ble: disconnected, reason {reason:#x}");
            send(ctx, BleMsg::Disconnected(conn));
            ctx.gap.start_advertising()?;
        }
        Event::Mtu { conn, mtu } => send(ctx, BleMsg::Mtu { conn, mtu }),
        Event::Write {
            conn,
            trans_id,
            handle,
            offset,
            need_rsp,
            is_prep,
            value,
        } => {
            let is_cccd = lock(&ctx.handles).cccd == Some(handle);
            let status = match (is_cccd, value) {
                (false, _) => GattStatus::WriteNotPermitted,
                _ if is_prep => GattStatus::ReqNotSupported,
                _ if offset != 0 => GattStatus::InvalidOffset,
                (true, &[lo, hi]) => {
                    log::info!(
                        "ble: CCCD {:#06x}, need_rsp {need_rsp}",
                        u16::from_le_bytes([lo, hi])
                    );
                    lock(&ctx.handles).cccd_value = [lo, hi];
                    send(
                        ctx,
                        BleMsg::Cccd {
                            conn,
                            value: [lo, hi],
                        },
                    );
                    GattStatus::Ok
                }
                (true, _) => GattStatus::InvalidAttrLen,
            };
            if need_rsp {
                gatts.send_response(gatts_if, conn, trans_id, status, None)?;
            }
        }
        Event::Read {
            conn,
            trans_id,
            handle,
            need_rsp: true,
        } => {
            let (is_cccd, value) = {
                let h = lock(&ctx.handles);
                (h.cccd == Some(handle), h.cccd_value)
            };
            if is_cccd {
                let mut rsp = GattResponse::new();
                rsp.attr_handle(handle).value(&value)?;
                gatts.send_response(gatts_if, conn, trans_id, GattStatus::Ok, Some(&rsp))?;
            } else {
                let status = GattStatus::ReadNotPermitted;
                gatts.send_response(gatts_if, conn, trans_id, status, None)?;
            }
        }
        Event::Confirm {
            status,
            conn,
            handle,
        } if lock(&ctx.handles).event == Some(handle) => {
            // BUSY: an earlier indication is still unanswered, ours was not sent. CONGESTED:
            // ours was sent and its answer comes later (ESP-IDF gatt_api.c). Neither is the
            // phone's answer, so neither is passed on.
            if status == esp_gatt_status_t_ESP_GATT_BUSY
                || status == esp_gatt_status_t_ESP_GATT_CONGESTED
            {
                log::warn!("ble: indication status {status:#x}, waiting for the answer");
            } else {
                let ok = status == esp_gatt_status_t_ESP_GATT_OK;
                send(ctx, BleMsg::Confirm { conn, ok });
            }
        }
        _ => {}
    }
    Ok(())
}

fn check(status: esp_gatt_status_t, what: &str) -> Result<(), EspError> {
    if status == esp_gatt_status_t_ESP_GATT_OK {
        Ok(())
    } else {
        log::error!("ble: {what} failed: status {status:#x}");
        Err(EspError::from_infallible::<ESP_ERR_INVALID_STATE>())
    }
}

fn send(ctx: &Ctx, msg: BleMsg) {
    // The receiver lives in `BleServer`; if it is gone nobody is listening anyway.
    let _ = lock(&ctx.tx).send(msg);
}
