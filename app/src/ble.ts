// AI-DRAFT: review and understand before use (rule A3.3).
//
// Thin Web Bluetooth wrapper. NOT TESTABLE OFFLINE and NOT verified on real hardware:
// it needs a browser with Web Bluetooth (Chrome on Android/desktop, secure context: https or localhost),
// a user gesture, and the real firmware. Nothing here proves that the BLE link works.
//
// OPEN QUESTIONS to agree with the firmware (firmware/core/PROTOCOL.md is the intended place):
//  - The UUIDs below are PLACEHOLDERS, not agreed with anyone.
//  - One 22-byte packet per indication at ATT MTU >= 25. At the default MTU 23 the belt sends two
//    fragments (decision 2) and FragmentJoiner puts them back together. [НЕ ПРОВЕРЕНО] whether Chrome
//    negotiates a larger MTU, and that fragments arrive in order (expected on one ATT bearer).
//  - The belt sends indications (decision 36): the phone's Bluetooth stack confirms each one;
//    startNotifications() subscribes to indications as well [НЕ ПРОВЕРЕНО]. The only write to the belt is
//    the standard CCCD subscription done by startNotifications(); the app sends no commands or data.
//  - History readout (journal) and time sync are not implemented. The app only displays data.
import { FragmentJoiner, decode } from "./proto.ts";
import type { DecodeError, Packet } from "./proto.ts";

// ----- PLACEHOLDER UUIDs: replace after agreeing with the firmware -----
export const SERVICE_UUID = "ffffffff-0000-4000-8000-00000000a001"; // PLACEHOLDER
export const EVENT_CHAR_UUID = "ffffffff-0000-4000-8000-00000000a002"; // PLACEHOLDER (indicate, packet or fragment)
// -----------------------------------------------------------------------

export interface BleHandlers {
  onPacket(packet: Packet): void;
  /** Called for a notification that failed strict validation (length/version/type/crc),
   *  or for a second fragment that came without a first one. */
  onInvalid?(error: DecodeError | "fragment"): void;
  onDisconnected?(): void;
}

export interface BleConnection {
  deviceName: string;
  disconnect(): void;
}

export function isWebBluetoothAvailable(): boolean {
  return typeof (globalThis as any).navigator !== "undefined" && "bluetooth" in (globalThis as any).navigator;
}

/** Must be called from a user gesture (button click). Throws if the user cancels or the link fails. */
export async function connectBle(handlers: BleHandlers): Promise<BleConnection> {
  const bt = (globalThis as any).navigator?.bluetooth;
  if (!bt) throw new Error("Web Bluetooth недоступен в этом браузере");
  const device = await bt.requestDevice({ filters: [{ services: [SERVICE_UUID] }] });
  const joiner = new FragmentJoiner();
  device.addEventListener("gattserverdisconnected", () => {
    joiner.reset();
    handlers.onDisconnected?.();
  });
  const server = await device.gatt.connect();
  const service = await server.getPrimaryService(SERVICE_UUID);
  const ch = await service.getCharacteristic(EVENT_CHAR_UUID);
  ch.addEventListener("characteristicvaluechanged", (ev: any) => {
    const dv: DataView = ev.target.value;
    const joined = joiner.feed(new Uint8Array(dv.buffer, dv.byteOffset, dv.byteLength));
    if (joined.kind === "wait") return;
    if (joined.kind === "orphan") {
      handlers.onInvalid?.("fragment");
      return;
    }
    const r = decode(joined.bytes);
    if (r.ok) handlers.onPacket(r.packet);
    else handlers.onInvalid?.(r.error);
  });
  await ch.startNotifications();
  return {
    deviceName: device.name ?? "устройство",
    disconnect: () => device.gatt.disconnect(),
  };
}
